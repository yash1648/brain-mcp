use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::Utc;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use brain_core::CoreError;
use brain_core::learning::{CandidateCategory, EvidenceItem, EvidenceKind, LearningCandidate};
use brain_core::model::{Scope, VerificationStatus};
use brain_core::security::CapabilityScope;
use brain_core::skills::{
    SkillCompatibilityStatus, SkillEdge, SkillKind, SkillRecord, SkillRelationKind,
    SkillSecurityFinding, SkillTrust, analyze_skill_security, evaluate_skill_compatibility,
    parse_skill_markdown,
};

use crate::error::StorageError;
use crate::learning::LearningStore;
use crate::lock::{FileLock, atomic_write};
use crate::migrations::{configure_connection, migrate};
use crate::search::sanitize_fts_query;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillDiscoveryRoot {
    pub harness: String,
    pub path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillDiscoveryReport {
    pub scanned_roots: usize,
    pub discovered: usize,
    pub updated: usize,
    pub unchanged: usize,
    pub removed: usize,
    pub duplicates_detected: Vec<String>,
    pub skipped_symlinks: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillDependencyReport {
    pub skill_id: String,
    pub name: String,
    pub resolved_order: Vec<String>,
    pub missing: Vec<String>,
    pub cycles: Vec<Vec<String>>,
    pub conflicts: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillSyncAction {
    pub skill_id: String,
    pub name: String,
    pub source_path: String,
    pub target_path: String,
    pub action: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillSyncManifest {
    pub sync_id: String,
    pub target_harness: String,
    pub target_root: String,
    pub created_at: String,
    pub actions: Vec<SkillSyncAction>,
    pub backup_files: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillInspectReport {
    pub skill: SkillRecord,
    pub security_findings: Vec<SkillSecurityFinding>,
    pub compatibility: BTreeMap<String, (SkillCompatibilityStatus, String)>,
    pub dependencies: SkillDependencyReport,
    pub instructions_preview: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillUsageStat {
    pub skill_id: String,
    pub harness: String,
    pub count: usize,
    pub last_used: String,
}

pub struct SkillRegistryStore {
    pub db_path: PathBuf,
    pub base_dir: PathBuf,
    pub lock_path: PathBuf,
    pub read_only: bool,
    pub capability: CapabilityScope,
}

impl SkillRegistryStore {
    pub fn new(
        db_path: &Path,
        base_dir: &Path,
        lock_path: &Path,
        read_only: bool,
        capability: CapabilityScope,
    ) -> Self {
        Self {
            db_path: db_path.to_path_buf(),
            base_dir: base_dir.to_path_buf(),
            lock_path: lock_path.to_path_buf(),
            read_only,
            capability,
        }
    }

    fn open_conn(&self) -> Result<Connection, StorageError> {
        if self.read_only {
            if !self.db_path.exists() {
                return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                    "skill registry database does not exist yet in read-only mode".into(),
                )));
            }
            let conn = Connection::open_with_flags(
                &self.db_path,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                    | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )?;
            Ok(conn)
        } else {
            if let Some(p) = self.db_path.parent() {
                std::fs::create_dir_all(p)?;
            }
            let conn = Connection::open(&self.db_path)?;
            configure_connection(&conn)?;
            migrate(&conn, false)?;
            Ok(conn)
        }
    }

    pub fn default_roots(cwd: Option<&Path>) -> Vec<SkillDiscoveryRoot> {
        let mut roots = Vec::new();
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            let candidates = [
                ("agy", home.join(".gemini/antigravity-cli/skills")),
                ("agy", home.join(".gemini/config/skills")),
                ("agy", home.join(".agents/skills")),
                ("claude-code", home.join(".claude/skills")),
                ("codex", home.join(".codex/skills")),
                ("opencode", home.join(".config/opencode/skills")),
                ("hermes", home.join(".hermes/skills")),
                ("pi", home.join(".pi/agent/skills")),
            ];
            for (harness, path) in candidates {
                if path.exists() {
                    roots.push(SkillDiscoveryRoot {
                        harness: harness.to_string(),
                        path,
                    });
                }
            }
        }
        if let Some(c) = cwd {
            for (harness, rel) in [
                ("claude-code", ".claude/skills"),
                ("codex", ".codex/skills"),
                ("opencode", ".opencode/skills"),
                ("agy", ".agents/skills"),
            ] {
                let p = c.join(rel);
                if p.exists() {
                    roots.push(SkillDiscoveryRoot {
                        harness: harness.to_string(),
                        path: p,
                    });
                }
            }
        }
        roots
    }

    pub fn discover(
        &self,
        roots: &[SkillDiscoveryRoot],
    ) -> Result<SkillDiscoveryReport, StorageError> {
        if self.read_only {
            return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                "skill discovery write requires non-read-only store".into(),
            )));
        }
        let _lock = FileLock::acquire_exclusive(&self.lock_path)?;
        let mut conn = self.open_conn()?;

        let mut existing_hashes: HashMap<String, String> = HashMap::new();
        {
            let mut stmt = conn.prepare("SELECT source_path, content_hash FROM skills")?;
            let rows =
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows {
                let (p, h) = row?;
                existing_hashes.insert(p, h);
            }
        }

        let approvals = load_durable_approvals(&self.base_dir);
        let mut seen_paths = HashSet::new();
        let mut name_to_paths: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut discovered = 0usize;
        let mut updated = 0usize;
        let mut unchanged = 0usize;
        let mut skipped_symlinks = 0usize;
        let mut scanned_roots = 0usize;

        let tx = conn.transaction()?;
        for root in roots {
            if !root.path.exists() {
                continue;
            }
            scanned_roots += 1;
            for entry in WalkDir::new(&root.path).follow_links(false).max_depth(4) {
                let entry = match entry {
                    Ok(e) => e,
                    Err(_) => continue,
                };
                if entry.path_is_symlink() {
                    skipped_symlinks += 1;
                    continue;
                }
                if !entry.file_type().is_file() {
                    continue;
                }
                let fname = entry.file_name().to_string_lossy();
                if fname != "SKILL.md" {
                    continue;
                }
                let path_str = entry.path().to_string_lossy().to_string();
                seen_paths.insert(path_str.clone());

                let raw = match std::fs::read_to_string(entry.path()) {
                    Ok(s) => s,
                    Err(_) => continue,
                };
                let skill_dir = entry.path().parent().unwrap_or(&root.path);
                let mut script_refs = Vec::new();
                for sub in ["scripts", "bin"] {
                    let sdir = skill_dir.join(sub);
                    if sdir.is_dir() {
                        for se in WalkDir::new(&sdir)
                            .follow_links(false)
                            .max_depth(2)
                            .into_iter()
                            .flatten()
                        {
                            if se.file_type().is_file() {
                                script_refs.push(se.path().to_string_lossy().to_string());
                            }
                        }
                    }
                }
                script_refs.sort();
                let has_scripts = !script_refs.is_empty();
                let mut record =
                    parse_skill_markdown(&root.harness, &path_str, &raw, has_scripts, script_refs);
                // Bind content_hash to SKILL.md AND all bundled script contents so script tampering invalidates approval
                if has_scripts {
                    let mut hasher = blake3::Hasher::new();
                    hasher.update(raw.as_bytes());
                    for sp in &record.script_refs {
                        hasher.update(sp.as_bytes());
                        if let Ok(sb) = std::fs::read(sp) {
                            hasher.update(&sb);
                        }
                    }
                    record.content_hash = hasher.finalize().to_hex().to_string();
                }
                if let Some(app) = approvals.get(&record.skill_id)
                    && app.approved_content_hash == record.content_hash
                {
                    record.trust = SkillTrust::Verified;
                    record.verification_status = VerificationStatus::Verified;
                    record.last_verified_at = app.approved_at;
                    record.extra_frontmatter.insert(
                        "approved_content_hash".into(),
                        serde_json::Value::String(record.content_hash.clone()),
                    );
                }
                name_to_paths
                    .entry(record.name.clone())
                    .or_default()
                    .push(path_str.clone());

                match existing_hashes.get(&path_str) {
                    Some(prev) if prev == &record.content_hash => {
                        unchanged += 1;
                        continue;
                    }
                    Some(_) => updated += 1,
                    None => discovered += 1,
                }

                upsert_skill_tx(&tx, &record)?;
            }
        }

        // Remove skills whose source_path no longer exists under any scanned root
        let mut removed = 0usize;
        for prev_path in existing_hashes.keys() {
            if !seen_paths.contains(prev_path)
                && !Path::new(prev_path).exists()
                && let Some(sid) = tx
                    .query_row(
                        "SELECT skill_id FROM skills WHERE source_path = ?1",
                        rusqlite::params![prev_path],
                        |r| r.get::<_, String>(0),
                    )
                    .optional()?
            {
                tx.execute(
                    "DELETE FROM skills WHERE skill_id = ?1",
                    rusqlite::params![sid],
                )?;
                tx.execute(
                    "DELETE FROM skills_fts WHERE skill_id = ?1",
                    rusqlite::params![sid],
                )?;
                tx.execute(
                    "DELETE FROM skill_edges WHERE from_skill = ?1 OR to_skill = ?1",
                    rusqlite::params![sid],
                )?;
                removed += 1;
            }
        }
        tx.commit()?;

        let duplicates_detected = name_to_paths
            .into_iter()
            .filter(|(_, paths)| paths.len() > 1)
            .map(|(name, paths)| format!("{name} ({} copies)", paths.len()))
            .collect();

        Ok(SkillDiscoveryReport {
            scanned_roots,
            discovered,
            updated,
            unchanged,
            removed,
            duplicates_detected,
            skipped_symlinks,
        })
    }

    pub fn list(
        &self,
        harness: Option<&str>,
        limit: usize,
    ) -> Result<Vec<SkillRecord>, StorageError> {
        let conn = self.open_conn()?;
        let mut out = Vec::new();
        if let Some(h) = harness {
            let mut stmt = conn.prepare(
                "SELECT record_json FROM skills WHERE origin_harness = ?1 ORDER BY name ASC LIMIT ?2",
            )?;
            let rows = stmt.query_map(rusqlite::params![h, limit as i64], |r| {
                r.get::<_, String>(0)
            })?;
            for r in rows {
                if let Ok(rec) = serde_json::from_str::<SkillRecord>(&r?) {
                    out.push(rec);
                }
            }
        } else {
            let mut stmt =
                conn.prepare("SELECT record_json FROM skills ORDER BY name ASC LIMIT ?1")?;
            let rows =
                stmt.query_map(rusqlite::params![limit as i64], |r| r.get::<_, String>(0))?;
            for r in rows {
                if let Ok(rec) = serde_json::from_str::<SkillRecord>(&r?) {
                    out.push(rec);
                }
            }
        }
        Ok(out)
    }

    pub fn get(&self, id_or_name: &str) -> Result<Option<SkillRecord>, StorageError> {
        let conn = self.open_conn()?;
        let row = conn
            .query_row(
                "SELECT record_json FROM skills WHERE skill_id = ?1 OR name = ?1 LIMIT 1",
                rusqlite::params![id_or_name],
                |r| r.get::<_, String>(0),
            )
            .optional()?;
        match row {
            Some(j) => Ok(serde_json::from_str(&j).ok()),
            None => Ok(None),
        }
    }

    pub fn search(
        &self,
        query: &str,
        harness: Option<&str>,
        limit: usize,
    ) -> Result<Vec<SkillRecord>, StorageError> {
        let conn = self.open_conn()?;
        let Some(fts_q) = sanitize_fts_query(query, false) else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        let sql = "SELECT s.record_json FROM skills_fts f \
                   JOIN skills s ON s.skill_id = f.skill_id \
                   WHERE skills_fts MATCH ?1 \
                   ORDER BY bm25(skills_fts) ASC LIMIT ?2";
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map(rusqlite::params![fts_q, (limit * 3) as i64], |r| {
            r.get::<_, String>(0)
        })?;
        for r in rows {
            if let Ok(rec) = serde_json::from_str::<SkillRecord>(&r?) {
                if let Some(h) = harness
                    && rec.origin_harness != h
                    && !rec.compatible_harnesses.iter().any(|x| x == h)
                {
                    continue;
                }
                out.push(rec);
                if out.len() >= limit {
                    break;
                }
            }
        }
        Ok(out)
    }

    pub fn recommend(
        &self,
        task_query: &str,
        target_harness: Option<&str>,
        limit: usize,
    ) -> Result<Vec<SkillRecord>, StorageError> {
        let mut candidates = self.search(task_query, target_harness, limit * 2)?;
        // Never recommend unverified/blocked executable skills as ready to execute
        candidates.retain(|s| {
            !(s.kind == SkillKind::Executable && s.trust == SkillTrust::Unverified) && s.enabled
        });
        candidates.truncate(limit);
        Ok(candidates)
    }

    pub fn resolve_dependencies(
        &self,
        id_or_name: &str,
    ) -> Result<SkillDependencyReport, StorageError> {
        let all = self.list(None, 2000)?;
        let by_name: HashMap<String, SkillRecord> =
            all.iter().map(|s| (s.name.clone(), s.clone())).collect();
        let by_id: HashMap<String, SkillRecord> = all
            .iter()
            .map(|s| (s.skill_id.clone(), s.clone()))
            .collect();

        let root = by_id
            .get(id_or_name)
            .or_else(|| by_name.get(id_or_name))
            .ok_or_else(|| StorageError::Core(CoreError::NotFound(id_or_name.to_string())))?;

        struct DfsState {
            visiting: HashSet<String>,
            visited: HashSet<String>,
            stack: Vec<String>,
            order: Vec<String>,
            missing: Vec<String>,
            cycles: Vec<Vec<String>>,
            conflicts: Vec<String>,
        }
        let mut st = DfsState {
            visiting: HashSet::new(),
            visited: HashSet::new(),
            stack: Vec::new(),
            order: Vec::new(),
            missing: Vec::new(),
            cycles: Vec::new(),
            conflicts: Vec::new(),
        };

        fn dfs(name: &str, by_name: &HashMap<String, SkillRecord>, st: &mut DfsState) {
            if st.visited.contains(name) {
                return;
            }
            if st.visiting.contains(name) {
                let mut cyc = st.stack.clone();
                cyc.push(name.to_string());
                st.cycles.push(cyc);
                return;
            }
            let Some(rec) = by_name.get(name) else {
                if !st.missing.contains(&name.to_string()) {
                    st.missing.push(name.to_string());
                }
                return;
            };
            st.visiting.insert(name.to_string());
            st.stack.push(name.to_string());
            for dep in &rec.dependencies {
                dfs(dep, by_name, st);
            }
            for c in &rec.conflicts {
                if !st.conflicts.contains(c) {
                    st.conflicts.push(c.clone());
                }
            }
            st.stack.pop();
            st.visiting.remove(name);
            st.visited.insert(name.to_string());
            st.order.push(name.to_string());
        }

        dfs(&root.name, &by_name, &mut st);

        Ok(SkillDependencyReport {
            skill_id: root.skill_id.clone(),
            name: root.name.clone(),
            resolved_order: st.order,
            missing: st.missing,
            cycles: st.cycles,
            conflicts: st.conflicts,
        })
    }

    pub fn inspect(
        &self,
        id_or_name: &str,
        include_instructions: bool,
    ) -> Result<SkillInspectReport, StorageError> {
        let skill = self
            .get(id_or_name)?
            .ok_or_else(|| StorageError::Core(CoreError::NotFound(id_or_name.to_string())))?;
        let raw = std::fs::read_to_string(&skill.source_path).unwrap_or_default();
        let security_findings = analyze_skill_security(&raw, &skill.script_refs);
        let mut compatibility = BTreeMap::new();
        for h in ["agy", "claude-code", "codex", "opencode", "hermes", "pi"] {
            compatibility.insert(h.to_string(), evaluate_skill_compatibility(&skill, h));
        }
        let dependencies = self.resolve_dependencies(&skill.skill_id)?;
        let instructions_preview = if include_instructions {
            Some(raw.chars().take(16_000).collect())
        } else {
            None
        };
        Ok(SkillInspectReport {
            skill,
            security_findings,
            compatibility,
            dependencies,
            instructions_preview,
        })
    }

    pub fn approve_skill(&self, id_or_name: &str) -> Result<SkillRecord, StorageError> {
        if self.read_only || !self.capability.allows(CapabilityScope::Administration) {
            return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                "skill approval requires administration capability".into(),
            )));
        }
        let _lock = FileLock::acquire_exclusive(&self.lock_path)?;
        let conn = self.open_conn()?;
        let mut skill = self
            .get(id_or_name)?
            .ok_or_else(|| StorageError::Core(CoreError::NotFound(id_or_name.to_string())))?;
        let now = Utc::now();
        skill.trust = SkillTrust::Verified;
        skill.verification_status = VerificationStatus::Verified;
        skill.last_verified_at = Some(now);
        skill.extra_frontmatter.insert(
            "approved_content_hash".into(),
            serde_json::Value::String(skill.content_hash.clone()),
        );
        save_durable_approval(
            &self.base_dir,
            &DurableSkillApproval {
                skill_id: skill.skill_id.clone(),
                name: skill.name.clone(),
                approved_content_hash: skill.content_hash.clone(),
                approved_at: Some(now),
            },
        )?;
        upsert_skill_tx(&conn, &skill)?;
        Ok(skill)
    }

    pub fn plan_sync(
        &self,
        target_harness: &str,
        target_root: &Path,
        skill_names: Option<&[String]>,
    ) -> Result<SkillSyncManifest, StorageError> {
        let all = self.list(None, 2000)?;
        let filter: Option<BTreeSet<&str>> =
            skill_names.map(|list| list.iter().map(String::as_str).collect());
        let mut actions = Vec::new();
        for s in all {
            if let Some(ref f) = filter
                && !f.contains(s.name.as_str())
                && !f.contains(s.skill_id.as_str())
            {
                continue;
            }
            if s.origin_harness == target_harness {
                continue;
            }
            let (compat, reason) = evaluate_skill_compatibility(&s, target_harness);
            let dest = target_root.join(&s.name).join("SKILL.md");
            if !matches!(
                compat,
                SkillCompatibilityStatus::Native | SkillCompatibilityStatus::Portable
            ) {
                actions.push(SkillSyncAction {
                    skill_id: s.skill_id,
                    name: s.name,
                    source_path: s.source_path,
                    target_path: dest.to_string_lossy().to_string(),
                    action: "skip".into(),
                    reason,
                });
                continue;
            }
            if dest.exists() {
                let existing_raw = std::fs::read_to_string(&dest).unwrap_or_default();
                let existing_hash = blake3::hash(existing_raw.as_bytes()).to_hex().to_string();
                if existing_hash == s.content_hash {
                    actions.push(SkillSyncAction {
                        skill_id: s.skill_id,
                        name: s.name,
                        source_path: s.source_path,
                        target_path: dest.to_string_lossy().to_string(),
                        action: "unchanged".into(),
                        reason: "destination already matches content hash".into(),
                    });
                } else {
                    actions.push(SkillSyncAction {
                        skill_id: s.skill_id,
                        name: s.name,
                        source_path: s.source_path,
                        target_path: dest.to_string_lossy().to_string(),
                        action: "conflict".into(),
                        reason: "destination exists with different content; preserving user file"
                            .into(),
                    });
                }
            } else {
                actions.push(SkillSyncAction {
                    skill_id: s.skill_id,
                    name: s.name,
                    source_path: s.source_path,
                    target_path: dest.to_string_lossy().to_string(),
                    action: "create".into(),
                    reason,
                });
            }
        }
        Ok(SkillSyncManifest {
            sync_id: format!("sync-{}", &uuid::Uuid::new_v4().to_string()[..8]),
            target_harness: target_harness.to_string(),
            target_root: target_root.to_string_lossy().to_string(),
            created_at: Utc::now().to_rfc3339(),
            actions,
            backup_files: BTreeMap::new(),
        })
    }

    pub fn apply_sync(
        &self,
        mut manifest: SkillSyncManifest,
    ) -> Result<SkillSyncManifest, StorageError> {
        if self.read_only || !self.capability.allows(CapabilityScope::Administration) {
            return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                "skill sync apply requires administration capability".into(),
            )));
        }
        let _lock = FileLock::acquire_exclusive(&self.lock_path)?;
        for act in &manifest.actions {
            if act.action != "create" {
                continue;
            }
            let src = Path::new(&act.source_path);
            let dst = Path::new(&act.target_path);
            let raw = std::fs::read_to_string(src)?;
            if brain_core::learning::contains_secret_pattern(&raw) {
                return Err(StorageError::Core(CoreError::InvalidInput(format!(
                    "refusing to sync skill '{}' containing secret-like pattern",
                    act.name
                ))));
            }
            if let Some(p) = dst.parent() {
                std::fs::create_dir_all(p)?;
            }
            atomic_write(dst, raw.as_bytes())?;
            manifest
                .backup_files
                .insert(act.target_path.clone(), "created".into());
        }
        let dir = self.base_dir.join("skill_sync_manifests");
        std::fs::create_dir_all(&dir)?;
        let mpath = dir.join(format!("{}.json", manifest.sync_id));
        atomic_write(&mpath, serde_json::to_string_pretty(&manifest)?.as_bytes())?;
        Ok(manifest)
    }

    pub fn rollback_sync(&self, sync_id: &str) -> Result<Vec<String>, StorageError> {
        if self.read_only || !self.capability.allows(CapabilityScope::Administration) {
            return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                "skill sync rollback requires administration capability".into(),
            )));
        }
        let _lock = FileLock::acquire_exclusive(&self.lock_path)?;
        let mpath = self
            .base_dir
            .join("skill_sync_manifests")
            .join(format!("{sync_id}.json"));
        let raw = std::fs::read(&mpath)?;
        let manifest: SkillSyncManifest = serde_json::from_slice(&raw)?;
        let mut removed = Vec::new();
        for (target_path, state) in &manifest.backup_files {
            if state == "created" {
                let p = Path::new(target_path);
                if p.exists() {
                    std::fs::remove_file(p)?;
                    removed.push(target_path.clone());
                }
            }
        }
        Ok(removed)
    }

    pub fn record_usage(
        &self,
        skill_id: &str,
        harness: &str,
        project_id: Option<&str>,
        outcome: &str,
    ) -> Result<(), StorageError> {
        if self.read_only {
            return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                "recording skill usage requires write access".into(),
            )));
        }
        let _lock = FileLock::acquire_exclusive(&self.lock_path)?;
        let conn = self.open_conn()?;
        conn.execute(
            "INSERT INTO skill_usage (skill_id, harness, project_id, outcome, recorded_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![skill_id, harness, project_id, outcome, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn usage_stats(&self, limit: usize) -> Result<Vec<SkillUsageStat>, StorageError> {
        let conn = self.open_conn()?;
        let mut stmt = conn.prepare(
            "SELECT skill_id, harness, COUNT(*), MAX(recorded_at) FROM skill_usage GROUP BY skill_id, harness ORDER BY COUNT(*) DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(rusqlite::params![limit as i64], |r| {
            Ok(SkillUsageStat {
                skill_id: r.get(0)?,
                harness: r.get(1)?,
                count: r.get::<_, i64>(2)? as usize,
                last_used: r.get(3)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn submit_improvement_candidate(
        &self,
        skill_id_or_name: &str,
        harness: &str,
        title: &str,
        claim: &str,
    ) -> Result<LearningCandidate, StorageError> {
        if !self
            .capability
            .allows(CapabilityScope::CandidateMemoryWrite)
        {
            return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                "submitting skill improvement candidate requires candidate-memory-write capability"
                    .into(),
            )));
        }
        let skill = self
            .get(skill_id_or_name)?
            .ok_or_else(|| StorageError::Core(CoreError::NotFound(skill_id_or_name.to_string())))?;
        let learning = LearningStore::new(&self.base_dir, &self.lock_path);
        learning.submit_candidate(
            None,
            Scope::Global,
            harness,
            None,
            None,
            CandidateCategory::Workflow,
            &format!("Skill improvement ({}): {}", skill.name, title),
            claim,
            vec![EvidenceItem {
                kind: EvidenceKind::FileReference,
                reference: skill.source_path.clone(),
                content_hash: Some(skill.content_hash),
                git_revision: None,
                verified_independently: true,
                timestamp: Utc::now(),
            }],
            vec![skill.source_path],
        )
    }
}

fn upsert_skill_tx(conn: &Connection, rec: &SkillRecord) -> Result<(), StorageError> {
    let tags_json = serde_json::to_string(&rec.tags)?;
    let record_json = serde_json::to_string(rec)?;
    let now = Utc::now().to_rfc3339();
    conn.execute(
        "INSERT OR REPLACE INTO skills \
         (skill_id, name, description, category, tags_json, version, source_path, content_hash, origin_harness, kind, trust, estimated_tokens, enabled, record_json, updated_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        rusqlite::params![
            rec.skill_id,
            rec.name,
            rec.description,
            rec.category,
            tags_json,
            rec.version,
            rec.source_path,
            rec.content_hash,
            rec.origin_harness,
            serde_json::to_string(&rec.kind)?,
            serde_json::to_string(&rec.trust)?,
            rec.estimated_tokens as i64,
            if rec.enabled { 1i64 } else { 0i64 },
            record_json,
            now
        ],
    )?;
    conn.execute(
        "DELETE FROM skills_fts WHERE skill_id = ?1",
        rusqlite::params![rec.skill_id],
    )?;
    conn.execute(
        "INSERT INTO skills_fts (skill_id, name, description, tags, origin_harness) VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![
            rec.skill_id,
            rec.name,
            rec.description,
            rec.tags.join(" "),
            rec.origin_harness
        ],
    )?;
    conn.execute(
        "DELETE FROM skill_edges WHERE from_skill = ?1",
        rusqlite::params![rec.skill_id],
    )?;
    for dep in &rec.dependencies {
        let edge = SkillEdge {
            from_skill: rec.skill_id.clone(),
            to_skill: dep.clone(),
            kind: SkillRelationKind::Requires,
        };
        conn.execute(
            "INSERT OR IGNORE INTO skill_edges (from_skill, to_skill, kind) VALUES (?1, ?2, ?3)",
            rusqlite::params![edge.from_skill, edge.to_skill, "requires"],
        )?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DurableSkillApproval {
    skill_id: String,
    name: String,
    approved_content_hash: String,
    approved_at: Option<chrono::DateTime<Utc>>,
}

fn load_durable_approvals(base_dir: &Path) -> BTreeMap<String, DurableSkillApproval> {
    let path = base_dir.join("skills_state/approvals.json");
    let Ok(bytes) = std::fs::read(&path) else {
        return BTreeMap::new();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn save_durable_approval(
    base_dir: &Path,
    approval: &DurableSkillApproval,
) -> Result<(), StorageError> {
    let dir = base_dir.join("skills_state");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("approvals.json");
    let mut map = load_durable_approvals(base_dir);
    map.insert(approval.skill_id.clone(), approval.clone());
    atomic_write(&path, &serde_json::to_vec_pretty(&map)?)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

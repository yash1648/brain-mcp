use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use brain_core::CoreError;
use brain_core::learning::{CandidateStatus, FreshnessState, evaluate_freshness};
use brain_core::security::CapabilityScope;

use crate::BrainStore;
use crate::backup::{create_full_backup, restore_full_backup, verify_backup};
use crate::error::StorageError;
use crate::lock::{FileLock, atomic_write};
use crate::semantic::verify_model_dir;
use crate::skills::SkillRegistryStore;

const MAX_HISTORY_ENTRIES: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaintenanceCadence {
    Daily,
    Weekly,
    Monthly,
}

impl MaintenanceCadence {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Daily => "daily",
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaintenancePolicy {
    pub daily_keep: usize,
    pub weekly_keep: usize,
    pub monthly_keep: usize,
    pub backup_max_age_hours: i64,
    pub allow_network_advisory_refresh: bool,
    pub auto_delete_backups: bool,
}

impl Default for MaintenancePolicy {
    fn default() -> Self {
        Self {
            daily_keep: 7,
            weekly_keep: 4,
            monthly_keep: 6,
            backup_max_age_hours: 24,
            allow_network_advisory_refresh: false,
            auto_delete_backups: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetentionPlan {
    pub total_backups: usize,
    pub verified_backups: usize,
    pub keep_count: usize,
    pub eligible_for_prune: Vec<String>,
    pub pruned: Vec<String>,
    pub auto_delete_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaintenanceReport {
    pub cadence: MaintenanceCadence,
    pub dry_run: bool,
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
    pub duration_ms: u64,
    pub overall_health: String,
    pub actions_taken: Vec<String>,
    pub skipped_actions: Vec<String>,
    pub recommendations: Vec<String>,
    pub errors: Vec<String>,
    pub scanned_notes: usize,
    pub indexed_notes: usize,
    pub skipped_unchanged: usize,
    pub expired_leases: usize,
    pub interrupted_handovers: usize,
    pub pending_candidates: usize,
    pub duplicates_detected: usize,
    pub conflicts_detected: usize,
    pub stale_candidates: usize,
    pub skill_changes: usize,
    pub model_verified: Option<bool>,
    pub recovery_drill_ok: Option<bool>,
    pub last_verified_backup: Option<String>,
    pub retention_plan: RetentionPlan,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MaintenanceStatus {
    pub policy_path: String,
    pub last_run_path: String,
    pub last_run: Option<MaintenanceReport>,
    pub history_count: usize,
}

pub struct MaintenanceRunner<'a> {
    store: &'a BrainStore,
}

impl<'a> MaintenanceRunner<'a> {
    pub fn new(store: &'a BrainStore) -> Self {
        Self { store }
    }

    pub fn maint_dir(&self) -> PathBuf {
        self.store.state_paths.base_dir.join("maintenance")
    }

    pub fn load_policy(&self) -> MaintenancePolicy {
        let p = self.maint_dir().join("policy.json");
        std::fs::read(&p)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn status(&self) -> MaintenanceStatus {
        let dir = self.maint_dir();
        let last_p = dir.join("last_run.json");
        let last_run = std::fs::read(&last_p)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok());
        let hist_p = dir.join("history.jsonl");
        let history_count = std::fs::read_to_string(&hist_p)
            .map(|s| s.lines().filter(|l| !l.trim().is_empty()).count())
            .unwrap_or(0);
        MaintenanceStatus {
            policy_path: dir.join("policy.json").to_string_lossy().to_string(),
            last_run_path: last_p.to_string_lossy().to_string(),
            last_run,
            history_count,
        }
    }

    pub fn run(
        &self,
        cadence: MaintenanceCadence,
        dry_run: bool,
    ) -> Result<MaintenanceReport, StorageError> {
        if !dry_run
            && (self.store.read_only
                || !self
                    .store
                    .capability
                    .allows(CapabilityScope::Administration))
        {
            return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                "non-dry-run maintenance requires administration capability".into(),
            )));
        }

        let started_at = Utc::now();
        let t0 = std::time::Instant::now();
        let policy = self.load_policy();
        let mut actions_taken = Vec::new();
        let mut skipped_actions = Vec::new();
        let mut recommendations = Vec::new();
        let mut errors = Vec::new();

        // 1. Incremental lexical indexing (safe, automatic when not dry_run)
        let mut scanned_notes = 0;
        let mut indexed_notes = 0;
        let mut skipped_unchanged = 0;
        if dry_run {
            skipped_actions.push("incremental lexical index (dry-run)".into());
        } else {
            match self.store.index(false) {
                Ok(st) => {
                    scanned_notes = st.scanned;
                    indexed_notes = st.indexed;
                    skipped_unchanged = st.skipped_unchanged;
                    actions_taken.push(format!(
                        "incremental index: scanned={}, indexed={}, unchanged={}",
                        st.scanned, st.indexed, st.skipped_unchanged
                    ));
                }
                Err(e) => errors.push(format!("index error: {e}")),
            }
        }

        // 2. Operational state consistency: expired leases & interrupted handovers (never auto-claim)
        let mut expired_leases = 0;
        let mut interrupted_handovers = 0;
        let now = Utc::now();
        if let Ok(tasks) = self.store.ops().list_tasks(None) {
            for t in tasks {
                if let Some(exp) = t.lease_expires_at
                    && exp < now
                    && t.assigned_session.is_some()
                {
                    expired_leases += 1;
                }
            }
        }
        if let Ok(rd) = std::fs::read_dir(self.store.ops().ops_dir.join("handovers")) {
            for entry in rd.flatten() {
                if entry.path().extension().and_then(|s| s.to_str()) == Some("json")
                    && let Ok(bytes) = std::fs::read(entry.path())
                    && let Ok(h) =
                        serde_json::from_slice::<brain_core::ops::HandoverPackage>(&bytes)
                    && h.status == brain_core::ops::HandoverStatus::Pending
                    && h.expires_at < now
                {
                    interrupted_handovers += 1;
                }
            }
        }
        if expired_leases > 0 {
            recommendations.push(format!(
                "{expired_leases} task(s) have expired leases; review with `brain tasks`"
            ));
        }

        // 3. Learning candidates review queue
        let ls = self.store.learning();
        let cands = ls.list_candidates(None).unwrap_or_default();
        let pending_candidates = cands
            .iter()
            .filter(|c| {
                !matches!(
                    c.status,
                    CandidateStatus::Promoted
                        | CandidateStatus::Rejected
                        | CandidateStatus::Archived
                )
            })
            .count();
        if pending_candidates > 0 {
            recommendations.push(format!(
                "{pending_candidates} learning candidate(s) awaiting review (`brain learn list`)"
            ));
        }

        // 4. Backup verification & creation when due
        let (retention_plan, latest_backup_dir, latest_backup_age_hours) =
            evaluate_backups(&self.store.state_paths.backups_dir, &policy);
        let mut last_verified_backup = latest_backup_dir
            .as_ref()
            .map(|p| p.to_string_lossy().to_string());

        let backup_due = latest_backup_age_hours
            .map(|h| h >= policy.backup_max_age_hours)
            .unwrap_or(true);
        if backup_due {
            if dry_run {
                skipped_actions.push("create full backup (dry-run)".into());
            } else {
                let dest = self
                    .store
                    .state_paths
                    .backups_dir
                    .join(Utc::now().format("maint-%Y%m%d-%H%M%S").to_string());
                match create_full_backup(
                    &self.store.vault_root,
                    &self.store.state_paths.base_dir,
                    &dest,
                )
                .and_then(|_| verify_backup(&dest))
                {
                    Ok(m) => {
                        let pstr = dest.to_string_lossy().to_string();
                        actions_taken.push(format!(
                            "created & verified backup {} ({} vault, {} state files)",
                            pstr, m.file_count, m.state_file_count
                        ));
                        last_verified_backup = Some(pstr);
                    }
                    Err(e) => errors.push(format!("backup failed: {e}")),
                }
            }
        } else {
            skipped_actions.push("backup not due yet".into());
        }

        // 5. Skill source change detection
        let mut skill_changes = 0;
        if !dry_run {
            let roots = SkillRegistryStore::default_roots(None);
            if !roots.is_empty()
                && let Ok(rep) = self.store.skills().discover(&roots)
            {
                skill_changes = rep.discovered + rep.updated + rep.removed;
                if skill_changes > 0 {
                    actions_taken.push(format!(
                        "skill discovery: {} new, {} updated, {} removed",
                        rep.discovered, rep.updated, rep.removed
                    ));
                }
            }
        }

        // 6. Weekly / Monthly checks
        let mut duplicates_detected = 0;
        let mut conflicts_detected = 0;
        let mut stale_candidates = 0;
        let mut model_verified = None;
        let mut recovery_drill_ok = None;

        if matches!(
            cadence,
            MaintenanceCadence::Weekly | MaintenanceCadence::Monthly
        ) {
            if let Ok(d) = ls.detect_duplicates(None) {
                duplicates_detected = d.exact_duplicates.len() + d.near_duplicates.len();
            }
            if let Ok(c) = ls.detect_conflicts(None) {
                conflicts_detected = c.len();
            }
            stale_candidates = cands
                .iter()
                .filter(|c| {
                    let age = (now - c.created_at).num_seconds() as f64 / 86400.0;
                    matches!(
                        evaluate_freshness(
                            c.category,
                            age,
                            false,
                            c.status == CandidateStatus::Archived
                        ),
                        FreshnessState::Stale | FreshnessState::NeedsVerification
                    )
                })
                .count();
            if duplicates_detected > 0 || conflicts_detected > 0 {
                recommendations.push(format!(
                    "Review {duplicates_detected} duplicate(s) and {conflicts_detected} conflict(s) (`brain memory consolidate --dry-run`)"
                ));
            }
        }

        if cadence == MaintenanceCadence::Monthly {
            let mdir = crate::semantic::model_dir(&self.store.state_paths.models_dir);
            if mdir.join("manifest.json").exists() {
                let ok = verify_model_dir(&mdir).is_ok();
                model_verified = Some(ok);
                if !ok {
                    errors.push("local semantic model manifest verification failed".into());
                }
            }
            if let Some(ref bdir) = latest_backup_dir
                && !dry_run
                && let Ok(tmp) = tempfile::TempDir::new()
            {
                let tv = tmp.path().join("v");
                let ts = tmp.path().join("s");
                let ok = restore_full_backup(bdir, &tv, &ts, false, true).is_ok();
                recovery_drill_ok = Some(ok);
                if ok {
                    actions_taken.push("monthly recovery drill in isolated tempdir passed".into());
                } else {
                    errors.push("monthly recovery drill failed".into());
                }
            }
            if !policy.allow_network_advisory_refresh {
                skipped_actions.push("network advisory refresh (offline policy)".into());
            }
        }

        let finished_at = Utc::now();
        let report = MaintenanceReport {
            cadence,
            dry_run,
            started_at,
            finished_at,
            duration_ms: t0.elapsed().as_millis() as u64,
            overall_health: if errors.is_empty() {
                "healthy".into()
            } else {
                "attention_required".into()
            },
            actions_taken,
            skipped_actions,
            recommendations,
            errors,
            scanned_notes,
            indexed_notes,
            skipped_unchanged,
            expired_leases,
            interrupted_handovers,
            pending_candidates,
            duplicates_detected,
            conflicts_detected,
            stale_candidates,
            skill_changes,
            model_verified,
            recovery_drill_ok,
            last_verified_backup,
            retention_plan,
        };

        if !dry_run {
            self.persist_report(&report)?;
        }

        Ok(report)
    }

    fn persist_report(&self, report: &MaintenanceReport) -> Result<(), StorageError> {
        let _lock = FileLock::acquire_exclusive(&self.store.state_paths.lock_path)?;
        let dir = self.maint_dir();
        std::fs::create_dir_all(&dir)?;
        atomic_write(
            &dir.join("last_run.json"),
            &serde_json::to_vec_pretty(report)?,
        )?;
        let hist_p = dir.join("history.jsonl");
        let mut lines: Vec<String> = std::fs::read_to_string(&hist_p)
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(str::to_string)
            .collect();
        lines.push(serde_json::to_string(report)?);
        if lines.len() > MAX_HISTORY_ENTRIES {
            let start = lines.len() - MAX_HISTORY_ENTRIES;
            lines = lines.split_off(start);
        }
        atomic_write(&hist_p, (lines.join("\n") + "\n").as_bytes())?;
        Ok(())
    }
}

fn evaluate_backups(
    backups_dir: &Path,
    policy: &MaintenancePolicy,
) -> (RetentionPlan, Option<PathBuf>, Option<i64>) {
    let mut dirs: Vec<(PathBuf, DateTime<Utc>, bool)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(backups_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() && p.join("manifest.json").exists() {
                match verify_backup(&p) {
                    Ok(m) => dirs.push((p, m.created_at, true)),
                    Err(_) => dirs.push((p, Utc::now(), false)),
                }
            }
        }
    }
    dirs.sort_by_key(|d| std::cmp::Reverse(d.1));
    let verified_count = dirs.iter().filter(|d| d.2).count();
    let keep_count = policy.daily_keep.max(1);
    let mut eligible = Vec::new();
    for (idx, (p, _, valid)) in dirs.iter().enumerate() {
        // Never mark the only verified backup or anything within keep_count for pruning
        if *valid && idx >= keep_count && verified_count > 1 {
            eligible.push(p.to_string_lossy().to_string());
        }
    }
    let latest_valid = dirs.iter().find(|d| d.2);
    let latest_path = latest_valid.map(|d| d.0.clone());
    let latest_age_h = latest_valid.map(|d| (Utc::now() - d.1).num_hours());
    (
        RetentionPlan {
            total_backups: dirs.len(),
            verified_backups: verified_count,
            keep_count,
            eligible_for_prune: eligible,
            pruned: Vec::new(),
            auto_delete_enabled: policy.auto_delete_backups,
        },
        latest_path,
        latest_age_h,
    )
}

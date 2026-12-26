use std::path::{Path, PathBuf};

use chrono::Utc;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use brain_core::CoreError;
use brain_core::checkpoint::SessionCheckpoint;
use brain_core::markdown::{ParsedNote, parse_note, render_note};
use brain_core::model::{MemoryRecord, MemoryType, Provenance, Scope, VerificationStatus};
use brain_core::security::{
    resolve_contained_existing, resolve_contained_for_write, validate_rel_path,
};

use crate::error::StorageError;
use crate::indexer::{IndexStats, sync_index, upsert_note};
use crate::lock::{FileLock, atomic_write, maybe_fault};
use crate::migrations::{CURRENT_SCHEMA_VERSION, configure_connection, current_version, migrate};
use crate::paths::StatePaths;
use crate::search::{SearchHit, SearchQuery, search_fts};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreStatus {
    pub vault_root: String,
    pub state_dir: String,
    pub db_path: String,
    pub schema_version: i64,
    pub note_count: usize,
    pub checkpoint_count: usize,
    pub read_only: bool,
    pub db_size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RememberRequest {
    pub rel_path: String,
    pub title: String,
    pub content: String,
    pub memory_type: MemoryType,
    pub scope: Scope,
    pub project_id: Option<String>,
    pub tags: Vec<String>,
    pub provenance: Provenance,
    pub sources: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateRequest {
    pub rel_path: String,
    pub expected_revision: u64,
    pub title: Option<String>,
    pub content: Option<String>,
    pub tags: Option<Vec<String>>,
    pub verification_status: Option<VerificationStatus>,
    pub archived: Option<bool>,
}

pub struct BrainStore {
    pub vault_root: PathBuf,
    pub state_paths: StatePaths,
    pub read_only: bool,
    pub capability: brain_core::security::CapabilityScope,
    pub extra_exclusions: Vec<String>,
}

impl BrainStore {
    pub fn open(
        vault_root: &Path,
        state_dir_override: Option<&Path>,
        read_only: bool,
        extra_exclusions: Vec<String>,
    ) -> Result<Self, StorageError> {
        let canonical_vault = std::fs::canonicalize(vault_root)?;
        let state_paths = StatePaths::resolve(&canonical_vault, state_dir_override)?;
        if !read_only {
            state_paths.ensure_dirs()?;
        }
        let capability = if read_only {
            brain_core::security::CapabilityScope::Read
        } else {
            brain_core::security::CapabilityScope::Administration
        };
        Ok(Self {
            vault_root: canonical_vault,
            state_paths,
            read_only,
            capability,
            extra_exclusions,
        })
    }

    pub fn with_capability(mut self, cap: brain_core::security::CapabilityScope) -> Self {
        self.capability = cap;
        self.read_only = cap == brain_core::security::CapabilityScope::Read;
        self
    }

    pub fn require_capability(
        &self,
        required: brain_core::security::CapabilityScope,
    ) -> Result<(), StorageError> {
        if !self.capability.allows(required) {
            return Err(StorageError::Core(CoreError::ReadOnlyViolation(format!(
                "operation requires capability '{}', current scope is '{}'",
                required.as_str(),
                self.capability.as_str()
            ))));
        }
        Ok(())
    }

    pub fn ops(&self) -> crate::ops::OpsStore {
        crate::ops::OpsStore::with_capability(
            &self.state_paths.base_dir,
            &self.state_paths.lock_path,
            self.capability,
        )
    }

    pub fn learning(&self) -> crate::learning::LearningStore {
        crate::learning::LearningStore::with_capability(
            &self.state_paths.base_dir,
            &self.state_paths.lock_path,
            self.capability,
        )
    }

    pub fn maintenance(&self) -> crate::maintenance::MaintenanceRunner<'_> {
        crate::maintenance::MaintenanceRunner::new(self)
    }

    pub fn skills(&self) -> crate::skills::SkillRegistryStore {
        crate::skills::SkillRegistryStore::new(
            &self.state_paths.db_path,
            &self.state_paths.base_dir,
            &self.state_paths.lock_path,
            self.read_only,
            self.capability,
        )
    }

    fn open_conn(&self) -> Result<Connection, StorageError> {
        if self.read_only && !self.state_paths.db_path.exists() {
            return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                "database does not exist yet in read-only mode; run `brain index` first".into(),
            )));
        }
        let conn = if self.read_only {
            Connection::open_with_flags(
                &self.state_paths.db_path,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                    | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )?
        } else {
            if let Some(p) = self.state_paths.db_path.parent() {
                std::fs::create_dir_all(p)?;
            }
            let c = Connection::open(&self.state_paths.db_path)?;
            configure_connection(&c)?;
            migrate(&c, false)?;
            c
        };
        Ok(conn)
    }

    pub fn init(&self, dry_run: bool) -> Result<Vec<i64>, StorageError> {
        if self.read_only && !dry_run {
            return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                "cannot initialize database in read-only mode".into(),
            )));
        }
        if dry_run && !self.state_paths.db_path.exists() {
            return Ok(vec![CURRENT_SCHEMA_VERSION]);
        }
        let _lock = if !dry_run {
            Some(FileLock::acquire_exclusive(&self.state_paths.lock_path)?)
        } else {
            None
        };
        self.state_paths.ensure_dirs()?;
        let conn = Connection::open(&self.state_paths.db_path)?;
        configure_connection(&conn)?;
        migrate(&conn, dry_run)
    }

    pub fn status(&self) -> Result<StoreStatus, StorageError> {
        let db_exists = self.state_paths.db_path.exists();
        let (schema_version, note_count) = if db_exists {
            let conn = Connection::open_with_flags(
                &self.state_paths.db_path,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                    | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )?;
            let v = current_version(&conn)?;
            let count: i64 = conn
                .query_row("SELECT COUNT(*) FROM notes", [], |r| r.get(0))
                .unwrap_or(0);
            (v, count as usize)
        } else {
            (0, 0)
        };
        let checkpoint_count = if self.state_paths.checkpoints_dir.exists() {
            std::fs::read_dir(&self.state_paths.checkpoints_dir)?
                .filter_map(Result::ok)
                .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("json"))
                .count()
        } else {
            0
        };
        let db_size_bytes = std::fs::metadata(&self.state_paths.db_path)
            .map(|m| m.len())
            .unwrap_or(0);
        Ok(StoreStatus {
            vault_root: self.vault_root.to_string_lossy().to_string(),
            state_dir: self.state_paths.base_dir.to_string_lossy().to_string(),
            db_path: self.state_paths.db_path.to_string_lossy().to_string(),
            schema_version,
            note_count,
            checkpoint_count,
            read_only: self.read_only,
            db_size_bytes,
        })
    }

    pub fn index(&self, rebuild: bool) -> Result<IndexStats, StorageError> {
        if self.read_only {
            return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                "cannot index in read-only mode".into(),
            )));
        }
        let _lock = FileLock::acquire_exclusive(&self.state_paths.lock_path)?;
        let mut conn = self.open_conn()?;
        sync_index(&mut conn, &self.vault_root, &self.extra_exclusions, rebuild)
    }

    pub fn search(&self, q: &SearchQuery) -> Result<Vec<SearchHit>, StorageError> {
        if !self.state_paths.db_path.exists() {
            if q.allow_rg_fallback {
                return Ok(crate::search::search_ripgrep_fallback(
                    &self.vault_root,
                    &self.extra_exclusions,
                    q,
                ));
            }
            return Ok(Vec::new());
        }
        let conn = Connection::open_with_flags(
            &self.state_paths.db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        search_fts(&conn, &self.vault_root, &self.extra_exclusions, q)
    }

    pub fn advanced_search(
        &self,
        req: &crate::search::AdvancedSearchRequest,
    ) -> Result<crate::search::AdvancedSearchResponse, StorageError> {
        if !self.state_paths.db_path.exists() {
            return Err(StorageError::Core(CoreError::NotFound(
                "index database does not exist yet; run `brain index` first".into(),
            )));
        }
        let conn = Connection::open_with_flags(
            &self.state_paths.db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;

        #[allow(unused_mut)]
        let mut query_vec: Option<Vec<f32>> = None;
        #[cfg(feature = "semantic")]
        {
            use brain_core::ranking::RetrievalMode;
            if matches!(
                req.mode,
                RetrievalMode::Auto | RetrievalMode::Semantic | RetrievalMode::Hybrid
            ) {
                let mdir = crate::semantic::model_dir(&self.state_paths.models_dir);
                if mdir.join("manifest.json").exists()
                    && let Ok(embedder) = crate::semantic::onnx::LocalEmbedder::load_offline(&mdir)
                    && let Ok(v) = embedder.embed_query(&req.query)
                {
                    query_vec = Some(v);
                }
            }
        }

        crate::search::advanced_search(
            &conn,
            &self.vault_root,
            &self.extra_exclusions,
            req,
            query_vec.as_deref(),
            crate::semantic::DEFAULT_MODEL_ID,
        )
    }

    pub fn advanced_search_with_vec(
        &self,
        req: &crate::search::AdvancedSearchRequest,
        query_vec: Option<&[f32]>,
        model_id: &str,
    ) -> Result<crate::search::AdvancedSearchResponse, StorageError> {
        let conn = Connection::open_with_flags(
            &self.state_paths.db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        crate::search::advanced_search(
            &conn,
            &self.vault_root,
            &self.extra_exclusions,
            req,
            query_vec,
            model_id,
        )
    }

    pub fn graph_neighbors(
        &self,
        start: &str,
        max_depth: usize,
        max_results: usize,
        rel_type: Option<&str>,
    ) -> Result<Vec<crate::graph::GraphEdge>, StorageError> {
        self.graph_neighbors_scoped(start, max_depth, max_results, rel_type, None, false)
    }

    pub fn graph_neighbors_scoped(
        &self,
        start: &str,
        max_depth: usize,
        max_results: usize,
        rel_type: Option<&str>,
        project_id: Option<&str>,
        include_global: bool,
    ) -> Result<Vec<crate::graph::GraphEdge>, StorageError> {
        let conn = Connection::open_with_flags(
            &self.state_paths.db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        crate::graph::graph_neighbors_scoped(
            &conn,
            start,
            max_depth,
            max_results,
            rel_type,
            project_id,
            include_global,
        )
    }

    pub fn graph_path(
        &self,
        from: &str,
        to: &str,
        max_depth: usize,
    ) -> Result<Option<Vec<String>>, StorageError> {
        let conn = Connection::open_with_flags(
            &self.state_paths.db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        crate::graph::graph_shortest_path(&conn, from, to, max_depth)
    }

    pub fn graph_stats(&self) -> Result<crate::graph::GraphStats, StorageError> {
        let conn = Connection::open_with_flags(
            &self.state_paths.db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        crate::graph::graph_stats(&conn)
    }

    pub fn embedding_status(&self) -> Result<crate::semantic::EmbeddingStatus, StorageError> {
        if !self.state_paths.db_path.exists() {
            return Ok(crate::semantic::EmbeddingStatus {
                semantic_feature_compiled: crate::semantic::semantic_compiled(),
                model_id: crate::semantic::DEFAULT_MODEL_ID.to_string(),
                model_installed: crate::semantic::model_dir(&self.state_paths.models_dir)
                    .join("manifest.json")
                    .exists(),
                model_verified: false,
                model_dir: crate::semantic::model_dir(&self.state_paths.models_dir)
                    .to_string_lossy()
                    .to_string(),
                total_chunks: 0,
                embedded_chunks: 0,
                stale_chunks: 0,
            });
        }
        let conn = Connection::open_with_flags(
            &self.state_paths.db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        crate::semantic::embedding_status(&conn, &self.state_paths.models_dir)
    }

    pub fn index_embeddings_with<F>(
        &self,
        model_id: &str,
        model_revision: &str,
        dim: usize,
        batch_size: usize,
        rebuild: bool,
        embed_fn: F,
    ) -> Result<crate::semantic::EmbeddingIndexStats, StorageError>
    where
        F: FnMut(&[String]) -> Result<Vec<Vec<f32>>, StorageError>,
    {
        if self.read_only {
            return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                "cannot index embeddings in read-only mode".into(),
            )));
        }
        let _lock = FileLock::acquire_exclusive(&self.state_paths.lock_path)?;
        let mut conn = self.open_conn()?;
        crate::semantic::index_embeddings_with(
            &mut conn,
            model_id,
            model_revision,
            dim,
            batch_size,
            rebuild,
            embed_fn,
        )
    }

    #[cfg(feature = "semantic")]
    pub fn index_embeddings_onnx(
        &self,
        batch_size: usize,
        rebuild: bool,
    ) -> Result<crate::semantic::EmbeddingIndexStats, StorageError> {
        if self.read_only {
            return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                "cannot index embeddings in read-only mode".into(),
            )));
        }
        let mdir = crate::semantic::model_dir(&self.state_paths.models_dir);
        let embedder = crate::semantic::onnx::LocalEmbedder::load_offline(&mdir)?;
        let rev = embedder.manifest.model_revision.clone();
        let dim = embedder.manifest.dim;
        self.index_embeddings_with(
            crate::semantic::DEFAULT_MODEL_ID,
            &rev,
            dim,
            batch_size,
            rebuild,
            |docs| embedder.embed_documents(docs),
        )
    }

    pub fn resolve_note_path(&self, path_or_id: &str) -> Result<String, StorageError> {
        if self.state_paths.db_path.exists() {
            let conn = Connection::open_with_flags(
                &self.state_paths.db_path,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY
                    | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )?;
            let found: Option<String> = conn
                .query_row(
                    "SELECT path FROM notes WHERE path = ?1 OR id = ?1 LIMIT 1",
                    [path_or_id],
                    |r| r.get(0),
                )
                .ok();
            Ok(found.unwrap_or_else(|| path_or_id.to_string()))
        } else {
            Ok(path_or_id.to_string())
        }
    }

    pub fn recall(&self, path_or_id: &str) -> Result<ParsedNote, StorageError> {
        let rel_path = self.resolve_note_path(path_or_id)?;

        let clean_rel = validate_rel_path(&rel_path)?;
        let full =
            resolve_contained_existing(&self.vault_root, &clean_rel).map_err(|e| match e {
                CoreError::Io(ioe) if ioe.kind() == std::io::ErrorKind::NotFound => {
                    CoreError::NotFound(rel_path.clone())
                }
                other => other,
            })?;
        let raw = std::fs::read_to_string(full)?;
        Ok(parse_note(&rel_path, &raw)?)
    }

    pub fn remember(&self, req: RememberRequest) -> Result<(String, MemoryRecord), StorageError> {
        self.require_capability(brain_core::security::CapabilityScope::TrustedMemoryWrite)?;
        let _lock = FileLock::acquire_exclusive(&self.state_paths.lock_path)?;
        self.remember_unlocked(req)
    }

    pub(crate) fn remember_unlocked(
        &self,
        req: RememberRequest,
    ) -> Result<(String, MemoryRecord), StorageError> {
        self.require_capability(brain_core::security::CapabilityScope::TrustedMemoryWrite)?;
        let clean_rel = validate_rel_path(&req.rel_path)?;
        let target = resolve_contained_for_write(&self.vault_root, &clean_rel)?;
        let rel_str = clean_rel.to_string_lossy().replace('\\', "/");

        if target.exists() {
            return Err(StorageError::Core(CoreError::InvalidInput(format!(
                "note already exists at {rel_str}; use update instead"
            ))));
        }

        let mut rec = MemoryRecord::new(req.title, req.content, req.memory_type, req.provenance);
        rec.scope = req.scope;
        rec.project_id = req.project_id;
        rec.tags = req.tags;
        rec.sources = req.sources;

        let rendered = render_note(&rec)?;
        atomic_write(&target, rendered.as_bytes())?;
        maybe_fault("after_markdown_replace_before_sqlite_commit");

        let hash = blake3::hash(rendered.as_bytes()).to_hex().to_string();
        let parsed = parse_note(&rel_str, &rendered)?;
        let mut conn = self.open_conn()?;
        let tx = conn.transaction()?;
        upsert_note(&tx, &rel_str, &hash, 0, rendered.len() as u64, &parsed)?;
        tx.commit()?;

        Ok((rel_str, rec))
    }

    pub fn update(&self, req: UpdateRequest) -> Result<MemoryRecord, StorageError> {
        self.require_capability(brain_core::security::CapabilityScope::TrustedMemoryWrite)?;
        let clean_rel = validate_rel_path(&req.rel_path)?;
        let rel_str = clean_rel.to_string_lossy().replace('\\', "/");
        let target = resolve_contained_existing(&self.vault_root, &clean_rel)?;

        let _lock = FileLock::acquire_exclusive(&self.state_paths.lock_path)?;
        let mut conn = self.open_conn()?;

        let on_disk_bytes = std::fs::read(&target)?;
        let on_disk_hash = blake3::hash(&on_disk_bytes).to_hex().to_string();

        // Detect external Obsidian edits before mutating
        let indexed_hash: Option<String> = conn
            .query_row(
                "SELECT blake3_hash FROM notes WHERE path = ?1",
                [&rel_str],
                |r| r.get(0),
            )
            .ok();
        if let Some(expected_hash) = indexed_hash
            && expected_hash != on_disk_hash
        {
            return Err(StorageError::Core(CoreError::ExternalConflict {
                path: rel_str,
                expected: expected_hash,
                actual: on_disk_hash,
            }));
        }

        let raw = String::from_utf8_lossy(&on_disk_bytes);
        let mut parsed = parse_note(&rel_str, &raw)?;
        if parsed.record.revision != req.expected_revision {
            return Err(StorageError::Core(CoreError::RevisionConflict {
                path: rel_str,
                expected: req.expected_revision,
                actual: parsed.record.revision,
            }));
        }

        if let Some(t) = req.title {
            parsed.record.title = t;
        }
        if let Some(c) = req.content {
            parsed.record.content = c;
        }
        if let Some(tags) = req.tags {
            parsed.record.tags = tags;
        }
        if let Some(vs) = req.verification_status {
            parsed.record.verification_status = vs;
            if vs == VerificationStatus::Verified {
                parsed.record.last_verified_at = Some(Utc::now());
            }
        }
        if let Some(arch) = req.archived {
            parsed.record.archived = arch;
        }
        parsed.record.revision += 1;
        parsed.record.updated_at = Utc::now();

        let rendered = render_note(&parsed.record)?;
        atomic_write(&target, rendered.as_bytes())?;
        maybe_fault("after_markdown_replace_before_sqlite_commit");

        let new_hash = blake3::hash(rendered.as_bytes()).to_hex().to_string();
        let reparsed = parse_note(&rel_str, &rendered)?;
        let tx = conn.transaction()?;
        upsert_note(
            &tx,
            &rel_str,
            &new_hash,
            0,
            rendered.len() as u64,
            &reparsed,
        )?;
        tx.commit()?;

        Ok(parsed.record)
    }

    pub fn save_checkpoint(
        &self,
        mut cp: SessionCheckpoint,
    ) -> Result<SessionCheckpoint, StorageError> {
        self.require_capability(brain_core::security::CapabilityScope::OperationalWrite)?;
        let _lock = FileLock::acquire_exclusive(&self.state_paths.lock_path)?;
        self.state_paths.ensure_dirs()?;

        let safe_name = format!(
            "{}__{}.json",
            sanitize_filename(&cp.project_id),
            sanitize_filename(&cp.session_id)
        );
        let path = self.state_paths.checkpoints_dir.join(safe_name);
        if path.exists()
            && let Ok(bytes) = std::fs::read(&path)
            && let Ok(prev) = serde_json::from_slice::<SessionCheckpoint>(&bytes)
        {
            let unchanged = prev.project_id == cp.project_id
                && prev.harness == cp.harness
                && prev.session_id == cp.session_id
                && prev.objective == cp.objective
                && prev.git_branch == cp.git_branch
                && prev.git_commit == cp.git_commit
                && prev.working_tree_dirty == cp.working_tree_dirty
                && prev.completed_work == cp.completed_work
                && prev.modified_files == cp.modified_files
                && prev.test_results == cp.test_results
                && prev.known_blockers == cp.known_blockers
                && prev.next_actions == cp.next_actions
                && prev.acceptance_criteria == cp.acceptance_criteria
                && prev.superseded == cp.superseded;
            if unchanged {
                return Ok(prev);
            }
            cp.revision = prev.revision + 1;
        }
        cp.timestamp = Utc::now();
        let json = serde_json::to_vec_pretty(&cp)?;
        atomic_write(&path, &json)?;
        Ok(cp)
    }

    pub fn list_checkpoints(
        &self,
        project_id: &str,
    ) -> Result<Vec<SessionCheckpoint>, StorageError> {
        if !self.state_paths.checkpoints_dir.exists() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for entry in std::fs::read_dir(&self.state_paths.checkpoints_dir)? {
            let entry = entry?;
            let p = entry.path();
            if p.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            if let Ok(bytes) = std::fs::read(&p)
                && let Ok(cp) = serde_json::from_slice::<SessionCheckpoint>(&bytes)
                && cp.project_id == project_id
            {
                out.push(cp);
            }
        }
        out.sort_by_key(|a| std::cmp::Reverse(a.timestamp));
        Ok(out)
    }

    pub fn load_checkpoint(
        &self,
        project_id: &str,
        session_id: Option<&str>,
    ) -> Result<Option<(SessionCheckpoint, usize)>, StorageError> {
        let all = self.list_checkpoints(project_id)?;
        let total = all.len();
        if let Some(sid) = session_id {
            let found = all.into_iter().find(|c| c.session_id == sid);
            Ok(found.map(|c| (c, total.saturating_sub(1))))
        } else {
            let found = all.into_iter().next();
            Ok(found.map(|c| (c, total.saturating_sub(1))))
        }
    }
}

fn sanitize_filename(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

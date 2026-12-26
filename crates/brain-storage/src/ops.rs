use std::path::{Path, PathBuf};

use chrono::{Duration, Utc};
use uuid::Uuid;

use brain_core::CoreError;
use brain_core::ops::{
    CheckpointV2, HandoverPackage, HandoverStatus, SessionRecord, SessionState, TaskRecord,
    TaskStatus, working_tree_fingerprint,
};
use brain_core::project::ProjectIdentity;
use brain_core::security::CapabilityScope;

use crate::error::StorageError;
use crate::lock::{FileLock, atomic_write, maybe_fault};

pub struct OpsStore {
    pub ops_dir: PathBuf,
    pub lock_path: PathBuf,
    capability: CapabilityScope,
}

impl OpsStore {
    pub fn new(base_dir: &Path, lock_path: &Path) -> Self {
        Self::with_capability(base_dir, lock_path, CapabilityScope::Administration)
    }

    pub fn with_capability(base_dir: &Path, lock_path: &Path, capability: CapabilityScope) -> Self {
        Self {
            ops_dir: base_dir.join("ops"),
            lock_path: lock_path.to_path_buf(),
            capability,
        }
    }

    fn require_capability(&self, required: CapabilityScope) -> Result<(), StorageError> {
        if !self.capability.allows(required) {
            return Err(StorageError::Core(CoreError::ReadOnlyViolation(format!(
                "operation requires capability '{}', current scope is '{}'",
                required.as_str(),
                self.capability.as_str()
            ))));
        }
        Ok(())
    }

    fn enforce_write(&self) -> Result<(), StorageError> {
        self.require_capability(CapabilityScope::OperationalWrite)
    }

    fn ensure_dirs(&self) -> Result<(), StorageError> {
        for sub in ["tasks", "sessions", "checkpoints_v2", "handovers"] {
            std::fs::create_dir_all(self.ops_dir.join(sub))?;
        }
        Ok(())
    }

    fn task_path(&self, id: &str) -> PathBuf {
        self.ops_dir
            .join("tasks")
            .join(format!("{}.json", sanitize(id)))
    }

    fn session_path(&self, id: &str) -> PathBuf {
        self.ops_dir
            .join("sessions")
            .join(format!("{}.json", sanitize(id)))
    }

    fn handover_path(&self, id: &str) -> PathBuf {
        self.ops_dir
            .join("handovers")
            .join(format!("{}.json", sanitize(id)))
    }

    fn checkpoint_path(&self, id: &str) -> PathBuf {
        self.ops_dir
            .join("checkpoints_v2")
            .join(format!("{}.json", sanitize(id)))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_task(
        &self,
        project_id: &str,
        title: &str,
        objective: &str,
        priority: u8,
        acceptance_criteria: Vec<String>,
        dependencies: Vec<String>,
        advisory_files: Vec<String>,
    ) -> Result<TaskRecord, StorageError> {
        self.enforce_write()?;
        let _lock = FileLock::acquire_exclusive(&self.lock_path)?;
        self.ensure_dirs()?;

        // Duplicate task prevention for same project + title in active state
        for existing in self.list_tasks_unlocked(Some(project_id))? {
            if existing.title.eq_ignore_ascii_case(title.trim())
                && !matches!(
                    existing.status,
                    TaskStatus::Completed | TaskStatus::Cancelled
                )
            {
                return Err(StorageError::Core(CoreError::InvalidInput(format!(
                    "active task with title '{}' already exists (id={})",
                    title, existing.id
                ))));
            }
        }

        let now = Utc::now();
        let id = format!("task-{}", Uuid::now_v7().simple());
        let status = if dependencies.is_empty() {
            TaskStatus::Ready
        } else {
            TaskStatus::Pending
        };
        let rec = TaskRecord {
            id: id.clone(),
            project_id: project_id.to_string(),
            title: title.to_string(),
            objective: objective.to_string(),
            acceptance_criteria,
            priority,
            status,
            dependencies,
            assigned_harness: None,
            assigned_session: None,
            ownership_generation: 0,
            revision: 1,
            lease_expires_at: None,
            created_at: now,
            updated_at: now,
            progress_refs: Vec::new(),
            latest_checkpoint_id: None,
            blockers: Vec::new(),
            completion_evidence: Vec::new(),
            advisory_files,
        };
        atomic_write(&self.task_path(&id), &serde_json::to_vec_pretty(&rec)?)?;
        Ok(rec)
    }

    pub fn get_task(&self, id: &str) -> Result<TaskRecord, StorageError> {
        let p = self.task_path(id);
        if !p.exists() {
            return Err(StorageError::Core(CoreError::NotFound(format!(
                "task {id} not found"
            ))));
        }
        Ok(serde_json::from_slice(&std::fs::read(p)?)?)
    }

    pub fn list_tasks(&self, project_id: Option<&str>) -> Result<Vec<TaskRecord>, StorageError> {
        self.list_tasks_unlocked(project_id)
    }

    fn list_tasks_unlocked(
        &self,
        project_id: Option<&str>,
    ) -> Result<Vec<TaskRecord>, StorageError> {
        let dir = self.ops_dir.join("tasks");
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for entry in std::fs::read_dir(dir)? {
            let p = entry?.path();
            if p.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            if let Ok(bytes) = std::fs::read(&p)
                && let Ok(t) = serde_json::from_slice::<TaskRecord>(&bytes)
                && project_id.is_none_or(|pid| t.project_id == pid)
            {
                out.push(t);
            }
        }
        out.sort_by_key(|t| (t.priority, t.created_at));
        Ok(out)
    }

    pub fn claim_task(
        &self,
        task_id: &str,
        harness: &str,
        session_id: &str,
        lease_secs: i64,
        force_expired_takeover: bool,
    ) -> Result<TaskRecord, StorageError> {
        self.enforce_write()?;
        let _lock = FileLock::acquire_exclusive(&self.lock_path)?;
        self.ensure_dirs()?;
        let mut t = self.get_task(task_id)?;
        let now = Utc::now();

        // Check dependencies
        for dep_id in &t.dependencies {
            let dep = self.get_task(dep_id)?;
            if dep.status != TaskStatus::Completed {
                return Err(StorageError::Core(CoreError::InvalidInput(format!(
                    "dependency task {} is {:?}, not completed",
                    dep_id, dep.status
                ))));
            }
        }

        // Check existing ownership & lease
        if let Some(cur_sess) = &t.assigned_session
            && cur_sess != session_id
            && matches!(t.status, TaskStatus::Claimed | TaskStatus::InProgress)
        {
            if !t.is_lease_expired(now) {
                return Err(StorageError::Core(CoreError::RevisionConflict {
                    path: task_id.to_string(),
                    expected: t.ownership_generation,
                    actual: t.ownership_generation,
                }));
            }
            if !force_expired_takeover {
                return Err(StorageError::Core(CoreError::InvalidInput(format!(
                    "task {task_id} has expired lease from session {cur_sess}; pass explicit takeover to claim"
                ))));
            }
        }

        // Advisory file conflict check within same project
        if !t.advisory_files.is_empty() {
            for other in self.list_tasks_unlocked(Some(&t.project_id))? {
                if other.id != t.id
                    && matches!(other.status, TaskStatus::Claimed | TaskStatus::InProgress)
                    && other
                        .advisory_files
                        .iter()
                        .any(|f| t.advisory_files.contains(f))
                {
                    return Err(StorageError::Core(CoreError::InvalidInput(format!(
                        "advisory file conflict with active task {}",
                        other.id
                    ))));
                }
            }
        }

        t.transition(TaskStatus::Claimed)?;
        t.assigned_harness = Some(harness.to_string());
        t.assigned_session = Some(session_id.to_string());
        t.ownership_generation += 1;
        t.lease_expires_at = Some(now + Duration::seconds(lease_secs.max(30)));
        atomic_write(&self.task_path(task_id), &serde_json::to_vec_pretty(&t)?)?;
        maybe_fault("after_ops_replace_before_ack");
        Ok(t)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_task(
        &self,
        task_id: &str,
        expected_generation: u64,
        expected_revision: u64,
        new_status: Option<TaskStatus>,
        blocker: Option<String>,
        evidence: Option<String>,
        renew_lease_secs: Option<i64>,
    ) -> Result<TaskRecord, StorageError> {
        self.enforce_write()?;
        let _lock = FileLock::acquire_exclusive(&self.lock_path)?;
        let mut t = self.get_task(task_id)?;
        if t.ownership_generation != expected_generation {
            return Err(StorageError::Core(CoreError::RevisionConflict {
                path: format!("{task_id}:generation"),
                expected: expected_generation,
                actual: t.ownership_generation,
            }));
        }
        if t.revision != expected_revision {
            return Err(StorageError::Core(CoreError::RevisionConflict {
                path: format!("{task_id}:revision"),
                expected: expected_revision,
                actual: t.revision,
            }));
        }
        if let Some(b) = blocker {
            t.blockers.push(b);
        }
        if let Some(ev) = evidence {
            t.completion_evidence.push(ev);
        }
        if let Some(secs) = renew_lease_secs {
            t.lease_expires_at = Some(Utc::now() + Duration::seconds(secs.max(30)));
        }
        if let Some(st) = new_status {
            if st == TaskStatus::Completed && t.completion_evidence.is_empty() {
                return Err(StorageError::Core(CoreError::InvalidInput(
                    "completing a task requires completion_evidence".into(),
                )));
            }
            t.transition(st)?;
        } else {
            t.updated_at = Utc::now();
            t.revision += 1;
        }
        atomic_write(&self.task_path(task_id), &serde_json::to_vec_pretty(&t)?)?;
        Ok(t)
    }

    pub fn release_task(
        &self,
        task_id: &str,
        expected_generation: u64,
    ) -> Result<TaskRecord, StorageError> {
        self.enforce_write()?;
        let _lock = FileLock::acquire_exclusive(&self.lock_path)?;
        let mut t = self.get_task(task_id)?;
        if t.ownership_generation != expected_generation {
            return Err(StorageError::Core(CoreError::RevisionConflict {
                path: format!("{task_id}:generation"),
                expected: expected_generation,
                actual: t.ownership_generation,
            }));
        }
        t.transition(TaskStatus::Ready)?;
        t.assigned_harness = None;
        t.assigned_session = None;
        t.lease_expires_at = None;
        atomic_write(&self.task_path(task_id), &serde_json::to_vec_pretty(&t)?)?;
        Ok(t)
    }

    pub fn start_session(
        &self,
        harness: &str,
        project: &ProjectIdentity,
        task_id: Option<String>,
    ) -> Result<SessionRecord, StorageError> {
        self.start_session_inner(harness, project, task_id, None)
    }

    /// Creates a session owned by this MCP server and returns its one-time binding token.
    pub fn start_bound_session(
        &self,
        harness: &str,
        project: &ProjectIdentity,
        task_id: Option<String>,
    ) -> Result<(SessionRecord, String), StorageError> {
        let token = issue_binding_token("sbt");
        let rec = self.start_session_inner(harness, project, task_id, Some(hash_token(&token)))?;
        Ok((rec, token))
    }

    fn start_session_inner(
        &self,
        harness: &str,
        project: &ProjectIdentity,
        task_id: Option<String>,
        binding_token_hash: Option<String>,
    ) -> Result<SessionRecord, StorageError> {
        self.enforce_write()?;
        let _lock = FileLock::acquire_exclusive(&self.lock_path)?;
        self.ensure_dirs()?;
        let now = Utc::now();
        let session_id = format!("sess-{}", Uuid::now_v7().simple());
        let (fp, _, _) = working_tree_fingerprint(&project.root);
        let ownership_gen = if let Some(tid) = &task_id {
            self.get_task(tid)
                .map(|t| t.ownership_generation)
                .unwrap_or(0)
        } else {
            0
        };
        let rec = SessionRecord {
            session_id: session_id.clone(),
            harness: harness.to_string(),
            project_id: project.id.clone(),
            workspace_root: project.root.to_string_lossy().to_string(),
            is_worktree: project.is_worktree,
            task_id,
            git_branch: project.branch.clone(),
            git_commit: project.commit.clone(),
            working_tree_fingerprint: fp,
            started_at: now,
            last_activity: now,
            latest_checkpoint_id: None,
            state: SessionState::Active,
            ownership_generation: ownership_gen,
            recovery_notes: Vec::new(),
            binding_token_hash,
        };
        atomic_write(
            &self.session_path(&session_id),
            &serde_json::to_vec_pretty(&rec)?,
        )?;
        Ok(rec)
    }

    /// Verifies a server-issued session token without accepting caller-supplied identity.
    pub fn verify_session_token(
        &self,
        session_id: &str,
        token: &str,
    ) -> Result<SessionRecord, StorageError> {
        if token.trim().is_empty() {
            return Err(StorageError::Core(CoreError::InvalidInput(
                "session_token is required".into(),
            )));
        }
        let rec = self.get_session(session_id)?;
        let expected = rec.binding_token_hash.as_deref().ok_or_else(|| {
            StorageError::Core(CoreError::InvalidInput(
                "session has no server-issued binding".into(),
            ))
        })?;
        if expected != hash_token(token) {
            return Err(StorageError::Core(CoreError::InvalidInput(
                "session binding token does not match".into(),
            )));
        }
        Ok(rec)
    }

    pub fn get_session(&self, session_id: &str) -> Result<SessionRecord, StorageError> {
        let p = self.session_path(session_id);
        if !p.exists() {
            return Err(StorageError::Core(CoreError::NotFound(format!(
                "session {session_id} not found"
            ))));
        }
        Ok(serde_json::from_slice(&std::fs::read(p)?)?)
    }

    pub fn list_sessions(
        &self,
        project_id: Option<&str>,
    ) -> Result<Vec<SessionRecord>, StorageError> {
        let dir = self.ops_dir.join("sessions");
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for entry in std::fs::read_dir(dir)? {
            let p = entry?.path();
            if p.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            if let Ok(bytes) = std::fs::read(&p)
                && let Ok(s) = serde_json::from_slice::<SessionRecord>(&bytes)
                && project_id.is_none_or(|pid| s.project_id == pid)
            {
                out.push(s);
            }
        }
        out.sort_by_key(|s| std::cmp::Reverse(s.last_activity));
        Ok(out)
    }

    pub fn save_checkpoint_v2(&self, mut cp: CheckpointV2) -> Result<CheckpointV2, StorageError> {
        self.enforce_write()?;
        let _lock = FileLock::acquire_exclusive(&self.lock_path)?;
        self.ensure_dirs()?;

        if let Some(tid) = &cp.task_id {
            let t = self.get_task(tid)?;
            if t.ownership_generation != cp.ownership_generation {
                return Err(StorageError::Core(CoreError::RevisionConflict {
                    path: format!("{tid}:checkpoint_generation"),
                    expected: t.ownership_generation,
                    actual: cp.ownership_generation,
                }));
            }
        }

        let seed = format!(
            "{}:{}:{}:{:?}",
            cp.project_id, cp.objective, cp.implementation_state, cp.remaining_work
        );
        cp.content_hash = blake3::hash(seed.as_bytes()).to_hex()[..16].to_string();

        // Duplicate checkpoint prevention
        let existing = self.list_checkpoints_v2_unlocked(&cp.project_id)?;
        if let Some(latest) = existing.first()
            && latest.content_hash == cp.content_hash
            && latest.session_id == cp.session_id
        {
            return Ok(latest.clone());
        }
        cp.sequence = existing.first().map(|c| c.sequence + 1).unwrap_or(1);
        cp.checkpoint_id = format!("cp-{:06}-{}", cp.sequence, &Uuid::now_v7().to_string()[..8]);
        cp.timestamp = Utc::now();

        atomic_write(
            &self.checkpoint_path(&cp.checkpoint_id),
            &serde_json::to_vec_pretty(&cp)?,
        )?;

        if let Some(tid) = &cp.task_id
            && let Ok(mut t) = self.get_task(tid)
        {
            t.latest_checkpoint_id = Some(cp.checkpoint_id.clone());
            t.updated_at = Utc::now();
            t.revision += 1;
            let _ = atomic_write(&self.task_path(tid), &serde_json::to_vec_pretty(&t)?);
        }

        Ok(cp)
    }

    fn list_checkpoints_v2_unlocked(
        &self,
        project_id: &str,
    ) -> Result<Vec<CheckpointV2>, StorageError> {
        let dir = self.ops_dir.join("checkpoints_v2");
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for entry in std::fs::read_dir(dir)? {
            let p = entry?.path();
            if p.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            if let Ok(bytes) = std::fs::read(&p)
                && let Ok(c) = serde_json::from_slice::<CheckpointV2>(&bytes)
                && c.project_id == project_id
            {
                out.push(c);
            }
        }
        out.sort_by_key(|c| std::cmp::Reverse(c.sequence));
        Ok(out)
    }

    pub fn list_checkpoints_v2(&self, project_id: &str) -> Result<Vec<CheckpointV2>, StorageError> {
        self.list_checkpoints_v2_unlocked(project_id)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_handover(
        &self,
        source_harness: &str,
        target_harness: &str,
        task_id: &str,
        project: &ProjectIdentity,
        next_actions: Vec<String>,
        decisions: Vec<String>,
        test_status: Option<String>,
        ttl_secs: i64,
    ) -> Result<(HandoverPackage, String), StorageError> {
        self.enforce_write()?;
        let _lock = FileLock::acquire_exclusive(&self.lock_path)?;
        self.ensure_dirs()?;
        let mut task = self.get_task(task_id)?;
        if task.assigned_harness.as_deref() != Some(source_harness) {
            return Err(StorageError::Core(CoreError::InvalidInput(
                "handover source harness does not own the task".into(),
            )));
        }

        let (fp, _, _) = working_tree_fingerprint(&project.root);
        let now = Utc::now();
        let hid = format!("ho-{}", Uuid::now_v7().simple());
        let acceptance_token = issue_binding_token("hot");
        let pkg = HandoverPackage {
            handover_id: hid.clone(),
            source_harness: source_harness.to_string(),
            target_harness: target_harness.to_string(),
            task_id: task_id.to_string(),
            project_id: project.id.clone(),
            checkpoint_id: task.latest_checkpoint_id.clone(),
            verified_repo_state: format!(
                "branch={} commit={} fp={}",
                project.branch.as_deref().unwrap_or("none"),
                project.commit.as_deref().unwrap_or("none"),
                fp
            ),
            decisions,
            blockers: task.blockers.clone(),
            next_actions,
            test_status,
            acceptance_criteria: task.acceptance_criteria.clone(),
            source_refs: task.progress_refs.clone(),
            expected_ownership_generation: task.ownership_generation,
            revision: 1,
            expires_at: now + Duration::seconds(ttl_secs.max(60)),
            created_at: now,
            status: HandoverStatus::Pending,
            acceptance_token_hash: Some(hash_token(&acceptance_token)),
        };
        atomic_write(&self.handover_path(&hid), &serde_json::to_vec_pretty(&pkg)?)?;
        maybe_fault("create_handover_between_records");
        task.transition(TaskStatus::HandoffPending)?;
        atomic_write(&self.task_path(task_id), &serde_json::to_vec_pretty(&task)?)?;
        Ok((pkg, acceptance_token))
    }

    pub fn inspect_handover(&self, handover_id: &str) -> Result<HandoverPackage, StorageError> {
        let p = self.handover_path(handover_id);
        if !p.exists() {
            return Err(StorageError::Core(CoreError::NotFound(format!(
                "handover {handover_id} not found"
            ))));
        }
        Ok(serde_json::from_slice(&std::fs::read(p)?)?)
    }

    pub fn accept_handover(
        &self,
        handover_id: &str,
        accepting_harness: &str,
        new_session_id: &str,
        acceptance_token: &str,
    ) -> Result<(HandoverPackage, TaskRecord), StorageError> {
        self.enforce_write()?;
        let _lock = FileLock::acquire_exclusive(&self.lock_path)?;
        let mut pkg = self.inspect_handover(handover_id)?;
        if acceptance_token.trim().is_empty()
            || pkg.acceptance_token_hash.as_deref() != Some(hash_token(acceptance_token).as_str())
        {
            return Err(StorageError::Core(CoreError::InvalidInput(
                "handover acceptance token is invalid".into(),
            )));
        }
        if accepting_harness != pkg.target_harness {
            return Err(StorageError::Core(CoreError::InvalidInput(
                "accepting harness does not match handover target".into(),
            )));
        }
        let new_session = self.get_session(new_session_id)?;
        if new_session.project_id != pkg.project_id || new_session.harness != accepting_harness {
            return Err(StorageError::Core(CoreError::InvalidInput(
                "accepting session does not match handover project or target harness".into(),
            )));
        }
        if pkg.status != HandoverStatus::Pending {
            return Err(StorageError::Core(CoreError::InvalidInput(format!(
                "handover {handover_id} is {:?}, cannot accept",
                pkg.status
            ))));
        }
        if Utc::now() >= pkg.expires_at {
            pkg.status = HandoverStatus::Expired;
            pkg.revision += 1;
            atomic_write(
                &self.handover_path(handover_id),
                &serde_json::to_vec_pretty(&pkg)?,
            )?;
            return Err(StorageError::Core(CoreError::InvalidInput(format!(
                "handover {handover_id} has expired"
            ))));
        }

        let mut task = self.get_task(&pkg.task_id)?;
        // Support idempotent recovery if a prior accept_handover crashed after updating task
        // but before marking the handover package Accepted.
        let already_transferred_by_this_accept = task.status == TaskStatus::Claimed
            && task.assigned_harness.as_deref() == Some(accepting_harness)
            && task.assigned_session.as_deref() == Some(new_session_id)
            && task.ownership_generation == pkg.expected_ownership_generation + 1;

        if !already_transferred_by_this_accept {
            if task.ownership_generation != pkg.expected_ownership_generation {
                return Err(StorageError::Core(CoreError::RevisionConflict {
                    path: format!("{}:handover_generation", pkg.task_id),
                    expected: pkg.expected_ownership_generation,
                    actual: task.ownership_generation,
                }));
            }

            task.transition(TaskStatus::Claimed)?;
            task.assigned_harness = Some(accepting_harness.to_string());
            task.assigned_session = Some(new_session_id.to_string());
            task.ownership_generation += 1;
            task.lease_expires_at = Some(Utc::now() + Duration::seconds(3600));

            atomic_write(
                &self.task_path(&task.id),
                &serde_json::to_vec_pretty(&task)?,
            )?;
        }
        maybe_fault("accept_handover_between_records");

        pkg.status = HandoverStatus::Accepted;
        pkg.revision += 1;

        atomic_write(
            &self.handover_path(handover_id),
            &serde_json::to_vec_pretty(&pkg)?,
        )?;
        Ok((pkg, task))
    }

    pub fn reject_handover(
        &self,
        handover_id: &str,
        reason: Option<String>,
    ) -> Result<HandoverPackage, StorageError> {
        self.enforce_write()?;
        let _lock = FileLock::acquire_exclusive(&self.lock_path)?;
        let mut pkg = self.inspect_handover(handover_id)?;
        if pkg.status != HandoverStatus::Pending {
            return Err(StorageError::Core(CoreError::InvalidInput(format!(
                "handover {handover_id} is {:?}, cannot reject",
                pkg.status
            ))));
        }
        pkg.status = HandoverStatus::Rejected;
        pkg.revision += 1;
        if let Some(r) = reason {
            pkg.blockers.push(format!("rejected: {r}"));
        }
        atomic_write(
            &self.handover_path(handover_id),
            &serde_json::to_vec_pretty(&pkg)?,
        )?;
        Ok(pkg)
    }
}

fn issue_binding_token(prefix: &str) -> String {
    format!(
        "{prefix}_{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    )
}

fn hash_token(token: &str) -> String {
    blake3::hash(token.as_bytes()).to_hex().to_string()
}

fn sanitize(s: &str) -> String {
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

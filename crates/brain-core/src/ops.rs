use std::path::Path;
use std::process::Command;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::CoreError;
use crate::project::ProjectIdentity;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Pending,
    Ready,
    Claimed,
    InProgress,
    Blocked,
    Interrupted,
    HandoffPending,
    Completed,
    Cancelled,
}

impl TaskStatus {
    pub fn can_transition_to(self, next: Self) -> bool {
        if self == next {
            return true;
        }
        match self {
            Self::Pending => matches!(
                next,
                Self::Ready | Self::Claimed | Self::Blocked | Self::Cancelled
            ),
            Self::Ready => matches!(
                next,
                Self::Claimed | Self::InProgress | Self::Blocked | Self::Cancelled
            ),
            Self::Claimed => matches!(
                next,
                Self::InProgress
                    | Self::Ready
                    | Self::Blocked
                    | Self::Interrupted
                    | Self::HandoffPending
                    | Self::Cancelled
            ),
            Self::InProgress => matches!(
                next,
                Self::Blocked
                    | Self::Interrupted
                    | Self::HandoffPending
                    | Self::Completed
                    | Self::Ready
                    | Self::Cancelled
            ),
            Self::Blocked => matches!(
                next,
                Self::Ready
                    | Self::Claimed
                    | Self::InProgress
                    | Self::Interrupted
                    | Self::HandoffPending
                    | Self::Cancelled
            ),
            Self::Interrupted => matches!(
                next,
                Self::Ready
                    | Self::Claimed
                    | Self::InProgress
                    | Self::HandoffPending
                    | Self::Cancelled
            ),
            Self::HandoffPending => matches!(
                next,
                Self::Claimed
                    | Self::InProgress
                    | Self::Ready
                    | Self::Interrupted
                    | Self::Cancelled
            ),
            Self::Completed | Self::Cancelled => false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskRecord {
    pub id: String,
    pub project_id: String,
    pub title: String,
    pub objective: String,
    pub acceptance_criteria: Vec<String>,
    pub priority: u8,
    pub status: TaskStatus,
    pub dependencies: Vec<String>,
    pub assigned_harness: Option<String>,
    pub assigned_session: Option<String>,
    pub ownership_generation: u64,
    pub revision: u64,
    pub lease_expires_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub progress_refs: Vec<String>,
    pub latest_checkpoint_id: Option<String>,
    pub blockers: Vec<String>,
    pub completion_evidence: Vec<String>,
    pub advisory_files: Vec<String>,
}

impl TaskRecord {
    pub fn transition(&mut self, next: TaskStatus) -> Result<(), CoreError> {
        if !self.status.can_transition_to(next) {
            return Err(CoreError::InvalidInput(format!(
                "illegal task transition {:?} -> {:?}",
                self.status, next
            )));
        }
        self.status = next;
        self.updated_at = Utc::now();
        self.revision += 1;
        Ok(())
    }

    pub fn is_lease_expired(&self, now: DateTime<Utc>) -> bool {
        self.lease_expires_at.is_some_and(|exp| now >= exp)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    Active,
    Idle,
    Interrupted,
    HandedOff,
    Ended,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionRecord {
    pub session_id: String,
    pub harness: String,
    pub project_id: String,
    pub workspace_root: String,
    pub is_worktree: bool,
    pub task_id: Option<String>,
    pub git_branch: Option<String>,
    pub git_commit: Option<String>,
    pub working_tree_fingerprint: String,
    pub started_at: DateTime<Utc>,
    pub last_activity: DateTime<Utc>,
    pub latest_checkpoint_id: Option<String>,
    pub state: SessionState,
    pub ownership_generation: u64,
    pub recovery_notes: Vec<String>,
    /// BLAKE3 hash of the server-issued session binding token (never the plaintext token).
    #[serde(default)]
    pub binding_token_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckpointV2 {
    pub checkpoint_id: String,
    pub sequence: u64,
    pub task_id: Option<String>,
    pub project_id: String,
    pub harness: String,
    pub session_id: String,
    pub ownership_generation: u64,
    pub objective: String,
    pub completed_milestones: Vec<String>,
    pub implementation_state: String,
    pub relevant_files: Vec<String>,
    pub git_branch: Option<String>,
    pub git_commit: Option<String>,
    pub working_tree_fingerprint: String,
    pub untracked_files: Vec<String>,
    pub verified_test_commands: Vec<String>,
    pub agent_observations: Vec<String>,
    pub known_failures: Vec<String>,
    pub remaining_work: Vec<String>,
    pub important_decisions: Vec<String>,
    pub acceptance_criteria: Vec<String>,
    pub timestamp: DateTime<Utc>,
    pub content_hash: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandoverStatus {
    Pending,
    Accepted,
    Rejected,
    Cancelled,
    Expired,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HandoverPackage {
    pub handover_id: String,
    pub source_harness: String,
    pub target_harness: String,
    pub task_id: String,
    pub project_id: String,
    pub checkpoint_id: Option<String>,
    pub verified_repo_state: String,
    pub decisions: Vec<String>,
    pub blockers: Vec<String>,
    pub next_actions: Vec<String>,
    pub test_status: Option<String>,
    pub acceptance_criteria: Vec<String>,
    pub source_refs: Vec<String>,
    pub expected_ownership_generation: u64,
    pub revision: u64,
    pub expires_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub status: HandoverStatus,
    /// BLAKE3 hash of the source-authorized handover acceptance token.
    #[serde(default)]
    pub acceptance_token_hash: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitDriftClass {
    Unchanged,
    Compatible,
    RequiresReview,
    Incompatible,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GitDriftReport {
    pub classification: GitDriftClass,
    pub head_changed: bool,
    pub branch_diverged: bool,
    pub working_tree_changed: bool,
    pub merge_or_rebase_in_progress: bool,
    pub missing_files: Vec<String>,
    pub warnings: Vec<String>,
}

/// Computes a deterministic fingerprint of the working tree (`git status --porcelain`) without modifying state.
pub fn working_tree_fingerprint(root: &Path) -> (String, Vec<String>, bool) {
    let porcelain = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["status", "--porcelain"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();

    let untracked: Vec<String> = porcelain
        .lines()
        .filter_map(|l| l.strip_prefix("?? ").map(|s| s.trim().to_string()))
        .take(50)
        .collect();

    let git_dir = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "--git-dir"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            let binding = String::from_utf8_lossy(&o.stdout);
            let p = Path::new(binding.trim());
            if p.is_absolute() {
                p.to_path_buf()
            } else {
                root.join(p)
            }
        });

    let merge_or_rebase = git_dir.is_some_and(|gd| {
        gd.join("MERGE_HEAD").exists()
            || gd.join("rebase-merge").exists()
            || gd.join("rebase-apply").exists()
            || gd.join("CHERRY_PICK_HEAD").exists()
    });

    let fp = blake3::hash(porcelain.as_bytes()).to_hex()[..16].to_string();
    (fp, untracked, merge_or_rebase)
}

pub fn evaluate_git_drift(
    expected_branch: Option<&str>,
    expected_commit: Option<&str>,
    expected_fp: &str,
    expected_files: &[String],
    live: &ProjectIdentity,
) -> GitDriftReport {
    let (live_fp, _, merge_in_progress) = working_tree_fingerprint(&live.root);
    let head_changed = match (expected_commit, live.commit.as_deref()) {
        (Some(a), Some(b)) => a != b,
        _ => false,
    };
    let branch_diverged = match (expected_branch, live.branch.as_deref()) {
        (Some(a), Some(b)) => a != b,
        _ => false,
    };
    let working_tree_changed = expected_fp != live_fp;

    let mut missing_files = Vec::new();
    for f in expected_files {
        let p = Path::new(f);
        let full = if p.is_absolute() {
            p.to_path_buf()
        } else {
            live.root.join(p)
        };
        if !full.exists() {
            missing_files.push(f.clone());
        }
    }

    let mut warnings = Vec::new();
    if merge_in_progress {
        warnings.push("merge/rebase/cherry-pick in progress".into());
    }
    if branch_diverged {
        warnings.push("git branch diverged".into());
    }
    if head_changed {
        warnings.push("git HEAD commit changed".into());
    }
    if working_tree_changed {
        warnings.push("working tree status changed".into());
    }
    if !missing_files.is_empty() {
        warnings.push(format!("{} expected file(s) missing", missing_files.len()));
    }

    let classification = if merge_in_progress || branch_diverged {
        GitDriftClass::Incompatible
    } else if head_changed || !missing_files.is_empty() {
        GitDriftClass::RequiresReview
    } else if working_tree_changed {
        GitDriftClass::Compatible
    } else {
        GitDriftClass::Unchanged
    };

    GitDriftReport {
        classification,
        head_changed,
        branch_diverged,
        working_tree_changed,
        merge_or_rebase_in_progress: merge_in_progress,
        missing_files,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_legal_task_transitions() {
        let mut t = TaskRecord {
            id: "t1".into(),
            project_id: "p1".into(),
            title: "Test".into(),
            objective: "Obj".into(),
            acceptance_criteria: vec![],
            priority: 1,
            status: TaskStatus::Pending,
            dependencies: vec![],
            assigned_harness: None,
            assigned_session: None,
            ownership_generation: 0,
            revision: 1,
            lease_expires_at: None,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            progress_refs: vec![],
            latest_checkpoint_id: None,
            blockers: vec![],
            completion_evidence: vec![],
            advisory_files: vec![],
        };
        assert!(t.transition(TaskStatus::Claimed).is_ok());
        assert!(t.transition(TaskStatus::Completed).is_err()); // must go through InProgress
        assert!(t.transition(TaskStatus::InProgress).is_ok());
        assert!(t.transition(TaskStatus::Completed).is_ok());
        assert!(t.transition(TaskStatus::InProgress).is_err()); // terminal state
    }
}

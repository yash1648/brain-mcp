use std::path::Path;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::project::ProjectIdentity;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionCheckpoint {
    pub project_id: String,
    pub harness: String,
    pub session_id: String,
    pub objective: String,
    pub git_branch: Option<String>,
    pub git_commit: Option<String>,
    pub working_tree_dirty: Option<bool>,
    pub completed_work: Vec<String>,
    pub modified_files: Vec<String>,
    pub test_results: Option<String>,
    pub known_blockers: Vec<String>,
    pub next_actions: Vec<String>,
    pub acceptance_criteria: Vec<String>,
    pub timestamp: DateTime<Utc>,
    pub revision: u64,
    #[serde(default)]
    pub superseded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumeDrift {
    pub commit_changed: bool,
    pub branch_diverged: bool,
    pub working_tree_changed: bool,
    pub missing_files: Vec<String>,
    pub conflicting_checkpoints: usize,
    pub superseded_task: bool,
    pub warnings: Vec<String>,
}

/// Evaluates drift between a persisted checkpoint and live repository/filesystem state.
/// Never modifies repository state.
pub fn evaluate_resume_drift(
    cp: &SessionCheckpoint,
    live: &ProjectIdentity,
    other_active_checkpoints: usize,
) -> ResumeDrift {
    let mut warnings = Vec::new();

    let commit_changed = match (&cp.git_commit, &live.commit) {
        (Some(a), Some(b)) => a != b,
        _ => false,
    };
    if commit_changed {
        warnings.push(format!(
            "git commit changed: checkpoint={} live={}",
            cp.git_commit.as_deref().unwrap_or("none"),
            live.commit.as_deref().unwrap_or("none")
        ));
    }

    let branch_diverged = match (&cp.git_branch, &live.branch) {
        (Some(a), Some(b)) => a != b,
        _ => false,
    };
    if branch_diverged {
        warnings.push(format!(
            "git branch diverged: checkpoint={} live={}",
            cp.git_branch.as_deref().unwrap_or("none"),
            live.branch.as_deref().unwrap_or("none")
        ));
    }

    let working_tree_changed = match (cp.working_tree_dirty, live.is_dirty) {
        (Some(a), Some(b)) => a != b,
        _ => false,
    };
    if working_tree_changed {
        warnings.push("working tree dirty state changed since checkpoint".into());
    }

    let mut missing_files = Vec::new();
    for f in &cp.modified_files {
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
    if !missing_files.is_empty() {
        warnings.push(format!("{} modified file(s) missing", missing_files.len()));
    }

    let conflicting_checkpoints = other_active_checkpoints;
    if conflicting_checkpoints > 0 {
        warnings.push(format!(
            "{conflicting_checkpoints} other active session checkpoint(s) exist for this project"
        ));
    }

    if cp.superseded {
        warnings.push("checkpoint task has been marked superseded".into());
    }

    ResumeDrift {
        commit_changed,
        branch_diverged,
        working_tree_changed,
        missing_files,
        conflicting_checkpoints,
        superseded_task: cp.superseded,
        warnings,
    }
}

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::security::redact_url_credentials;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectIdentity {
    pub id: String,
    pub name: String,
    pub root: PathBuf,
    pub git_root: Option<PathBuf>,
    pub remote_url: Option<String>,
    pub branch: Option<String>,
    pub commit: Option<String>,
    pub is_dirty: Option<bool>,
    pub is_worktree: bool,
}

/// Detects project identity from `cwd` using Git metadata (with credential redaction)
/// and optional explicit path->project_id mappings. Never performs recursive directory scans.
pub fn detect_project(cwd: &Path, explicit_mappings: &BTreeMap<String, String>) -> ProjectIdentity {
    let canonical_cwd = std::fs::canonicalize(cwd).unwrap_or_else(|_| cwd.to_path_buf());

    let git_root = run_git(&canonical_cwd, &["rev-parse", "--show-toplevel"]).map(PathBuf::from);
    let git_dir = run_git(&canonical_cwd, &["rev-parse", "--git-dir"]).map(PathBuf::from);
    let git_common = run_git(&canonical_cwd, &["rev-parse", "--git-common-dir"]).map(PathBuf::from);

    let is_worktree = match (&git_dir, &git_common) {
        (Some(d), Some(c)) => d != c,
        _ => false,
    };

    let root = git_root.clone().unwrap_or_else(|| canonical_cwd.clone());
    let root_str = root.to_string_lossy().to_string();

    let remote_url =
        run_git(&root, &["remote", "get-url", "origin"]).map(|u| redact_url_credentials(&u));
    let branch = run_git(&root, &["rev-parse", "--abbrev-ref", "HEAD"]);
    let commit = run_git(&root, &["rev-parse", "HEAD"]);
    let is_dirty = run_git(&root, &["status", "--porcelain"]).map(|s| !s.trim().is_empty());

    let name = root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("workspace")
        .to_string();

    let id = if let Some(mapped) = explicit_mappings.get(&root_str) {
        mapped.clone()
    } else if let Some(remote) = &remote_url {
        let normalized = normalize_remote(remote);
        let hash = blake3::hash(normalized.as_bytes());
        format!("{}-{}", slugify(&name), &hash.to_hex()[..8])
    } else if let Some(common) = &git_common {
        let abs_common = if common.is_absolute() {
            common.clone()
        } else {
            root.join(common)
        };
        let canonical_common = std::fs::canonicalize(&abs_common).unwrap_or(abs_common);
        let hash = blake3::hash(canonical_common.to_string_lossy().as_bytes());
        format!("{}-{}", slugify(&name), &hash.to_hex()[..8])
    } else {
        let hash = blake3::hash(root_str.as_bytes());
        format!("{}-{}", slugify(&name), &hash.to_hex()[..8])
    };

    ProjectIdentity {
        id,
        name,
        root,
        git_root,
        remote_url,
        branch,
        commit,
        is_dirty,
        is_worktree,
    }
}

fn run_git(cwd: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(cwd)
        .args(args)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() && args.first() != Some(&"status") {
        None
    } else {
        Some(s)
    }
}

fn normalize_remote(remote: &str) -> String {
    remote.trim().trim_end_matches(".git").to_ascii_lowercase()
}

fn slugify(s: &str) -> String {
    let out: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    out.trim_matches('-').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn detects_non_git_directory_deterministically() {
        let dir = TempDir::new().unwrap();
        let p1 = detect_project(dir.path(), &BTreeMap::new());
        let p2 = detect_project(dir.path(), &BTreeMap::new());
        assert_eq!(p1.id, p2.id);
        assert!(p1.git_root.is_none());
        assert!(!p1.is_worktree);
    }

    #[test]
    fn respects_explicit_mapping() {
        let dir = TempDir::new().unwrap();
        let canon = std::fs::canonicalize(dir.path()).unwrap();
        let mut map = BTreeMap::new();
        map.insert(canon.to_string_lossy().to_string(), "custom-proj".into());
        let p = detect_project(dir.path(), &map);
        assert_eq!(p.id, "custom-proj");
    }
}

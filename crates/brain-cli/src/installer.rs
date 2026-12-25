use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BinaryStatus {
    pub target_path: String,
    pub installed: bool,
    pub is_brain_mcp: bool,
    pub installed_version: Option<String>,
    pub current_version: String,
    pub semantic_feature_enabled: bool,
    pub backup_exists: bool,
}

pub fn default_install_target() -> PathBuf {
    let home = std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/tmp"));
    home.join(".local/bin/brain")
}

pub fn backup_path_for(state_base: &Path) -> PathBuf {
    state_base.join("bin-backup/brain.prev")
}

pub fn inspect_binary(target: &Path, state_base: &Path) -> BinaryStatus {
    let installed = target.exists();
    let mut is_brain_mcp = false;
    let mut installed_version = None;
    if installed
        && let Ok(out) = Command::new(target).arg("--version").output()
        && out.status.success()
    {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if s.starts_with("brain ") {
            is_brain_mcp = true;
            installed_version = Some(s);
        }
    }
    BinaryStatus {
        target_path: target.to_string_lossy().to_string(),
        installed,
        is_brain_mcp,
        installed_version,
        current_version: format!("brain {}", env!("CARGO_PKG_VERSION")),
        semantic_feature_enabled: brain_storage::semantic::semantic_compiled(),
        backup_exists: backup_path_for(state_base).exists(),
    }
}

/// Atomically installs the current executable to `target` (preserving previous `brain-mcp` binary for rollback).
/// Refuses to overwrite an unrelated executable named `brain`.
pub fn install_binary(
    target: &Path,
    state_base: &Path,
    dry_run: bool,
    confirm: bool,
) -> anyhow::Result<BinaryStatus> {
    let status = inspect_binary(target, state_base);
    if status.installed && !status.is_brain_mcp {
        anyhow::bail!(
            "refusing to overwrite unrelated executable at {}",
            target.display()
        );
    }
    if dry_run || !confirm {
        return Ok(status);
    }

    let current_exe = std::env::current_exe()?;
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let backup = backup_path_for(state_base);
    if target.exists() {
        let prev_bytes = std::fs::read(target)?;
        brain_storage::lock::atomic_write(&backup, &prev_bytes)?;
    }

    let new_bytes = std::fs::read(&current_exe)?;
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let tmp = parent.join(".brain.install.tmp");
    std::fs::write(&tmp, &new_bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
    }
    // Verify replacement binary runs before atomic rename
    let verify = Command::new(&tmp).arg("--version").output()?;
    if !verify.status.success() {
        let _ = std::fs::remove_file(&tmp);
        anyhow::bail!("replacement binary verification failed");
    }
    std::fs::rename(&tmp, target)?;
    Ok(inspect_binary(target, state_base))
}

pub fn rollback_binary(
    target: &Path,
    state_base: &Path,
    confirm: bool,
) -> anyhow::Result<BinaryStatus> {
    if !confirm {
        anyhow::bail!("rollback requires --confirm");
    }
    let backup = backup_path_for(state_base);
    if !backup.exists() {
        anyhow::bail!("no previous binary backup found at {}", backup.display());
    }
    let bytes = std::fs::read(&backup)?;
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let tmp = parent.join(".brain.rollback.tmp");
    std::fs::write(&tmp, &bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
    }
    std::fs::rename(&tmp, target)?;
    Ok(inspect_binary(target, state_base))
}

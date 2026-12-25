use std::path::Path;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use brain_core::security::{resolve_contained_for_write, validate_rel_path};

use crate::error::StorageError;
use crate::lock::atomic_write;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupFileEntry {
    pub rel_path: String,
    pub blake3: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupManifest {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub created_at: DateTime<Utc>,
    pub vault_root: String,
    #[serde(default)]
    pub includes_operational_state: bool,
    pub file_count: usize,
    pub files: Vec<BackupFileEntry>,
    #[serde(default)]
    pub state_file_count: usize,
    #[serde(default)]
    pub state_files: Vec<BackupFileEntry>,
}

fn default_schema_version() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestorePlan {
    pub backup_dir: String,
    pub target_vault: String,
    pub to_create: Vec<String>,
    pub to_overwrite: Vec<String>,
    pub unchanged: usize,
    #[serde(default)]
    pub state_to_create: Vec<String>,
    #[serde(default)]
    pub state_to_overwrite: Vec<String>,
    #[serde(default)]
    pub state_unchanged: usize,
    pub dry_run: bool,
}

pub fn create_backup(vault_root: &Path, dest_dir: &Path) -> Result<BackupManifest, StorageError> {
    create_backup_inner(vault_root, None, dest_dir)
}

pub fn create_full_backup(
    vault_root: &Path,
    state_dir: &Path,
    dest_dir: &Path,
) -> Result<BackupManifest, StorageError> {
    create_backup_inner(vault_root, Some(state_dir), dest_dir)
}

fn set_restrictive_perms(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

fn create_backup_inner(
    vault_root: &Path,
    state_dir: Option<&Path>,
    dest_dir: &Path,
) -> Result<BackupManifest, StorageError> {
    let canonical_vault = std::fs::canonicalize(vault_root)?;
    let files_dir = dest_dir.join("files");
    std::fs::create_dir_all(&files_dir)?;

    let mut entries = Vec::new();
    for entry in WalkDir::new(&canonical_vault).follow_links(false) {
        let entry = entry.map_err(|e| StorageError::Io(std::io::Error::other(e.to_string())))?;
        if !entry.file_type().is_file() {
            continue;
        }
        let abs = entry.path();
        let rel = match abs.strip_prefix(&canonical_vault) {
            Ok(r) => r,
            Err(_) => continue,
        };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if rel_str.starts_with(".second-brain-mcp/") || rel_str.starts_with(".git/") {
            continue;
        }
        let bytes = std::fs::read(abs)?;
        let hash = blake3::hash(&bytes).to_hex().to_string();
        let target = files_dir.join(rel);
        atomic_write(&target, &bytes)?;
        entries.push(BackupFileEntry {
            rel_path: rel_str,
            blake3: hash,
            size_bytes: bytes.len() as u64,
        });
    }
    entries.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));

    let mut state_entries = Vec::new();
    let mut includes_state = false;
    if let Some(sdir) = state_dir
        && sdir.exists()
    {
        includes_state = true;
        let canonical_state = std::fs::canonicalize(sdir)?;
        let out_state_dir = dest_dir.join("state");
        std::fs::create_dir_all(&out_state_dir)?;
        for sub in [
            "ops",
            "checkpoints",
            "learning",
            "skill_sync_manifests",
            "skills_state",
        ] {
            let sub_path = canonical_state.join(sub);
            if !sub_path.exists() {
                continue;
            }
            for entry in WalkDir::new(&sub_path).follow_links(false) {
                let entry =
                    entry.map_err(|e| StorageError::Io(std::io::Error::other(e.to_string())))?;
                if !entry.file_type().is_file() {
                    continue;
                }
                let abs = entry.path();
                let rel = match abs.strip_prefix(&canonical_state) {
                    Ok(r) => r,
                    Err(_) => continue,
                };
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                let bytes = std::fs::read(abs)?;
                let hash = blake3::hash(&bytes).to_hex().to_string();
                let target = out_state_dir.join(rel);
                atomic_write(&target, &bytes)?;
                set_restrictive_perms(&target);
                state_entries.push(BackupFileEntry {
                    rel_path: rel_str,
                    blake3: hash,
                    size_bytes: bytes.len() as u64,
                });
            }
        }
        state_entries.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    }

    let manifest = BackupManifest {
        schema_version: if includes_state { 2 } else { 1 },
        created_at: Utc::now(),
        vault_root: canonical_vault.to_string_lossy().to_string(),
        includes_operational_state: includes_state,
        file_count: entries.len(),
        files: entries,
        state_file_count: state_entries.len(),
        state_files: state_entries,
    };
    let json = serde_json::to_vec_pretty(&manifest)?;
    let mpath = dest_dir.join("manifest.json");
    atomic_write(&mpath, &json)?;
    set_restrictive_perms(&mpath);
    Ok(manifest)
}

fn verify_entries(root_dir: &Path, entries: &[BackupFileEntry]) -> Result<(), StorageError> {
    let canon_root = std::fs::canonicalize(root_dir)?;
    for f in entries {
        let clean_rel = validate_rel_path(&f.rel_path)?;
        let src = canon_root.join(&clean_rel);
        if !src.exists() {
            return Err(StorageError::BackupVerification(format!(
                "missing backup file: {}",
                f.rel_path
            )));
        }
        let canon_src = std::fs::canonicalize(&src)?;
        if !canon_src.starts_with(&canon_root) {
            return Err(StorageError::BackupVerification(format!(
                "symlink escape in backup: {}",
                f.rel_path
            )));
        }
        let bytes = std::fs::read(&canon_src)?;
        let actual = blake3::hash(&bytes).to_hex().to_string();
        if actual != f.blake3 {
            return Err(StorageError::BackupVerification(format!(
                "checksum mismatch for {}: expected {}, found {}",
                f.rel_path, f.blake3, actual
            )));
        }
    }
    Ok(())
}

pub fn verify_backup(backup_dir: &Path) -> Result<BackupManifest, StorageError> {
    let manifest_bytes = std::fs::read(backup_dir.join("manifest.json"))?;
    let manifest: BackupManifest = serde_json::from_slice(&manifest_bytes)?;
    verify_entries(&backup_dir.join("files"), &manifest.files)?;
    if !manifest.state_files.is_empty() {
        verify_entries(&backup_dir.join("state"), &manifest.state_files)?;
    }
    Ok(manifest)
}

pub fn restore_backup(
    backup_dir: &Path,
    target_vault: &Path,
    dry_run: bool,
    confirm: bool,
) -> Result<RestorePlan, StorageError> {
    restore_backup_inner(backup_dir, target_vault, None, dry_run, confirm)
}

pub fn restore_full_backup(
    backup_dir: &Path,
    target_vault: &Path,
    target_state_dir: &Path,
    dry_run: bool,
    confirm: bool,
) -> Result<RestorePlan, StorageError> {
    restore_backup_inner(
        backup_dir,
        target_vault,
        Some(target_state_dir),
        dry_run,
        confirm,
    )
}

fn restore_entries(
    src_root: &Path,
    dst_root: &Path,
    entries: &[BackupFileEntry],
    dry_run: bool,
    restrictive: bool,
) -> Result<(Vec<String>, Vec<String>, usize), StorageError> {
    std::fs::create_dir_all(dst_root)?;
    let canonical_target = std::fs::canonicalize(dst_root)?;
    let canonical_src = std::fs::canonicalize(src_root)?;
    let mut to_create = Vec::new();
    let mut to_overwrite = Vec::new();
    let mut unchanged = 0usize;

    for f in entries {
        let clean_rel = validate_rel_path(&f.rel_path)?;
        let dst = resolve_contained_for_write(&canonical_target, &clean_rel)?;
        let src = canonical_src.join(&clean_rel);
        let bytes = std::fs::read(&src)?;

        if dst.exists() {
            let cur_bytes = std::fs::read(&dst)?;
            let cur_hash = blake3::hash(&cur_bytes).to_hex().to_string();
            if cur_hash == f.blake3 {
                unchanged += 1;
                continue;
            }
            to_overwrite.push(f.rel_path.clone());
        } else {
            to_create.push(f.rel_path.clone());
        }

        if !dry_run {
            atomic_write(&dst, &bytes)?;
            if restrictive {
                set_restrictive_perms(&dst);
            }
        }
    }
    Ok((to_create, to_overwrite, unchanged))
}

fn restore_backup_inner(
    backup_dir: &Path,
    target_vault: &Path,
    target_state_dir: Option<&Path>,
    dry_run: bool,
    confirm: bool,
) -> Result<RestorePlan, StorageError> {
    if !dry_run && !confirm {
        return Err(StorageError::RestoreNotConfirmed);
    }
    let manifest = verify_backup(backup_dir)?;
    let (to_create, to_overwrite, unchanged) = restore_entries(
        &backup_dir.join("files"),
        target_vault,
        &manifest.files,
        dry_run,
        false,
    )?;

    let (state_to_create, state_to_overwrite, state_unchanged) = if let Some(sdir) =
        target_state_dir
        && !manifest.state_files.is_empty()
    {
        restore_entries(
            &backup_dir.join("state"),
            sdir,
            &manifest.state_files,
            dry_run,
            true,
        )?
    } else {
        (Vec::new(), Vec::new(), 0)
    };

    Ok(RestorePlan {
        backup_dir: backup_dir.to_string_lossy().to_string(),
        target_vault: std::fs::canonicalize(target_vault)
            .unwrap_or_else(|_| target_vault.to_path_buf())
            .to_string_lossy()
            .to_string(),
        to_create,
        to_overwrite,
        unchanged,
        state_to_create,
        state_to_overwrite,
        state_unchanged,
        dry_run,
    })
}

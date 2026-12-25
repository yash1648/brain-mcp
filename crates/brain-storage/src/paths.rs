use std::path::{Path, PathBuf};

use crate::error::StorageError;

#[derive(Debug, Clone)]
pub struct StatePaths {
    pub base_dir: PathBuf,
    pub vault_key: String,
    pub db_path: PathBuf,
    pub lock_path: PathBuf,
    pub checkpoints_dir: PathBuf,
    pub backups_dir: PathBuf,
    pub models_dir: PathBuf,
}

impl StatePaths {
    pub fn resolve(
        vault_root: &Path,
        state_dir_override: Option<&Path>,
    ) -> Result<Self, StorageError> {
        let canonical_vault = std::fs::canonicalize(vault_root)?;
        let hash = blake3::hash(canonical_vault.to_string_lossy().as_bytes());
        let vault_key = hash.to_hex()[..16].to_string();

        let root_state = if let Some(override_dir) = state_dir_override {
            override_dir.to_path_buf()
        } else if let Ok(xdg) = std::env::var("XDG_STATE_HOME") {
            PathBuf::from(xdg).join("brain-mcp")
        } else if let Ok(home) = std::env::var("HOME") {
            PathBuf::from(home).join(".local/state/brain-mcp")
        } else {
            return Err(StorageError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "neither XDG_STATE_HOME nor HOME is set",
            )));
        };

        let base_dir = root_state.join("vaults").join(&vault_key);
        Ok(Self {
            db_path: base_dir.join("index.sqlite"),
            lock_path: base_dir.join("index.lock"),
            checkpoints_dir: base_dir.join("checkpoints"),
            backups_dir: root_state.join("backups"),
            models_dir: root_state.join("models"),
            base_dir,
            vault_key,
        })
    }

    pub fn ensure_dirs(&self) -> Result<(), StorageError> {
        std::fs::create_dir_all(&self.base_dir)?;
        std::fs::create_dir_all(&self.checkpoints_dir)?;
        std::fs::create_dir_all(&self.backups_dir)?;
        std::fs::create_dir_all(&self.models_dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ =
                std::fs::set_permissions(&self.base_dir, std::fs::Permissions::from_mode(0o700));
            let _ = std::fs::set_permissions(
                &self.checkpoints_dir,
                std::fs::Permissions::from_mode(0o700),
            );
        }
        Ok(())
    }
}

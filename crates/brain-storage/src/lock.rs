use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;

use tempfile::NamedTempFile;

use crate::error::StorageError;

/// Cross-process exclusive advisory lock using `fs4`.
pub struct FileLock {
    file: File,
}

impl FileLock {
    pub fn acquire_exclusive(lock_path: &Path) -> Result<Self, StorageError> {
        if let Some(parent) = lock_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(lock_path)?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            match fs4::FileExt::try_lock(&file) {
                Ok(()) => break,
                Err(fs4::TryLockError::WouldBlock) => {
                    if std::time::Instant::now() >= deadline {
                        return Err(StorageError::Lock(format!(
                            "{}: timed out waiting for exclusive lock after 5s",
                            lock_path.display()
                        )));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(fs4::TryLockError::Error(e)) => {
                    return Err(StorageError::Lock(format!("{}: {e}", lock_path.display())));
                }
            }
        }
        Ok(Self { file })
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = fs4::FileExt::unlock(&self.file);
    }
}

/// Atomically writes `bytes` to `target_path` by writing to a temp file in the same directory,
/// syncing to disk, and persisting via rename.
pub fn atomic_write(target_path: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    let parent = target_path.parent().ok_or_else(|| {
        StorageError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "target path has no parent",
        ))
    })?;
    std::fs::create_dir_all(parent)?;
    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(target_path)
        .map_err(|e| StorageError::Io(e.error))?;
    if let Ok(dir) = File::open(parent) {
        let _ = dir.sync_all();
    }
    Ok(())
}

use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error(transparent)]
    Core(#[from] brain_core::CoreError),

    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("lock error: {0}")]
    Lock(String),

    #[error("backup verification failed: {0}")]
    BackupVerification(String),

    #[error("restore requires explicit confirmation")]
    RestoreNotConfirmed,

    #[error("semantic retrieval unavailable: {0}")]
    SemanticUnavailable(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("path traversal rejected: {0}")]
    PathTraversal(String),

    #[error("symlink escape rejected: {0}")]
    SymlinkEscape(String),

    #[error("operation blocked in read-only mode: {0}")]
    ReadOnlyViolation(String),

    #[error("revision conflict on {path}: expected {expected}, found {actual}")]
    RevisionConflict {
        path: String,
        expected: u64,
        actual: u64,
    },

    #[error("external modification conflict on {path}: expected hash {expected}, found {actual}")]
    ExternalConflict {
        path: String,
        expected: String,
        actual: String,
    },

    #[error("malformed frontmatter in {path}: {reason}")]
    MalformedFrontmatter { path: String, reason: String },

    #[error("file exceeds max size ({size} > {max} bytes): {path}")]
    FileTooLarge { path: String, size: u64, max: u64 },

    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

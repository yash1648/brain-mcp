use rusqlite::Connection;

use crate::error::StorageError;

pub const CURRENT_SCHEMA_VERSION: i64 = 3;

const MIGRATION_V1: &str = r#"
CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY,
    applied_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS notes (
    path TEXT PRIMARY KEY,
    id TEXT NOT NULL,
    title TEXT NOT NULL,
    memory_type TEXT NOT NULL,
    scope TEXT NOT NULL,
    project_id TEXT,
    verification_status TEXT NOT NULL,
    confidence TEXT NOT NULL,
    revision INTEGER NOT NULL,
    blake3_hash TEXT NOT NULL,
    mtime_ns INTEGER NOT NULL,
    size_bytes INTEGER NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0,
    has_frontmatter INTEGER NOT NULL DEFAULT 0,
    plain_text TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_notes_id ON notes(id);
CREATE INDEX IF NOT EXISTS idx_notes_project ON notes(project_id);
CREATE INDEX IF NOT EXISTS idx_notes_type ON notes(memory_type);
CREATE INDEX IF NOT EXISTS idx_notes_status ON notes(verification_status);
CREATE INDEX IF NOT EXISTS idx_notes_updated ON notes(updated_at DESC);

CREATE TABLE IF NOT EXISTS note_tags (
    path TEXT NOT NULL,
    tag TEXT NOT NULL,
    PRIMARY KEY (path, tag),
    FOREIGN KEY (path) REFERENCES notes(path) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_note_tags_tag ON note_tags(tag);

CREATE TABLE IF NOT EXISTS note_links (
    path TEXT NOT NULL,
    target TEXT NOT NULL,
    PRIMARY KEY (path, target),
    FOREIGN KEY (path) REFERENCES notes(path) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS note_aliases (
    path TEXT NOT NULL,
    alias TEXT NOT NULL,
    PRIMARY KEY (path, alias),
    FOREIGN KEY (path) REFERENCES notes(path) ON DELETE CASCADE
);

CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(
    path UNINDEXED,
    title,
    plain_text,
    tags,
    aliases,
    tokenize='unicode61'
);
"#;

pub fn configure_connection(conn: &Connection) -> Result<(), StorageError> {
    conn.busy_timeout(std::time::Duration::from_millis(5000))?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;",
    )?;
    Ok(())
}

pub fn current_version(conn: &Connection) -> Result<i64, StorageError> {
    let has_table: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='schema_migrations')",
        [],
        |r| r.get(0),
    )?;
    if !has_table {
        return Ok(0);
    }
    let v: i64 = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |r| r.get(0),
    )?;
    Ok(v)
}

const MIGRATION_V2: &str = r#"
CREATE TABLE IF NOT EXISTS note_chunks (
    chunk_id TEXT PRIMARY KEY,
    path TEXT NOT NULL,
    parent_id TEXT NOT NULL,
    chunk_index INTEGER NOT NULL,
    heading_path TEXT NOT NULL,
    start_line INTEGER NOT NULL,
    end_line INTEGER NOT NULL,
    content_hash TEXT NOT NULL,
    content TEXT NOT NULL,
    project_id TEXT,
    memory_type TEXT NOT NULL,
    verification_status TEXT NOT NULL,
    token_estimate INTEGER NOT NULL,
    FOREIGN KEY (path) REFERENCES notes(path) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_chunks_path ON note_chunks(path);
CREATE INDEX IF NOT EXISTS idx_chunks_hash ON note_chunks(content_hash);

CREATE TABLE IF NOT EXISTS relationships (
    source_path TEXT NOT NULL,
    target TEXT NOT NULL,
    rel_type TEXT NOT NULL,
    origin TEXT NOT NULL,
    weight REAL NOT NULL,
    PRIMARY KEY (source_path, target, rel_type, origin),
    FOREIGN KEY (source_path) REFERENCES notes(path) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_rel_target ON relationships(target);
CREATE INDEX IF NOT EXISTS idx_rel_type ON relationships(rel_type);

CREATE TABLE IF NOT EXISTS chunk_embeddings (
    chunk_id TEXT NOT NULL,
    model_id TEXT NOT NULL,
    model_revision TEXT NOT NULL,
    dim INTEGER NOT NULL,
    content_hash TEXT NOT NULL,
    vector_blob BLOB NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (chunk_id, model_id),
    FOREIGN KEY (chunk_id) REFERENCES note_chunks(chunk_id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_emb_model ON chunk_embeddings(model_id);

CREATE TABLE IF NOT EXISTS embedding_models (
    model_id TEXT PRIMARY KEY,
    model_revision TEXT NOT NULL,
    dim INTEGER NOT NULL,
    blake3_manifest TEXT NOT NULL,
    local_path TEXT NOT NULL,
    verified_at TEXT NOT NULL
);
"#;

const MIGRATION_V3: &str = r#"
CREATE TABLE IF NOT EXISTS skills (
    skill_id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT NOT NULL,
    category TEXT NOT NULL,
    tags_json TEXT NOT NULL,
    version TEXT NOT NULL,
    source_path TEXT NOT NULL UNIQUE,
    content_hash TEXT NOT NULL,
    origin_harness TEXT NOT NULL,
    kind TEXT NOT NULL,
    trust TEXT NOT NULL,
    estimated_tokens INTEGER NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    record_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_skills_name ON skills(name);
CREATE INDEX IF NOT EXISTS idx_skills_harness ON skills(origin_harness);

CREATE VIRTUAL TABLE IF NOT EXISTS skills_fts USING fts5(
    skill_id UNINDEXED,
    name,
    description,
    tags,
    origin_harness,
    tokenize='porter unicode61'
);

CREATE TABLE IF NOT EXISTS skill_edges (
    from_skill TEXT NOT NULL,
    to_skill TEXT NOT NULL,
    kind TEXT NOT NULL,
    PRIMARY KEY (from_skill, to_skill, kind)
);

CREATE TABLE IF NOT EXISTS skill_usage (
    skill_id TEXT NOT NULL,
    harness TEXT NOT NULL,
    project_id TEXT,
    outcome TEXT NOT NULL,
    recorded_at TEXT NOT NULL
);
"#;

pub fn migrate(conn: &Connection, dry_run: bool) -> Result<Vec<i64>, StorageError> {
    let cur = current_version(conn)?;
    let mut pending = Vec::new();
    if cur < 1 {
        pending.push(1);
        if !dry_run {
            conn.execute_batch(MIGRATION_V1)?;
            conn.execute(
                "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                rusqlite::params![1i64, chrono::Utc::now().to_rfc3339()],
            )?;
        }
    }
    if cur < 2 {
        pending.push(2);
        if !dry_run {
            conn.execute_batch(MIGRATION_V2)?;
            conn.execute(
                "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                rusqlite::params![2i64, chrono::Utc::now().to_rfc3339()],
            )?;
        }
    }
    if cur < 3 {
        pending.push(3);
        if !dry_run {
            conn.execute_batch(MIGRATION_V3)?;
            conn.execute(
                "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                rusqlite::params![3i64, chrono::Utc::now().to_rfc3339()],
            )?;
        }
    }
    Ok(pending)
}

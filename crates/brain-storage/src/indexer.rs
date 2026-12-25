use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::UNIX_EPOCH;

use rusqlite::{Connection, Transaction};
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use brain_core::chunker::{ChunkConfig, chunk_note};
use brain_core::graph::extract_relationships;
use brain_core::markdown::{ParsedNote, parse_note};
use brain_core::security::{DEFAULT_MAX_FILE_BYTES, is_excluded_path};

use crate::error::StorageError;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct IndexStats {
    pub scanned: usize,
    pub indexed: usize,
    pub skipped_unchanged: usize,
    pub removed: usize,
    pub excluded: usize,
    pub chunks_written: usize,
    pub edges_written: usize,
    pub errors: Vec<String>,
}

pub fn sync_index(
    conn: &mut Connection,
    vault_root: &Path,
    extra_exclusions: &[String],
    rebuild: bool,
) -> Result<IndexStats, StorageError> {
    let mut stats = IndexStats::default();
    let canonical_root = std::fs::canonicalize(vault_root)?;

    let existing_hashes: HashMap<String, String> = if rebuild {
        HashMap::new()
    } else {
        let mut stmt = conn.prepare("SELECT path, blake3_hash FROM notes")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut map = HashMap::new();
        for row in rows {
            let (p, h) = row?;
            map.insert(p, h);
        }
        map
    };

    let mut seen_paths: HashSet<String> = HashSet::new();
    let mut to_upsert: Vec<(String, String, i64, u64, ParsedNote)> = Vec::new();

    for entry in WalkDir::new(&canonical_root).follow_links(false) {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                stats.errors.push(e.to_string());
                continue;
            }
        };
        if entry.path_is_symlink() || !entry.file_type().is_file() {
            continue;
        }
        let abs_path = entry.path();
        let rel = match abs_path.strip_prefix(&canonical_root) {
            Ok(r) => r,
            Err(_) => continue,
        };
        if is_excluded_path(rel, extra_exclusions) {
            stats.excluded += 1;
            continue;
        }
        if rel.extension().and_then(|s| s.to_str()) != Some("md") {
            continue;
        }

        let rel_str = rel.to_string_lossy().replace('\\', "/");
        stats.scanned += 1;

        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(e) => {
                stats.errors.push(format!("{rel_str}: {e}"));
                continue;
            }
        };
        if meta.len() > DEFAULT_MAX_FILE_BYTES {
            stats.errors.push(format!(
                "{rel_str}: exceeds max file size ({} bytes)",
                meta.len()
            ));
            continue;
        }

        let bytes = match std::fs::read(abs_path) {
            Ok(b) => b,
            Err(e) => {
                stats.errors.push(format!("{rel_str}: {e}"));
                continue;
            }
        };
        let hash = blake3::hash(&bytes).to_hex().to_string();
        seen_paths.insert(rel_str.clone());

        if !rebuild && existing_hashes.get(&rel_str) == Some(&hash) {
            stats.skipped_unchanged += 1;
            continue;
        }

        let text = String::from_utf8_lossy(&bytes);
        let parsed = match parse_note(&rel_str, &text) {
            Ok(p) => p,
            Err(e) => {
                stats.errors.push(format!("{rel_str}: {e}"));
                continue;
            }
        };

        let mtime_ns = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos() as i64)
            .unwrap_or(0);

        to_upsert.push((rel_str, hash, mtime_ns, meta.len(), parsed));
    }

    let tx = conn.transaction()?;
    if rebuild {
        tx.execute_batch(
            "DELETE FROM notes_fts;
             DELETE FROM note_tags;
             DELETE FROM note_links;
             DELETE FROM note_aliases;
             DELETE FROM note_chunks;
             DELETE FROM relationships;
             DELETE FROM notes;",
        )?;
    }

    for (rel_str, hash, mtime_ns, size_bytes, parsed) in to_upsert {
        let is_new = rebuild || !existing_hashes.contains_key(&rel_str);
        let (c_cnt, e_cnt) =
            upsert_note_opts(&tx, &rel_str, &hash, mtime_ns, size_bytes, &parsed, is_new)?;
        stats.indexed += 1;
        stats.chunks_written += c_cnt;
        stats.edges_written += e_cnt;
    }

    if !rebuild {
        for old_path in existing_hashes.keys() {
            if !seen_paths.contains(old_path) {
                delete_note(&tx, old_path)?;
                stats.removed += 1;
            }
        }
    }

    tx.commit()?;
    Ok(stats)
}

pub fn upsert_note(
    tx: &Transaction<'_>,
    rel_path: &str,
    blake3_hash: &str,
    mtime_ns: i64,
    size_bytes: u64,
    parsed: &ParsedNote,
) -> Result<(usize, usize), StorageError> {
    upsert_note_opts(
        tx,
        rel_path,
        blake3_hash,
        mtime_ns,
        size_bytes,
        parsed,
        false,
    )
}

pub fn upsert_note_opts(
    tx: &Transaction<'_>,
    rel_path: &str,
    blake3_hash: &str,
    mtime_ns: i64,
    size_bytes: u64,
    parsed: &ParsedNote,
    skip_deletes: bool,
) -> Result<(usize, usize), StorageError> {
    let r = &parsed.record;
    {
        let mut stmt = tx.prepare_cached(
            "INSERT INTO notes (
                path, id, title, memory_type, scope, project_id, verification_status,
                confidence, revision, blake3_hash, mtime_ns, size_bytes, created_at,
                updated_at, archived, has_frontmatter, plain_text
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
             ON CONFLICT(path) DO UPDATE SET
                id=excluded.id,
                title=excluded.title,
                memory_type=excluded.memory_type,
                scope=excluded.scope,
                project_id=excluded.project_id,
                verification_status=excluded.verification_status,
                confidence=excluded.confidence,
                revision=excluded.revision,
                blake3_hash=excluded.blake3_hash,
                mtime_ns=excluded.mtime_ns,
                size_bytes=excluded.size_bytes,
                created_at=excluded.created_at,
                updated_at=excluded.updated_at,
                archived=excluded.archived,
                has_frontmatter=excluded.has_frontmatter,
                plain_text=excluded.plain_text",
        )?;
        stmt.execute(rusqlite::params![
            rel_path,
            r.id,
            r.title,
            r.memory_type.as_str(),
            r.scope.as_str(),
            r.project_id,
            r.verification_status.as_str(),
            r.confidence.as_str(),
            r.revision as i64,
            blake3_hash,
            mtime_ns,
            size_bytes as i64,
            r.created_at.to_rfc3339(),
            r.updated_at.to_rfc3339(),
            i64::from(r.archived),
            i64::from(parsed.has_frontmatter),
            parsed.plain_text,
        ])?;
    }

    {
        if !skip_deletes {
            tx.prepare_cached("DELETE FROM note_tags WHERE path = ?1")?
                .execute([rel_path])?;
        }
        let mut ins_tag =
            tx.prepare_cached("INSERT OR IGNORE INTO note_tags (path, tag) VALUES (?1, ?2)")?;
        for tag in &r.tags {
            ins_tag.execute(rusqlite::params![rel_path, tag])?;
        }
    }

    {
        if !skip_deletes {
            tx.prepare_cached("DELETE FROM note_links WHERE path = ?1")?
                .execute([rel_path])?;
        }
        let mut ins_link =
            tx.prepare_cached("INSERT OR IGNORE INTO note_links (path, target) VALUES (?1, ?2)")?;
        for link in &parsed.wikilinks {
            ins_link.execute(rusqlite::params![rel_path, link])?;
        }
    }

    {
        if !skip_deletes {
            tx.prepare_cached("DELETE FROM note_aliases WHERE path = ?1")?
                .execute([rel_path])?;
        }
        let mut ins_alias =
            tx.prepare_cached("INSERT OR IGNORE INTO note_aliases (path, alias) VALUES (?1, ?2)")?;
        for alias in &parsed.aliases {
            ins_alias.execute(rusqlite::params![rel_path, alias])?;
        }
    }

    {
        if !skip_deletes {
            tx.prepare_cached("DELETE FROM notes_fts WHERE path = ?1")?
                .execute([rel_path])?;
        }
        let tags_joined = r.tags.join(" ");
        let aliases_joined = parsed.aliases.join(" ");
        tx.prepare_cached(
            "INSERT INTO notes_fts (path, title, plain_text, tags, aliases) VALUES (?1, ?2, ?3, ?4, ?5)",
        )?
        .execute(rusqlite::params![
            rel_path,
            r.title,
            parsed.plain_text,
            tags_joined,
            aliases_joined
        ])?;
    }

    let chunks = chunk_note(rel_path, parsed, ChunkConfig::default());
    let chunk_count = chunks.len();
    {
        if !skip_deletes {
            tx.prepare_cached("DELETE FROM note_chunks WHERE path = ?1")?
                .execute([rel_path])?;
        }
        let mut ins_chunk = tx.prepare_cached(
            "INSERT INTO note_chunks (
                chunk_id, path, parent_id, chunk_index, heading_path, start_line,
                end_line, content_hash, content, project_id, memory_type,
                verification_status, token_estimate
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        )?;
        for c in chunks {
            ins_chunk.execute(rusqlite::params![
                c.chunk_id,
                c.rel_path,
                c.parent_id,
                c.chunk_index as i64,
                c.heading_path,
                c.start_line as i64,
                c.end_line as i64,
                c.content_hash,
                c.content,
                c.project_id,
                c.memory_type.as_str(),
                c.verification_status.as_str(),
                c.token_estimate as i64,
            ])?;
        }
    }

    let edges = extract_relationships(rel_path, parsed);
    let edge_count = edges.len();
    {
        if !skip_deletes {
            tx.prepare_cached("DELETE FROM relationships WHERE source_path = ?1")?
                .execute([rel_path])?;
        }
        let mut ins_rel = tx.prepare_cached(
            "INSERT OR IGNORE INTO relationships (source_path, target, rel_type, origin, weight)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )?;
        for e in edges {
            ins_rel.execute(rusqlite::params![
                e.source_path,
                e.target,
                e.rel_type.as_str(),
                e.origin.as_str(),
                e.weight,
            ])?;
        }
    }

    Ok((chunk_count, edge_count))
}

pub fn delete_note(tx: &Transaction<'_>, rel_path: &str) -> Result<(), StorageError> {
    tx.prepare_cached("DELETE FROM notes_fts WHERE path = ?1")?
        .execute([rel_path])?;
    tx.prepare_cached("DELETE FROM notes WHERE path = ?1")?
        .execute([rel_path])?;
    Ok(())
}

use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::error::StorageError;

pub const DEFAULT_MODEL_ID: &str = "Xenova/bge-small-en-v1.5-int8";
pub const DEFAULT_MODEL_SLUG: &str = "bge-small-en-v1.5-int8";
pub const DEFAULT_MODEL_DIM: usize = 384;
pub const BGE_QUERY_PREFIX: &str = "Represent this sentence for searching relevant passages: ";
pub const MAX_VECTOR_DIM: usize = 4096;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelManifest {
    pub model_id: String,
    pub model_revision: String,
    pub dim: usize,
    pub files: Vec<ModelFileChecksum>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelFileChecksum {
    pub name: String,
    pub blake3: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmbeddingStatus {
    pub semantic_feature_compiled: bool,
    pub model_id: String,
    pub model_installed: bool,
    pub model_verified: bool,
    pub model_dir: String,
    pub total_chunks: usize,
    pub embedded_chunks: usize,
    pub stale_chunks: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmbeddingIndexStats {
    pub total_chunks: usize,
    pub embedded: usize,
    pub skipped_cached: usize,
    pub deleted_stale: usize,
    pub model_id: String,
    pub model_revision: String,
}

#[derive(Debug, Clone)]
pub struct SemanticHit {
    pub chunk_id: String,
    pub path: String,
    pub parent_id: String,
    pub title: String,
    pub heading_path: String,
    pub start_line: usize,
    pub end_line: usize,
    pub memory_type: String,
    pub scope: String,
    pub project_id: Option<String>,
    pub verification_status: String,
    pub snippet: String,
    pub cosine_score: f64,
}

pub fn semantic_compiled() -> bool {
    cfg!(feature = "semantic")
}

pub fn model_dir(models_root: &Path) -> PathBuf {
    models_root.join(DEFAULT_MODEL_SLUG)
}

pub fn verify_model_dir(dir: &Path) -> Result<ModelManifest, StorageError> {
    let manifest_path = dir.join("manifest.json");
    if !manifest_path.exists() {
        return Err(StorageError::BackupVerification(format!(
            "model manifest not found at {}",
            manifest_path.display()
        )));
    }
    let bytes = std::fs::read(&manifest_path)?;
    let manifest: ModelManifest = serde_json::from_slice(&bytes)?;
    if manifest.dim == 0 || manifest.dim > MAX_VECTOR_DIM {
        return Err(StorageError::BackupVerification(format!(
            "invalid model dimension: {}",
            manifest.dim
        )));
    }
    for f in &manifest.files {
        let p = dir.join(&f.name);
        if !p.exists() {
            return Err(StorageError::BackupVerification(format!(
                "missing model artifact: {}",
                f.name
            )));
        }
        let data = std::fs::read(&p)?;
        let actual = blake3::hash(&data).to_hex().to_string();
        if actual != f.blake3 {
            return Err(StorageError::BackupVerification(format!(
                "model checksum mismatch for {}: expected {}, found {}",
                f.name, f.blake3, actual
            )));
        }
    }
    Ok(manifest)
}

pub fn encode_f32_blob(vec: &[f32]) -> Result<Vec<u8>, StorageError> {
    if vec.is_empty() || vec.len() > MAX_VECTOR_DIM {
        return Err(StorageError::BackupVerification(format!(
            "invalid embedding dimension {}",
            vec.len()
        )));
    }
    let mut out = Vec::with_capacity(vec.len() * 4);
    for &v in vec {
        if !v.is_finite() {
            return Err(StorageError::BackupVerification(
                "non-finite float in embedding vector".into(),
            ));
        }
        out.extend_from_slice(&v.to_le_bytes());
    }
    Ok(out)
}

pub fn decode_f32_blob(blob: &[u8], expected_dim: usize) -> Result<Vec<f32>, StorageError> {
    if expected_dim == 0 || expected_dim > MAX_VECTOR_DIM || blob.len() != expected_dim * 4 {
        return Err(StorageError::BackupVerification(format!(
            "embedding blob size mismatch: len={} expected_dim={}",
            blob.len(),
            expected_dim
        )));
    }
    let mut out = Vec::with_capacity(expected_dim);
    for &chunk in blob.as_chunks::<4>().0 {
        let v = f32::from_le_bytes(chunk);
        if !v.is_finite() {
            return Err(StorageError::BackupVerification(
                "corrupt non-finite float in stored embedding".into(),
            ));
        }
        out.push(v);
    }
    Ok(out)
}

pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f64 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let mut dot = 0.0f64;
    let mut na = 0.0f64;
    let mut nb = 0.0f64;
    for (&x, &y) in a.iter().zip(b.iter()) {
        let xf = x as f64;
        let yf = y as f64;
        dot += xf * yf;
        na += xf * xf;
        nb += yf * yf;
    }
    if na <= 0.0 || nb <= 0.0 {
        return 0.0;
    }
    let sim = dot / (na.sqrt() * nb.sqrt());
    if sim.is_finite() { sim } else { 0.0 }
}

pub fn embedding_status(
    conn: &Connection,
    models_root: &Path,
) -> Result<EmbeddingStatus, StorageError> {
    let mdir = model_dir(models_root);
    let model_installed = mdir.join("manifest.json").exists();
    let model_verified = if model_installed {
        verify_model_dir(&mdir).is_ok()
    } else {
        false
    };
    let total_chunks: i64 = conn
        .query_row("SELECT COUNT(*) FROM note_chunks", [], |r| r.get(0))
        .unwrap_or(0);
    let embedded_chunks: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM chunk_embeddings WHERE model_id = ?1",
            [DEFAULT_MODEL_ID],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let stale_chunks: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM note_chunks c
             LEFT JOIN chunk_embeddings e ON e.chunk_id = c.chunk_id AND e.model_id = ?1
             WHERE e.chunk_id IS NULL OR e.content_hash != c.content_hash",
            [DEFAULT_MODEL_ID],
            |r| r.get(0),
        )
        .unwrap_or(total_chunks);

    Ok(EmbeddingStatus {
        semantic_feature_compiled: semantic_compiled(),
        model_id: DEFAULT_MODEL_ID.to_string(),
        model_installed,
        model_verified,
        model_dir: mdir.to_string_lossy().to_string(),
        total_chunks: total_chunks as usize,
        embedded_chunks: embedded_chunks as usize,
        stale_chunks: stale_chunks as usize,
    })
}

pub const MIN_SEMANTIC_COSINE_BOW: f64 = 0.25;
pub const MIN_SEMANTIC_COSINE_BGE: f64 = 0.65;

pub fn min_cosine_for_model(model_id: &str) -> f64 {
    if model_id == DEFAULT_MODEL_ID || model_id.contains("bge-small-en-v1.5") {
        if let Ok(v) = std::env::var("BRAIN_BGE_MIN_COSINE")
            && let Ok(parsed) = v.parse::<f64>()
        {
            return parsed;
        }
        MIN_SEMANTIC_COSINE_BGE
    } else {
        MIN_SEMANTIC_COSINE_BOW
    }
}

/// Exact cosine-similarity search over stored chunk embeddings with calibrated relevance gating.
/// Visibility and metadata filters are applied before scoring limits and ranking.
pub fn search_vectors(
    conn: &Connection,
    query_vec: &[f32],
    model_id: &str,
    q: &crate::search::SearchQuery,
) -> Result<Vec<SemanticHit>, StorageError> {
    let limit = q.limit.clamp(1, crate::search::MAX_SEARCH_LIMIT);
    let min_cos = min_cosine_for_model(model_id);
    let q_norm_sq: f64 = query_vec.iter().map(|&x| (x as f64) * (x as f64)).sum();
    if !q_norm_sq.is_finite() || q_norm_sq < 1e-6 {
        return Ok(Vec::new());
    }
    let mut sql = String::from(
        "SELECT e.chunk_id, e.dim, e.vector_blob,
                c.path, c.parent_id, n.title, c.heading_path,
                c.start_line, c.end_line, n.memory_type, n.scope,
                n.project_id, n.verification_status, c.content
         FROM chunk_embeddings e
         JOIN note_chunks c ON c.chunk_id = e.chunk_id
         JOIN notes n ON n.path = c.path
         WHERE e.model_id = ?1 AND n.archived = 0",
    );
    let mut params: Vec<rusqlite::types::Value> = vec![model_id.to_string().into()];
    let mut idx = 2usize;
    if let Some(pid) = &q.project_id {
        if q.include_global {
            sql.push_str(&format!(
                " AND (n.project_id = ?{idx} OR (n.project_id IS NULL AND LOWER(n.scope) = 'global'))"
            ));
        } else {
            sql.push_str(&format!(" AND n.project_id = ?{idx}"));
        }
        params.push(pid.clone().into());
        idx += 1;
    }
    if let Some(mt) = &q.memory_type {
        sql.push_str(&format!(" AND n.memory_type = ?{idx}"));
        params.push(mt.to_ascii_lowercase().into());
        idx += 1;
    }
    if let Some(vs) = &q.verification_status {
        sql.push_str(&format!(" AND n.verification_status = ?{idx}"));
        params.push(vs.to_ascii_lowercase().into());
        idx += 1;
    }
    if let Some(after) = &q.after {
        sql.push_str(&format!(" AND n.updated_at >= ?{idx}"));
        params.push(after.clone().into());
        idx += 1;
    }
    if let Some(before) = &q.before {
        sql.push_str(&format!(" AND n.updated_at <= ?{idx}"));
        params.push(before.clone().into());
        idx += 1;
    }
    if let Some(tag) = &q.tag {
        let clean_tag = tag.trim_start_matches('#').to_ascii_lowercase();
        sql.push_str(&format!(
            " AND EXISTS (SELECT 1 FROM note_tags t WHERE t.path = n.path AND t.tag = ?{idx})"
        ));
        params.push(clean_tag.into());
        idx += 1;
    }
    let _ = idx;
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(params), |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, Vec<u8>>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, String>(6)?,
            r.get::<_, i64>(7)?,
            r.get::<_, i64>(8)?,
            r.get::<_, String>(9)?,
            r.get::<_, String>(10)?,
            r.get::<_, Option<String>>(11)?,
            r.get::<_, String>(12)?,
            r.get::<_, String>(13)?,
        ))
    })?;

    let mut scored = Vec::new();
    for row in rows {
        let (
            chunk_id,
            dim,
            blob,
            path,
            parent_id,
            title,
            heading_path,
            start_line,
            end_line,
            memory_type,
            scope,
            project_id,
            verification_status,
            content,
        ) = row?;

        if dim as usize != query_vec.len() {
            continue;
        }
        let Ok(vec) = decode_f32_blob(&blob, dim as usize) else {
            continue;
        };
        let sim = cosine_similarity(query_vec, &vec);
        if sim < min_cos {
            continue;
        }
        let snippet: String = content.chars().take(240).collect();
        scored.push(SemanticHit {
            chunk_id,
            path,
            parent_id,
            title,
            heading_path,
            start_line: start_line as usize,
            end_line: end_line as usize,
            memory_type,
            scope,
            project_id,
            verification_status,
            snippet,
            cosine_score: sim,
        });
    }

    scored.sort_by(|a, b| {
        b.cosine_score
            .partial_cmp(&a.cosine_score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.path.cmp(&b.path))
            .then_with(|| a.chunk_id.cmp(&b.chunk_id))
    });
    scored.truncate(limit);
    Ok(scored)
}

#[cfg(feature = "semantic")]
pub mod onnx {
    use super::*;
    use fastembed::{
        InitOptionsUserDefined, TextEmbedding, TokenizerFiles, UserDefinedEmbeddingModel,
    };
    use std::sync::Mutex;

    pub struct LocalEmbedder {
        model: Mutex<TextEmbedding>,
        pub manifest: ModelManifest,
    }

    impl LocalEmbedder {
        pub fn load_offline(dir: &Path) -> Result<Self, StorageError> {
            let manifest = verify_model_dir(dir)?;
            let onnx_file = std::fs::read(dir.join("model.onnx"))?;
            let tokenizer_file = std::fs::read(dir.join("tokenizer.json"))?;
            let config_file = std::fs::read(dir.join("config.json"))?;
            let special_tokens_map_file = std::fs::read(dir.join("special_tokens_map.json"))?;
            let tokenizer_config_file = std::fs::read(dir.join("tokenizer_config.json"))?;

            let user_model = UserDefinedEmbeddingModel::new(
                onnx_file,
                TokenizerFiles {
                    tokenizer_file,
                    config_file,
                    special_tokens_map_file,
                    tokenizer_config_file,
                },
            );
            let model = TextEmbedding::try_new_from_user_defined(
                user_model,
                InitOptionsUserDefined::default(),
            )
            .map_err(|e| {
                StorageError::Lock(format!("failed to initialize local ONNX embedder: {e}"))
            })?;

            Ok(Self {
                model: Mutex::new(model),
                manifest,
            })
        }

        pub fn embed_query(&self, query: &str) -> Result<Vec<f32>, StorageError> {
            let prefixed = format!("{BGE_QUERY_PREFIX}{query}");
            let mut guard = self
                .model
                .lock()
                .map_err(|_| StorageError::Lock("embedder mutex poisoned".into()))?;
            let mut vecs = guard
                .embed(vec![prefixed], None)
                .map_err(|e| StorageError::Lock(format!("embedding failed: {e}")))?;
            vecs.pop()
                .ok_or_else(|| StorageError::Lock("empty embedding output".into()))
        }

        pub fn embed_documents(&self, docs: &[String]) -> Result<Vec<Vec<f32>>, StorageError> {
            if docs.is_empty() {
                return Ok(Vec::new());
            }
            let mut guard = self
                .model
                .lock()
                .map_err(|_| StorageError::Lock("embedder mutex poisoned".into()))?;
            guard
                .embed(docs, Some(8))
                .map_err(|e| StorageError::Lock(format!("batch embedding failed: {e}")))
        }
    }
}

/// Incrementally indexes chunk embeddings in bounded batches. Skips unchanged chunks,
/// removes stale/deleted chunk embeddings, and commits per batch for crash-safe resumption.
pub fn index_embeddings_with<F>(
    conn: &mut Connection,
    model_id: &str,
    model_revision: &str,
    expected_dim: usize,
    batch_size: usize,
    rebuild: bool,
    mut embed_fn: F,
) -> Result<EmbeddingIndexStats, StorageError>
where
    F: FnMut(&[String]) -> Result<Vec<Vec<f32>>, StorageError>,
{
    let batch_size = batch_size.clamp(1, 128);
    if rebuild {
        conn.execute(
            "DELETE FROM chunk_embeddings WHERE model_id = ?1",
            [model_id],
        )?;
    }

    let deleted_stale = conn.execute(
        "DELETE FROM chunk_embeddings
         WHERE model_id = ?1
           AND (model_revision != ?2 OR chunk_id NOT IN (SELECT chunk_id FROM note_chunks))",
        rusqlite::params![model_id, model_revision],
    )?;

    let mut pending: Vec<(String, String, String)> = Vec::new();
    let total_chunks: usize;
    {
        let mut stmt = conn.prepare(
            "SELECT c.chunk_id, c.content_hash, c.content, e.content_hash
             FROM note_chunks c
             LEFT JOIN chunk_embeddings e ON e.chunk_id = c.chunk_id AND e.model_id = ?1",
        )?;
        let rows = stmt.query_map([model_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })?;
        let mut total = 0usize;
        for row in rows {
            total += 1;
            let (cid, chash, content, ehash) = row?;
            if ehash.as_deref() != Some(chash.as_str()) {
                pending.push((cid, chash, content));
            }
        }
        total_chunks = total;
    }

    let skipped_cached = total_chunks.saturating_sub(pending.len());
    let mut embedded = 0usize;

    for batch in pending.chunks(batch_size) {
        let texts: Vec<String> = batch.iter().map(|(_, _, c)| c.clone()).collect();
        let vecs = embed_fn(&texts)?;
        if vecs.len() != batch.len() {
            return Err(StorageError::Lock(format!(
                "embedder returned {} vectors for {} inputs",
                vecs.len(),
                batch.len()
            )));
        }

        let tx = conn.transaction()?;
        {
            let mut ins = tx.prepare_cached(
                "INSERT INTO chunk_embeddings (
                    chunk_id, model_id, model_revision, dim, content_hash, vector_blob, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(chunk_id, model_id) DO UPDATE SET
                    model_revision=excluded.model_revision,
                    dim=excluded.dim,
                    content_hash=excluded.content_hash,
                    vector_blob=excluded.vector_blob,
                    updated_at=excluded.updated_at",
            )?;
            let now = chrono::Utc::now().to_rfc3339();
            for ((cid, chash, _), vec) in batch.iter().zip(vecs.iter()) {
                if vec.len() != expected_dim {
                    return Err(StorageError::BackupVerification(format!(
                        "embedding dimension mismatch: expected {}, got {}",
                        expected_dim,
                        vec.len()
                    )));
                }
                let blob = encode_f32_blob(vec)?;
                ins.execute(rusqlite::params![
                    cid,
                    model_id,
                    model_revision,
                    expected_dim as i64,
                    chash,
                    blob,
                    &now
                ])?;
                embedded += 1;
            }
        }
        tx.commit()?;
    }

    Ok(EmbeddingIndexStats {
        total_chunks,
        embedded,
        skipped_cached,
        deleted_stale,
        model_id: model_id.to_string(),
        model_revision: model_revision.to_string(),
    })
}

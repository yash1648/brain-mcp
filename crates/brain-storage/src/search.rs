use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::process::Command;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use brain_core::markdown::parse_note;
use brain_core::model::MemoryRecord;
use brain_core::security::is_excluded_path;

use crate::error::StorageError;

pub const MAX_SEARCH_LIMIT: usize = 50;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SearchQuery {
    pub query: String,
    pub project_id: Option<String>,
    pub memory_type: Option<String>,
    pub tag: Option<String>,
    pub after: Option<String>,
    pub before: Option<String>,
    pub verification_status: Option<String>,
    pub limit: usize,
    pub exact_phrase: bool,
    pub allow_rg_fallback: bool,
    #[serde(default)]
    pub include_global: bool,
}

/// Project visibility policy shared by every retrieval path.
///
/// Unscoped requests see all notes. Project-scoped requests see notes owned by
/// that project; callers assembling project context may additionally request
/// explicitly global (`scope = global`, unowned) notes.
pub fn visible_in_project(
    note_project_id: Option<&str>,
    note_scope: &str,
    project_id: Option<&str>,
    include_global: bool,
) -> bool {
    match project_id {
        None => true,
        Some(pid) => {
            note_project_id == Some(pid)
                || (include_global
                    && note_project_id.is_none()
                    && note_scope.eq_ignore_ascii_case("global"))
        }
    }
}

fn matches_filters(record: &MemoryRecord, q: &SearchQuery) -> bool {
    if record.archived {
        return false;
    }
    if !visible_in_project(
        record.project_id.as_deref(),
        record.scope.as_str(),
        q.project_id.as_deref(),
        q.include_global,
    ) {
        return false;
    }
    if let Some(mt) = &q.memory_type
        && !record.memory_type.as_str().eq_ignore_ascii_case(mt)
    {
        return false;
    }
    if let Some(vs) = &q.verification_status
        && !record.verification_status.as_str().eq_ignore_ascii_case(vs)
    {
        return false;
    }
    if let Some(after) = &q.after
        && record.updated_at.to_rfc3339() < *after
    {
        return false;
    }
    if let Some(before) = &q.before
        && record.updated_at.to_rfc3339() > *before
    {
        return false;
    }
    if let Some(tag) = &q.tag {
        let clean_tag = tag.trim_start_matches('#');
        if !record
            .tags
            .iter()
            .any(|t| t.eq_ignore_ascii_case(clean_tag))
        {
            return false;
        }
    }
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    pub path: String,
    pub id: String,
    pub title: String,
    pub memory_type: String,
    pub scope: String,
    pub project_id: Option<String>,
    pub verification_status: String,
    pub snippet: String,
    pub score: f64,
    pub source_backend: String,
}

/// Sanitizes arbitrary user queries into safe FTS5 match expressions so malformed
/// syntax (unmatched quotes, colons, operators) never errors.
pub fn sanitize_fts_query(raw: &str, exact_phrase: bool) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if exact_phrase {
        let escaped = trimmed.replace('"', "\"\"");
        return Some(format!("\"{escaped}\""));
    }
    let tokens: Vec<String> = trimmed
        .split_whitespace()
        .map(|tok| {
            let clean: String = tok
                .chars()
                .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-' || *c == '/')
                .collect();
            clean
        })
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{t}\""))
        .collect();

    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" "))
    }
}

pub fn search_fts(
    conn: &Connection,
    vault_root: &Path,
    extra_exclusions: &[String],
    q: &SearchQuery,
) -> Result<Vec<SearchHit>, StorageError> {
    let limit = q.limit.clamp(1, MAX_SEARCH_LIMIT);
    let mut hits = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();

    if let Some(fts_expr) = sanitize_fts_query(&q.query, q.exact_phrase) {
        let mut sql = String::from(
            "SELECT n.path, n.id, n.title, n.memory_type, n.scope, n.project_id,
                    n.verification_status,
                    snippet(notes_fts, 2, '[', ']', '...', 16) AS snip,
                    bm25(notes_fts, 2.0, 1.0, 1.5, 1.2) AS rank
             FROM notes_fts
             JOIN notes n ON n.path = notes_fts.path
             WHERE notes_fts MATCH ?1 AND n.archived = 0",
        );
        let mut params: Vec<rusqlite::types::Value> = vec![fts_expr.into()];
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
        sql.push_str(&format!(" ORDER BY rank ASC, n.path ASC LIMIT ?{idx}"));
        params.push((limit as i64).into());

        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(params), |r| {
            Ok(SearchHit {
                path: r.get(0)?,
                id: r.get(1)?,
                title: r.get(2)?,
                memory_type: r.get(3)?,
                scope: r.get(4)?,
                project_id: r.get(5)?,
                verification_status: r.get(6)?,
                snippet: r.get(7)?,
                score: -r.get::<_, f64>(8)?,
                source_backend: "sqlite_fts5".to_string(),
            })
        })?;

        for row in rows {
            let hit = row?;
            if seen_ids.insert(hit.id.clone()) {
                hits.push(hit);
            }
        }
    }

    if hits.is_empty() && q.allow_rg_fallback && !q.query.trim().is_empty() {
        hits = search_ripgrep_fallback(vault_root, extra_exclusions, q);
    }

    Ok(hits)
}

pub fn search_ripgrep_fallback(
    vault_root: &Path,
    extra_exclusions: &[String],
    q: &SearchQuery,
) -> Vec<SearchHit> {
    let limit = q.limit.clamp(1, MAX_SEARCH_LIMIT);
    if q.query.trim().is_empty() {
        return Vec::new();
    }
    let out = match Command::new("rg")
        .args([
            "-n",
            "-i",
            "-F",
            "--max-count",
            "2",
            "--glob",
            "*.md",
            &q.query,
        ])
        .arg(vault_root)
        .output()
    {
        Ok(o) => o,
        Err(_) => return Vec::new(),
    };
    if !out.status.success() && out.stdout.is_empty() {
        return Vec::new();
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut matches_by_path: BTreeMap<String, (usize, String)> = BTreeMap::new();

    for line in stdout.lines() {
        let mut parts = line.splitn(3, ':');
        let abs_str = match parts.next() {
            Some(s) => s,
            None => continue,
        };
        let line_no = parts
            .next()
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(usize::MAX);
        let snippet = parts.next().unwrap_or("").trim().to_string();

        let rel = match Path::new(abs_str).strip_prefix(vault_root) {
            Ok(r) => r,
            Err(_) => continue,
        };
        if is_excluded_path(rel, extra_exclusions) {
            continue;
        }
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        let replace = match matches_by_path.get(&rel_str) {
            Some((existing_line, _)) => line_no < *existing_line,
            None => true,
        };
        if replace {
            matches_by_path.insert(rel_str, (line_no, snippet));
        }
    }

    let mut hits = Vec::new();
    for (rel_str, (line_no, snippet)) in matches_by_path {
        let raw = match std::fs::read_to_string(vault_root.join(&rel_str)) {
            Ok(raw) => raw,
            Err(_) => continue,
        };
        let parsed = parse_note(&rel_str, &raw).ok();
        let record = parsed.as_ref().map(|p| &p.record);
        if q.project_id.is_some()
            || q.memory_type.is_some()
            || q.tag.is_some()
            || q.after.is_some()
            || q.before.is_some()
            || q.verification_status.is_some()
        {
            let Some(record) = record else {
                continue;
            };
            if !matches_filters(record, q) {
                continue;
            }
        }
        let id = record
            .map(|r| r.id.clone())
            .unwrap_or_else(|| format!("rg-{}", &blake3::hash(rel_str.as_bytes()).to_hex()[..16]));
        let title = record
            .map(|r| r.title.clone())
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| {
                Path::new(&rel_str)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&rel_str)
                    .to_string()
            });
        let (memory_type, scope, project_id, verification_status) = match record {
            Some(r) => (
                r.memory_type.as_str().to_string(),
                r.scope.as_str().to_string(),
                r.project_id.clone(),
                r.verification_status.as_str().to_string(),
            ),
            None => (
                "semantic".to_string(),
                "legacy".to_string(),
                None,
                "unverified".to_string(),
            ),
        };

        hits.push(SearchHit {
            path: rel_str,
            id,
            title,
            memory_type,
            scope,
            project_id,
            verification_status,
            snippet: format!(
                "L{}: {snippet}",
                if line_no == usize::MAX { 1 } else { line_no }
            ),
            score: 1.0,
            source_backend: "ripgrep_fallback".to_string(),
        });
        if hits.len() >= limit {
            break;
        }
    }
    hits
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdvancedSearchRequest {
    pub query: String,
    pub mode: brain_core::ranking::RetrievalMode,
    pub project_id: Option<String>,
    pub memory_type: Option<String>,
    pub tag: Option<String>,
    pub after: Option<String>,
    pub before: Option<String>,
    pub verification_status: Option<String>,
    pub limit: usize,
    pub explain: bool,
    pub allow_rg_fallback: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RankedHit {
    pub path: String,
    pub id: String,
    pub title: String,
    pub memory_type: String,
    pub scope: String,
    pub project_id: Option<String>,
    pub verification_status: String,
    pub snippet: String,
    pub score: f64,
    pub backends: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explanation: Option<brain_core::ranking::ScoreBreakdown>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdvancedSearchResponse {
    pub requested_mode: String,
    pub effective_mode: String,
    pub query_class: brain_core::ranking::QueryClass,
    pub semantic_used: bool,
    pub degraded_reason: Option<String>,
    pub hits: Vec<RankedHit>,
}

/// Hybrid retrieval combining exact/FTS5 lexical, optional semantic cosine search,
/// bounded 1-hop graph proximity, RRF fusion, and multi-signal ranking.
pub fn advanced_search(
    conn: &Connection,
    vault_root: &Path,
    extra_exclusions: &[String],
    req: &AdvancedSearchRequest,
    query_vec: Option<&[f32]>,
    model_id: &str,
) -> Result<AdvancedSearchResponse, StorageError> {
    use brain_core::model::{MemoryType, VerificationStatus};
    use brain_core::ranking::{
        RankingSignals, RetrievalMode, classify_query, compute_ranking_score, rrf_contribution,
    };
    use std::collections::HashMap;

    let semantic_available = query_vec.is_some();
    let (qclass, auto_mode) = classify_query(&req.query, semantic_available);
    let mut effective = match req.mode {
        RetrievalMode::Auto => auto_mode,
        other => other,
    };

    let mut degraded_reason = None;
    if effective == RetrievalMode::Semantic && !semantic_available {
        return Err(StorageError::SemanticUnavailable(
            "semantic retrieval requested but no verified local embedding model/index is active"
                .into(),
        ));
    }
    if effective == RetrievalMode::Hybrid && !semantic_available {
        effective = RetrievalMode::Lexical;
        degraded_reason =
            Some("semantic backend unavailable; degraded gracefully to lexical FTS5".into());
    }

    let limit = req.limit.clamp(1, MAX_SEARCH_LIMIT);
    let candidate_limit = (limit * 3).min(MAX_SEARCH_LIMIT);

    let fts_q = SearchQuery {
        query: req.query.clone(),
        project_id: req.project_id.clone(),
        memory_type: req.memory_type.clone(),
        tag: req.tag.clone(),
        after: req.after.clone(),
        before: req.before.clone(),
        verification_status: req.verification_status.clone(),
        limit: candidate_limit,
        exact_phrase: effective == RetrievalMode::Exact,
        allow_rg_fallback: req.allow_rg_fallback,
        include_global: false,
    };

    let mut lexical_hits = Vec::new();
    if matches!(
        effective,
        RetrievalMode::Exact | RetrievalMode::Lexical | RetrievalMode::Hybrid
    ) {
        lexical_hits = search_fts(conn, vault_root, extra_exclusions, &fts_q)?;
    }

    let mut semantic_hits = Vec::new();
    let mut semantic_used = false;
    if matches!(effective, RetrievalMode::Semantic | RetrievalMode::Hybrid)
        && let Some(qvec) = query_vec
    {
        semantic_hits = crate::semantic::search_vectors(conn, qvec, model_id, &fts_q)?;
        semantic_used = true;
    }

    #[derive(Default)]
    struct Acc {
        path: String,
        id: String,
        title: String,
        memory_type: String,
        scope: String,
        project_id: Option<String>,
        verification_status: String,
        snippet: String,
        rrf: f64,
        lex_rank: Option<usize>,
        sem_rank: Option<usize>,
        backends: Vec<String>,
    }

    let mut by_path: HashMap<String, Acc> = HashMap::new();
    const RRF_K: f64 = 60.0;

    for (idx, h) in lexical_hits.into_iter().enumerate() {
        let rank = idx + 1;
        let entry = by_path.entry(h.path.clone()).or_insert_with(|| Acc {
            path: h.path.clone(),
            id: h.id.clone(),
            title: h.title.clone(),
            memory_type: h.memory_type.clone(),
            scope: h.scope.clone(),
            project_id: h.project_id.clone(),
            verification_status: h.verification_status.clone(),
            snippet: h.snippet.clone(),
            ..Default::default()
        });
        entry.rrf += rrf_contribution(rank, RRF_K);
        entry.lex_rank = Some(rank);
        if !entry.backends.contains(&h.source_backend) {
            entry.backends.push(h.source_backend);
        }
    }

    for (idx, sh) in semantic_hits.into_iter().enumerate() {
        let rank = idx + 1;
        let entry = by_path.entry(sh.path.clone()).or_insert_with(|| Acc {
            path: sh.path.clone(),
            id: sh.parent_id.clone(),
            title: sh.title.clone(),
            memory_type: sh.memory_type.clone(),
            scope: sh.scope.clone(),
            project_id: sh.project_id.clone(),
            verification_status: sh.verification_status.clone(),
            snippet: format!(
                "{} (L{}-L{}): {}",
                sh.heading_path, sh.start_line, sh.end_line, sh.snippet
            ),
            ..Default::default()
        });
        entry.rrf += rrf_contribution(rank, RRF_K);
        entry.sem_rank = Some(rank);
        let b = "semantic_cosine".to_string();
        if !entry.backends.contains(&b) {
            entry.backends.push(b);
        }
    }

    // Only run 1-hop graph proximity when we already have relevant seed results.
    // Choose the seed deterministically from the best fused candidate (ties by path).
    let mut graph_neighbors_set: HashSet<String> = HashSet::new();
    let top_path = by_path
        .values()
        .min_by(|a, b| {
            b.rrf
                .partial_cmp(&a.rrf)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.path.cmp(&b.path))
        })
        .map(|a| a.path.clone());
    if let Some(top_path) = top_path
        && let Ok(edges) = crate::graph::graph_neighbors_scoped(
            conn,
            &top_path,
            1,
            15,
            None,
            req.project_id.as_deref(),
            false,
        )
    {
        for e in edges {
            if e.source_path != top_path {
                graph_neighbors_set.insert(e.source_path);
            }
            if e.target != top_path {
                graph_neighbors_set.insert(e.target);
            }
        }
    }

    let q_lower = req.query.trim().trim_matches('"').to_ascii_lowercase();
    let mut ranked: Vec<RankedHit> = by_path
        .into_values()
        .map(|a| {
            let mt = MemoryType::parse(&a.memory_type).unwrap_or(MemoryType::Semantic);
            let vs = VerificationStatus::parse(&a.verification_status)
                .unwrap_or(VerificationStatus::Unverified);
            let exact_match = !q_lower.is_empty()
                && (a.title.to_ascii_lowercase().contains(&q_lower)
                    || a.path.to_ascii_lowercase().contains(&q_lower));
            let project_match =
                req.project_id.is_some() && a.project_id.as_deref() == req.project_id.as_deref();
            let graph_proximity = if graph_neighbors_set.contains(&a.path) {
                1.0
            } else {
                0.0
            };

            let breakdown = compute_ranking_score(&RankingSignals {
                rrf_score: a.rrf,
                lexical_rank: a.lex_rank,
                semantic_rank: a.sem_rank,
                exact_match,
                project_match,
                verification_status: vs,
                memory_type: mt,
                age_days: 0.0,
                superseded: false,
                graph_proximity,
            });
            RankedHit {
                path: a.path,
                id: a.id,
                title: a.title,
                memory_type: a.memory_type,
                scope: a.scope,
                project_id: a.project_id,
                verification_status: a.verification_status,
                snippet: a.snippet,
                score: breakdown.final_score,
                backends: a.backends,
                explanation: if req.explain { Some(breakdown) } else { None },
            }
        })
        .collect();

    ranked.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.path.cmp(&b.path))
            .then_with(|| a.id.cmp(&b.id))
    });
    ranked.truncate(limit);

    Ok(AdvancedSearchResponse {
        requested_mode: req.mode.as_str().to_string(),
        effective_mode: effective.as_str().to_string(),
        query_class: qclass,
        semantic_used,
        degraded_reason,
        hits: ranked,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_malformed_fts_queries() {
        assert_eq!(
            sanitize_fts_query("foo AND (bar:baz* \"unclosed", false),
            Some("\"foo\" \"AND\" \"barbaz\" \"unclosed\"".to_string())
        );
        assert_eq!(
            sanitize_fts_query("exact \"phrase\"", true),
            Some("\"exact \"\"phrase\"\"\"".to_string())
        );
        assert_eq!(sanitize_fts_query("   ", false), None);
    }
}

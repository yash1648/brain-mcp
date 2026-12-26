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
    /// Relevant verbatim source passage (never a generated summary).
    #[serde(default)]
    pub passage: String,
    /// Heading/title locating the passage; `None` when the source has none.
    #[serde(default)]
    pub heading: Option<String>,
    #[serde(default)]
    pub passage_location: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    /// `None` distinguishes "not recorded" from a known verification date.
    #[serde(default)]
    pub last_verified_at: Option<String>,
    /// Replacement note path if superseded within the permitted project scope.
    #[serde(default)]
    pub superseded_by: Option<String>,
    /// Explicitly conflicting note paths within the permitted project scope.
    #[serde(default)]
    pub conflicts_with: Vec<String>,
    /// Deterministic freshness/trust state (`verified | unverified | due_for_review | superseded | conflicting`).
    #[serde(default)]
    pub freshness: Option<String>,
}

const STOPWORDS: &[&str] = &[
    "a", "an", "the", "and", "or", "but", "if", "then", "else", "of", "at", "by", "for", "in",
    "on", "to", "from", "with", "without", "into", "onto", "over", "under", "about", "between",
    "through", "is", "are", "was", "were", "be", "been", "being", "am", "do", "does", "did",
    "done", "have", "has", "had", "having", "can", "could", "will", "would", "shall", "should",
    "may", "might", "must", "it", "its", "this", "that", "these", "those", "there", "here", "what",
    "which", "who", "whom", "whose", "why", "how", "where", "when", "i", "you", "he", "she", "we",
    "they", "me", "him", "her", "us", "them", "my", "your", "his", "our", "their", "mine", "yours",
    "ours", "theirs", "just", "already", "also", "very", "too", "so", "as", "than", "now",
    "should", "cannot", "cant", "isn", "aren", "wasn", "weren",
];

pub fn is_stopword(token: &str) -> bool {
    STOPWORDS.contains(&token)
}

/// Minimal deterministic stemmer for query/document matching (no linguistic model).
pub fn stem_token(token: &str) -> String {
    let t = token.to_ascii_lowercase();
    if t.len() > 5 && t.ends_with("ing") {
        t[..t.len() - 3].to_string()
    } else if t.len() > 4 && t.ends_with("ies") {
        format!("{}y", &t[..t.len() - 3])
    } else if t.len() > 4
        && (t.ends_with("ed")
            || t.ends_with("ches")
            || t.ends_with("shes")
            || t.ends_with("sses")
            || t.ends_with("xes"))
    {
        t[..t.len() - 2].to_string()
    } else if t.len() > 3
        && t.ends_with('s')
        && !t.ends_with("ss")
        && !t.ends_with("us")
        && !t.ends_with("is")
    {
        t[..t.len() - 1].to_string()
    } else {
        t
    }
}

/// Splits a query into meaningful lexical tokens. Punctuation separates tokens
/// (so `libcublas.so.12`, `error[E0599]`, `notes.db` keep their constituent
/// identifiers instead of being glued together); underscores inside an
/// identifier are preserved. Filler/stopwords are dropped. This is used only
/// for non-exact lexical retrieval; exact-phrase mode keeps its semantics.
pub fn meaningful_query_terms(raw: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    let mut cur = String::new();
    let flush = |cur: &mut String, terms: &mut Vec<String>| {
        if cur.is_empty() {
            return;
        }
        let t = cur.to_ascii_lowercase();
        cur.clear();
        if is_stopword(&t) {
            return;
        }
        if t.len() < 2 && !t.chars().any(|c| c.is_ascii_digit()) {
            return;
        }
        if !terms.contains(&t) {
            terms.push(t);
        }
    };
    for c in raw.chars() {
        if c.is_alphanumeric() || c == '_' {
            cur.push(c);
        } else {
            flush(&mut cur, &mut terms);
        }
    }
    flush(&mut cur, &mut terms);
    terms
}

fn doc_token_set(text: &str) -> HashSet<String> {
    let mut set = HashSet::new();
    let mut cur = String::new();
    for c in text.chars() {
        if c.is_alphanumeric() || c == '_' {
            cur.push(c.to_ascii_lowercase());
        } else if !cur.is_empty() {
            set.insert(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        set.insert(cur);
    }
    set
}

/// Extracts a verbatim window of source text around the earliest query-term
/// hit (falls back to the start of the text). Whitespace is collapsed only.
pub fn extract_passage(text: &str, terms: &[String]) -> String {
    let lower = text.to_ascii_lowercase();
    let mut best: Option<usize> = None;
    for term in terms {
        for variant in [term.as_str(), stem_token(term).as_str()] {
            if let Some(pos) = lower.find(variant) {
                best = Some(best.map_or(pos, |b: usize| b.min(pos)));
            }
        }
    }
    let start_byte = match best {
        Some(p) => {
            let mut s = p.saturating_sub(100);
            while s > 0 && !text.is_char_boundary(s) {
                s -= 1;
            }
            s
        }
        None => 0,
    };
    let mut end_byte = (start_byte + 320).min(text.len());
    while end_byte < text.len() && !text.is_char_boundary(end_byte) {
        end_byte += 1;
    }
    text[start_byte..end_byte]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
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

fn filter_sql(q: &SearchQuery, start_idx: usize) -> (String, Vec<rusqlite::types::Value>, usize) {
    let mut sql = String::new();
    let mut params: Vec<rusqlite::types::Value> = Vec::new();
    let mut idx = start_idx;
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
    (sql, params, idx)
}

struct FtsCandidate {
    hit: SearchHit,
    /// title + plain_text + tags + aliases, for coverage computation only.
    doc_text: String,
}

/// Returns a verbatim passage from the source Markdown body (frontmatter excluded).
/// `None` means the source file could not be read; callers keep the indexed fallback.
fn verbatim_passage(vault_root: &Path, path: &str, terms: &[String]) -> Option<String> {
    let raw = std::fs::read_to_string(vault_root.join(path)).ok()?;
    let body = if let Some(rest) = raw.strip_prefix("---") {
        rest.split_once("---").map(|(_, b)| b).unwrap_or(&raw)
    } else {
        &raw
    };
    Some(extract_passage(body, terms))
}

fn run_fts_query(
    conn: &Connection,
    vault_root: &Path,
    q: &SearchQuery,
    fts_expr: &str,
    limit: usize,
    terms: &[String],
) -> Result<Vec<FtsCandidate>, StorageError> {
    let mut sql = String::from(
        "SELECT n.path, n.id, n.title, n.memory_type, n.scope, n.project_id,
                n.verification_status,
                snippet(notes_fts, 2, '[', ']', '...', 16) AS snip,
                bm25(notes_fts, 2.0, 1.0, 1.5, 1.2) AS rank,
                n.created_at, n.updated_at,
                notes_fts.plain_text, notes_fts.tags, notes_fts.aliases
         FROM notes_fts
         JOIN notes n ON n.path = notes_fts.path
         WHERE notes_fts MATCH ?1 AND n.archived = 0",
    );
    let mut params: Vec<rusqlite::types::Value> = vec![fts_expr.to_string().into()];
    let (frag, fparams, idx) = filter_sql(q, 2);
    sql.push_str(&frag);
    params.extend(fparams);
    sql.push_str(&format!(" ORDER BY rank ASC, n.path ASC LIMIT ?{idx}"));
    params.push((limit as i64).into());

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(params), |r| {
        let title: String = r.get(2)?;
        let plain: String = r.get(11)?;
        let tags: String = r.get(12)?;
        let aliases: String = r.get(13)?;
        let passage = extract_passage(&plain, terms);
        let heading = if title.trim().is_empty() {
            None
        } else {
            Some(title.clone())
        };
        Ok(FtsCandidate {
            hit: SearchHit {
                path: r.get(0)?,
                id: r.get(1)?,
                title: title.clone(),
                memory_type: r.get(3)?,
                scope: r.get(4)?,
                project_id: r.get(5)?,
                verification_status: r.get(6)?,
                snippet: r.get(7)?,
                score: -r.get::<_, f64>(8)?,
                source_backend: "sqlite_fts5".to_string(),
                passage,
                passage_location: heading.as_ref().map(|h| format!("title: {h}")),
                heading,
                created_at: r.get(9)?,
                updated_at: r.get(10)?,
                last_verified_at: None,
                superseded_by: None,
                conflicts_with: Vec::new(),
                freshness: None,
            },
            doc_text: format!("{title} {plain} {tags} {aliases}"),
        })
    })?;
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for row in rows {
        let mut c = row?;
        if seen.insert(c.hit.id.clone()) {
            if let Some(verbatim) = verbatim_passage(vault_root, &c.hit.path, terms) {
                c.hit.passage = verbatim.clone();
                c.hit.snippet = verbatim;
            }
            out.push(c);
        }
    }
    Ok(out)
}

fn visible_count(conn: &Connection, q: &SearchQuery) -> i64 {
    let (frag, params, _) = filter_sql(q, 1);
    let sql = format!("SELECT COUNT(*) FROM notes n WHERE n.archived = 0{frag}");
    conn.query_row(&sql, rusqlite::params_from_iter(params), |r| r.get(0))
        .unwrap_or(0)
}

fn term_df(conn: &Connection, q: &SearchQuery, term: &str) -> i64 {
    let expr = format!("\"{}\"", term.replace('"', "\"\""));
    let (frag, mut params, _) = filter_sql(q, 2);
    let mut p2: Vec<rusqlite::types::Value> = vec![expr.into()];
    p2.append(&mut params);
    let sql = format!(
        "SELECT COUNT(*) FROM notes_fts JOIN notes n ON n.path = notes_fts.path \
         WHERE notes_fts MATCH ?1 AND n.archived = 0{frag}"
    );
    conn.query_row(&sql, rusqlite::params_from_iter(p2), |r| r.get(0))
        .unwrap_or(0)
}

pub fn search_fts(
    conn: &Connection,
    vault_root: &Path,
    extra_exclusions: &[String],
    q: &SearchQuery,
) -> Result<Vec<SearchHit>, StorageError> {
    let limit = q.limit.clamp(1, MAX_SEARCH_LIMIT);
    let mut hits: Vec<SearchHit> = Vec::new();

    if q.exact_phrase {
        // Preserve exact-mode semantics exactly.
        if let Some(expr) = sanitize_fts_query(&q.query, true) {
            let terms = meaningful_query_terms(&q.query);
            hits = run_fts_query(conn, vault_root, q, &expr, limit, &terms)?
                .into_iter()
                .map(|c| c.hit)
                .collect();
        }
    } else {
        let terms = meaningful_query_terms(&q.query);
        if terms.is_empty() {
            if let Some(expr) = sanitize_fts_query(&q.query, false) {
                hits = run_fts_query(conn, vault_root, q, &expr, limit, &terms)?
                    .into_iter()
                    .map(|c| c.hit)
                    .collect();
            }
        } else {
            // Tier 1: high-precision AND of meaningful terms (BM25 order).
            let and_expr = terms
                .iter()
                .map(|t| format!("\"{}\"", t.replace('"', "\"\"")))
                .collect::<Vec<_>>()
                .join(" ");
            let mut combined: Vec<SearchHit> =
                run_fts_query(conn, vault_root, q, &and_expr, limit, &terms)?
                    .into_iter()
                    .map(|c| c.hit)
                    .collect();

            // Tier 2: weighted any-word (OR) relaxation, only when tier 1 is
            // insufficient. Candidates are gated by rarity-weighted meaningful
            // coverage and re-ranked by BM25 scaled by that coverage; there is
            // no universal absolute BM25 cutoff.
            if combined.len() < limit {
                let mut variants: Vec<String> = Vec::new();
                for t in &terms {
                    if !variants.contains(t) {
                        variants.push(t.clone());
                    }
                    let st = stem_token(t);
                    if st.len() >= 3 && !variants.contains(&st) {
                        variants.push(st);
                    }
                }
                let or_expr = variants
                    .iter()
                    .map(|t| format!("\"{}\"", t.replace('"', "\"\"")))
                    .collect::<Vec<_>>()
                    .join(" OR ");
                let or_candidates =
                    run_fts_query(conn, vault_root, q, &or_expr, MAX_SEARCH_LIMIT, &terms)?;
                if !or_candidates.is_empty() {
                    #[allow(clippy::too_many_lines)]
                    {
                        let total_docs = visible_count(conn, q).max(1) as f64;
                        let max_idf = (1.0 + total_docs).ln() + 1.0;
                        let mut idfs: Vec<f64> = Vec::new();
                        let mut dfs: Vec<i64> = Vec::new();
                        for t in &terms {
                            let mut df = term_df(conn, q, t);
                            let st = stem_token(t);
                            if st != *t {
                                df = df.max(term_df(conn, q, &st));
                            }
                            dfs.push(df);
                            let idf = if df <= 0 {
                                max_idf
                            } else {
                                (1.0 + (total_docs - df as f64 + 0.5) / (df as f64 + 0.5)).ln()
                                    + 1.0
                            };
                            idfs.push(idf);
                        }
                        let total_idf: f64 = idfs.iter().sum();
                        let phrase = terms.join(" ");
                        let q_lower = q.query.trim().to_ascii_lowercase();
                        let already: HashSet<String> =
                            combined.iter().map(|h| h.path.clone()).collect();
                        let mut relaxed: Vec<(f64, SearchHit)> = Vec::new();
                        for cand in or_candidates {
                            if already.contains(&cand.hit.path) {
                                continue;
                            }
                            let doc_tokens = doc_token_set(&cand.doc_text);
                            let doc_stems: HashSet<String> =
                                doc_tokens.iter().map(|t| stem_token(t)).collect();
                            let mut matched = 0usize;
                            let mut matched_idf = 0.0f64;
                            let mut identifier_hit = false;
                            for (i, t) in terms.iter().enumerate() {
                                let is_match =
                                    doc_tokens.contains(t) || doc_stems.contains(&stem_token(t));
                                if is_match {
                                    matched += 1;
                                    matched_idf += idfs[i];
                                    if t.contains('_') || t.chars().any(|c| c.is_ascii_digit()) {
                                        identifier_hit = true;
                                    }
                                }
                            }
                            if matched == 0 {
                                continue;
                            }
                            let coverage = if total_idf > 0.0 {
                                matched_idf / total_idf
                            } else {
                                0.0
                            };
                            let doc_joined = cand
                                .doc_text
                                .to_ascii_lowercase()
                                .split_whitespace()
                                .collect::<Vec<_>>()
                                .join(" ");
                            let phrase_hit = (!phrase.is_empty() && doc_joined.contains(&phrase))
                                || (!q_lower.is_empty()
                                    && cand.doc_text.to_ascii_lowercase().contains(&q_lower));
                            let majority_terms = matched * 2 >= terms.len();
                            let accept =
                                coverage >= 0.5 && (phrase_hit || identifier_hit || majority_terms);
                            if !accept {
                                continue;
                            }
                            let _ = &dfs;
                            let boost = if phrase_hit || identifier_hit {
                                1.5
                            } else {
                                1.0
                            };
                            let adj = cand.hit.score * (0.4 + 0.6 * coverage) * boost;
                            relaxed.push((adj, cand.hit));
                        }
                        relaxed.sort_by(|a, b| {
                            b.0.partial_cmp(&a.0)
                                .unwrap_or(std::cmp::Ordering::Equal)
                                .then_with(|| a.1.path.cmp(&b.1.path))
                                .then_with(|| a.1.id.cmp(&b.1.id))
                        });
                        for (_, mut h) in relaxed {
                            if combined.len() >= limit {
                                break;
                            }
                            h.score = h.score.max(0.0);
                            h.source_backend = "sqlite_fts5_relaxed".to_string();
                            combined.push(h);
                        }
                    }
                }
            }
            hits = combined;
        }
    }

    if hits.is_empty() && q.allow_rg_fallback && !q.query.trim().is_empty() {
        hits = search_ripgrep_fallback(vault_root, extra_exclusions, q);
    }

    for hit in &mut hits {
        enrich_hit_trust(
            Some(conn),
            vault_root,
            hit,
            q.project_id.as_deref(),
            q.include_global,
        );
    }

    Ok(hits)
}

fn enrich_hit_trust(
    conn: Option<&Connection>,
    vault_root: &Path,
    hit: &mut SearchHit,
    query_project: Option<&str>,
    include_global: bool,
) {
    if let Some(c) = conn {
        if let Ok(mut stmt) = c.prepare_cached(
            "SELECT r.source_path, n.project_id, n.scope
             FROM relationships r
             JOIN notes n ON n.path = r.source_path
             WHERE r.rel_type = 'supersedes' AND (r.target = ?1 OR r.target = ?2)
               AND n.archived = 0",
        ) && let Ok(rows) = stmt.query_map(rusqlite::params![&hit.path, &hit.id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, String>(2)?,
            ))
        }) {
            for row in rows.flatten() {
                if visible_in_project(row.1.as_deref(), &row.2, query_project, include_global) {
                    hit.superseded_by = Some(row.0);
                    break;
                }
            }
        }

        if let Ok(mut stmt) = c.prepare_cached(
            "SELECT r.source_path, r.target
             FROM relationships r
             WHERE r.rel_type = 'conflicts_with'
               AND (r.source_path = ?1 OR r.target = ?1 OR r.target = ?2)",
        ) && let Ok(rows) = stmt.query_map(rusqlite::params![&hit.path, &hit.id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        }) {
            for (src, tgt) in rows.flatten() {
                let other = if src == hit.path { tgt } else { src };
                if let Ok((o_path, o_proj, o_scope)) = c.query_row(
                    "SELECT path, project_id, scope FROM notes WHERE (path = ?1 OR id = ?1) AND archived = 0 LIMIT 1",
                    [&other],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, String>(2)?)),
                ) && visible_in_project(o_proj.as_deref(), &o_scope, query_project, include_global)
                    && !hit.conflicts_with.contains(&o_path)
                {
                    hit.conflicts_with.push(o_path);
                }
            }
        }
    }

    if let Ok(clean) = brain_core::security::validate_rel_path(&hit.path)
        && let Ok(full) = brain_core::security::resolve_contained_existing(vault_root, &clean)
        && let Ok(raw) = std::fs::read_to_string(full)
        && let Ok(parsed) = brain_core::markdown::parse_note(&hit.path, &raw)
    {
        let freshness = crate::trust::evaluate_note_freshness(
            &parsed.record,
            hit.superseded_by.is_some(),
            !hit.conflicts_with.is_empty(),
            chrono::Utc::now(),
        );
        hit.freshness = Some(freshness.as_str().to_string());
    }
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
    let mut matches_by_path: BTreeMap<String, (usize, String)> = BTreeMap::new();
    match Command::new("rg")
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
        Ok(out) => {
            if !out.status.success() && out.stdout.is_empty() {
                return Vec::new();
            }
            let stdout = String::from_utf8_lossy(&out.stdout);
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
        }
        Err(_) => {
            // Pure-Rust fallback when `rg` is not installed (e.g. minimal containers or CI runners).
            let q_low = q.query.to_ascii_lowercase();
            for entry in walkdir::WalkDir::new(vault_root).follow_links(false) {
                let Ok(entry) = entry else { continue };
                if entry.path_is_symlink() || !entry.file_type().is_file() {
                    continue;
                }
                let Ok(rel) = entry.path().strip_prefix(vault_root) else {
                    continue;
                };
                if is_excluded_path(rel, extra_exclusions)
                    || rel.extension().and_then(|s| s.to_str()) != Some("md")
                {
                    continue;
                }
                let Ok(raw) = std::fs::read_to_string(entry.path()) else {
                    continue;
                };
                for (idx, line) in raw.lines().enumerate() {
                    if line.to_ascii_lowercase().contains(&q_low) {
                        let rel_str = rel.to_string_lossy().replace('\\', "/");
                        matches_by_path.insert(rel_str, (idx + 1, line.trim().to_string()));
                        break;
                    }
                }
            }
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

        let loc_line = if line_no == usize::MAX { 1 } else { line_no };
        hits.push(SearchHit {
            passage_location: Some(format!("{rel_str}:L{loc_line}")),
            heading: if title.trim().is_empty() {
                None
            } else {
                Some(title.clone())
            },
            passage: snippet.clone(),
            created_at: record.map(|r| r.created_at.to_rfc3339()),
            updated_at: record.map(|r| r.updated_at.to_rfc3339()),
            last_verified_at: record.and_then(|r| r.last_verified_at.map(|d| d.to_rfc3339())),
            path: rel_str,
            id,
            title,
            memory_type,
            scope,
            project_id,
            verification_status,
            snippet: format!("L{loc_line}: {snippet}"),
            score: 1.0,
            source_backend: "ripgrep_fallback".to_string(),
            superseded_by: None,
            conflicts_with: Vec::new(),
            freshness: None,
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
    /// Best semantic cosine for this note when a semantic backend ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantic_score: Option<f64>,
    #[serde(default)]
    pub passage: String,
    #[serde(default)]
    pub heading: Option<String>,
    #[serde(default)]
    pub passage_location: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub last_verified_at: Option<String>,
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

    // Cross-method answerability: in hybrid mode a relaxed lexical candidate
    // (partial term coverage, no high-precision anchor) must also be supported
    // by the semantic backend. Independent agreement suppresses spurious
    // keyword coincidences without a broad absolute relevance cutoff.
    if semantic_used {
        let supported: HashSet<String> = semantic_hits.iter().map(|s| s.path.clone()).collect();
        lexical_hits
            .retain(|h| h.source_backend != "sqlite_fts5_relaxed" || supported.contains(&h.path));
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
        passage: String,
        heading: Option<String>,
        passage_location: Option<String>,
        created_at: Option<String>,
        updated_at: Option<String>,
        last_verified_at: Option<String>,
        semantic_score: Option<f64>,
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
        entry.semantic_score = Some(
            entry
                .semantic_score
                .map_or(sh.cosine_score, |s| s.max(sh.cosine_score)),
        );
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
                semantic_score: a.semantic_score,
                passage: a.passage,
                heading: a.heading,
                passage_location: a.passage_location,
                created_at: a.created_at,
                updated_at: a.updated_at,
                last_verified_at: a.last_verified_at,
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

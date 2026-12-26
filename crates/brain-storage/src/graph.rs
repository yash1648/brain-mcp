use std::collections::{HashSet, VecDeque};

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::StorageError;
use crate::search::visible_in_project;

pub const MAX_GRAPH_DEPTH: usize = 4;
pub const MAX_GRAPH_RESULTS: usize = 50;
pub const MAX_DEGREE_PER_NODE: usize = 25;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphEdge {
    pub source_path: String,
    pub target: String,
    pub rel_type: String,
    pub origin: String,
    pub weight: f64,
    pub depth: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphStats {
    pub total_edges: usize,
    pub explicit_edges: usize,
    pub inferred_edges: usize,
    pub unique_sources: usize,
    pub unique_targets: usize,
}

pub fn graph_stats(conn: &Connection) -> Result<GraphStats, StorageError> {
    let total_edges: i64 =
        conn.query_row("SELECT COUNT(*) FROM relationships", [], |r| r.get(0))?;
    let explicit_edges: i64 = conn.query_row(
        "SELECT COUNT(*) FROM relationships WHERE origin = 'explicit'",
        [],
        |r| r.get(0),
    )?;
    let inferred_edges: i64 = conn.query_row(
        "SELECT COUNT(*) FROM relationships WHERE origin = 'inferred'",
        [],
        |r| r.get(0),
    )?;
    let unique_sources: i64 = conn.query_row(
        "SELECT COUNT(DISTINCT source_path) FROM relationships",
        [],
        |r| r.get(0),
    )?;
    let unique_targets: i64 = conn.query_row(
        "SELECT COUNT(DISTINCT target) FROM relationships",
        [],
        |r| r.get(0),
    )?;
    Ok(GraphStats {
        total_edges: total_edges as usize,
        explicit_edges: explicit_edges as usize,
        inferred_edges: inferred_edges as usize,
        unique_sources: unique_sources as usize,
        unique_targets: unique_targets as usize,
    })
}

/// Bounded BFS neighbor traversal with cycle detection and per-node degree cap.
pub fn graph_neighbors(
    conn: &Connection,
    start: &str,
    max_depth: usize,
    max_results: usize,
    rel_type_filter: Option<&str>,
) -> Result<Vec<GraphEdge>, StorageError> {
    graph_neighbors_scoped(
        conn,
        start,
        max_depth,
        max_results,
        rel_type_filter,
        None,
        false,
    )
}

fn node_visible_sql(alias: &str, column: &str, include_global: bool) -> String {
    let note_visible = if include_global {
        format!(
            "{alias}.project_id = ?2 OR ({alias}.project_id IS NULL AND LOWER({alias}.scope) = 'global')"
        )
    } else {
        format!("{alias}.project_id = ?2")
    };
    format!(
        "(({alias}.path IS NOT NULL AND ({note_visible})) OR ({alias}.path IS NULL AND {column} = 'project:' || ?2))"
    )
}

fn edge_visibility_predicates(include_global: bool) -> String {
    let src = node_visible_sql("ns", "r.source_path", include_global);
    let tgt = node_visible_sql("nt", "r.target", include_global);
    format!(" AND {src} AND {tgt}")
}

fn node_is_visible(
    conn: &Connection,
    node: &str,
    project_id: Option<&str>,
    include_global: bool,
) -> Result<bool, StorageError> {
    let Some(pid) = project_id else {
        return Ok(true);
    };
    if let Some(project_target) = node.strip_prefix("project:") {
        return Ok(project_target == pid);
    }
    let row: Option<(Option<String>, String)> = conn
        .query_row(
            "SELECT project_id, scope FROM notes WHERE path = ?1",
            [node],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(match row {
        Some((note_project, scope)) => {
            visible_in_project(note_project.as_deref(), &scope, Some(pid), include_global)
        }
        None => false,
    })
}

/// Project-aware bounded BFS neighbor traversal.
///
/// Visibility is applied inside the per-node SQL query before the degree cap so
/// invisible edges cannot crowd out visible neighbors.
pub fn graph_neighbors_scoped(
    conn: &Connection,
    start: &str,
    max_depth: usize,
    max_results: usize,
    rel_type_filter: Option<&str>,
    project_id: Option<&str>,
    include_global: bool,
) -> Result<Vec<GraphEdge>, StorageError> {
    let depth_limit = max_depth.clamp(1, MAX_GRAPH_DEPTH);
    let result_limit = max_results.clamp(1, MAX_GRAPH_RESULTS);

    if !node_is_visible(conn, start, project_id, include_global)? {
        return Ok(Vec::new());
    }

    let mut visited: HashSet<String> = HashSet::new();
    visited.insert(start.to_string());
    let mut seen_edges: HashSet<(String, String, String, String)> = HashSet::new();

    let mut queue: VecDeque<(String, usize)> = VecDeque::new();
    queue.push_back((start.to_string(), 0));

    let mut out = Vec::new();
    let (sql_out, sql_in) = if project_id.is_some() {
        let visibility = edge_visibility_predicates(include_global);
        let joins = " FROM relationships r
            LEFT JOIN notes ns ON ns.path = r.source_path
            LEFT JOIN notes nt ON nt.path = r.target";
        (
            format!(
                "SELECT r.source_path, r.target, r.rel_type, r.origin, r.weight{joins}
                 WHERE r.source_path = ?1{visibility}
                 ORDER BY r.weight DESC, r.target ASC, r.rel_type ASC, r.origin ASC
                 LIMIT ?3"
            ),
            format!(
                "SELECT r.source_path, r.target, r.rel_type, r.origin, r.weight{joins}
                 WHERE r.target = ?1{visibility}
                 ORDER BY r.weight DESC, r.source_path ASC, r.rel_type ASC, r.origin ASC
                 LIMIT ?3"
            ),
        )
    } else {
        (
            "SELECT source_path, target, rel_type, origin, weight
             FROM relationships
             WHERE source_path = ?1
             ORDER BY weight DESC, target ASC, rel_type ASC, origin ASC
             LIMIT ?2"
                .to_string(),
            "SELECT source_path, target, rel_type, origin, weight
             FROM relationships
             WHERE target = ?1
             ORDER BY weight DESC, source_path ASC, rel_type ASC, origin ASC
             LIMIT ?2"
                .to_string(),
        )
    };
    let mut stmt_out = conn.prepare_cached(&sql_out)?;
    let mut stmt_in = conn.prepare_cached(&sql_in)?;

    while let Some((node, depth)) = queue.pop_front() {
        if depth >= depth_limit || out.len() >= result_limit {
            continue;
        }

        let mut candidates = Vec::new();
        if let Some(pid) = project_id {
            {
                let rows = stmt_out.query_map(
                    rusqlite::params![&node, pid, MAX_DEGREE_PER_NODE as i64],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, f64>(4)?,
                        ))
                    },
                )?;
                for row in rows {
                    candidates.push(row?);
                }
            }
            {
                let rows = stmt_in.query_map(
                    rusqlite::params![&node, pid, MAX_DEGREE_PER_NODE as i64],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, f64>(4)?,
                        ))
                    },
                )?;
                for row in rows {
                    candidates.push(row?);
                }
            }
        } else {
            {
                let rows = stmt_out.query_map(
                    rusqlite::params![&node, MAX_DEGREE_PER_NODE as i64],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, f64>(4)?,
                        ))
                    },
                )?;
                for row in rows {
                    candidates.push(row?);
                }
            }
            {
                let rows = stmt_in.query_map(
                    rusqlite::params![&node, MAX_DEGREE_PER_NODE as i64],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, String>(3)?,
                            r.get::<_, f64>(4)?,
                        ))
                    },
                )?;
                for row in rows {
                    candidates.push(row?);
                }
            }
        }

        for (src, tgt, rtype, origin, weight) in candidates {
            if let Some(f) = rel_type_filter
                && !rtype.eq_ignore_ascii_case(f)
            {
                continue;
            }
            let edge_key = (src.clone(), tgt.clone(), rtype.clone(), origin.clone());
            if !seen_edges.insert(edge_key) {
                continue;
            }
            let next_node = if src == node { &tgt } else { &src };
            out.push(GraphEdge {
                source_path: src.clone(),
                target: tgt.clone(),
                rel_type: rtype,
                origin,
                weight,
                depth: depth + 1,
            });
            if visited.insert(next_node.clone()) {
                queue.push_back((next_node.clone(), depth + 1));
            }
            if out.len() >= result_limit {
                break;
            }
        }
    }

    Ok(out)
}

/// Bounded BFS shortest path between `from` and `to`.
pub fn graph_shortest_path(
    conn: &Connection,
    from: &str,
    to: &str,
    max_depth: usize,
) -> Result<Option<Vec<String>>, StorageError> {
    if from == to {
        return Ok(Some(vec![from.to_string()]));
    }
    let depth_limit = max_depth.clamp(1, MAX_GRAPH_DEPTH);
    let mut visited: HashSet<String> = HashSet::new();
    visited.insert(from.to_string());

    let mut queue: VecDeque<Vec<String>> = VecDeque::new();
    queue.push_back(vec![from.to_string()]);

    let mut stmt = conn.prepare_cached(
        "SELECT target FROM relationships WHERE source_path = ?1
         UNION
         SELECT source_path FROM relationships WHERE target = ?1
         ORDER BY 1 ASC
         LIMIT ?2",
    )?;

    while let Some(path) = queue.pop_front() {
        if path.len() > depth_limit {
            continue;
        }
        let cur = path.last().unwrap();
        let rows = stmt.query_map(rusqlite::params![cur, MAX_DEGREE_PER_NODE as i64], |r| {
            r.get::<_, String>(0)
        })?;
        for row in rows {
            let nxt = row?;
            if nxt == to {
                let mut found = path.clone();
                found.push(nxt);
                return Ok(Some(found));
            }
            if visited.insert(nxt.clone()) {
                let mut next_path = path.clone();
                next_path.push(nxt);
                queue.push_back(next_path);
            }
        }
    }

    Ok(None)
}

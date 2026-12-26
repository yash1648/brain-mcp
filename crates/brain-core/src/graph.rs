use serde::{Deserialize, Serialize};

use crate::markdown::ParsedNote;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationType {
    RelatesTo,
    BelongsTo,
    DependsOn,
    Supersedes,
    ConflictsWith,
    Resolves,
    References,
    DerivedFrom,
}

impl RelationType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::RelatesTo => "relates_to",
            Self::BelongsTo => "belongs_to",
            Self::DependsOn => "depends_on",
            Self::Supersedes => "supersedes",
            Self::ConflictsWith => "conflicts_with",
            Self::Resolves => "resolves",
            Self::References => "references",
            Self::DerivedFrom => "derived_from",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "belongs_to" => Self::BelongsTo,
            "depends_on" => Self::DependsOn,
            "supersedes" => Self::Supersedes,
            "conflicts_with" => Self::ConflictsWith,
            "resolves" => Self::Resolves,
            "references" => Self::References,
            "derived_from" => Self::DerivedFrom,
            _ => Self::RelatesTo,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationOrigin {
    Explicit,
    Inferred,
}

impl RelationOrigin {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Explicit => "explicit",
            Self::Inferred => "inferred",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExtractedEdge {
    pub source_path: String,
    pub target: String,
    pub rel_type: RelationType,
    pub origin: RelationOrigin,
    pub weight: f64,
}

/// Extracts explicit and inferred relationships from a parsed note without modifying the note.
pub fn extract_relationships(rel_path: &str, parsed: &ParsedNote) -> Vec<ExtractedEdge> {
    let mut edges = Vec::new();

    for rel in &parsed.record.relationships {
        if !rel.target.trim().is_empty() {
            edges.push(ExtractedEdge {
                source_path: rel_path.to_string(),
                target: rel.target.trim().to_string(),
                rel_type: RelationType::parse(&rel.kind),
                origin: RelationOrigin::Explicit,
                weight: 1.0,
            });
        }
    }

    if let Some(sup) = &parsed.record.supersedes
        && !sup.trim().is_empty()
    {
        edges.push(ExtractedEdge {
            source_path: rel_path.to_string(),
            target: sup.trim().to_string(),
            rel_type: RelationType::Supersedes,
            origin: RelationOrigin::Explicit,
            weight: 1.0,
        });
    }

    if let Some(pid) = &parsed.record.project_id
        && !pid.trim().is_empty()
    {
        edges.push(ExtractedEdge {
            source_path: rel_path.to_string(),
            target: format!("project:{pid}"),
            rel_type: RelationType::BelongsTo,
            origin: RelationOrigin::Explicit,
            weight: 0.9,
        });
    }

    for wl in &parsed.wikilinks {
        edges.push(ExtractedEdge {
            source_path: rel_path.to_string(),
            target: wl.clone(),
            rel_type: RelationType::References,
            origin: RelationOrigin::Inferred,
            weight: 0.6,
        });
    }

    for md_link in extract_markdown_links(&parsed.record.content) {
        edges.push(ExtractedEdge {
            source_path: rel_path.to_string(),
            target: md_link,
            rel_type: RelationType::References,
            origin: RelationOrigin::Inferred,
            weight: 0.5,
        });
    }

    edges
}

fn extract_markdown_links(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(open) = rest.find("](") {
        let after = &rest[open + 2..];
        if let Some(close) = after.find(')') {
            let target = after[..close].trim();
            if !target.is_empty()
                && !target.starts_with("http://")
                && !target.starts_with("https://")
                && !target.starts_with("mailto:")
                && !target.contains('\n')
            {
                let clean = target.split('#').next().unwrap_or(target).trim();
                if !clean.is_empty() {
                    out.push(clean.to_string());
                }
            }
            rest = &after[close + 1..];
        } else {
            break;
        }
    }
    out
}

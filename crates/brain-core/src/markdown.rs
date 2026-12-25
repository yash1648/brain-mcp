use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::error::CoreError;
use crate::model::{
    Confidence, MemoryRecord, MemoryType, Provenance, Relationship, Scope, VerificationStatus,
};

#[derive(Debug, Clone)]
pub struct ParsedNote {
    pub record: MemoryRecord,
    pub wikilinks: Vec<String>,
    pub aliases: Vec<String>,
    pub plain_text: String,
    pub has_frontmatter: bool,
}

const KNOWN_KEYS: &[&str] = &[
    "id",
    "memory_type",
    "type",
    "scope",
    "project_id",
    "project",
    "title",
    "tags",
    "aliases",
    "provenance",
    "sources",
    "created_at",
    "created",
    "updated_at",
    "updated",
    "modified",
    "last_verified_at",
    "verification_status",
    "confidence",
    "revision",
    "relationships",
    "supersedes",
    "archived",
];

/// Splits optional YAML frontmatter (`---` delimited) from Markdown body.
pub fn split_frontmatter(raw: &str) -> (Option<&str>, &str) {
    let normalized = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let after_open = if let Some(rest) = normalized.strip_prefix("---\n") {
        rest
    } else if let Some(rest) = normalized.strip_prefix("---\r\n") {
        rest
    } else {
        return (None, raw);
    };

    let mut offset = 0usize;
    for line in after_open.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
        if trimmed == "---" {
            let fm = &after_open[..offset];
            let body = &after_open[offset + line.len()..];
            return (Some(fm), body);
        }
        offset += line.len();
    }
    (None, raw)
}

/// Parses a Markdown note (with or without frontmatter) into a canonical `MemoryRecord` + metadata.
pub fn parse_note(rel_path: &str, raw: &str) -> Result<ParsedNote, CoreError> {
    let (fm_opt, body) = split_frontmatter(raw);
    let mut has_frontmatter = false;
    let mut fm_map: serde_yaml_ng::Mapping = serde_yaml_ng::Mapping::new();

    if let Some(fm_str) = fm_opt {
        has_frontmatter = true;
        if !fm_str.trim().is_empty() {
            let val: serde_yaml_ng::Value =
                serde_yaml_ng::from_str(fm_str).map_err(|e| CoreError::MalformedFrontmatter {
                    path: rel_path.to_string(),
                    reason: e.to_string(),
                })?;
            if let serde_yaml_ng::Value::Mapping(m) = val {
                fm_map = m;
            }
        }
    }

    let get_str = |k: &str| -> Option<String> {
        fm_map
            .get(serde_yaml_ng::Value::String(k.to_string()))
            .and_then(|v| match v {
                serde_yaml_ng::Value::String(s) => Some(s.clone()),
                serde_yaml_ng::Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
    };

    let get_str_list = |k: &str| -> Vec<String> {
        match fm_map.get(serde_yaml_ng::Value::String(k.to_string())) {
            Some(serde_yaml_ng::Value::Sequence(seq)) => seq
                .iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect(),
            Some(serde_yaml_ng::Value::String(s)) => s
                .split(',')
                .map(|x| x.trim().to_string())
                .filter(|x| !x.is_empty())
                .collect(),
            _ => Vec::new(),
        }
    };

    let (plain_text, first_heading) = extract_markdown_text(body);
    let wikilinks = extract_wikilinks(body);
    let inline_tags = extract_inline_tags(body);

    let mut tag_set: BTreeSet<String> = BTreeSet::new();
    for t in get_str_list("tags") {
        let clean = t.trim_start_matches('#').to_ascii_lowercase();
        if !clean.is_empty() {
            tag_set.insert(clean);
        }
    }
    for t in inline_tags {
        tag_set.insert(t);
    }

    let aliases = get_str_list("aliases");

    let file_stem = std::path::Path::new(rel_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(rel_path)
        .to_string();

    let title = get_str("title")
        .filter(|s| !s.trim().is_empty())
        .or(first_heading)
        .unwrap_or(file_stem);

    let id = get_str("id").unwrap_or_else(|| {
        let hash = blake3::hash(rel_path.as_bytes());
        format!("legacy-{}", &hash.to_hex()[..16])
    });

    let memory_type = get_str("memory_type")
        .or_else(|| get_str("type"))
        .and_then(|s| MemoryType::parse(&s))
        .unwrap_or(MemoryType::Semantic);

    let scope = get_str("scope")
        .and_then(|s| Scope::parse(&s))
        .unwrap_or(if has_frontmatter {
            Scope::Global
        } else {
            Scope::Legacy
        });

    let project_id = get_str("project_id").or_else(|| get_str("project"));

    let provenance = fm_map
        .get(serde_yaml_ng::Value::String("provenance".to_string()))
        .and_then(|v| serde_json::to_value(v).ok())
        .and_then(|jv| serde_json::from_value::<Provenance>(jv).ok())
        .unwrap_or(Provenance::Imported);

    let sources = get_str_list("sources");

    let parse_dt = |keys: &[&str]| -> Option<DateTime<Utc>> {
        for k in keys {
            if let Some(s) = get_str(k) {
                if let Ok(dt) = DateTime::parse_from_rfc3339(&s) {
                    return Some(dt.with_timezone(&Utc));
                }
                if let Ok(d) = chrono::NaiveDate::parse_from_str(&s, "%Y-%m-%d")
                    && let Some(ndt) = d.and_hms_opt(0, 0, 0)
                {
                    return Some(DateTime::<Utc>::from_naive_utc_and_offset(ndt, Utc));
                }
            }
        }
        None
    };

    let now = Utc::now();
    let created_at = parse_dt(&["created_at", "created"]).unwrap_or(now);
    let updated_at = parse_dt(&["updated_at", "updated", "modified"]).unwrap_or(created_at);
    let last_verified_at = parse_dt(&["last_verified_at"]);

    let verification_status = get_str("verification_status")
        .and_then(|s| VerificationStatus::parse(&s))
        .unwrap_or(VerificationStatus::Unverified);

    let confidence = get_str("confidence")
        .and_then(|s| Confidence::parse(&s))
        .unwrap_or(Confidence::Medium);

    let revision = get_str("revision")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(1);

    let relationships = fm_map
        .get(serde_yaml_ng::Value::String("relationships".to_string()))
        .and_then(|v| serde_json::to_value(v).ok())
        .and_then(|jv| serde_json::from_value::<Vec<Relationship>>(jv).ok())
        .unwrap_or_default();

    let supersedes = get_str("supersedes");
    let archived = fm_map
        .get(serde_yaml_ng::Value::String("archived".to_string()))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let mut extra_frontmatter = BTreeMap::new();
    for (k, v) in &fm_map {
        if let Some(ks) = k.as_str()
            && !KNOWN_KEYS.contains(&ks)
            && let Ok(jv) = serde_json::to_value(v)
        {
            extra_frontmatter.insert(ks.to_string(), jv);
        }
    }

    let record = MemoryRecord {
        id,
        memory_type,
        scope,
        project_id,
        title,
        content: body.trim_start_matches('\n').to_string(),
        tags: tag_set.into_iter().collect(),
        provenance,
        sources,
        created_at,
        updated_at,
        last_verified_at,
        verification_status,
        confidence,
        revision,
        relationships,
        supersedes,
        archived,
        extra_frontmatter,
    };

    Ok(ParsedNote {
        record,
        wikilinks,
        aliases,
        plain_text,
        has_frontmatter,
    })
}

/// Renders a `MemoryRecord` to canonical Markdown with YAML frontmatter, preserving `extra_frontmatter`.
pub fn render_note(record: &MemoryRecord) -> Result<String, CoreError> {
    let mut map = serde_yaml_ng::Mapping::new();
    let put_str = |m: &mut serde_yaml_ng::Mapping, k: &str, v: &str| {
        m.insert(
            serde_yaml_ng::Value::String(k.to_string()),
            serde_yaml_ng::Value::String(v.to_string()),
        );
    };

    put_str(&mut map, "id", &record.id);
    put_str(&mut map, "title", &record.title);
    put_str(&mut map, "memory_type", record.memory_type.as_str());
    put_str(&mut map, "scope", record.scope.as_str());
    if let Some(pid) = &record.project_id {
        put_str(&mut map, "project_id", pid);
    }
    if !record.tags.is_empty() {
        let seq = record
            .tags
            .iter()
            .map(|t| serde_yaml_ng::Value::String(t.clone()))
            .collect();
        map.insert(
            serde_yaml_ng::Value::String("tags".to_string()),
            serde_yaml_ng::Value::Sequence(seq),
        );
    }
    if let Ok(pv) = serde_yaml_ng::to_value(&record.provenance) {
        map.insert(serde_yaml_ng::Value::String("provenance".to_string()), pv);
    }
    if !record.sources.is_empty() {
        let seq = record
            .sources
            .iter()
            .map(|s| serde_yaml_ng::Value::String(s.clone()))
            .collect();
        map.insert(
            serde_yaml_ng::Value::String("sources".to_string()),
            serde_yaml_ng::Value::Sequence(seq),
        );
    }
    put_str(&mut map, "created_at", &record.created_at.to_rfc3339());
    put_str(&mut map, "updated_at", &record.updated_at.to_rfc3339());
    if let Some(lv) = &record.last_verified_at {
        put_str(&mut map, "last_verified_at", &lv.to_rfc3339());
    }
    put_str(
        &mut map,
        "verification_status",
        record.verification_status.as_str(),
    );
    put_str(&mut map, "confidence", record.confidence.as_str());
    map.insert(
        serde_yaml_ng::Value::String("revision".to_string()),
        serde_yaml_ng::Value::Number(serde_yaml_ng::Number::from(record.revision)),
    );
    if !record.relationships.is_empty()
        && let Ok(rv) = serde_yaml_ng::to_value(&record.relationships)
    {
        map.insert(
            serde_yaml_ng::Value::String("relationships".to_string()),
            rv,
        );
    }
    if let Some(sup) = &record.supersedes {
        put_str(&mut map, "supersedes", sup);
    }
    if record.archived {
        map.insert(
            serde_yaml_ng::Value::String("archived".to_string()),
            serde_yaml_ng::Value::Bool(true),
        );
    }
    for (k, v) in &record.extra_frontmatter {
        if let Ok(yv) = serde_yaml_ng::to_value(v) {
            map.insert(serde_yaml_ng::Value::String(k.clone()), yv);
        }
    }

    let yaml = serde_yaml_ng::to_string(&map).map_err(|e| CoreError::MalformedFrontmatter {
        path: record.id.clone(),
        reason: e.to_string(),
    })?;
    let body = record.content.trim_end();
    Ok(format!("---\n{yaml}---\n\n{body}\n"))
}

fn extract_markdown_text(body: &str) -> (String, Option<String>) {
    let parser = Parser::new_ext(body, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH);
    let mut text = String::with_capacity(body.len());
    let mut first_heading: Option<String> = None;
    let mut in_h1 = false;
    let mut h1_buf = String::new();

    for event in parser {
        match event {
            Event::Start(Tag::Heading {
                level: HeadingLevel::H1,
                ..
            }) => {
                if first_heading.is_none() {
                    in_h1 = true;
                    h1_buf.clear();
                }
            }
            Event::End(TagEnd::Heading(HeadingLevel::H1)) => {
                if in_h1 {
                    in_h1 = false;
                    let trimmed = h1_buf.trim().to_string();
                    if !trimmed.is_empty() && first_heading.is_none() {
                        first_heading = Some(trimmed);
                    }
                }
                text.push('\n');
            }
            Event::Text(t) | Event::Code(t) => {
                if in_h1 {
                    h1_buf.push_str(&t);
                }
                text.push_str(&t);
                text.push(' ');
            }
            Event::SoftBreak | Event::HardBreak => text.push('\n'),
            _ => {}
        }
    }
    (text.trim().to_string(), first_heading)
}

pub fn extract_wikilinks(body: &str) -> Vec<String> {
    let mut links = BTreeSet::new();
    let mut rest = body;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        if let Some(end) = after.find("]]") {
            let inner = &after[..end];
            let target = inner.split('|').next().unwrap_or(inner);
            let target = target.split('#').next().unwrap_or(target).trim();
            if !target.is_empty() && !target.contains('\n') {
                links.insert(target.to_string());
            }
            rest = &after[end + 2..];
        } else {
            break;
        }
    }
    links.into_iter().collect()
}

pub fn extract_inline_tags(body: &str) -> Vec<String> {
    let mut tags = BTreeSet::new();
    for tok in body.split_whitespace() {
        if let Some(after_hash) = tok.strip_prefix('#') {
            let clean: String = after_hash
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-' || *c == '/')
                .collect();
            if !clean.is_empty() && !clean.chars().all(|c| c.is_ascii_digit()) {
                tags.insert(clean.to_ascii_lowercase());
            }
        }
    }
    tags.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_unknown_frontmatter_and_obsidian_syntax() {
        let raw = "---\ntitle: Decision Record\ncustom_owner: alice\nobsidian_flag: true\n---\n\n# Ignored Heading\n\nSee [[Brain/Memory/Passive-Knowledge|Passive]] and #decision #project/brain.\n";
        let parsed = parse_note("Brain/Decisions/d1.md", raw).unwrap();
        assert!(parsed.has_frontmatter);
        assert_eq!(parsed.record.title, "Decision Record");
        assert!(parsed.record.extra_frontmatter.contains_key("custom_owner"));
        assert!(
            parsed
                .record
                .extra_frontmatter
                .contains_key("obsidian_flag")
        );
        assert_eq!(parsed.wikilinks, vec!["Brain/Memory/Passive-Knowledge"]);
        assert!(parsed.record.tags.contains(&"decision".to_string()));
        assert!(parsed.record.tags.contains(&"project/brain".to_string()));

        let rendered = render_note(&parsed.record).unwrap();
        assert!(rendered.contains("custom_owner: alice"));
        assert!(rendered.contains("[[Brain/Memory/Passive-Knowledge|Passive]]"));
    }

    #[test]
    fn handles_legacy_note_without_frontmatter() {
        let raw = "# ReelForge Phase 0/1\n\n[codex] #project/reelforge #decision\nBody text.";
        let parsed = parse_note("Brain/Codex/reelforge.md", raw).unwrap();
        assert!(!parsed.has_frontmatter);
        assert_eq!(parsed.record.title, "ReelForge Phase 0/1");
        assert_eq!(parsed.record.scope, Scope::Legacy);
        assert!(
            parsed
                .record
                .tags
                .contains(&"project/reelforge".to_string())
        );
    }
}

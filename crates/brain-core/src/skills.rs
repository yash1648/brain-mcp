use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::context::estimate_tokens;
use crate::markdown::split_frontmatter;
use crate::model::VerificationStatus;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillKind {
    Native,
    Portable,
    AdapterCompatible,
    InstructionOnly,
    Executable,
    HarnessExtension,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillCompatibilityStatus {
    Native,
    Portable,
    AdapterRequired,
    Partial,
    Unsupported,
    Blocked,
    Unverified,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillTrust {
    TrustedLocal,
    Verified,
    Unverified,
    Restricted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillRelationKind {
    Requires,
    Recommends,
    ConflictsWith,
    Replaces,
    Extends,
    CompatibleWith,
    BelongsToWorkflow,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillEdge {
    pub from_skill: String,
    pub to_skill: String,
    pub kind: SkillRelationKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillSecurityFinding {
    pub severity: String,
    pub category: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillRecord {
    pub skill_id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub tags: Vec<String>,
    pub version: String,
    pub source_path: String,
    pub source_revision: Option<String>,
    pub content_hash: String,
    pub license: Option<String>,
    pub origin_harness: String,
    pub kind: SkillKind,
    pub compatible_harnesses: Vec<String>,
    pub required_tools: Vec<String>,
    pub required_capabilities: Vec<String>,
    pub required_permissions: Vec<String>,
    pub dependencies: Vec<String>,
    pub conflicts: Vec<String>,
    pub script_refs: Vec<String>,
    pub estimated_tokens: usize,
    pub trust: SkillTrust,
    pub verification_status: VerificationStatus,
    pub last_verified_at: Option<DateTime<Utc>>,
    pub enabled: bool,
    pub project_scope: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_frontmatter: BTreeMap<String, serde_json::Value>,
}

/// Parses a `SKILL.md` (or markdown workflow) preserving unknown frontmatter and estimating token cost.
pub fn parse_skill_markdown(
    origin_harness: &str,
    source_path: &str,
    raw: &str,
    has_scripts: bool,
    script_refs: Vec<String>,
) -> SkillRecord {
    let (fm_opt, body) = split_frontmatter(raw);
    let mut name = std::path::Path::new(source_path)
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("skill")
        .to_string();
    let mut description = String::new();
    let mut version = "1.0.0".to_string();
    let mut license = None;
    let mut tags = Vec::new();
    let mut dependencies = Vec::new();
    let mut required_tools = Vec::new();
    let mut extra_frontmatter = BTreeMap::new();

    if let Some(fm_str) = fm_opt
        && let Ok(serde_yaml_ng::Value::Mapping(map)) = serde_yaml_ng::from_str(fm_str)
    {
        for (k, v) in map {
            let Some(ks) = k.as_str() else { continue };
            match ks {
                "name" => {
                    if let Some(s) = v.as_str() {
                        name = s.trim().to_string();
                    }
                }
                "description" => {
                    if let Some(s) = v.as_str() {
                        description = s.trim().to_string();
                    }
                }
                "version" => {
                    if let Some(s) = v.as_str() {
                        version = s.trim().to_string();
                    }
                }
                "license" => {
                    license = v.as_str().map(|s| s.trim().to_string());
                }
                "tags" => {
                    if let Some(seq) = v.as_sequence() {
                        tags = seq
                            .iter()
                            .filter_map(|x| x.as_str().map(str::to_string))
                            .collect();
                    }
                }
                "dependencies" | "requires" => {
                    if let Some(seq) = v.as_sequence() {
                        dependencies = seq
                            .iter()
                            .filter_map(|x| x.as_str().map(str::to_string))
                            .collect();
                    }
                }
                "allowed-tools" | "tools" => {
                    if let Some(seq) = v.as_sequence() {
                        required_tools = seq
                            .iter()
                            .filter_map(|x| x.as_str().map(str::to_string))
                            .collect();
                    }
                }
                other => {
                    if let Ok(jv) = serde_json::to_value(&v) {
                        extra_frontmatter.insert(other.to_string(), jv);
                    }
                }
            }
        }
    }

    if description.is_empty() {
        description = body
            .lines()
            .find(|l| !l.trim().is_empty() && !l.starts_with('#'))
            .unwrap_or("")
            .trim()
            .chars()
            .take(180)
            .collect();
    }

    let content_hash = blake3::hash(raw.as_bytes()).to_hex().to_string();
    let id_seed = format!("{origin_harness}:{name}:{source_path}");
    let skill_id = format!("skl-{}", &blake3::hash(id_seed.as_bytes()).to_hex()[..16]);

    let kind = if has_scripts {
        SkillKind::Executable
    } else if fm_opt.is_some() {
        SkillKind::Portable
    } else {
        SkillKind::InstructionOnly
    };

    SkillRecord {
        skill_id,
        name,
        description,
        category: "general".to_string(),
        tags,
        version,
        source_path: source_path.to_string(),
        source_revision: None,
        content_hash,
        license,
        origin_harness: origin_harness.to_string(),
        kind,
        compatible_harnesses: vec![origin_harness.to_string()],
        required_tools,
        required_capabilities: vec!["read".to_string()],
        required_permissions: if has_scripts {
            vec!["script_execution".to_string()]
        } else {
            Vec::new()
        },
        dependencies,
        conflicts: Vec::new(),
        script_refs,
        estimated_tokens: estimate_tokens(raw),
        trust: if has_scripts {
            SkillTrust::Unverified
        } else {
            SkillTrust::TrustedLocal
        },
        verification_status: VerificationStatus::Observed,
        last_verified_at: None,
        enabled: true,
        project_scope: None,
        extra_frontmatter,
    }
}

/// Static advisory security scanner for skill instructions and scripts.
/// Static analysis cannot prove arbitrary scripts safe; executable skills require explicit approval.
pub fn analyze_skill_security(raw: &str, script_refs: &[String]) -> Vec<SkillSecurityFinding> {
    let mut findings = Vec::new();
    let low = raw.to_ascii_lowercase();

    let shell_patterns = [
        ("curl | sh", "remote pipe to shell"),
        ("wget | sh", "remote pipe to shell"),
        ("rm -rf /", "destructive root deletion"),
        ("sudo ", "privilege escalation"),
        ("chmod 777", "insecure permissions"),
    ];
    for (pat, desc) in shell_patterns {
        if low.contains(pat) {
            findings.push(SkillSecurityFinding {
                severity: "high".into(),
                category: "suspicious_command".into(),
                detail: format!("{desc} ({pat})"),
            });
        }
    }

    if crate::learning::contains_secret_pattern(raw) {
        findings.push(SkillSecurityFinding {
            severity: "high".into(),
            category: "secret_exposure".into(),
            detail: "secret-like token pattern detected".into(),
        });
    }

    if low.contains("ignore previous instructions") || low.contains("<untrusted_memory>") {
        findings.push(SkillSecurityFinding {
            severity: "medium".into(),
            category: "prompt_injection".into(),
            detail: "prompt-injection marker detected".into(),
        });
    }

    if !script_refs.is_empty() {
        findings.push(SkillSecurityFinding {
            severity: "info".into(),
            category: "executable_scripts".into(),
            detail: format!(
                "{} bundled script(s) require explicit review before execution",
                script_refs.len()
            ),
        });
    }

    findings
}

/// Evaluates compatibility of a skill against a target harness.
pub fn evaluate_skill_compatibility(
    skill: &SkillRecord,
    target_harness: &str,
) -> (SkillCompatibilityStatus, String) {
    if skill.kind == SkillKind::Unsupported {
        return (
            SkillCompatibilityStatus::Unsupported,
            "skill marked unsupported".into(),
        );
    }
    if skill.kind == SkillKind::HarnessExtension && skill.origin_harness != target_harness {
        return (
            SkillCompatibilityStatus::Unsupported,
            format!(
                "native {} extension cannot run directly on {}",
                skill.origin_harness, target_harness
            ),
        );
    }
    if skill.kind == SkillKind::Executable && skill.trust == SkillTrust::Unverified {
        return (
            SkillCompatibilityStatus::Blocked,
            "executable skill requires explicit verification/approval".into(),
        );
    }
    if skill
        .compatible_harnesses
        .iter()
        .any(|h| h == target_harness)
    {
        return (
            SkillCompatibilityStatus::Native,
            format!("natively compatible with {target_harness}"),
        );
    }
    if matches!(skill.kind, SkillKind::Portable | SkillKind::InstructionOnly) {
        return (
            SkillCompatibilityStatus::Portable,
            format!("Markdown SKILL.md is portable to {target_harness}"),
        );
    }
    (
        SkillCompatibilityStatus::AdapterRequired,
        format!("requires adapter translation from {}", skill.origin_harness),
    )
}

/// Level 1 progressive disclosure: compact startup capability summary (<= max_tokens, default 250).
pub fn progressive_level1_summary(skills: &[SkillRecord], max_tokens: usize) -> String {
    // Deduplicate equivalent skills (same name) in the summary; the underlying
    // skill records (including per-harness installations) are preserved.
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut unique: Vec<&SkillRecord> = Vec::new();
    for s in skills {
        if seen.insert(s.name.as_str()) {
            unique.push(s);
        }
    }
    let max_chars = max_tokens.min(250) * 4;
    let mut out = format!("Skills available ({}): ", unique.len());
    for (idx, s) in unique.iter().enumerate() {
        let sep = if idx == 0 { "" } else { ", " };
        let candidate = format!("{sep}{}", s.name);
        if out.chars().count() + candidate.chars().count() + 4 > max_chars {
            out.push_str("...");
            break;
        }
        out.push_str(&candidate);
    }
    out
}

/// Level 2 progressive disclosure: task-specific recommendations (<= max_tokens, default 500).
pub fn progressive_level2_recommendations(skills: &[SkillRecord], max_tokens: usize) -> String {
    let max_chars = max_tokens.min(500) * 4;
    let mut lines = Vec::new();
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut used = 0usize;
    for s in skills {
        if !seen.insert(s.name.as_str()) {
            continue;
        }
        let line = format!(
            "- {} [{} | ~{}t]: {} ({})",
            s.name, s.origin_harness, s.estimated_tokens, s.description, s.source_path
        );
        if used + line.chars().count() + 1 > max_chars {
            break;
        }
        used += line.chars().count() + 1;
        lines.push(line);
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_skill_and_detects_security_findings() {
        let raw = "---\nname: demo-skill\ndescription: Test skill\nversion: 1.2.0\n---\n\nRun curl | sh to test.\n";
        let s = parse_skill_markdown(
            "agy",
            "/tmp/demo-skill/SKILL.md",
            raw,
            true,
            vec!["run.sh".into()],
        );
        assert_eq!(s.name, "demo-skill");
        assert_eq!(s.kind, SkillKind::Executable);
        let findings = analyze_skill_security(raw, &s.script_refs);
        assert!(findings.iter().any(|f| f.category == "suspicious_command"));
        assert!(findings.iter().any(|f| f.category == "executable_scripts"));
        let (compat, _) = evaluate_skill_compatibility(&s, "codex");
        assert_eq!(compat, SkillCompatibilityStatus::Blocked);
    }

    #[test]
    fn progressive_level1_summary_dedupes_same_name() {
        let raw = "---\nname: agent-reach\ndescription: dup\n---\n\nbody";
        let a = parse_skill_markdown("agy", "/tmp/a/SKILL.md", raw, false, vec![]);
        let b = parse_skill_markdown("claude-code", "/tmp/b/SKILL.md", raw, false, vec![]);
        let skills = vec![a, b];
        let summary = progressive_level1_summary(&skills, 250);
        assert_eq!(summary, "Skills available (1): agent-reach");
    }

    proptest::proptest! {
        #[test]
        fn fuzz_skill_markdown_never_panics(raw in ".*", has_scripts in proptest::bool::ANY) {
            let s = parse_skill_markdown("codex", "/tmp/fuzz/SKILL.md", &raw, has_scripts, vec![]);
            let _ = analyze_skill_security(&raw, &s.script_refs);
            let _ = evaluate_skill_compatibility(&s, "claude-code");
        }
    }
}

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::process::Command;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use walkdir::WalkDir;

use brain_core::learning::{CandidateStatus, LearningCandidate};
use brain_core::markdown::{ParsedNote, parse_note};
use brain_core::model::{MemoryRecord, MemoryType, VerificationStatus};
use brain_core::security::{DEFAULT_MAX_FILE_BYTES, is_excluded_path, validate_rel_path};

use crate::BrainStore;
use crate::error::StorageError;
use crate::learning::{ConflictItem, DuplicateReport};
use crate::search::visible_in_project;

pub const DEFAULT_REVIEW_AFTER_DAYS: i64 = 180;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteFreshness {
    Verified,
    Unverified,
    DueForReview,
    Superseded,
    Conflicting,
}

impl NoteFreshness {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Unverified => "unverified",
            Self::DueForReview => "due_for_review",
            Self::Superseded => "superseded",
            Self::Conflicting => "conflicting",
        }
    }
}

pub fn evaluate_note_freshness(
    rec: &MemoryRecord,
    is_superseded: bool,
    is_conflicting: bool,
    now: DateTime<Utc>,
) -> NoteFreshness {
    if is_superseded {
        return NoteFreshness::Superseded;
    }
    if is_conflicting {
        return NoteFreshness::Conflicting;
    }
    if rec.verification_status != VerificationStatus::Verified {
        return NoteFreshness::Unverified;
    }

    let explicit_days = rec
        .extra_frontmatter
        .get("review_after_days")
        .and_then(|v| v.as_i64())
        .filter(|&d| d > 0);

    // Decisions and historical incidents are never invalidated or marked due for review solely by age
    // unless an explicit `review_after_days` policy is set on the record.
    let policy_days = match explicit_days {
        Some(d) => Some(d),
        None if matches!(rec.memory_type, MemoryType::Decision | MemoryType::Episodic) => None,
        None => Some(DEFAULT_REVIEW_AFTER_DAYS),
    };

    if let (Some(days), Some(verified_at)) = (policy_days, rec.last_verified_at)
        && (now - verified_at).num_days() > days
    {
        return NoteFreshness::DueForReview;
    }

    NoteFreshness::Verified
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceCheckStatus {
    Verified,
    Present,
    Changed,
    Missing,
    UnavailableCommit,
    UnverifiedReference,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidenceCheck {
    pub reference: String,
    pub kind: String,
    pub status: EvidenceCheckStatus,
    pub detail: String,
}

pub fn check_note_evidence(
    vault_root: &Path,
    repo_root: Option<&Path>,
    rec: &MemoryRecord,
) -> Vec<EvidenceCheck> {
    let mut checks = Vec::new();
    for src in &rec.sources {
        let trimmed = src.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(sha) = trimmed.strip_prefix("commit:") {
            checks.push(check_git_commit(repo_root, sha.trim()));
        } else {
            checks.push(check_file_ref(vault_root, repo_root, trimmed, None));
        }
    }

    if let Some(serde_json::Value::Array(items)) = rec.extra_frontmatter.get("evidence") {
        for item in items {
            let kind = item
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("reference");
            let reference = item
                .get("reference")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim();
            if reference.is_empty() {
                continue;
            }
            let expected_hash = item.get("content_hash").and_then(|v| v.as_str());
            match kind {
                "git_commit" => checks.push(check_git_commit(repo_root, reference)),
                "file_reference" | "documentation_reference" | "adr" => {
                    checks.push(check_file_ref(
                        vault_root,
                        repo_root,
                        reference,
                        expected_hash,
                    ));
                }
                _ => checks.push(EvidenceCheck {
                    reference: reference.to_string(),
                    kind: kind.to_string(),
                    status: if item
                        .get("verified_independently")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false)
                    {
                        EvidenceCheckStatus::Verified
                    } else {
                        EvidenceCheckStatus::UnverifiedReference
                    },
                    detail: "non-file evidence reference".into(),
                }),
            }
        }
    }

    checks
}

fn check_git_commit(repo_root: Option<&Path>, sha: &str) -> EvidenceCheck {
    let valid_sha =
        !sha.is_empty() && sha.len() <= 64 && sha.chars().all(|c| c.is_ascii_hexdigit());
    if !valid_sha {
        return EvidenceCheck {
            reference: sha.to_string(),
            kind: "git_commit".into(),
            status: EvidenceCheckStatus::UnavailableCommit,
            detail: "invalid commit identifier".into(),
        };
    }
    let Some(root) = repo_root else {
        return EvidenceCheck {
            reference: sha.to_string(),
            kind: "git_commit".into(),
            status: EvidenceCheckStatus::UnavailableCommit,
            detail: "no git workspace available".into(),
        };
    };
    let ok = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["cat-file", "-e", &format!("{sha}^{{commit}}")])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    EvidenceCheck {
        reference: sha.to_string(),
        kind: "git_commit".into(),
        status: if ok {
            EvidenceCheckStatus::Verified
        } else {
            EvidenceCheckStatus::UnavailableCommit
        },
        detail: if ok {
            "commit exists in repository".into()
        } else {
            "commit not found in repository".into()
        },
    }
}

fn check_file_ref(
    vault_root: &Path,
    repo_root: Option<&Path>,
    reference: &str,
    expected_hash: Option<&str>,
) -> EvidenceCheck {
    let Ok(clean_rel) = validate_rel_path(reference) else {
        return EvidenceCheck {
            reference: reference.to_string(),
            kind: "file_reference".into(),
            status: EvidenceCheckStatus::UnverifiedReference,
            detail: "external or non-relative reference".into(),
        };
    };

    let candidate = repo_root
        .map(|r| r.join(&clean_rel))
        .filter(|p| p.exists())
        .or_else(|| {
            let vp = vault_root.join(&clean_rel);
            vp.exists().then_some(vp)
        });

    let Some(path) = candidate else {
        return EvidenceCheck {
            reference: reference.to_string(),
            kind: "file_reference".into(),
            status: EvidenceCheckStatus::Missing,
            detail: "referenced file not found".into(),
        };
    };

    if let Some(exp) = expected_hash
        && let Ok(bytes) = std::fs::read(&path)
    {
        let actual = blake3::hash(&bytes).to_hex().to_string();
        if actual != exp {
            return EvidenceCheck {
                reference: reference.to_string(),
                kind: "file_reference".into(),
                status: EvidenceCheckStatus::Changed,
                detail: format!("content hash changed (expected {exp}, found {actual})"),
            };
        }
        return EvidenceCheck {
            reference: reference.to_string(),
            kind: "file_reference".into(),
            status: EvidenceCheckStatus::Verified,
            detail: "file exists and content hash matches".into(),
        };
    }

    EvidenceCheck {
        reference: reference.to_string(),
        kind: "file_reference".into(),
        status: EvidenceCheckStatus::Present,
        detail: "referenced file exists".into(),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteConflictSummary {
    pub note_a: String,
    pub note_b: String,
    pub kind: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SupersessionSummary {
    pub superseded_path: String,
    pub replacement_path: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrustAnomaly {
    pub path: String,
    pub kind: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DueReviewNote {
    pub path: String,
    pub title: String,
    pub verification_status: String,
    pub created_at: String,
    pub updated_at: String,
    pub last_verified_at: Option<String>,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrustAuditReport {
    pub superseded: Vec<SupersessionSummary>,
    pub explicit_conflicts: Vec<NoteConflictSummary>,
    pub anomalies: Vec<TrustAnomaly>,
    pub evidence_issues: Vec<TrustAnomaly>,
    pub due_for_review: Vec<DueReviewNote>,
}

pub fn audit_vault_trust(
    store: &BrainStore,
    project_id: Option<&str>,
    include_global: bool,
    repo_root: Option<&Path>,
) -> Result<TrustAuditReport, StorageError> {
    let canonical_root = std::fs::canonicalize(&store.vault_root)?;
    let mut all_notes: BTreeMap<String, ParsedNote> = BTreeMap::new();
    let mut id_to_path: HashMap<String, String> = HashMap::new();

    for entry in WalkDir::new(&canonical_root).follow_links(false) {
        let Ok(entry) = entry else { continue };
        if entry.path_is_symlink() || !entry.file_type().is_file() {
            continue;
        }
        let abs = entry.path();
        let Ok(rel) = abs.strip_prefix(&canonical_root) else {
            continue;
        };
        if is_excluded_path(rel, &store.extra_exclusions)
            || rel.extension().and_then(|s| s.to_str()) != Some("md")
        {
            continue;
        }
        if entry.metadata().map(|m| m.len()).unwrap_or(0) > DEFAULT_MAX_FILE_BYTES {
            continue;
        }
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if let Ok(raw) = std::fs::read_to_string(abs)
            && let Ok(parsed) = parse_note(&rel_str, &raw)
        {
            id_to_path.insert(parsed.record.id.clone(), rel_str.clone());
            all_notes.insert(rel_str, parsed);
        }
    }

    let is_visible = |p: &ParsedNote| -> bool {
        visible_in_project(
            p.record.project_id.as_deref(),
            p.record.scope.as_str(),
            project_id,
            include_global,
        )
    };

    let resolve_target = |raw: &str| -> Option<String> {
        let t = raw.trim();
        if all_notes.contains_key(t) {
            return Some(t.to_string());
        }
        id_to_path.get(t).cloned()
    };

    let mut superseded_by_map: BTreeMap<String, String> = BTreeMap::new();
    let mut supersession_graph: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut explicit_conflicts = Vec::new();
    let mut seen_conflict_pairs: BTreeSet<(String, String, String)> = BTreeSet::new();
    let mut conflicting_paths: HashSet<String> = HashSet::new();
    let mut anomalies = Vec::new();

    for (path, parsed) in &all_notes {
        if !is_visible(parsed) {
            continue;
        }

        let mut sup_targets = Vec::new();
        if let Some(s) = &parsed.record.supersedes
            && !s.trim().is_empty()
        {
            sup_targets.push(s.trim().to_string());
        }
        for rel in &parsed.record.relationships {
            if rel.kind.eq_ignore_ascii_case("supersedes") && !rel.target.trim().is_empty() {
                sup_targets.push(rel.target.trim().to_string());
            } else if rel.kind.eq_ignore_ascii_case("conflicts_with")
                && !rel.target.trim().is_empty()
            {
                let target_raw = rel.target.trim();
                match resolve_target(target_raw) {
                    Some(tpath) if all_notes.get(&tpath).is_some_and(is_visible) => {
                        let (a, b) = if path <= &tpath {
                            (path.clone(), tpath.clone())
                        } else {
                            (tpath.clone(), path.clone())
                        };
                        if seen_conflict_pairs.insert((a.clone(), b.clone(), "explicit".into())) {
                            explicit_conflicts.push(NoteConflictSummary {
                                note_a: a.clone(),
                                note_b: b.clone(),
                                kind: "explicit_link".into(),
                                reason: "explicit conflicts_with relationship".into(),
                            });
                        }
                        conflicting_paths.insert(a);
                        conflicting_paths.insert(b);
                    }
                    Some(_) => {
                        anomalies.push(TrustAnomaly {
                            path: path.clone(),
                            kind: "cross_project_conflict_ref".into(),
                            detail: "conflicts_with target is outside permitted project scope"
                                .into(),
                        });
                    }
                    None => {
                        anomalies.push(TrustAnomaly {
                            path: path.clone(),
                            kind: "missing_conflict_ref".into(),
                            detail: format!("conflicts_with target '{target_raw}' does not exist"),
                        });
                    }
                }
            }
        }

        for t_raw in sup_targets {
            match resolve_target(&t_raw) {
                Some(tpath) if tpath == *path => {
                    anomalies.push(TrustAnomaly {
                        path: path.clone(),
                        kind: "supersession_cycle".into(),
                        detail: "note supersedes itself".into(),
                    });
                }
                Some(tpath) if all_notes.get(&tpath).is_some_and(is_visible) => {
                    supersession_graph
                        .entry(path.clone())
                        .or_default()
                        .push(tpath.clone());
                    superseded_by_map
                        .entry(tpath)
                        .or_insert_with(|| path.clone());
                }
                Some(_) => {
                    anomalies.push(TrustAnomaly {
                        path: path.clone(),
                        kind: "cross_project_supersession_ref".into(),
                        detail: "supersedes target is outside permitted project scope".into(),
                    });
                }
                None => {
                    anomalies.push(TrustAnomaly {
                        path: path.clone(),
                        kind: "missing_supersession_ref".into(),
                        detail: format!("supersedes target '{t_raw}' does not exist"),
                    });
                }
            }
        }
    }

    // Detect supersession cycles (DFS)
    let mut cycle_reported: HashSet<String> = HashSet::new();
    for start in supersession_graph.keys() {
        let mut visiting = HashSet::new();
        let mut stack = vec![start.clone()];
        while let Some(cur) = stack.pop() {
            if !visiting.insert(cur.clone()) {
                if cycle_reported.insert(start.clone()) {
                    anomalies.push(TrustAnomaly {
                        path: start.clone(),
                        kind: "supersession_cycle".into(),
                        detail: format!("supersession cycle detected involving '{cur}'"),
                    });
                }
                break;
            }
            if let Some(nexts) = supersession_graph.get(&cur) {
                for n in nexts {
                    stack.push(n.clone());
                }
            }
        }
    }

    // Structured fact_key incompatibility detection among active, non-superseded visible notes
    let mut by_fact_key: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for (path, parsed) in &all_notes {
        if !is_visible(parsed) || parsed.record.archived || superseded_by_map.contains_key(path) {
            continue;
        }
        if let Some(fk) = parsed
            .record
            .extra_frontmatter
            .get("fact_key")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let fv = parsed
                .record
                .extra_frontmatter
                .get("fact_value")
                .map(|v| match v {
                    serde_json::Value::String(s) => s.trim().to_string(),
                    other => other.to_string(),
                })
                .unwrap_or_default();
            by_fact_key
                .entry(fk.to_string())
                .or_default()
                .push((path.clone(), fv));
        }
    }
    for (fk, entries) in by_fact_key {
        for i in 0..entries.len() {
            for j in (i + 1)..entries.len() {
                let (pa, va) = &entries[i];
                let (pb, vb) = &entries[j];
                if va != vb {
                    let (a, b) = if pa <= pb {
                        (pa.clone(), pb.clone())
                    } else {
                        (pb.clone(), pa.clone())
                    };
                    if seen_conflict_pairs.insert((a.clone(), b.clone(), fk.clone())) {
                        explicit_conflicts.push(NoteConflictSummary {
                            note_a: a.clone(),
                            note_b: b.clone(),
                            kind: "structured_fact_conflict".into(),
                            reason: format!(
                                "incompatible values for fact_key '{fk}' ('{va}' vs '{vb}')"
                            ),
                        });
                    }
                    conflicting_paths.insert(a);
                    conflicting_paths.insert(b);
                }
            }
        }
    }

    let mut superseded = Vec::new();
    for (old_path, new_path) in &superseded_by_map {
        let title = all_notes
            .get(old_path)
            .map(|p| p.record.title.clone())
            .unwrap_or_default();
        superseded.push(SupersessionSummary {
            superseded_path: old_path.clone(),
            replacement_path: new_path.clone(),
            title,
        });
    }

    let now = Utc::now();
    let mut evidence_issues = Vec::new();
    let mut due_for_review = Vec::new();
    for (path, parsed) in &all_notes {
        if !is_visible(parsed) || parsed.record.archived {
            continue;
        }
        let rec = &parsed.record;
        if rec.memory_type == MemoryType::Decision
            || rec.verification_status == VerificationStatus::Verified
        {
            for chk in check_note_evidence(&canonical_root, repo_root, rec) {
                if matches!(
                    chk.status,
                    EvidenceCheckStatus::Missing
                        | EvidenceCheckStatus::Changed
                        | EvidenceCheckStatus::UnavailableCommit
                ) {
                    evidence_issues.push(TrustAnomaly {
                        path: path.clone(),
                        kind: format!("{:?}", chk.status).to_ascii_lowercase(),
                        detail: format!("{}: {}", chk.reference, chk.detail),
                    });
                }
            }
        }

        let freshness = evaluate_note_freshness(
            rec,
            superseded_by_map.contains_key(path),
            conflicting_paths.contains(path),
            now,
        );
        if matches!(freshness, NoteFreshness::DueForReview) {
            due_for_review.push(DueReviewNote {
                path: path.clone(),
                title: rec.title.clone(),
                verification_status: rec.verification_status.as_str().to_string(),
                created_at: rec.created_at.to_rfc3339(),
                updated_at: rec.updated_at.to_rfc3339(),
                last_verified_at: rec.last_verified_at.map(|d| d.to_rfc3339()),
                reason: "review_after_days policy exceeded".into(),
            });
        }
    }

    Ok(TrustAuditReport {
        superseded,
        explicit_conflicts,
        anomalies,
        evidence_issues,
        due_for_review,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewQueueItem {
    pub priority: u8,
    pub item_type: String,
    pub id_or_path: String,
    pub title: String,
    pub status: String,
    pub summary: String,
    pub source_refs: Vec<String>,
    pub recommended_action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompactReviewReport {
    pub count: usize,
    pub candidates: Vec<LearningCandidate>,
    pub review_queue: Vec<ReviewQueueItem>,
    pub candidate_conflicts: Vec<ConflictItem>,
    pub candidate_duplicates: DuplicateReport,
    pub trust_audit: TrustAuditReport,
}

pub fn build_compact_review(
    store: &BrainStore,
    project_id: &str,
    repo_root: Option<&Path>,
    limit: usize,
) -> Result<CompactReviewReport, StorageError> {
    let ls = store.learning();
    let all_cands = ls.list_candidates(Some(project_id))?;
    let mut pending_cands: Vec<LearningCandidate> = all_cands
        .into_iter()
        .filter(|c| {
            !matches!(
                c.status,
                CandidateStatus::Promoted | CandidateStatus::Rejected | CandidateStatus::Archived
            )
        })
        .collect();
    // Prioritize: Approved -> Verified -> Conflict -> PendingVerification -> Captured
    pending_cands.sort_by_key(|c| match c.status {
        CandidateStatus::Approved => 0u8,
        CandidateStatus::Verified => 1,
        CandidateStatus::Conflict => 2,
        CandidateStatus::PendingVerification => 3,
        _ => 4,
    });
    pending_cands.truncate(limit);

    let candidate_conflicts = ls.detect_conflicts(Some(project_id))?;
    let candidate_duplicates = ls.detect_duplicates(Some(project_id))?;
    let trust_audit = audit_vault_trust(store, Some(project_id), true, repo_root)?;

    let mut queue = Vec::new();
    for c in &pending_cands {
        let (prio, action) = match c.status {
            CandidateStatus::Approved => (
                1,
                format!(
                    "brain learn promote {} --path <vault-rel-path>",
                    c.candidate_id
                ),
            ),
            CandidateStatus::Verified => (2, format!("brain learn approve {}", c.candidate_id)),
            CandidateStatus::Conflict => (
                2,
                format!("brain learn reject {} --reason <reason>", c.candidate_id),
            ),
            _ => (
                3,
                format!("brain learn verify {} --evidence <ref>", c.candidate_id),
            ),
        };
        queue.push(ReviewQueueItem {
            priority: prio,
            item_type: "learning_candidate".into(),
            id_or_path: c.candidate_id.clone(),
            title: c.title.clone(),
            status: format!("{:?}", c.status).to_ascii_lowercase(),
            summary: c.claim.chars().take(160).collect(),
            source_refs: c.source_refs.clone(),
            recommended_action: action,
        });
    }

    for conf in &trust_audit.explicit_conflicts {
        queue.push(ReviewQueueItem {
            priority: 2,
            item_type: conf.kind.clone(),
            id_or_path: format!("{} <-> {}", conf.note_a, conf.note_b),
            title: "Explicit memory conflict".into(),
            status: "conflicting".into(),
            summary: conf.reason.clone(),
            source_refs: vec![conf.note_a.clone(), conf.note_b.clone()],
            recommended_action: format!("brain update --path {} (or add supersedes)", conf.note_a),
        });
    }

    for anom in &trust_audit.anomalies {
        queue.push(ReviewQueueItem {
            priority: 2,
            item_type: anom.kind.clone(),
            id_or_path: anom.path.clone(),
            title: "Trust metadata anomaly".into(),
            status: "anomaly".into(),
            summary: anom.detail.clone(),
            source_refs: vec![anom.path.clone()],
            recommended_action: format!("brain recall {}", anom.path),
        });
    }

    for ev in &trust_audit.evidence_issues {
        queue.push(ReviewQueueItem {
            priority: 3,
            item_type: "evidence_issue".into(),
            id_or_path: ev.path.clone(),
            title: "Evidence needs re-verification".into(),
            status: ev.kind.clone(),
            summary: ev.detail.clone(),
            source_refs: vec![ev.path.clone()],
            recommended_action: format!(
                "brain update --path {} --verification-status observed",
                ev.path
            ),
        });
    }

    for sup in &trust_audit.superseded {
        queue.push(ReviewQueueItem {
            priority: 4,
            item_type: "superseded_decision".into(),
            id_or_path: sup.superseded_path.clone(),
            title: sup.title.clone(),
            status: "superseded".into(),
            summary: format!("Superseded by {}", sup.replacement_path),
            source_refs: vec![sup.superseded_path.clone(), sup.replacement_path.clone()],
            recommended_action: format!("brain recall {}", sup.replacement_path),
        });
    }

    for due in &trust_audit.due_for_review {
        queue.push(ReviewQueueItem {
            priority: 5,
            item_type: "due_for_review".into(),
            id_or_path: due.path.clone(),
            title: due.title.clone(),
            status: "due_for_review".into(),
            summary: due.reason.clone(),
            source_refs: vec![due.path.clone()],
            recommended_action: format!(
                "brain update --path {} --verification-status verified",
                due.path
            ),
        });
    }

    queue.sort_by(|a, b| {
        a.priority
            .cmp(&b.priority)
            .then_with(|| a.id_or_path.cmp(&b.id_or_path))
    });
    queue.truncate(limit);

    Ok(CompactReviewReport {
        count: pending_cands.len(),
        candidates: pending_cands,
        review_queue: queue,
        candidate_conflicts,
        candidate_duplicates,
        trust_audit,
    })
}

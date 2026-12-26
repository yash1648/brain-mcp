use std::collections::{BTreeSet, HashSet};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use brain_core::CoreError;
use brain_core::learning::{
    CandidateCategory, CandidateStatus, EvidenceItem, LearningCandidate, MAX_CANDIDATE_CLAIM_CHARS,
    PromotionPolicy, RetrievalFeedback, contains_secret_pattern, evaluate_freshness,
    evaluate_promotion_eligibility, normalize_claim,
};
use brain_core::model::{MemoryType, Provenance, Scope, VerificationStatus};
use brain_core::security::CapabilityScope;

use crate::error::StorageError;
use crate::lock::{FileLock, atomic_write, maybe_fault};
use crate::store::{BrainStore, RememberRequest};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateReport {
    pub exact_duplicates: Vec<(String, String)>,
    pub near_duplicates: Vec<(String, String, f64)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConflictItem {
    pub candidate_a: String,
    pub candidate_b: String,
    pub reason: String,
    pub scope_a: String,
    pub scope_b: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConsolidationPlan {
    pub dry_run: bool,
    pub to_archive_expired: Vec<String>,
    pub to_mark_duplicate: Vec<(String, String)>,
    pub conflicts_flagged: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LearningHealth {
    pub total_candidates: usize,
    pub pending_verification: usize,
    pub verified: usize,
    pub approved: usize,
    pub promoted: usize,
    pub rejected: usize,
    pub duplicates: usize,
    pub conflicts: usize,
    pub stale_candidates: usize,
    pub feedback_count: usize,
}

pub struct LearningStore {
    pub learning_dir: PathBuf,
    pub lock_path: PathBuf,
    capability: CapabilityScope,
}

impl LearningStore {
    pub fn new(base_dir: &Path, lock_path: &Path) -> Self {
        Self::with_capability(base_dir, lock_path, CapabilityScope::Administration)
    }

    pub fn with_capability(base_dir: &Path, lock_path: &Path, capability: CapabilityScope) -> Self {
        Self {
            learning_dir: base_dir.join("learning"),
            lock_path: lock_path.to_path_buf(),
            capability,
        }
    }

    fn require_capability(&self, required: CapabilityScope) -> Result<(), StorageError> {
        if !self.capability.allows(required) {
            return Err(StorageError::Core(CoreError::ReadOnlyViolation(format!(
                "operation requires capability '{}', current scope is '{}'",
                required.as_str(),
                self.capability.as_str()
            ))));
        }
        Ok(())
    }

    fn ensure_dirs(&self) -> Result<(), StorageError> {
        for sub in ["candidates", "feedback"] {
            std::fs::create_dir_all(self.learning_dir.join(sub))?;
        }
        Ok(())
    }

    fn candidate_path(&self, id: &str) -> PathBuf {
        self.learning_dir
            .join("candidates")
            .join(format!("{}.json", sanitize(id)))
    }

    fn append_audit(&self, event: &str, candidate_id: &str, detail: &str) {
        let p = self.learning_dir.join("audit.jsonl");
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(p) {
            let line = serde_json::json!({
                "ts": Utc::now().to_rfc3339(),
                "event": event,
                "candidate_id": candidate_id,
                "detail": detail
            });
            let _ = writeln!(f, "{line}");
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn submit_candidate(
        &self,
        project_id: Option<String>,
        scope: Scope,
        source_harness: &str,
        source_session: Option<String>,
        source_task: Option<String>,
        category: CandidateCategory,
        title: &str,
        claim: &str,
        evidence: Vec<EvidenceItem>,
        source_refs: Vec<String>,
    ) -> Result<LearningCandidate, StorageError> {
        self.require_capability(CapabilityScope::CandidateMemoryWrite)?;
        if title.trim().is_empty() || claim.trim().is_empty() {
            return Err(StorageError::Core(CoreError::InvalidInput(
                "candidate title and claim must be non-empty".into(),
            )));
        }
        if claim.chars().count() > MAX_CANDIDATE_CLAIM_CHARS {
            return Err(StorageError::Core(CoreError::InvalidInput(format!(
                "candidate claim exceeds max {MAX_CANDIDATE_CLAIM_CHARS} chars"
            ))));
        }
        if contains_secret_pattern(title) || contains_secret_pattern(claim) {
            return Err(StorageError::Core(CoreError::InvalidInput(
                "candidate rejected: secret-like pattern detected".into(),
            )));
        }

        let _lock = FileLock::acquire_exclusive(&self.lock_path)?;
        self.ensure_dirs()?;

        let norm = normalize_claim(claim);
        let content_hash = blake3::hash(norm.as_bytes()).to_hex().to_string();

        // Check exact duplicate in existing active candidates within same project/scope
        let existing = self.list_candidates_unlocked(project_id.as_deref())?;
        for ex in &existing {
            if ex.content_hash == content_hash
                && ex.scope == scope
                && !matches!(
                    ex.status,
                    CandidateStatus::Rejected | CandidateStatus::Archived
                )
            {
                return Ok(ex.clone());
            }
        }

        let now = Utc::now();
        let id = format!("cand-{}", Uuid::now_v7().simple());
        // Never trust caller-supplied verified_independently; independent checks run via verify_candidate.
        let sanitized_evidence: Vec<EvidenceItem> = evidence
            .into_iter()
            .map(|mut e| {
                e.verified_independently = false;
                e
            })
            .collect();
        let status = CandidateStatus::Captured;
        let verification_status = VerificationStatus::Unverified;

        let mut cand = LearningCandidate {
            candidate_id: id.clone(),
            project_id,
            scope,
            source_harness: source_harness.to_string(),
            source_session,
            source_task,
            source_checkpoint: None,
            category,
            title: title.trim().to_string(),
            claim: claim.trim().to_string(),
            supporting_evidence: sanitized_evidence,
            contradictory_evidence: Vec::new(),
            source_refs,
            affected_versions: Vec::new(),
            environment_constraints: Vec::new(),
            verification_status,
            confidence: brain_core::model::Confidence::Low,
            created_at: now,
            last_verified_at: None,
            revision: 1,
            content_hash,
            status,
            promotion_eligible: false,
            expires_at: None,
            promoted_path: None,
        };
        let (elig, _) = evaluate_promotion_eligibility(&cand, PromotionPolicy::default());
        cand.promotion_eligible = elig;

        atomic_write(
            &self.candidate_path(&id),
            &serde_json::to_vec_pretty(&cand)?,
        )?;
        self.append_audit("submit", &id, category.as_str());
        Ok(cand)
    }

    pub fn get_candidate(&self, id: &str) -> Result<LearningCandidate, StorageError> {
        let p = self.candidate_path(id);
        if !p.exists() {
            return Err(StorageError::Core(CoreError::NotFound(format!(
                "candidate {id} not found"
            ))));
        }
        Ok(serde_json::from_slice(&std::fs::read(p)?)?)
    }

    pub fn list_candidates(
        &self,
        project_id: Option<&str>,
    ) -> Result<Vec<LearningCandidate>, StorageError> {
        self.list_candidates_unlocked(project_id)
    }

    fn list_candidates_unlocked(
        &self,
        project_id: Option<&str>,
    ) -> Result<Vec<LearningCandidate>, StorageError> {
        let dir = self.learning_dir.join("candidates");
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for entry in std::fs::read_dir(dir)? {
            let p = entry?.path();
            if p.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            if let Ok(bytes) = std::fs::read(&p)
                && let Ok(c) = serde_json::from_slice::<LearningCandidate>(&bytes)
                && project_id.is_none_or(|pid| c.project_id.as_deref() == Some(pid))
            {
                out.push(c);
            }
        }
        out.sort_by_key(|c| std::cmp::Reverse(c.created_at));
        Ok(out)
    }

    pub fn verify_candidate(
        &self,
        id: &str,
        expected_revision: u64,
        evidence: EvidenceItem,
    ) -> Result<LearningCandidate, StorageError> {
        self.require_capability(CapabilityScope::Administration)?;
        let _lock = FileLock::acquire_exclusive(&self.lock_path)?;
        let mut c = self.get_candidate(id)?;
        if c.revision != expected_revision {
            return Err(StorageError::Core(CoreError::RevisionConflict {
                path: id.to_string(),
                expected: expected_revision,
                actual: c.revision,
            }));
        }
        c.supporting_evidence.push(evidence);
        c.verification_status = VerificationStatus::Verified;
        c.last_verified_at = Some(Utc::now());
        c.transition(CandidateStatus::Verified)?;
        let (elig, _) = evaluate_promotion_eligibility(&c, PromotionPolicy::default());
        c.promotion_eligible = elig;
        atomic_write(&self.candidate_path(id), &serde_json::to_vec_pretty(&c)?)?;
        self.append_audit("verify", id, "verified");
        Ok(c)
    }

    pub fn approve_candidate(
        &self,
        id: &str,
        expected_revision: u64,
    ) -> Result<LearningCandidate, StorageError> {
        self.require_capability(CapabilityScope::Administration)?;
        let _lock = FileLock::acquire_exclusive(&self.lock_path)?;
        let mut c = self.get_candidate(id)?;
        if c.revision != expected_revision {
            return Err(StorageError::Core(CoreError::RevisionConflict {
                path: id.to_string(),
                expected: expected_revision,
                actual: c.revision,
            }));
        }
        let (elig, reasons) = evaluate_promotion_eligibility(&c, PromotionPolicy::default());
        if !elig {
            return Err(StorageError::Core(CoreError::InvalidInput(format!(
                "candidate not eligible for approval: {}",
                reasons.join("; ")
            ))));
        }
        c.transition(CandidateStatus::Approved)?;
        atomic_write(&self.candidate_path(id), &serde_json::to_vec_pretty(&c)?)?;
        self.append_audit("approve", id, "approved");
        Ok(c)
    }

    pub fn reject_candidate(
        &self,
        id: &str,
        expected_revision: u64,
        reason: &str,
    ) -> Result<LearningCandidate, StorageError> {
        self.require_capability(CapabilityScope::Administration)?;
        let _lock = FileLock::acquire_exclusive(&self.lock_path)?;
        let mut c = self.get_candidate(id)?;
        if c.revision != expected_revision {
            return Err(StorageError::Core(CoreError::RevisionConflict {
                path: id.to_string(),
                expected: expected_revision,
                actual: c.revision,
            }));
        }
        c.transition(CandidateStatus::Rejected)?;
        c.promotion_eligible = false;
        atomic_write(&self.candidate_path(id), &serde_json::to_vec_pretty(&c)?)?;
        self.append_audit("reject", id, reason);
        Ok(c)
    }

    /// Promotes an `Approved` candidate into a canonical Markdown note in the vault.
    /// Idempotent: if already `Promoted`, returns the existing record without duplicating;
    /// if interrupted after writing the note but before marking `Promoted`, recovers cleanly.
    pub fn promote_candidate(
        &self,
        store: &BrainStore,
        id: &str,
        rel_path: &str,
    ) -> Result<LearningCandidate, StorageError> {
        self.require_capability(CapabilityScope::TrustedMemoryWrite)?;
        let _lock = FileLock::acquire_exclusive(&self.lock_path)?;
        let mut c = self.get_candidate(id)?;
        if c.status == CandidateStatus::Promoted {
            return Ok(c);
        }
        if c.status != CandidateStatus::Approved {
            return Err(StorageError::Core(CoreError::InvalidInput(format!(
                "candidate {id} is {:?}; must be Approved before promotion",
                c.status
            ))));
        }

        let memory_type = match c.category {
            CandidateCategory::ProjectDecision => MemoryType::Decision,
            CandidateCategory::Incident | CandidateCategory::VerifiedSolution => {
                MemoryType::Episodic
            }
            CandidateCategory::UserPreference | CandidateCategory::Workflow => {
                MemoryType::Procedural
            }
            CandidateCategory::ProjectFact => MemoryType::Project,
            _ => MemoryType::Semantic,
        };

        let marker = format!("- Candidate: `{}`", c.candidate_id);
        let already_written_for_candidate = store
            .recall(rel_path)
            .map(|parsed| parsed.record.content.contains(&marker))
            .unwrap_or(false);

        if !already_written_for_candidate {
            let (_, _) = store.remember_unlocked(RememberRequest {
                rel_path: rel_path.to_string(),
                title: c.title.clone(),
                content: format!(
                    "{}\n\n## Provenance\n- Candidate: `{}`\n- Source harness: `{}`\n- Category: `{}`\n",
                    c.claim,
                    c.candidate_id,
                    c.source_harness,
                    c.category.as_str()
                ),
                memory_type,
                scope: c.scope,
                project_id: c.project_id.clone(),
                tags: vec![c.category.as_str().to_string(), "promoted".to_string()],
                provenance: Provenance::Agent(c.source_harness.clone()),
                sources: c.source_refs.clone(),
            })?;
        }
        maybe_fault("promote_between_remember_and_candidate_update");

        c.transition(CandidateStatus::Promoted)?;
        c.promoted_path = Some(rel_path.to_string());
        atomic_write(&self.candidate_path(id), &serde_json::to_vec_pretty(&c)?)?;
        self.append_audit("promote", id, rel_path);
        Ok(c)
    }

    pub fn detect_duplicates(
        &self,
        project_id: Option<&str>,
    ) -> Result<DuplicateReport, StorageError> {
        let cands = self.list_candidates_unlocked(project_id)?;
        let mut exact_duplicates = Vec::new();
        let mut near_duplicates = Vec::new();

        for i in 0..cands.len() {
            for j in (i + 1)..cands.len() {
                let a = &cands[i];
                let b = &cands[j];
                if a.scope != b.scope || a.project_id != b.project_id {
                    continue;
                }
                if a.content_hash == b.content_hash {
                    exact_duplicates.push((a.candidate_id.clone(), b.candidate_id.clone()));
                } else {
                    let sim = jaccard_tokens(&a.claim, &b.claim);
                    if sim >= 0.72 {
                        near_duplicates.push((a.candidate_id.clone(), b.candidate_id.clone(), sim));
                    }
                }
            }
        }
        Ok(DuplicateReport {
            exact_duplicates,
            near_duplicates,
        })
    }

    pub fn detect_conflicts(
        &self,
        project_id: Option<&str>,
    ) -> Result<Vec<ConflictItem>, StorageError> {
        let cands = self.list_candidates_unlocked(project_id)?;
        let mut conflicts = Vec::new();

        for i in 0..cands.len() {
            for j in (i + 1)..cands.len() {
                let a = &cands[i];
                let b = &cands[j];
                if a.category != b.category || a.project_id != b.project_id {
                    continue;
                }
                if a.title.eq_ignore_ascii_case(&b.title) && a.content_hash != b.content_hash {
                    conflicts.push(ConflictItem {
                        candidate_a: a.candidate_id.clone(),
                        candidate_b: b.candidate_id.clone(),
                        reason: format!("same title '{}' with differing claims", a.title),
                        scope_a: a.scope.as_str().to_string(),
                        scope_b: b.scope.as_str().to_string(),
                    });
                }
            }
        }
        Ok(conflicts)
    }

    pub fn consolidate(
        &self,
        project_id: Option<&str>,
        dry_run: bool,
        confirm: bool,
    ) -> Result<ConsolidationPlan, StorageError> {
        self.require_capability(CapabilityScope::Administration)?;
        if !dry_run && !confirm {
            return Err(StorageError::RestoreNotConfirmed);
        }
        let now = Utc::now();
        let cands = self.list_candidates_unlocked(project_id)?;
        let dups = self.detect_duplicates(project_id)?;
        let conflicts = self.detect_conflicts(project_id)?;

        let mut to_archive_expired = Vec::new();
        for c in &cands {
            let age_days = (now - c.created_at).num_seconds() as f64 / 86400.0;
            let f = evaluate_freshness(
                c.category,
                age_days,
                false,
                c.status == CandidateStatus::Archived,
            );
            if matches!(f, brain_core::learning::FreshnessState::Stale)
                && matches!(
                    c.status,
                    CandidateStatus::Captured
                        | CandidateStatus::Rejected
                        | CandidateStatus::Expired
                )
            {
                to_archive_expired.push(c.candidate_id.clone());
            }
        }

        if !dry_run && confirm {
            let _lock = FileLock::acquire_exclusive(&self.lock_path)?;
            for cid in &to_archive_expired {
                if let Ok(mut c) = self.get_candidate(cid)
                    && c.transition(CandidateStatus::Archived).is_ok()
                {
                    let _ =
                        atomic_write(&self.candidate_path(cid), &serde_json::to_vec_pretty(&c)?);
                    self.append_audit("consolidate_archive", cid, "stale_archived");
                }
            }
        }

        Ok(ConsolidationPlan {
            dry_run,
            to_archive_expired,
            to_mark_duplicate: dups.exact_duplicates,
            conflicts_flagged: conflicts.len(),
        })
    }

    pub fn submit_feedback(&self, fb: RetrievalFeedback) -> Result<(), StorageError> {
        self.require_capability(CapabilityScope::CandidateMemoryWrite)?;
        let _lock = FileLock::acquire_exclusive(&self.lock_path)?;
        self.ensure_dirs()?;
        let p = self
            .learning_dir
            .join("feedback")
            .join(format!("{}.json", sanitize(&fb.feedback_id)));
        atomic_write(&p, &serde_json::to_vec_pretty(&fb)?)?;
        Ok(())
    }

    pub fn health(&self) -> Result<LearningHealth, StorageError> {
        let cands = self.list_candidates_unlocked(None)?;
        let now = Utc::now();
        let mut h = LearningHealth {
            total_candidates: cands.len(),
            pending_verification: 0,
            verified: 0,
            approved: 0,
            promoted: 0,
            rejected: 0,
            duplicates: 0,
            conflicts: 0,
            stale_candidates: 0,
            feedback_count: 0,
        };
        for c in &cands {
            match c.status {
                CandidateStatus::Captured | CandidateStatus::PendingVerification => {
                    h.pending_verification += 1
                }
                CandidateStatus::Verified => h.verified += 1,
                CandidateStatus::Approved => h.approved += 1,
                CandidateStatus::Promoted => h.promoted += 1,
                CandidateStatus::Rejected => h.rejected += 1,
                CandidateStatus::Duplicate => h.duplicates += 1,
                CandidateStatus::Conflict => h.conflicts += 1,
                _ => {}
            }
            let age_days = (now - c.created_at).num_seconds() as f64 / 86400.0;
            if matches!(
                evaluate_freshness(
                    c.category,
                    age_days,
                    false,
                    c.status == CandidateStatus::Archived
                ),
                brain_core::learning::FreshnessState::Stale
                    | brain_core::learning::FreshnessState::NeedsVerification
            ) {
                h.stale_candidates += 1;
            }
        }
        let fb_dir = self.learning_dir.join("feedback");
        if fb_dir.exists() {
            h.feedback_count = std::fs::read_dir(fb_dir)?
                .filter_map(Result::ok)
                .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("json"))
                .count();
        }
        Ok(h)
    }
}

fn jaccard_tokens(a: &str, b: &str) -> f64 {
    let ta: HashSet<String> = normalize_claim(a)
        .split_whitespace()
        .map(str::to_string)
        .collect();
    let tb: BTreeSet<String> = normalize_claim(b)
        .split_whitespace()
        .map(str::to_string)
        .collect();
    if ta.is_empty() && tb.is_empty() {
        return 1.0;
    }
    let inter = ta.iter().filter(|t| tb.contains(*t)).count() as f64;
    let union = (ta.len() + tb.len()) as f64 - inter;
    if union <= 0.0 { 0.0 } else { inter / union }
}

fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

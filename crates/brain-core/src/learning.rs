use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::CoreError;
use crate::model::{Confidence, Scope, VerificationStatus};

pub const MAX_CANDIDATE_CLAIM_CHARS: usize = 8192;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateCategory {
    UserPreference,
    EnvironmentFact,
    ProjectDecision,
    Incident,
    VerifiedSolution,
    FailedApproach,
    Workflow,
    ToolCapability,
    ProjectFact,
    TemporaryObservation,
}

impl CandidateCategory {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::UserPreference => "user_preference",
            Self::EnvironmentFact => "environment_fact",
            Self::ProjectDecision => "project_decision",
            Self::Incident => "incident",
            Self::VerifiedSolution => "verified_solution",
            Self::FailedApproach => "failed_approach",
            Self::Workflow => "workflow",
            Self::ToolCapability => "tool_capability",
            Self::ProjectFact => "project_fact",
            Self::TemporaryObservation => "temporary_observation",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "user_preference" => Some(Self::UserPreference),
            "environment_fact" => Some(Self::EnvironmentFact),
            "project_decision" => Some(Self::ProjectDecision),
            "incident" => Some(Self::Incident),
            "verified_solution" => Some(Self::VerifiedSolution),
            "failed_approach" => Some(Self::FailedApproach),
            "workflow" => Some(Self::Workflow),
            "tool_capability" => Some(Self::ToolCapability),
            "project_fact" => Some(Self::ProjectFact),
            "temporary_observation" => Some(Self::TemporaryObservation),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind {
    UserConfirmation,
    FileReference,
    GitCommit,
    TestResult,
    CommandResult,
    ConfigurationReference,
    DocumentationReference,
    CheckpointReference,
    AgentObservation,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceItem {
    pub kind: EvidenceKind,
    pub reference: String,
    pub content_hash: Option<String>,
    pub git_revision: Option<String>,
    pub verified_independently: bool,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateStatus {
    Captured,
    PendingVerification,
    Verified,
    Approved,
    Promoted,
    Rejected,
    Duplicate,
    Conflict,
    Expired,
    Archived,
}

impl CandidateStatus {
    pub fn can_transition_to(self, next: Self) -> bool {
        if self == next {
            return true;
        }
        match self {
            Self::Captured => matches!(
                next,
                Self::PendingVerification
                    | Self::Verified
                    | Self::Duplicate
                    | Self::Conflict
                    | Self::Rejected
                    | Self::Expired
            ),
            Self::PendingVerification => matches!(
                next,
                Self::Verified | Self::Duplicate | Self::Conflict | Self::Rejected | Self::Expired
            ),
            Self::Verified => matches!(
                next,
                Self::Approved | Self::Duplicate | Self::Conflict | Self::Rejected | Self::Expired
            ),
            Self::Approved => matches!(next, Self::Promoted | Self::Rejected | Self::Conflict),
            Self::Conflict => matches!(
                next,
                Self::Verified | Self::Approved | Self::Rejected | Self::Archived
            ),
            Self::Promoted | Self::Rejected | Self::Duplicate | Self::Expired => {
                matches!(next, Self::Archived)
            }
            Self::Archived => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FreshnessState {
    Fresh,
    Stale,
    NeedsVerification,
    Superseded,
    Archived,
}

pub fn evaluate_freshness(
    category: CandidateCategory,
    age_days: f64,
    superseded: bool,
    archived: bool,
) -> FreshnessState {
    if archived {
        return FreshnessState::Archived;
    }
    if superseded {
        return FreshnessState::Superseded;
    }
    match category {
        CandidateCategory::ProjectDecision | CandidateCategory::UserPreference => {
            FreshnessState::Fresh
        }
        CandidateCategory::Incident => FreshnessState::Fresh, // preserved as historical evidence
        CandidateCategory::TemporaryObservation => {
            if age_days > 7.0 {
                FreshnessState::Stale
            } else {
                FreshnessState::Fresh
            }
        }
        CandidateCategory::EnvironmentFact | CandidateCategory::ToolCapability => {
            if age_days > 30.0 {
                FreshnessState::NeedsVerification
            } else {
                FreshnessState::Fresh
            }
        }
        _ => {
            if age_days > 90.0 {
                FreshnessState::Stale
            } else {
                FreshnessState::Fresh
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LearningCandidate {
    pub candidate_id: String,
    pub project_id: Option<String>,
    pub scope: Scope,
    pub source_harness: String,
    pub source_session: Option<String>,
    pub source_task: Option<String>,
    pub source_checkpoint: Option<String>,
    pub category: CandidateCategory,
    pub title: String,
    pub claim: String,
    pub supporting_evidence: Vec<EvidenceItem>,
    pub contradictory_evidence: Vec<EvidenceItem>,
    pub source_refs: Vec<String>,
    pub affected_versions: Vec<String>,
    pub environment_constraints: Vec<String>,
    pub verification_status: VerificationStatus,
    pub confidence: Confidence,
    pub created_at: DateTime<Utc>,
    pub last_verified_at: Option<DateTime<Utc>>,
    pub revision: u64,
    pub content_hash: String,
    pub status: CandidateStatus,
    pub promotion_eligible: bool,
    pub expires_at: Option<DateTime<Utc>>,
    pub promoted_path: Option<String>,
}

impl LearningCandidate {
    pub fn transition(&mut self, next: CandidateStatus) -> Result<(), CoreError> {
        if !self.status.can_transition_to(next) {
            return Err(CoreError::InvalidInput(format!(
                "illegal candidate transition {:?} -> {:?}",
                self.status, next
            )));
        }
        self.status = next;
        self.revision += 1;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IncidentRecord {
    pub problem: String,
    pub symptoms: Vec<String>,
    pub environment: String,
    pub versions: Vec<String>,
    pub root_cause: Option<String>,
    pub failed_approaches: Vec<String>,
    pub successful_solution: Option<String>,
    pub verification_evidence: Vec<EvidenceItem>,
    pub limitations: Vec<String>,
    pub related_incidents: Vec<String>,
    pub last_verified: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetrievalFeedback {
    pub feedback_id: String,
    pub query_hash: String,
    pub retrieved_ids: Vec<String>,
    pub selected_ids: Vec<String>,
    pub useful: bool,
    pub missing_knowledge: Option<String>,
    pub incorrect_or_stale: Option<String>,
    pub source_correct: bool,
    pub project_scope_correct: bool,
    pub harness: String,
    pub timestamp: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct PromotionPolicy {
    pub allow_auto_promote: bool,
}

/// Evaluates whether a candidate is eligible for promotion under conservative policy.
/// Rejects secrets, prevents self-reported agent observations from auto-promoting,
/// and requires explicit approval for global preferences and security-sensitive items.
pub fn evaluate_promotion_eligibility(
    c: &LearningCandidate,
    _policy: PromotionPolicy,
) -> (bool, Vec<String>) {
    let mut reasons = Vec::new();
    if contains_secret_pattern(&c.title) || contains_secret_pattern(&c.claim) {
        reasons.push("rejected: secret-like pattern detected".into());
        return (false, reasons);
    }
    if c.status == CandidateStatus::Conflict || !c.contradictory_evidence.is_empty() {
        reasons.push("contradictory evidence requires manual review".into());
    }
    let has_independent_evidence = c
        .supporting_evidence
        .iter()
        .any(|e| e.verified_independently || e.kind == EvidenceKind::UserConfirmation);

    if !has_independent_evidence {
        reasons.push("requires independent verification or user confirmation".into());
    }
    if c.category == CandidateCategory::UserPreference && c.scope == Scope::Global {
        let user_confirmed = c
            .supporting_evidence
            .iter()
            .any(|e| e.kind == EvidenceKind::UserConfirmation);
        if !user_confirmed {
            reasons.push("global user preferences require explicit user confirmation".into());
        }
    }
    if c.category == CandidateCategory::TemporaryObservation {
        reasons.push("temporary observations are not eligible for canonical promotion".into());
    }

    (reasons.is_empty(), reasons)
}

pub fn contains_secret_pattern(text: &str) -> bool {
    let markers = [
        "ghp_",
        "gho_",
        "github_pat_",
        "sk-",
        "AKIA",
        "AIza",
        "ya29.",
        "-----BEGIN ",
        "PRIVATE KEY-----",
        "xoxb-",
        "xoxp-",
    ];
    if markers.iter().any(|m| text.contains(m)) {
        return true;
    }
    let low = text.to_ascii_lowercase();
    if low.contains("password=")
        || low.contains("api_key=")
        || low.contains("secret_key=")
        || low.contains("aws_secret_access_key=")
        || low.contains("authorization: bearer ")
    {
        return true;
    }
    // Credential-bearing URLs: scheme://user:pass@host
    if let Some(idx) = text.find("://") {
        let rest = &text[idx + 3..];
        let end = rest
            .find(['/', ' ', '\n', '\r', '\t'])
            .unwrap_or(rest.len());
        let auth = &rest[..end];
        if let Some(at) = auth.find('@')
            && auth[..at].contains(':')
        {
            return true;
        }
    }
    false
}

pub fn normalize_claim(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric())
                .to_ascii_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_secrets_and_unverified_agent_observations() {
        let mut c = LearningCandidate {
            candidate_id: "c1".into(),
            project_id: Some("p1".into()),
            scope: Scope::Project,
            source_harness: "agy".into(),
            source_session: None,
            source_task: None,
            source_checkpoint: None,
            category: CandidateCategory::VerifiedSolution,
            title: "Use token".into(),
            claim: "Set token ghp_1234567890abcdef".into(),
            supporting_evidence: vec![EvidenceItem {
                kind: EvidenceKind::AgentObservation,
                reference: "obs".into(),
                content_hash: None,
                git_revision: None,
                verified_independently: false,
                timestamp: Utc::now(),
            }],
            contradictory_evidence: vec![],
            source_refs: vec![],
            affected_versions: vec![],
            environment_constraints: vec![],
            verification_status: VerificationStatus::Unverified,
            confidence: Confidence::High, // self-reported high confidence must not bypass evidence
            created_at: Utc::now(),
            last_verified_at: None,
            revision: 1,
            content_hash: "h".into(),
            status: CandidateStatus::Captured,
            promotion_eligible: false,
            expires_at: None,
            promoted_path: None,
        };
        let (ok, reasons) = evaluate_promotion_eligibility(&c, PromotionPolicy::default());
        assert!(!ok);
        assert!(reasons[0].contains("secret"));

        c.claim = "Use fs4::FileExt::lock".into();
        let (ok2, _) = evaluate_promotion_eligibility(&c, PromotionPolicy::default());
        assert!(!ok2); // still unverified agent observation
    }
}

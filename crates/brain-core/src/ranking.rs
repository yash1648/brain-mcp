use serde::{Deserialize, Serialize};

use crate::model::{MemoryType, VerificationStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RetrievalMode {
    #[default]
    Auto,
    Exact,
    Lexical,
    Semantic,
    Hybrid,
}

impl RetrievalMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Exact => "exact",
            Self::Lexical => "lexical",
            Self::Semantic => "semantic",
            Self::Hybrid => "hybrid",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "exact" => Some(Self::Exact),
            "lexical" => Some(Self::Lexical),
            "semantic" => Some(Self::Semantic),
            "hybrid" => Some(Self::Hybrid),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueryClass {
    QuotedPhrase,
    FilePathOrIdentifier,
    ErrorMessage,
    NaturalLanguage,
    ShortKeyword,
}

/// Deterministically classifies a query for `auto` retrieval mode.
/// Prefers inexpensive exact/lexical retrieval when sufficient.
pub fn classify_query(query: &str, semantic_available: bool) -> (QueryClass, RetrievalMode) {
    let q = query.trim();
    if q.starts_with('"') && q.ends_with('"') && q.len() > 2 {
        return (QueryClass::QuotedPhrase, RetrievalMode::Exact);
    }
    if q.contains('/')
        || q.contains("::")
        || q.contains(".rs")
        || q.contains(".md")
        || q.contains(".py")
        || q.contains(".ts")
        || (q.contains('_') && !q.contains(' '))
    {
        return (QueryClass::FilePathOrIdentifier, RetrievalMode::Exact);
    }
    if q.contains("error[E")
        || q.contains("Error:")
        || q.contains("Exception")
        || q.contains("panic")
        || q.contains("SIGSEGV")
        || q.contains("exit code")
    {
        return (QueryClass::ErrorMessage, RetrievalMode::Lexical);
    }

    let word_count = q.split_whitespace().count();
    let is_question = q.ends_with('?')
        || q.to_ascii_lowercase().starts_with("how ")
        || q.to_ascii_lowercase().starts_with("why ")
        || q.to_ascii_lowercase().starts_with("what ")
        || q.to_ascii_lowercase().starts_with("when ")
        || q.to_ascii_lowercase().starts_with("where ");

    if (is_question || word_count >= 4) && semantic_available {
        return (QueryClass::NaturalLanguage, RetrievalMode::Hybrid);
    }
    if is_question || word_count >= 4 {
        return (QueryClass::NaturalLanguage, RetrievalMode::Lexical);
    }

    (QueryClass::ShortKeyword, RetrievalMode::Lexical)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RankingSignals {
    pub rrf_score: f64,
    pub lexical_rank: Option<usize>,
    pub semantic_rank: Option<usize>,
    pub exact_match: bool,
    pub project_match: bool,
    pub verification_status: VerificationStatus,
    pub memory_type: MemoryType,
    pub age_days: f64,
    pub superseded: bool,
    pub graph_proximity: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreBreakdown {
    pub final_score: f64,
    pub rrf_component: f64,
    pub exact_bonus: f64,
    pub project_bonus: f64,
    pub verification_multiplier: f64,
    pub freshness_multiplier: f64,
    pub graph_bonus: f64,
    pub supersession_penalty: f64,
}

/// Computes deterministic multi-signal ranking score.
/// - Historical decisions (`MemoryType::Decision`) are not penalized for age.
/// - Unverified observations are down-weighted relative to verified knowledge.
/// - Superseded records are penalized unless explicitly queried.
pub fn compute_ranking_score(sig: &RankingSignals) -> ScoreBreakdown {
    let rrf_component = sig.rrf_score;
    let exact_bonus = if sig.exact_match { 0.035 } else { 0.0 };
    let project_bonus = if sig.project_match { 0.020 } else { 0.0 };
    let graph_bonus = (sig.graph_proximity * 0.015).min(0.03);

    let verification_multiplier = match sig.verification_status {
        VerificationStatus::Verified => 1.25,
        VerificationStatus::Observed => 1.05,
        VerificationStatus::Assumption => 0.90,
        VerificationStatus::Unverified => 0.80,
    };

    let freshness_multiplier = match sig.memory_type {
        MemoryType::Decision | MemoryType::Procedural => 1.0, // valid decisions don't decay with age
        MemoryType::Working | MemoryType::Episodic => {
            1.0 / (1.0 + (sig.age_days.max(0.0) / 30.0) * 0.25)
        }
        MemoryType::Semantic | MemoryType::Project => {
            1.0 / (1.0 + (sig.age_days.max(0.0) / 180.0) * 0.10)
        }
    };

    let supersession_penalty = if sig.superseded { 0.35 } else { 1.0 };

    let base = rrf_component + exact_bonus + project_bonus + graph_bonus;
    let final_score = base * verification_multiplier * freshness_multiplier * supersession_penalty;

    ScoreBreakdown {
        final_score,
        rrf_component,
        exact_bonus,
        project_bonus,
        verification_multiplier,
        freshness_multiplier,
        graph_bonus,
        supersession_penalty,
    }
}

/// Reciprocal Rank Fusion score contribution: `1.0 / (k + rank)` (1-indexed rank).
pub fn rrf_contribution(rank_1_based: usize, k: f64) -> f64 {
    1.0 / (k + rank_1_based as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_queries_deterministically() {
        assert_eq!(
            classify_query("\"exact phrase\"", true),
            (QueryClass::QuotedPhrase, RetrievalMode::Exact)
        );
        assert_eq!(
            classify_query("crates/brain-core/src/lib.rs", true),
            (QueryClass::FilePathOrIdentifier, RetrievalMode::Exact)
        );
        assert_eq!(
            classify_query("error[E0599]: no method", true),
            (QueryClass::ErrorMessage, RetrievalMode::Lexical)
        );
        assert_eq!(
            classify_query("how does context budgeting work?", true),
            (QueryClass::NaturalLanguage, RetrievalMode::Hybrid)
        );
        assert_eq!(
            classify_query("how does context budgeting work?", false),
            (QueryClass::NaturalLanguage, RetrievalMode::Lexical)
        );
    }

    #[test]
    fn historical_decisions_do_not_decay_and_verified_beats_unverified() {
        let old_decision = compute_ranking_score(&RankingSignals {
            rrf_score: 0.03,
            lexical_rank: Some(1),
            semantic_rank: None,
            exact_match: false,
            project_match: true,
            verification_status: VerificationStatus::Verified,
            memory_type: MemoryType::Decision,
            age_days: 365.0,
            superseded: false,
            graph_proximity: 0.0,
        });
        let unverified_obs = compute_ranking_score(&RankingSignals {
            rrf_score: 0.03,
            lexical_rank: Some(1),
            semantic_rank: None,
            exact_match: false,
            project_match: true,
            verification_status: VerificationStatus::Unverified,
            memory_type: MemoryType::Episodic,
            age_days: 30.0,
            superseded: false,
            graph_proximity: 0.0,
        });
        assert_eq!(old_decision.freshness_multiplier, 1.0);
        assert!(old_decision.final_score > unverified_obs.final_score);
    }
}

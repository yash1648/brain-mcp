use std::path::Path;

use brain_core::context::{AssembledContext, ContextBudget, ContextItem, assemble_context};
use brain_core::model::VerificationStatus;
use brain_core::project::ProjectIdentity;
use brain_storage::BrainStore;
use brain_storage::search::{SearchQuery, visible_in_project};

pub fn build_context_for_project(
    store: &BrainStore,
    project: &ProjectIdentity,
    objective: Option<&str>,
    query: Option<&str>,
    budget: ContextBudget,
) -> Result<AssembledContext, brain_storage::StorageError> {
    let mut items = Vec::new();

    if let Some(obj) = objective
        && !obj.trim().is_empty()
    {
        items.push(ContextItem {
            priority: 1,
            category: "objective".into(),
            source: "session".into(),
            verification_status: VerificationStatus::Observed,
            content: obj.to_string(),
        });
    }

    if let Ok(Some((cp, _))) = store.load_checkpoint(&project.id, None) {
        let mut cp_text = format!(
            "session={} objective={} branch={} commit={}",
            cp.session_id,
            cp.objective,
            cp.git_branch.as_deref().unwrap_or("none"),
            cp.git_commit.as_deref().unwrap_or("none")
        );
        if !cp.known_blockers.is_empty() {
            cp_text.push_str(&format!("\nblockers: {}", cp.known_blockers.join("; ")));
        }
        if !cp.next_actions.is_empty() {
            cp_text.push_str(&format!("\nnext: {}", cp.next_actions.join("; ")));
        }
        items.push(ContextItem {
            priority: 2,
            category: "checkpoint".into(),
            source: format!("checkpoint:{}", cp.session_id),
            verification_status: VerificationStatus::Observed,
            content: cp_text,
        });
    }

    // Active ops tasks for this project (from OpsStore)
    if let Ok(tasks) = store.ops().list_tasks(Some(&project.id)) {
        let active: Vec<String> = tasks
            .into_iter()
            .filter(|t| {
                matches!(
                    t.status,
                    brain_core::ops::TaskStatus::Claimed
                        | brain_core::ops::TaskStatus::InProgress
                        | brain_core::ops::TaskStatus::HandoffPending
                        | brain_core::ops::TaskStatus::Ready
                )
            })
            .take(3)
            .map(|t| {
                format!(
                    "- [{}] {} (id={}, gen={}, owner={})",
                    format!("{:?}", t.status).to_ascii_lowercase(),
                    t.title,
                    t.id,
                    t.ownership_generation,
                    t.assigned_harness.as_deref().unwrap_or("unassigned")
                )
            })
            .collect();
        if !active.is_empty() {
            items.push(ContextItem {
                priority: 2,
                category: "active_ops_tasks".into(),
                source: "ops/tasks".into(),
                verification_status: VerificationStatus::Observed,
                content: active.join("\n"),
            });
        }
    }

    // Active tasks / blockers from canonical vault note if present
    for candidate in ["Brain/Memory/Active-Tasks.md", "Memory/Active-Tasks.md"] {
        if store.vault_root.join(candidate).exists()
            && let Ok(parsed) = store.recall(candidate)
            && visible_in_project(
                parsed.record.project_id.as_deref(),
                parsed.record.scope.as_str(),
                Some(&project.id),
                true,
            )
        {
            let excerpt: String = parsed
                .record
                .content
                .lines()
                .take(25)
                .collect::<Vec<_>>()
                .join("\n");
            items.push(ContextItem {
                priority: 3,
                category: "active_tasks".into(),
                source: candidate.into(),
                verification_status: parsed.record.verification_status,
                content: excerpt,
            });
            break;
        }
    }

    // Decisions & verified knowledge relevant to an explicit objective/query;
    // without one, keep the compact project-name startup lookup unchanged.
    let objective_terms: Vec<String> = objective
        .filter(|o| !o.trim().is_empty())
        .map(brain_storage::search::meaningful_query_terms)
        .unwrap_or_default();
    let query_terms: Vec<String> = query
        .filter(|q| !q.trim().is_empty())
        .map(brain_storage::search::meaningful_query_terms)
        .unwrap_or_default();
    let objective_driven = !objective_terms.is_empty() || !query_terms.is_empty();
    let mut search_terms: Vec<String> = Vec::new();
    for term in objective_terms.iter().chain(query_terms.iter()) {
        if !search_terms.contains(term) {
            search_terms.push(term.clone());
        }
    }
    let search_term = if objective_driven {
        search_terms.join(" ")
    } else {
        project.name.clone()
    };
    let mut hits = store.search(&SearchQuery {
        query: search_term.clone(),
        project_id: Some(project.id.clone()),
        include_global: true,
        limit: 12,
        allow_rg_fallback: true,
        ..Default::default()
    })?;
    if objective_driven {
        // Prioritize project memories, decisions and verified solutions that
        // actually overlap the objective; drop unrelated notes.
        hits.retain(|h| {
            let text = format!("{} {} {}", h.title, h.snippet, h.passage).to_ascii_lowercase();
            search_terms.iter().any(|t| text.contains(t.as_str()))
        });
    }

    for hit in hits {
        let status = VerificationStatus::parse(&hit.verification_status)
            .unwrap_or(VerificationStatus::Unverified);
        let mut priority: u8 = if hit.superseded_by.is_some() {
            6
        } else if hit.memory_type == "decision" {
            4
        } else if status == VerificationStatus::Verified {
            5
        } else {
            6
        };
        if objective_driven && hit.superseded_by.is_none() {
            let text =
                format!("{} {} {}", hit.title, hit.snippet, hit.passage).to_ascii_lowercase();
            let overlap = search_terms
                .iter()
                .filter(|t| text.contains(t.as_str()))
                .count();
            if overlap >= 2 {
                priority = priority.saturating_sub(1);
            }
        }
        let mut prefix = String::new();
        if let Some(ref rep) = hit.superseded_by {
            prefix.push_str(&format!("[SUPERSEDED by {rep}] "));
        } else if !hit.conflicts_with.is_empty() {
            prefix.push_str(&format!(
                "[CONFLICT with {}] ",
                hit.conflicts_with.join(", ")
            ));
        } else if hit.freshness.as_deref() == Some("due_for_review") {
            prefix.push_str("[DUE FOR REVIEW] ");
        }
        items.push(ContextItem {
            priority,
            category: hit.memory_type,
            source: hit.path,
            verification_status: status,
            content: format!("{prefix}{}: {}", hit.title, hit.snippet),
        });
    }

    // Essential user preferences / passive knowledge if space permits
    for candidate in [
        "Brain/Memory/Passive-Knowledge.md",
        "Memory/Passive-Knowledge.md",
    ] {
        if Path::new(&store.vault_root).join(candidate).exists()
            && let Ok(parsed) = store.recall(candidate)
            && visible_in_project(
                parsed.record.project_id.as_deref(),
                parsed.record.scope.as_str(),
                Some(&project.id),
                true,
            )
        {
            let excerpt: String = parsed
                .record
                .content
                .lines()
                .take(20)
                .collect::<Vec<_>>()
                .join("\n");
            items.push(ContextItem {
                priority: 5,
                category: "preferences".into(),
                source: candidate.into(),
                verification_status: VerificationStatus::Verified,
                content: excerpt,
            });
            break;
        }
    }

    // Level 1 progressive skill disclosure (only if budget permits; lowest priority so it never displaces startup state)
    if let Ok(skills) = store.skills().list(None, 24)
        && !skills.is_empty()
    {
        let summary = brain_core::skills::progressive_level1_summary(&skills, 250);
        items.push(ContextItem {
            priority: 7,
            category: "skills_summary".into(),
            source: "skill_registry".into(),
            verification_status: VerificationStatus::Observed,
            content: summary,
        });
    }

    Ok(assemble_context(project, items, budget))
}

pub fn build_context_for_project_v2(
    store: &BrainStore,
    project: &ProjectIdentity,
    objective: Option<&str>,
    query: Option<&str>,
    profile: brain_core::context::ContextProfile,
    budget: ContextBudget,
) -> Result<AssembledContext, brain_storage::StorageError> {
    use brain_core::context::ContextProfile;
    let effective_query = match query {
        Some(q) if !q.trim().is_empty() => Some(q.to_string()),
        _ if objective.is_some_and(|o| !o.trim().is_empty()) => None,
        _ => Some(match profile {
            ContextProfile::Debugging => format!("{} error incident", project.name),
            ContextProfile::Security => format!("{} security traversal", project.name),
            ContextProfile::Planning | ContextProfile::Review => {
                format!("{} decision", project.name)
            }
            ContextProfile::Release => format!("{} release benchmark", project.name),
            ContextProfile::Research => format!("{} architecture", project.name),
            ContextProfile::Resume | ContextProfile::Coding => project.name.clone(),
        }),
    };
    build_context_for_project(
        store,
        project,
        objective,
        effective_query.as_deref(),
        budget,
    )
}

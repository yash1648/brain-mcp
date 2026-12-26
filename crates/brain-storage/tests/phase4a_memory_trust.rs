use std::process::Command;

use brain_core::learning::{CandidateCategory, CandidateStatus, EvidenceItem, EvidenceKind};
use brain_core::markdown::{parse_note, render_note};
use brain_core::model::{MemoryType, Provenance, Scope, VerificationStatus};
use brain_storage::search::SearchQuery;
use brain_storage::trust::{
    EvidenceCheckStatus, NoteFreshness, audit_vault_trust, build_compact_review,
    check_note_evidence, evaluate_note_freshness,
};
use brain_storage::{BrainStore, RememberRequest};
use tempfile::TempDir;

#[test]
fn supersession_conflicts_cycles_cross_project_and_historical_retrieval() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let store = BrainStore::open(vault.path(), Some(state.path()), false, Vec::new()).unwrap();
    store.init(false).unwrap();

    // Old decision + replacement in proj-a
    std::fs::create_dir_all(vault.path().join("Decisions")).unwrap();
    std::fs::write(
        vault.path().join("Decisions/old-db.md"),
        "---\ntitle: Use MySQL\nmemory_type: decision\nscope: project\nproject_id: proj-a\nverification_status: verified\nfact_key: primary_db\nfact_value: mysql\n---\n\nLegacy MySQL decision.\n",
    )
    .unwrap();
    std::fs::write(
        vault.path().join("Decisions/new-db.md"),
        "---\ntitle: Use Postgres\nmemory_type: decision\nscope: project\nproject_id: proj-a\nverification_status: verified\nsupersedes: Decisions/old-db.md\nfact_key: primary_db\nfact_value: postgres\n---\n\nCurrent Postgres decision.\n",
    )
    .unwrap();

    // Explicit conflict pair + structured fact conflict in proj-a
    std::fs::write(
        vault.path().join("Decisions/cache-a.md"),
        "---\ntitle: Redis Cache\nmemory_type: decision\nscope: project\nproject_id: proj-a\nverification_status: observed\nfact_key: cache_backend\nfact_value: redis\nrelationships:\n  - target: Decisions/cache-b.md\n    kind: conflicts_with\n---\n\nUse Redis.\n",
    )
    .unwrap();
    std::fs::write(
        vault.path().join("Decisions/cache-b.md"),
        "---\ntitle: Memcached Cache\nmemory_type: decision\nscope: project\nproject_id: proj-a\nverification_status: observed\nfact_key: cache_backend\nfact_value: memcached\n---\n\nUse Memcached.\n",
    )
    .unwrap();

    // Cycle + missing ref + cross-project ref
    std::fs::write(
        vault.path().join("Decisions/cyc-a.md"),
        "---\ntitle: Cycle A\nmemory_type: decision\nscope: project\nproject_id: proj-a\nsupersedes: Decisions/cyc-b.md\n---\n\nA\n",
    )
    .unwrap();
    std::fs::write(
        vault.path().join("Decisions/cyc-b.md"),
        "---\ntitle: Cycle B\nmemory_type: decision\nscope: project\nproject_id: proj-a\nsupersedes: Decisions/cyc-a.md\n---\n\nB\n",
    )
    .unwrap();
    std::fs::write(
        vault.path().join("Decisions/missing-ref.md"),
        "---\ntitle: Missing Ref\nmemory_type: decision\nscope: project\nproject_id: proj-a\nsupersedes: Decisions/does-not-exist.md\n---\n\nM\n",
    )
    .unwrap();
    std::fs::write(
        vault.path().join("Decisions/proj-b-only.md"),
        "---\ntitle: Project B Only\nmemory_type: decision\nscope: project\nproject_id: proj-b\n---\n\nProject B\n",
    )
    .unwrap();
    std::fs::write(
        vault.path().join("Decisions/cross-ref.md"),
        "---\ntitle: Cross Ref\nmemory_type: decision\nscope: project\nproject_id: proj-a\nsupersedes: Decisions/proj-b-only.md\nrelationships:\n  - target: Decisions/proj-b-only.md\n    kind: conflicts_with\n---\n\nCross\n",
    )
    .unwrap();

    store.index(true).unwrap();

    // Historical retrieval of superseded decision shows status & replacement
    let hits = store
        .search(&SearchQuery {
            query: "Legacy MySQL".into(),
            project_id: Some("proj-a".into()),
            include_global: true,
            limit: 5,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].path, "Decisions/old-db.md");
    assert_eq!(
        hits[0].superseded_by.as_deref(),
        Some("Decisions/new-db.md")
    );
    assert_eq!(hits[0].freshness.as_deref(), Some("superseded"));
    assert!(
        hits[0].last_verified_at.is_none(),
        "must not invent verification date"
    );

    // Cross-project search must never leak secret-b.md
    let cross_hits = store
        .search(&SearchQuery {
            query: "Cross Ref".into(),
            project_id: Some("proj-a".into()),
            include_global: true,
            limit: 5,
            ..Default::default()
        })
        .unwrap();
    assert!(cross_hits[0].conflicts_with.is_empty());
    assert!(cross_hits[0].superseded_by.is_none());

    // Audit detects supersession, explicit + structured conflicts, cycle, missing ref, and cross-project ref (without leaking secret-b title)
    let audit = audit_vault_trust(&store, Some("proj-a"), true, None).unwrap();
    assert!(
        audit
            .superseded
            .iter()
            .any(|s| s.superseded_path == "Decisions/old-db.md"
                && s.replacement_path == "Decisions/new-db.md")
    );
    assert!(
        audit
            .explicit_conflicts
            .iter()
            .any(|c| c.kind == "explicit_link")
    );
    assert!(
        audit
            .explicit_conflicts
            .iter()
            .any(|c| c.kind == "structured_fact_conflict")
    );
    assert!(
        audit
            .anomalies
            .iter()
            .any(|a| a.kind == "supersession_cycle")
    );
    assert!(
        audit
            .anomalies
            .iter()
            .any(|a| a.kind == "missing_supersession_ref")
    );
    assert!(
        audit
            .anomalies
            .iter()
            .any(|a| a.kind == "cross_project_supersession_ref")
    );
    assert!(
        audit
            .anomalies
            .iter()
            .any(|a| a.kind == "cross_project_conflict_ref")
    );
}

#[test]
fn freshness_evidence_review_ordering_untrusted_learning_and_markdown_compat() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let repo = TempDir::new().unwrap();
    Command::new("git")
        .args(["init", "-q"])
        .current_dir(repo.path())
        .status()
        .unwrap();
    Command::new("git")
        .args(["config", "user.email", "t@example.com"])
        .current_dir(repo.path())
        .status()
        .unwrap();
    Command::new("git")
        .args(["config", "user.name", "Test"])
        .current_dir(repo.path())
        .status()
        .unwrap();
    std::fs::write(repo.path().join("src.rs"), "fn main() {}\n").unwrap();
    Command::new("git")
        .args(["add", "src.rs"])
        .current_dir(repo.path())
        .status()
        .unwrap();
    Command::new("git")
        .args(["commit", "-m", "init", "-q"])
        .current_dir(repo.path())
        .status()
        .unwrap();
    let sha = String::from_utf8(
        Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(repo.path())
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_string();

    let store = BrainStore::open(vault.path(), Some(state.path()), false, Vec::new()).unwrap();
    store.init(false).unwrap();

    // 1. Old but still valid decision (400 days old, no review_after_days -> remains Verified)
    let mut old_dec = brain_core::model::MemoryRecord::new(
        "Old Valid Decision",
        "Still valid.",
        MemoryType::Decision,
        Provenance::User,
    );
    old_dec.verification_status = VerificationStatus::Verified;
    old_dec.last_verified_at = Some(chrono::Utc::now() - chrono::Duration::days(400));
    assert_eq!(
        evaluate_note_freshness(&old_dec, false, false, chrono::Utc::now()),
        NoteFreshness::Verified
    );

    // 2. Evidence checks: valid commit, missing file, changed content hash
    let file_hash = blake3::hash(b"fn main() {}\n").to_hex().to_string();
    std::fs::write(
        repo.path().join("src.rs"),
        "fn main() { println!(\"changed\"); }\n",
    )
    .unwrap();
    old_dec.sources = vec![format!("commit:{sha}"), "missing.rs".into()];
    old_dec.extra_frontmatter.insert(
        "evidence".into(),
        serde_json::json!([{"kind": "file_reference", "reference": "src.rs", "content_hash": file_hash}]),
    );
    let checks = check_note_evidence(vault.path(), Some(repo.path()), &old_dec);
    assert!(
        checks
            .iter()
            .any(|c| c.status == EvidenceCheckStatus::Verified)
    );
    assert!(
        checks
            .iter()
            .any(|c| c.status == EvidenceCheckStatus::Missing)
    );
    assert!(
        checks
            .iter()
            .any(|c| c.status == EvidenceCheckStatus::Changed)
    );

    // 3. Due-for-review note & Markdown unknown frontmatter preservation
    std::fs::create_dir_all(vault.path().join("Notes")).unwrap();
    let old_ts = (chrono::Utc::now() - chrono::Duration::days(40)).to_rfc3339();
    let raw_md = format!(
        "---\ntitle: Tool Note\nmemory_type: semantic\nscope: project\nproject_id: proj-r\nverification_status: verified\nlast_verified_at: {old_ts}\nreview_after_days: 30\ncustom_owner: alice\n---\n\nSee [[OtherNote]] and #custom/tag.\n"
    );
    let parsed = parse_note("Notes/tool.md", &raw_md).unwrap();
    assert_eq!(
        parsed
            .record
            .extra_frontmatter
            .get("custom_owner")
            .and_then(|v| v.as_str()),
        Some("alice")
    );
    let rendered = render_note(&parsed.record).unwrap();
    assert!(rendered.contains("custom_owner: alice"));
    std::fs::write(vault.path().join("Notes/tool.md"), rendered).unwrap();

    // 4. Unverified learning candidate cannot auto-promote; review queue orders Approved before Captured
    let ls = store.learning();
    let c_cap = ls
        .submit_candidate(
            Some("proj-r".into()),
            Scope::Project,
            "agy",
            None,
            None,
            CandidateCategory::VerifiedSolution,
            "Captured only",
            "Claim A",
            vec![EvidenceItem {
                kind: EvidenceKind::AgentObservation,
                reference: "obs".into(),
                content_hash: None,
                git_revision: None,
                verified_independently: true, // caller-supplied true MUST be stripped!
                timestamp: chrono::Utc::now(),
            }],
            vec![],
        )
        .unwrap();
    assert_eq!(c_cap.status, CandidateStatus::Captured);
    assert!(!c_cap.supporting_evidence[0].verified_independently);
    assert!(
        ls.approve_candidate(&c_cap.candidate_id, c_cap.revision)
            .is_err()
    );

    let c_app = ls
        .submit_candidate(
            Some("proj-r".into()),
            Scope::Project,
            "agy",
            None,
            None,
            CandidateCategory::ProjectDecision,
            "Approved ready",
            "Claim B",
            vec![],
            vec![],
        )
        .unwrap();
    let ver = ls
        .verify_candidate(
            &c_app.candidate_id,
            c_app.revision,
            EvidenceItem {
                kind: EvidenceKind::TestResult,
                reference: "cargo test".into(),
                content_hash: None,
                git_revision: None,
                verified_independently: true,
                timestamp: chrono::Utc::now(),
            },
        )
        .unwrap();
    ls.approve_candidate(&c_app.candidate_id, ver.revision)
        .unwrap();

    // Seed a note with missing evidence so review queue includes it
    store
        .remember(RememberRequest {
            rel_path: "Decisions/bad-ev.md".into(),
            title: "Missing Ev Decision".into(),
            content: "Decision text".into(),
            memory_type: MemoryType::Decision,
            scope: Scope::Project,
            project_id: Some("proj-r".into()),
            tags: vec![],
            provenance: Provenance::User,
            sources: vec!["nonexistent/file.rs".into()],
        })
        .unwrap();

    let review = build_compact_review(&store, "proj-r", Some(repo.path()), 25).unwrap();
    assert_eq!(review.candidates[0].candidate_id, c_app.candidate_id);
    assert!(
        review
            .review_queue
            .iter()
            .any(|r| r.item_type == "evidence_issue")
    );
    assert!(
        review
            .review_queue
            .iter()
            .any(|r| r.item_type == "due_for_review")
    );
    assert_eq!(review.review_queue[0].id_or_path, c_app.candidate_id);
}

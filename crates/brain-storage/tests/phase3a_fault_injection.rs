use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use brain_core::learning::{CandidateCategory, EvidenceItem, EvidenceKind};
use brain_core::model::{MemoryType, Provenance, Scope};
use brain_core::ops::HandoverStatus;
use brain_core::project::detect_project;
use brain_storage::{BrainStore, RememberRequest, UpdateRequest};
use tempfile::TempDir;

fn run_fault_child(
    role: &str,
    fault_point: &str,
    vault: &Path,
    state: &Path,
) -> std::process::Output {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "fault_child_entrypoint", "--nocapture"])
        .env("BRAIN_FAULT_ROLE", role)
        .env("BRAIN_FAULT_POINT", fault_point)
        .env("BRAIN_FAULT_VAULT", vault)
        .env("BRAIN_FAULT_STATE", state)
        .output()
        .unwrap()
}

fn count_temp_files(dir: &Path) -> usize {
    if !dir.exists() {
        return 0;
    }
    walkdir::WalkDir::new(dir)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| {
            e.file_type().is_file()
                && e.file_name()
                    .to_str()
                    .is_some_and(|n| n.starts_with(".tmp"))
        })
        .count()
}

#[test]
fn fault_child_entrypoint() {
    let Ok(role) = std::env::var("BRAIN_FAULT_ROLE") else {
        return;
    };
    let vault = Path::new(&std::env::var("BRAIN_FAULT_VAULT").unwrap()).to_path_buf();
    let state = Path::new(&std::env::var("BRAIN_FAULT_STATE").unwrap()).to_path_buf();
    let store = BrainStore::open(&vault, Some(&state), false, Vec::new()).unwrap();

    match role.as_str() {
        "remember" => {
            let _ = store.remember(RememberRequest {
                rel_path: "Notes/new.md".into(),
                title: "New Note".into(),
                content: "Important durable content".into(),
                memory_type: MemoryType::Semantic,
                scope: Scope::Project,
                project_id: Some("proj-a".into()),
                tags: vec!["phase3a".into()],
                provenance: Provenance::User,
                sources: vec![],
            });
        }
        "update" => {
            let _ = store.update(UpdateRequest {
                rel_path: "Notes/existing.md".into(),
                expected_revision: 1,
                title: Some("Updated Title".into()),
                content: Some("Updated durable content".into()),
                tags: None,
                verification_status: None,
                archived: None,
            });
        }
        "claim_task" => {
            let ops = store.ops();
            let tasks = ops.list_tasks(Some("proj-a")).unwrap();
            let _ = ops.claim_task(&tasks[0].id, "agy", "sess-1", 300, false);
        }
        "create_handover" => {
            let ops = store.ops();
            let tasks = ops.list_tasks(Some("proj-a")).unwrap();
            let proj = detect_project(&vault, &BTreeMap::new());
            let _ = ops.create_handover(
                "agy",
                "codex",
                &tasks[0].id,
                &proj,
                vec!["next".into()],
                vec!["dec".into()],
                None,
                300,
            );
        }
        "accept_handover" => {
            let ops = store.ops();
            let ho_id = std::fs::read_to_string(state.join("ho_id.txt")).unwrap();
            let ho_tok = std::fs::read_to_string(state.join("ho_tok.txt")).unwrap();
            let sess2 = std::fs::read_to_string(state.join("sess2.txt")).unwrap();
            let _ = ops.accept_handover(ho_id.trim(), "codex", sess2.trim(), ho_tok.trim());
        }
        "promote_candidate" => {
            let ls = store.learning();
            let cid = std::fs::read_to_string(state.join("cid.txt")).unwrap();
            let _ = ls.promote_candidate(&store, cid.trim(), "Promoted/rule.md");
        }
        other => panic!("unknown fault role: {other}"),
    }
}

#[test]
fn crash_before_tmp_and_during_tmp_and_before_persist_preserves_previous_state() {
    for stage in [
        "atomic_write_before_tmp",
        "atomic_write_during_tmp",
        "atomic_write_before_persist",
    ] {
        let vault = TempDir::new().unwrap();
        let state = TempDir::new().unwrap();
        let store = BrainStore::open(vault.path(), Some(state.path()), false, Vec::new()).unwrap();
        store.init(false).unwrap();
        store
            .remember(RememberRequest {
                rel_path: "Notes/existing.md".into(),
                title: "Initial Title".into(),
                content: "Initial content".into(),
                memory_type: MemoryType::Semantic,
                scope: Scope::Project,
                project_id: Some("proj-a".into()),
                tags: vec![],
                provenance: Provenance::User,
                sources: vec![],
            })
            .unwrap();

        let out = run_fault_child("update", stage, vault.path(), state.path());
        assert!(
            !out.status.success() && out.status.code().is_none(),
            "expected signal termination for stage {stage}, got: {:?}",
            out.status
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains(&format!("FAULT_HIT:{stage}")),
            "expected FAULT_HIT:{stage}, got: {stderr}"
        );

        // Previous state must be completely intact and parseable
        let note = store.recall("Notes/existing.md").unwrap();
        assert_eq!(note.record.revision, 1);
        assert_eq!(note.record.title, "Initial Title");
        assert_eq!(note.record.content.trim(), "Initial content");

        // Index must still work and ignore any orphaned .tmp files
        let stats = store.index(false).unwrap();
        assert!(stats.errors.is_empty(), "index errors: {:?}", stats.errors);

        if stage == "atomic_write_before_tmp" {
            assert_eq!(count_temp_files(vault.path()), 0);
        } else {
            // SIGABRT skips Drop, so orphaned temp file may exist; verify it does not corrupt vault
            let _ = count_temp_files(vault.path());
        }
    }
}

#[test]
fn crash_after_markdown_replace_before_sqlite_commit_reconciles_cleanly() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let store = BrainStore::open(vault.path(), Some(state.path()), false, Vec::new()).unwrap();
    store.init(false).unwrap();
    store
        .remember(RememberRequest {
            rel_path: "Notes/existing.md".into(),
            title: "Initial".into(),
            content: "v1".into(),
            memory_type: MemoryType::Semantic,
            scope: Scope::Project,
            project_id: Some("proj-a".into()),
            tags: vec![],
            provenance: Provenance::User,
            sources: vec![],
        })
        .unwrap();

    let out = run_fault_child(
        "update",
        "after_markdown_replace_before_sqlite_commit",
        vault.path(),
        state.path(),
    );
    assert!(!out.status.success() && out.status.code().is_none());

    // Authoritative Markdown on disk has the new revision 2
    let note = store.recall("Notes/existing.md").unwrap();
    assert_eq!(note.record.revision, 2);
    assert_eq!(note.record.title, "Updated Title");

    // Updating before re-indexing must NOT silently overwrite; it must detect ExternalConflict
    let conflict = store.update(UpdateRequest {
        rel_path: "Notes/existing.md".into(),
        expected_revision: 1,
        title: Some("Stale".into()),
        content: None,
        tags: None,
        verification_status: None,
        archived: None,
    });
    assert!(conflict.is_err());

    // Re-indexing reconciles SQLite with authoritative Markdown
    let stats = store.index(false).unwrap();
    assert_eq!(stats.indexed, 1);
    assert!(stats.errors.is_empty());

    // Subsequent acknowledged update survives process exit
    let ok = store
        .update(UpdateRequest {
            rel_path: "Notes/existing.md".into(),
            expected_revision: 2,
            title: Some("Final Title".into()),
            content: None,
            tags: None,
            verification_status: None,
            archived: None,
        })
        .unwrap();
    assert_eq!(ok.revision, 3);
    assert_eq!(
        store.recall("Notes/existing.md").unwrap().record.title,
        "Final Title"
    );
}

#[test]
fn crash_after_ops_replace_before_ack_persists_claim_and_releases_lock() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let store = BrainStore::open(vault.path(), Some(state.path()), false, Vec::new()).unwrap();
    let ops = store.ops();
    let task = ops
        .create_task("proj-a", "T1", "obj", 1, vec![], vec![], vec![])
        .unwrap();

    let out = run_fault_child(
        "claim_task",
        "after_ops_replace_before_ack",
        vault.path(),
        state.path(),
    );
    assert!(!out.status.success() && out.status.code().is_none());

    // Claim persisted on disk and OS released the FileLock on SIGABRT
    let reloaded = ops.get_task(&task.id).unwrap();
    assert_eq!(reloaded.ownership_generation, 1);
    assert_eq!(reloaded.assigned_session.as_deref(), Some("sess-1"));

    // Another session must NOT be able to double-claim it
    let err = ops.claim_task(&task.id, "codex", "sess-2", 300, false);
    assert!(err.is_err());
}

#[test]
fn crash_during_multi_record_handover_recovers_without_double_ownership() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let store = BrainStore::open(vault.path(), Some(state.path()), false, Vec::new()).unwrap();
    let ops = store.ops();
    let proj = detect_project(vault.path(), &BTreeMap::new());
    let mut proj_a = proj.clone();
    proj_a.id = "proj-a".into();

    let task = ops
        .create_task("proj-a", "HandoverTask", "obj", 1, vec![], vec![], vec![])
        .unwrap();
    let (s1, _) = ops
        .start_bound_session("agy", &proj_a, Some(task.id.clone()))
        .unwrap();
    let (s2, _) = ops
        .start_bound_session("codex", &proj_a, Some(task.id.clone()))
        .unwrap();
    ops.claim_task(&task.id, "agy", &s1.session_id, 300, false)
        .unwrap();

    // 1. Crash during create_handover between handover write and task transition
    let out = run_fault_child(
        "create_handover",
        "create_handover_between_records",
        vault.path(),
        state.path(),
    );
    assert!(!out.status.success() && out.status.code().is_none());
    let t_after = ops.get_task(&task.id).unwrap();
    assert_eq!(t_after.ownership_generation, 1);
    assert_eq!(t_after.assigned_harness.as_deref(), Some("agy"));

    // 2. Normal create_handover succeeds, then crash during accept_handover between task and handover write
    let (ho, ho_tok) = ops
        .create_handover(
            "agy",
            "codex",
            &task.id,
            &proj_a,
            vec!["continue".into()],
            vec![],
            None,
            300,
        )
        .unwrap();
    std::fs::write(state.path().join("ho_id.txt"), &ho.handover_id).unwrap();
    std::fs::write(state.path().join("ho_tok.txt"), &ho_tok).unwrap();
    std::fs::write(state.path().join("sess2.txt"), &s2.session_id).unwrap();

    let out = run_fault_child(
        "accept_handover",
        "accept_handover_between_records",
        vault.path(),
        state.path(),
    );
    assert!(!out.status.success() && out.status.code().is_none());

    // Task was updated to generation 2, handover is still Pending
    let t_mid = ops.get_task(&task.id).unwrap();
    assert_eq!(t_mid.ownership_generation, 2);
    assert_eq!(t_mid.assigned_harness.as_deref(), Some("codex"));
    assert_eq!(
        ops.inspect_handover(&ho.handover_id).unwrap().status,
        HandoverStatus::Pending
    );

    // Retrying accept_handover recovers idempotently without bumping generation again!
    let (ho_final, t_final) = ops
        .accept_handover(&ho.handover_id, "codex", &s2.session_id, &ho_tok)
        .unwrap();
    assert_eq!(ho_final.status, HandoverStatus::Accepted);
    assert_eq!(t_final.ownership_generation, 2);
}

#[test]
fn crash_during_learning_promotion_recovers_without_duplicate_notes() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let store = BrainStore::open(vault.path(), Some(state.path()), false, Vec::new()).unwrap();
    store.init(false).unwrap();
    let ls = store.learning();

    let cand = ls
        .submit_candidate(
            Some("proj-a".into()),
            Scope::Project,
            "agy",
            None,
            None,
            CandidateCategory::VerifiedSolution,
            "Always sync_all before rename",
            "Call sync_all on temp file and parent directory before rename.",
            vec![EvidenceItem {
                kind: EvidenceKind::TestResult,
                reference: "cargo test".into(),
                content_hash: None,
                git_revision: None,
                verified_independently: false,
                timestamp: chrono::Utc::now(),
            }],
            vec![],
        )
        .unwrap();
    let verified = ls
        .verify_candidate(
            &cand.candidate_id,
            cand.revision,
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
    let _approved = ls
        .approve_candidate(&cand.candidate_id, verified.revision)
        .unwrap();
    std::fs::write(state.path().join("cid.txt"), &cand.candidate_id).unwrap();

    let out = run_fault_child(
        "promote_candidate",
        "promote_between_remember_and_candidate_update",
        vault.path(),
        state.path(),
    );
    assert!(!out.status.success() && out.status.code().is_none());

    // Promoted note exists, candidate is still Approved
    assert!(store.recall("Promoted/rule.md").is_ok());

    // Retry promote_candidate recovers cleanly and marks candidate Promoted
    let promoted = ls
        .promote_candidate(&store, &cand.candidate_id, "Promoted/rule.md")
        .unwrap();
    assert_eq!(promoted.promoted_path.as_deref(), Some("Promoted/rule.md"));

    // Exactly 1 note in vault
    let stats = store.index(false).unwrap();
    assert_eq!(stats.scanned, 1);
}

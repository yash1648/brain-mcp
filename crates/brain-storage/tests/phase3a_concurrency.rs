use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use brain_core::learning::{CandidateCategory, CandidateStatus, EvidenceItem, EvidenceKind};
use brain_core::model::{MemoryType, Provenance, Scope};
use brain_core::ops::HandoverStatus;
use brain_core::project::detect_project;
use brain_storage::{BrainStore, RememberRequest, UpdateRequest};
use tempfile::TempDir;

fn spawn_worker(role: &str, worker_id: usize, vault: &Path, state: &Path) -> Child {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "concurrency_worker_entrypoint", "--nocapture"])
        .env("BRAIN_CONC_ROLE", role)
        .env("BRAIN_CONC_ID", worker_id.to_string())
        .env("BRAIN_CONC_VAULT", vault)
        .env("BRAIN_CONC_STATE", state)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

#[test]
fn concurrency_worker_entrypoint() {
    let Ok(role) = std::env::var("BRAIN_CONC_ROLE") else {
        return;
    };
    let id: usize = std::env::var("BRAIN_CONC_ID").unwrap().parse().unwrap();
    let vault = Path::new(&std::env::var("BRAIN_CONC_VAULT").unwrap()).to_path_buf();
    let state = Path::new(&std::env::var("BRAIN_CONC_STATE").unwrap()).to_path_buf();
    let store = BrainStore::open(&vault, Some(&state), false, Vec::new()).unwrap();

    // Small staggered spin to maximize simultaneous FileLock contention across processes
    let barrier_file = state.join("go.flag");
    while !barrier_file.exists() {
        std::thread::sleep(std::time::Duration::from_millis(2));
    }

    let ok = match role.as_str() {
        "create_distinct" => store
            .remember(RememberRequest {
                rel_path: format!("Notes/p-{id}.md"),
                title: format!("Note {id}"),
                content: format!("Content from worker {id}"),
                memory_type: MemoryType::Semantic,
                scope: Scope::Project,
                project_id: Some("proj-c".into()),
                tags: vec![],
                provenance: Provenance::Agent(format!("worker-{id}")),
                sources: vec![],
            })
            .is_ok(),
        "update_same_rev" => store
            .update(UpdateRequest {
                rel_path: "Notes/shared.md".into(),
                expected_revision: 1,
                title: Some(format!("Winner {id}")),
                content: Some(format!("Updated by {id}")),
                tags: None,
                verification_status: None,
                archived: None,
            })
            .is_ok(),
        "update_distinct" => store
            .update(UpdateRequest {
                rel_path: format!("Notes/d-{id}.md"),
                expected_revision: 1,
                title: Some(format!("Updated {id}")),
                content: Some(format!("Body {id}")),
                tags: None,
                verification_status: None,
                archived: None,
            })
            .is_ok(),
        "claim_task" => {
            let tid = std::fs::read_to_string(state.join("task_id.txt")).unwrap();
            store
                .ops()
                .claim_task(
                    tid.trim(),
                    &format!("harness-{id}"),
                    &format!("sess-{id}"),
                    300,
                    false,
                )
                .is_ok()
        }
        "accept_handover" => {
            let ho_id = std::fs::read_to_string(state.join("ho_id.txt")).unwrap();
            let ho_tok = std::fs::read_to_string(state.join("ho_tok.txt")).unwrap();
            let sess = std::fs::read_to_string(state.join(format!("sess_{id}.txt"))).unwrap();
            store
                .ops()
                .accept_handover(ho_id.trim(), "codex", sess.trim(), ho_tok.trim())
                .is_ok()
        }
        "learn_identical" => store
            .learning()
            .submit_candidate(
                Some("proj-c".into()),
                Scope::Project,
                &format!("harness-{id}"),
                None,
                None,
                CandidateCategory::ProjectFact,
                "Shared Fact",
                "Always run cargo fmt before committing.",
                vec![],
                vec![],
            )
            .is_ok(),
        "learn_distinct" => store
            .learning()
            .submit_candidate(
                Some("proj-c".into()),
                Scope::Project,
                &format!("harness-{id}"),
                None,
                None,
                CandidateCategory::ProjectFact,
                &format!("Fact {id}"),
                &format!("Unique claim number {id} for concurrent test."),
                vec![],
                vec![],
            )
            .is_ok(),
        "promote_same" => {
            let cid = std::fs::read_to_string(state.join("cid.txt")).unwrap();
            store
                .learning()
                .promote_candidate(&store, cid.trim(), &format!("Promoted/p-{id}.md"))
                .is_ok()
        }
        other => panic!("unknown role: {other}"),
    };

    let marker = state.join(format!("result_{role}_{id}.txt"));
    std::fs::write(marker, if ok { "OK" } else { "ERR" }).unwrap();
}

fn run_workers(role: &str, count: usize, vault: &Path, state: &Path) -> usize {
    let flag = state.join("go.flag");
    let _ = std::fs::remove_file(&flag);
    let children: Vec<Child> = (0..count)
        .map(|i| spawn_worker(role, i, vault, state))
        .collect();
    std::fs::write(&flag, "go").unwrap();
    for mut c in children {
        let st = c.wait().unwrap();
        assert!(st.success(), "worker crashed: {:?}", st);
    }
    (0..count)
        .filter(|i| {
            std::fs::read_to_string(state.join(format!("result_{role}_{i}.txt")))
                .unwrap_or_default()
                == "OK"
        })
        .count()
}

#[test]
fn concurrent_process_memory_creation_and_updates() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let store = BrainStore::open(vault.path(), Some(state.path()), false, Vec::new()).unwrap();
    store.init(false).unwrap();

    // 1. Concurrent creation of 6 different memories
    let wins = run_workers("create_distinct", 6, vault.path(), state.path());
    assert_eq!(wins, 6);
    for i in 0..6 {
        assert!(store.recall(&format!("Notes/p-{i}.md")).is_ok());
    }

    // 2. Concurrent updates to the SAME memory revision
    store
        .remember(RememberRequest {
            rel_path: "Notes/shared.md".into(),
            title: "Shared".into(),
            content: "v1".into(),
            memory_type: MemoryType::Semantic,
            scope: Scope::Project,
            project_id: Some("proj-c".into()),
            tags: vec![],
            provenance: Provenance::User,
            sources: vec![],
        })
        .unwrap();
    let wins = run_workers("update_same_rev", 6, vault.path(), state.path());
    assert_eq!(wins, 1, "exactly one concurrent revision update must win");
    assert_eq!(store.recall("Notes/shared.md").unwrap().record.revision, 2);

    // 3. Concurrent updates to 6 DIFFERENT memories
    for i in 0..6 {
        store
            .remember(RememberRequest {
                rel_path: format!("Notes/d-{i}.md"),
                title: format!("Init {i}"),
                content: "v1".into(),
                memory_type: MemoryType::Semantic,
                scope: Scope::Project,
                project_id: Some("proj-c".into()),
                tags: vec![],
                provenance: Provenance::User,
                sources: vec![],
            })
            .unwrap();
    }
    let wins = run_workers("update_distinct", 6, vault.path(), state.path());
    assert_eq!(wins, 6);
    for i in 0..6 {
        assert_eq!(
            store
                .recall(&format!("Notes/d-{i}.md"))
                .unwrap()
                .record
                .revision,
            2
        );
    }
}

#[test]
fn concurrent_process_task_claim_handover_and_stale_generation() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let store = BrainStore::open(vault.path(), Some(state.path()), false, Vec::new()).unwrap();
    let ops = store.ops();
    let mut proj = detect_project(vault.path(), &BTreeMap::new());
    proj.id = "proj-c".into();

    // 4. Simultaneous task claims (6 processes)
    let task = ops
        .create_task("proj-c", "RaceTask", "obj", 1, vec![], vec![], vec![])
        .unwrap();
    std::fs::write(state.path().join("task_id.txt"), &task.id).unwrap();
    let wins = run_workers("claim_task", 6, vault.path(), state.path());
    assert_eq!(wins, 1, "exactly one process may claim the task");
    let claimed = ops.get_task(&task.id).unwrap();
    assert_eq!(claimed.ownership_generation, 1);

    // Stale ownership generation rejection
    let stale_err = ops.update_task(
        &task.id,
        0,
        claimed.revision,
        None,
        Some("b".into()),
        None,
        None,
    );
    assert!(stale_err.is_err(), "stale ownership generation must fail");

    // 5. Concurrent handover acceptance (6 processes)
    let source_harness = claimed.assigned_harness.clone().unwrap();
    let (ho, ho_tok) = ops
        .create_handover(
            &source_harness,
            "codex",
            &task.id,
            &proj,
            vec!["finish".into()],
            vec![],
            None,
            300,
        )
        .unwrap();
    std::fs::write(state.path().join("ho_id.txt"), &ho.handover_id).unwrap();
    std::fs::write(state.path().join("ho_tok.txt"), &ho_tok).unwrap();
    for i in 0..6 {
        let (s, _) = ops
            .start_bound_session("codex", &proj, Some(task.id.clone()))
            .unwrap();
        std::fs::write(state.path().join(format!("sess_{i}.txt")), &s.session_id).unwrap();
    }
    let wins = run_workers("accept_handover", 6, vault.path(), state.path());
    assert_eq!(wins, 1, "exactly one process may accept the handover");
    assert_eq!(
        ops.inspect_handover(&ho.handover_id).unwrap().status,
        HandoverStatus::Accepted
    );
    assert_eq!(ops.get_task(&task.id).unwrap().ownership_generation, 2);
}

#[test]
fn concurrent_process_learning_and_external_edit_conflict() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let store = BrainStore::open(vault.path(), Some(state.path()), false, Vec::new()).unwrap();
    store.init(false).unwrap();
    let ls = store.learning();

    // 6. Concurrent identical learning submissions deduplicate
    let wins = run_workers("learn_identical", 4, vault.path(), state.path());
    assert_eq!(wins, 4);
    let cands = ls.list_candidates(Some("proj-c")).unwrap();
    assert_eq!(cands.len(), 1, "identical claims must deduplicate");

    // 7. Concurrent distinct learning submissions preserve all
    let wins = run_workers("learn_distinct", 4, vault.path(), state.path());
    assert_eq!(wins, 4);
    let cands = ls.list_candidates(Some("proj-c")).unwrap();
    assert_eq!(cands.len(), 5);

    // Concurrent promotion of the same approved candidate must NOT duplicate notes
    let target = cands[0].clone();
    let verified = ls
        .verify_candidate(
            &target.candidate_id,
            target.revision,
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
    ls.approve_candidate(&target.candidate_id, verified.revision)
        .unwrap();
    std::fs::write(state.path().join("cid.txt"), &target.candidate_id).unwrap();
    let wins = run_workers("promote_same", 4, vault.path(), state.path());
    assert_eq!(wins, 4); // idempotent returns Ok(c)
    let promoted = ls.get_candidate(&target.candidate_id).unwrap();
    assert_eq!(promoted.status, CandidateStatus::Promoted);
    let promoted_files: Vec<_> = walkdir::WalkDir::new(vault.path().join("Promoted"))
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .collect();
    assert_eq!(
        promoted_files.len(),
        1,
        "must create only one promoted note"
    );

    // 8. External Markdown edit during update is rejected
    store
        .remember(RememberRequest {
            rel_path: "Notes/ext.md".into(),
            title: "External".into(),
            content: "Original".into(),
            memory_type: MemoryType::Semantic,
            scope: Scope::Project,
            project_id: Some("proj-c".into()),
            tags: vec![],
            provenance: Provenance::User,
            sources: vec![],
        })
        .unwrap();
    let disk_path = vault.path().join("Notes/ext.md");
    let mut raw = std::fs::read_to_string(&disk_path).unwrap();
    raw.push_str("\nExternal user edit in Obsidian.\n");
    std::fs::write(&disk_path, raw).unwrap();

    let err = store.update(UpdateRequest {
        rel_path: "Notes/ext.md".into(),
        expected_revision: 1,
        title: Some("Overwrite".into()),
        content: None,
        tags: None,
        verification_status: None,
        archived: None,
    });
    assert!(err.is_err(), "external edit must prevent silent overwrite");
}

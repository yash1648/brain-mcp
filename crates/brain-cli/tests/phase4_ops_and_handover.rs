use std::collections::BTreeMap;
use std::process::Command;

use tempfile::TempDir;

use brain_core::CoreError;
use brain_core::ops::{
    CheckpointV2, GitDriftClass, HandoverStatus, TaskStatus, evaluate_git_drift,
};
use brain_core::project::detect_project;
use brain_storage::{BrainStore, StorageError};

fn setup() -> (TempDir, TempDir, TempDir, BrainStore) {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let repo = TempDir::new().unwrap();
    let store = BrainStore::open(vault.path(), Some(state.path()), false, Vec::new()).unwrap();
    store.init(false).unwrap();
    (vault, state, repo, store)
}

#[test]
fn six_pair_cross_harness_handover_chain_and_double_accept_prevention() {
    let (_vault, _state, repo, store) = setup();
    let proj = detect_project(repo.path(), &BTreeMap::new());
    let ops = store.ops();

    let task = ops
        .create_task(
            &proj.id,
            "Cross-Harness Continuity",
            "Pass task cleanly across all 6 harnesses",
            1,
            vec!["All 6 handovers succeed".into()],
            vec![],
            vec!["src/lib.rs".into()],
        )
        .unwrap();

    // Start with AGY
    let s0 = ops
        .start_session("agy", &proj, Some(task.id.clone()))
        .unwrap();
    let mut cur_task = ops
        .claim_task(&task.id, "agy", &s0.session_id, 3600, false)
        .unwrap();
    assert_eq!(cur_task.ownership_generation, 1);

    let pairs = [
        ("agy", "codex"),
        ("codex", "claude"),
        ("claude", "opencode"),
        ("opencode", "hermes"),
        ("hermes", "pi"),
        ("pi", "agy"),
    ];

    for (src, dst) in pairs {
        // Save CheckpointV2 from current owner
        let cp = ops
            .save_checkpoint_v2(CheckpointV2 {
                checkpoint_id: String::new(),
                sequence: 0,
                task_id: Some(cur_task.id.clone()),
                project_id: proj.id.clone(),
                harness: src.into(),
                session_id: cur_task.assigned_session.clone().unwrap(),
                ownership_generation: cur_task.ownership_generation,
                objective: format!("Handover {src} -> {dst}"),
                completed_milestones: vec![format!("Done in {src}")],
                implementation_state: "clean".into(),
                relevant_files: vec!["src/lib.rs".into()],
                git_branch: proj.branch.clone(),
                git_commit: proj.commit.clone(),
                working_tree_fingerprint: "fp0".into(),
                untracked_files: vec![],
                verified_test_commands: vec!["cargo test".into()],
                agent_observations: vec![],
                known_failures: vec![],
                remaining_work: vec![format!("Continue in {dst}")],
                important_decisions: vec!["ADR-0006".into()],
                acceptance_criteria: vec![],
                timestamp: chrono::Utc::now(),
                content_hash: String::new(),
            })
            .unwrap();
        assert!(!cp.checkpoint_id.is_empty());

        let (pkg, acceptance_token) = ops
            .create_handover(
                src,
                dst,
                &cur_task.id,
                &proj,
                vec![format!("Resume in {dst}")],
                vec!["ADR-0006".into()],
                Some("passed".into()),
                3600,
            )
            .unwrap();

        let next_sess = ops
            .start_session(dst, &proj, Some(cur_task.id.clone()))
            .unwrap();
        let (accepted_pkg, next_task) = ops
            .accept_handover(
                &pkg.handover_id,
                dst,
                &next_sess.session_id,
                &acceptance_token,
            )
            .unwrap();
        assert_eq!(accepted_pkg.status, HandoverStatus::Accepted);
        assert_eq!(next_task.assigned_harness.as_deref(), Some(dst));
        assert_eq!(
            next_task.ownership_generation,
            cur_task.ownership_generation + 1
        );

        // Double acceptance MUST fail
        let double = ops.accept_handover(
            &pkg.handover_id,
            dst,
            &next_sess.session_id,
            &acceptance_token,
        );
        assert!(double.is_err());

        // Stale owner (old generation) MUST be rejected
        let stale = ops.update_task(
            &cur_task.id,
            cur_task.ownership_generation,
            cur_task.revision,
            Some(TaskStatus::InProgress),
            None,
            None,
            None,
        );
        assert!(matches!(
            stale,
            Err(StorageError::Core(CoreError::RevisionConflict { .. }))
        ));

        cur_task = next_task;
    }

    // Complete final task with verified evidence
    let in_prog = ops
        .update_task(
            &cur_task.id,
            cur_task.ownership_generation,
            cur_task.revision,
            Some(TaskStatus::InProgress),
            None,
            None,
            None,
        )
        .unwrap();
    let done = ops
        .update_task(
            &in_prog.id,
            in_prog.ownership_generation,
            in_prog.revision,
            Some(TaskStatus::Completed),
            None,
            Some("All 6 cross-harness handovers verified".into()),
            None,
        )
        .unwrap();
    assert_eq!(done.status, TaskStatus::Completed);
}

#[test]
fn failure_injection_git_drift_and_advisory_file_conflict() {
    let (_vault, _state, repo, store) = setup();
    Command::new("git")
        .arg("-C")
        .arg(repo.path())
        .args(["init", "-b", "main"])
        .output()
        .unwrap();
    Command::new("git")
        .arg("-C")
        .arg(repo.path())
        .args(["config", "user.email", "t@t.local"])
        .output()
        .unwrap();
    Command::new("git")
        .arg("-C")
        .arg(repo.path())
        .args(["config", "user.name", "Tester"])
        .output()
        .unwrap();
    std::fs::write(repo.path().join("a.txt"), "v1\n").unwrap();
    Command::new("git")
        .arg("-C")
        .arg(repo.path())
        .args(["add", "."])
        .output()
        .unwrap();
    Command::new("git")
        .arg("-C")
        .arg(repo.path())
        .args(["commit", "-m", "init"])
        .output()
        .unwrap();

    let proj1 = detect_project(repo.path(), &BTreeMap::new());
    let (fp1, _, _) = brain_core::ops::working_tree_fingerprint(repo.path());

    // Modify working tree -> Compatible drift
    std::fs::write(repo.path().join("a.txt"), "v2\n").unwrap();
    let proj2 = detect_project(repo.path(), &BTreeMap::new());
    let d_compat = evaluate_git_drift(
        proj1.branch.as_deref(),
        proj1.commit.as_deref(),
        &fp1,
        &["a.txt".into()],
        &proj2,
    );
    assert_eq!(d_compat.classification, GitDriftClass::Compatible);

    // Switch branch -> Incompatible drift
    Command::new("git")
        .arg("-C")
        .arg(repo.path())
        .args(["checkout", "-b", "feature"])
        .output()
        .unwrap();
    let proj3 = detect_project(repo.path(), &BTreeMap::new());
    let d_incompat = evaluate_git_drift(
        proj1.branch.as_deref(),
        proj1.commit.as_deref(),
        &fp1,
        &["a.txt".into()],
        &proj3,
    );
    assert_eq!(d_incompat.classification, GitDriftClass::Incompatible);

    // Advisory file conflict detection between concurrent tasks
    let ops = store.ops();
    let t1 = ops
        .create_task(
            &proj1.id,
            "T1",
            "O1",
            1,
            vec![],
            vec![],
            vec!["shared.rs".into()],
        )
        .unwrap();
    let t2 = ops
        .create_task(
            &proj1.id,
            "T2",
            "O2",
            1,
            vec![],
            vec![],
            vec!["shared.rs".into()],
        )
        .unwrap();
    ops.claim_task(&t1.id, "agy", "s1", 3600, false).unwrap();
    let conflict = ops.claim_task(&t2.id, "codex", "s2", 3600, false);
    assert!(conflict.is_err());
}

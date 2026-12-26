use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use brain_core::checkpoint::SessionCheckpoint;
use brain_core::learning::{CandidateCategory, EvidenceItem, EvidenceKind, RetrievalFeedback};
use brain_core::model::{MemoryType, Provenance, Scope};
use brain_core::ops::{CheckpointV2, HandoverStatus, TaskStatus};
use brain_core::project::detect_project;
use brain_storage::backup::{create_full_backup, restore_full_backup, verify_backup};
use brain_storage::search::SearchQuery;
use brain_storage::{BrainStore, RememberRequest};
use tempfile::TempDir;

#[test]
fn dr_fault_child_entrypoint() {
    let Ok(backup_dir) = std::env::var("BRAIN_DR_BACKUP") else {
        return;
    };
    let tv = Path::new(&std::env::var("BRAIN_DR_TARGET_VAULT").unwrap()).to_path_buf();
    let ts = Path::new(&std::env::var("BRAIN_DR_TARGET_STATE").unwrap()).to_path_buf();
    let _ = restore_full_backup(Path::new(&backup_dir), &tv, &ts, false, true);
}

#[test]
fn full_backup_clean_room_restore_excludes_secrets_and_rejects_corruption() {
    let src_vault = TempDir::new().unwrap();
    let src_state = TempDir::new().unwrap();
    let backup_dir = TempDir::new().unwrap();
    let store =
        BrainStore::open(src_vault.path(), Some(src_state.path()), false, Vec::new()).unwrap();
    store.init(false).unwrap();

    let mut proj = detect_project(src_vault.path(), &BTreeMap::new());
    proj.id = "proj-dr".into();

    // 1. Markdown memories
    store
        .remember(RememberRequest {
            rel_path: "Decisions/dr-rule.md".into(),
            title: "DR Rule".into(),
            content: "Always verify backups with blake3 checksums.".into(),
            memory_type: MemoryType::Decision,
            scope: Scope::Project,
            project_id: Some("proj-dr".into()),
            tags: vec!["dr".into()],
            provenance: Provenance::User,
            sources: vec![],
        })
        .unwrap();

    // 2. Tasks, sessions, checkpoints, handovers
    let ops = store.ops();
    let task = ops
        .create_task(
            "proj-dr",
            "DR Task",
            "verify restore",
            1,
            vec![],
            vec![],
            vec![],
        )
        .unwrap();
    let (sess, sess_tok) = ops
        .start_bound_session("agy", &proj, Some(task.id.clone()))
        .unwrap();
    ops.claim_task(&task.id, "agy", &sess.session_id, 600, false)
        .unwrap();
    store
        .save_checkpoint(SessionCheckpoint {
            project_id: "proj-dr".into(),
            harness: "agy".into(),
            session_id: sess.session_id.clone(),
            objective: "dr test".into(),
            git_branch: None,
            git_commit: None,
            working_tree_dirty: None,
            completed_work: vec!["saved v1".into()],
            modified_files: vec![],
            test_results: None,
            known_blockers: vec![],
            next_actions: vec![],
            acceptance_criteria: vec![],
            timestamp: chrono::Utc::now(),
            revision: 1,
            superseded: false,
        })
        .unwrap();
    let cp2 = ops
        .save_checkpoint_v2(CheckpointV2 {
            checkpoint_id: String::new(),
            sequence: 0,
            task_id: Some(task.id.clone()),
            project_id: "proj-dr".into(),
            harness: "agy".into(),
            session_id: sess.session_id.clone(),
            ownership_generation: 1,
            objective: "dr v2".into(),
            completed_milestones: vec![],
            implementation_state: "ready".into(),
            relevant_files: vec![],
            git_branch: None,
            git_commit: None,
            working_tree_fingerprint: "fp".into(),
            untracked_files: vec![],
            verified_test_commands: vec![],
            agent_observations: vec![],
            known_failures: vec![],
            remaining_work: vec![],
            important_decisions: vec![],
            acceptance_criteria: vec![],
            timestamp: chrono::Utc::now(),
            content_hash: String::new(),
        })
        .unwrap();
    let (ho, ho_tok) = ops
        .create_handover(
            "agy",
            "codex",
            &task.id,
            &proj,
            vec!["resume".into()],
            vec![],
            None,
            600,
        )
        .unwrap();

    // 3. Learning candidate + promotion + feedback
    let ls = store.learning();
    let cand = ls
        .submit_candidate(
            Some("proj-dr".into()),
            Scope::Project,
            "agy",
            Some(sess.session_id.clone()),
            Some(task.id.clone()),
            CandidateCategory::ProjectFact,
            "Backup excludes harness configs",
            "Portable backups exclude harness-backups and plaintext tokens.",
            vec![EvidenceItem {
                kind: EvidenceKind::FileReference,
                reference: "backup.rs".into(),
                content_hash: None,
                git_revision: None,
                verified_independently: false,
                timestamp: chrono::Utc::now(),
            }],
            vec![],
        )
        .unwrap();
    let ver = ls
        .verify_candidate(
            &cand.candidate_id,
            cand.revision,
            EvidenceItem {
                kind: EvidenceKind::FileReference,
                reference: "backup.rs".into(),
                content_hash: None,
                git_revision: None,
                verified_independently: true,
                timestamp: chrono::Utc::now(),
            },
        )
        .unwrap();
    ls.approve_candidate(&cand.candidate_id, ver.revision)
        .unwrap();
    ls.promote_candidate(&store, &cand.candidate_id, "Promoted/dr-fact.md")
        .unwrap();
    ls.submit_feedback(RetrievalFeedback {
        feedback_id: "fb-dr-1".into(),
        query_hash: "qhash".into(),
        retrieved_ids: vec!["Decisions/dr-rule.md".into()],
        selected_ids: vec!["Decisions/dr-rule.md".into()],
        useful: true,
        missing_knowledge: None,
        incorrect_or_stale: None,
        source_correct: true,
        project_scope_correct: true,
        harness: "agy".into(),
        timestamp: chrono::Utc::now(),
    })
    .unwrap();

    // 4. Skill approval
    let skills_root = TempDir::new().unwrap();
    let skill_dir = skills_root.path().join("dr-skill");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: dr-skill\ndescription: DR test skill\n---\n\n# DR Skill\n",
    )
    .unwrap();
    let skills = store.skills();
    skills
        .discover(&[brain_storage::skills::SkillDiscoveryRoot {
            harness: "agy".into(),
            path: skills_root.path().to_path_buf(),
        }])
        .unwrap();
    skills.approve_skill("dr-skill").unwrap();

    // 5. Sensitive harness-backups & bin-backup placed in state_dir must be excluded
    let harness_bak = store.state_paths.base_dir.join("harness-backups/codex");
    std::fs::create_dir_all(&harness_bak).unwrap();
    std::fs::write(
        harness_bak.join("secret-config.toml"),
        "api_key = \"sk-secret\"",
    )
    .unwrap();
    let bin_bak = store.state_paths.base_dir.join("bin-backup");
    std::fs::create_dir_all(&bin_bak).unwrap();
    std::fs::write(bin_bak.join("brain.prev"), b"binary").unwrap();

    let expected_md_hash =
        blake3::hash(&std::fs::read(src_vault.path().join("Decisions/dr-rule.md")).unwrap())
            .to_hex()
            .to_string();

    // Create & verify full backup
    let manifest = create_full_backup(
        src_vault.path(),
        &store.state_paths.base_dir,
        backup_dir.path(),
    )
    .unwrap();
    assert!(manifest.includes_operational_state);
    verify_backup(backup_dir.path()).unwrap();

    // Assert exclusion of harness-backups, bin-backup, and plaintext tokens
    for sf in &manifest.state_files {
        assert!(!sf.rel_path.contains("harness-backups"));
        assert!(!sf.rel_path.contains("bin-backup"));
    }
    for entry in walkdir::WalkDir::new(backup_dir.path())
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
    {
        let content = std::fs::read_to_string(entry.path()).unwrap_or_default();
        assert!(
            !content.contains(&sess_tok),
            "plaintext session token leaked in backup"
        );
        assert!(
            !content.contains(&ho_tok),
            "plaintext handover token leaked in backup"
        );
        assert!(
            !content.contains("sk-secret"),
            "harness config leaked in backup"
        );
    }

    // Restore into a completely fresh vault and state directory
    let dst_vault = TempDir::new().unwrap();
    let dst_state = TempDir::new().unwrap();
    let dst_store =
        BrainStore::open(dst_vault.path(), Some(dst_state.path()), false, Vec::new()).unwrap();
    let plan = restore_full_backup(
        backup_dir.path(),
        dst_vault.path(),
        &dst_store.state_paths.base_dir,
        false,
        true,
    )
    .unwrap();
    assert!(!plan.dry_run);
    assert_eq!(plan.to_create.len(), 2);

    // Rebuild SQLite index from restored vault
    let idx = dst_store.index(true).unwrap();
    assert_eq!(idx.indexed, 2);
    let hits = dst_store
        .search(&SearchQuery {
            query: "blake3".into(),
            project_id: Some("proj-dr".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hits.len(), 1);

    // Verify Markdown hash, task, session, checkpoints, handover, learning, skill approval
    let restored_md_hash =
        blake3::hash(&std::fs::read(dst_vault.path().join("Decisions/dr-rule.md")).unwrap())
            .to_hex()
            .to_string();
    assert_eq!(restored_md_hash, expected_md_hash);

    let dst_ops = dst_store.ops();
    let r_task = dst_ops.get_task(&task.id).unwrap();
    assert_eq!(r_task.ownership_generation, 1);
    assert_eq!(r_task.status, TaskStatus::HandoffPending);
    assert!(
        dst_ops
            .verify_session_token(&sess.session_id, &sess_tok)
            .is_ok()
    );
    assert!(
        dst_store
            .load_checkpoint("proj-dr", Some(&sess.session_id))
            .unwrap()
            .is_some()
    );
    assert_eq!(
        dst_ops.list_checkpoints_v2("proj-dr").unwrap()[0].checkpoint_id,
        cp2.checkpoint_id
    );
    assert_eq!(
        dst_ops.inspect_handover(&ho.handover_id).unwrap().status,
        HandoverStatus::Pending
    );

    let dst_ls = dst_store.learning();
    assert!(
        dst_ls
            .get_candidate(&cand.candidate_id)
            .unwrap()
            .promoted_path
            .is_some()
    );
    assert!(
        dst_store
            .state_paths
            .base_dir
            .join("learning/audit.jsonl")
            .exists()
    );
    assert_eq!(dst_ls.health().unwrap().feedback_count, 1);

    // Skill approval survives restore & re-discovery
    let dst_skills = dst_store.skills();
    dst_skills
        .discover(&[brain_storage::skills::SkillDiscoveryRoot {
            harness: "agy".into(),
            path: skills_root.path().to_path_buf(),
        }])
        .unwrap();
    let r_skill = dst_skills.get("dr-skill").unwrap().unwrap();
    assert_eq!(r_skill.trust, brain_core::skills::SkillTrust::Verified);

    // Interrupted restore test: abort mid-restore, then complete cleanly
    let int_vault = TempDir::new().unwrap();
    let int_state = TempDir::new().unwrap();
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "dr_fault_child_entrypoint", "--nocapture"])
        .env("BRAIN_FAULT_POINT", "atomic_write_before_persist")
        .env("BRAIN_DR_BACKUP", backup_dir.path())
        .env("BRAIN_DR_TARGET_VAULT", int_vault.path())
        .env("BRAIN_DR_TARGET_STATE", int_state.path())
        .output()
        .unwrap();
    assert!(!out.status.success() && out.status.code().is_none());
    assert!(!int_vault.path().join("Decisions/dr-rule.md").exists());
    let retry_plan = restore_full_backup(
        backup_dir.path(),
        int_vault.path(),
        int_state.path(),
        false,
        true,
    )
    .unwrap();
    assert_eq!(retry_plan.to_create.len(), 2);

    // Corrupted backup rejection
    let corrupt_dir = TempDir::new().unwrap();
    create_full_backup(
        src_vault.path(),
        &store.state_paths.base_dir,
        corrupt_dir.path(),
    )
    .unwrap();
    std::fs::write(
        corrupt_dir.path().join("files/Decisions/dr-rule.md"),
        "tampered",
    )
    .unwrap();
    assert!(verify_backup(corrupt_dir.path()).is_err());
    assert!(
        restore_full_backup(
            corrupt_dir.path(),
            dst_vault.path(),
            &dst_store.state_paths.base_dir,
            false,
            true,
        )
        .is_err()
    );
}

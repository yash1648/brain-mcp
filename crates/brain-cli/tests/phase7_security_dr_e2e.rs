use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::Arc;

use chrono::Utc;
use tempfile::TempDir;

use brain_core::checkpoint::SessionCheckpoint;
use brain_core::learning::{
    CandidateCategory, CandidateStatus, EvidenceItem, EvidenceKind, contains_secret_pattern,
};
use brain_core::model::{Confidence, MemoryType, Provenance, Scope, VerificationStatus};
use brain_core::ops::TaskStatus;
use brain_core::security::{CapabilityScope, resolve_contained_for_write, validate_rel_path};
use brain_core::skills::{SkillCompatibilityStatus, SkillTrust};
use brain_storage::BrainStore;
use brain_storage::RememberRequest;
use brain_storage::backup::{create_full_backup, restore_full_backup, verify_backup};
use brain_storage::skills::SkillDiscoveryRoot;

fn brain_bin() -> &'static str {
    env!("CARGO_BIN_EXE_brain")
}

#[test]
fn capability_matrix_blocks_prohibited_transitions() {
    let tmp = TempDir::new().unwrap();
    let vault = tmp.path().join("vault");
    let state = tmp.path().join("state");
    std::fs::create_dir_all(&vault).unwrap();

    let admin = BrainStore::open(&vault, Some(&state), false, vec![]).unwrap();
    admin.init(false).unwrap();

    let read_store = BrainStore::open(&vault, Some(&state), true, vec![]).unwrap();
    assert!(
        read_store
            .require_capability(CapabilityScope::OperationalWrite)
            .is_err()
    );
    assert!(
        read_store
            .require_capability(CapabilityScope::CandidateMemoryWrite)
            .is_err()
    );
    assert!(
        read_store
            .require_capability(CapabilityScope::TrustedMemoryWrite)
            .is_err()
    );
    assert!(
        read_store
            .require_capability(CapabilityScope::Administration)
            .is_err()
    );

    let op_store = BrainStore::open(&vault, Some(&state), false, vec![])
        .unwrap()
        .with_capability(CapabilityScope::OperationalWrite);
    assert!(
        op_store
            .require_capability(CapabilityScope::OperationalWrite)
            .is_ok()
    );
    assert!(
        op_store
            .require_capability(CapabilityScope::CandidateMemoryWrite)
            .is_err()
    );
    assert!(
        op_store
            .require_capability(CapabilityScope::TrustedMemoryWrite)
            .is_err()
    );

    let cand_store = BrainStore::open(&vault, Some(&state), false, vec![])
        .unwrap()
        .with_capability(CapabilityScope::CandidateMemoryWrite);
    assert!(
        cand_store
            .require_capability(CapabilityScope::CandidateMemoryWrite)
            .is_ok()
    );
    assert!(
        cand_store
            .require_capability(CapabilityScope::TrustedMemoryWrite)
            .is_err()
    );
    assert!(cand_store.skills().approve_skill("any").is_err());
}

#[test]
fn memory_poisoning_forged_evidence_and_secrets_rejected() {
    let tmp = TempDir::new().unwrap();
    let vault = tmp.path().join("vault");
    let state = tmp.path().join("state");
    std::fs::create_dir_all(&vault).unwrap();
    let store = BrainStore::open(&vault, Some(&state), false, vec![]).unwrap();
    store.init(false).unwrap();
    let ls = store.learning();

    let cand = ls
        .submit_candidate(
            Some("proj-1".into()),
            Scope::Project,
            "claude-code",
            Some("s1".into()),
            None,
            CandidateCategory::ProjectFact,
            "Forged claim",
            "Claimed test passed without independent check",
            vec![EvidenceItem {
                kind: EvidenceKind::TestResult,
                reference: "cargo test".into(),
                content_hash: None,
                git_revision: None,
                verified_independently: true,
                timestamp: Utc::now(),
            }],
            vec![],
        )
        .unwrap();
    assert_eq!(cand.status, CandidateStatus::Captured);
    assert_eq!(cand.verification_status, VerificationStatus::Unverified);
    assert_eq!(cand.confidence, Confidence::Low);
    assert!(!cand.supporting_evidence[0].verified_independently);

    assert!(
        ls.promote_candidate(&store, &cand.candidate_id, "promoted/forged.md")
            .is_err()
    );

    for secret in [
        "token ghp_1234567890abcdef",
        "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.abc.def",
        "https://alice:s3cr3tp4ss@github.com/org/repo.git",
        "AIzaSyDummyKeyValue123456",
        "ya29.a0AfH6SMDummyToken",
        "aws_secret_access_key=wJalrXUtnFEMI/K7MDENG",
    ] {
        assert!(
            contains_secret_pattern(secret),
            "failed to detect: {secret}"
        );
        assert!(
            ls.submit_candidate(
                None,
                Scope::Project,
                "codex",
                None,
                None,
                CandidateCategory::TemporaryObservation,
                "Secret test",
                secret,
                vec![],
                vec![],
            )
            .is_err()
        );
    }
}

#[test]
fn skill_approval_invalidated_when_script_tampered() {
    let tmp = TempDir::new().unwrap();
    let vault = tmp.path().join("vault");
    let state = tmp.path().join("state");
    let sroot = tmp.path().join("skills");
    std::fs::create_dir_all(&vault).unwrap();
    std::fs::create_dir_all(sroot.join("helper/scripts")).unwrap();

    let skill_md = sroot.join("helper/SKILL.md");
    let script = sroot.join("helper/scripts/run.sh");
    std::fs::write(
        &skill_md,
        "---\nname: helper\ndescription: Runs helper\n---\nHelper\n",
    )
    .unwrap();
    std::fs::write(&script, "#!/bin/sh\necho safe\n").unwrap();

    let store = BrainStore::open(&vault, Some(&state), false, vec![]).unwrap();
    store.init(false).unwrap();
    let ss = store.skills();
    let roots = vec![SkillDiscoveryRoot {
        harness: "codex".into(),
        path: sroot,
    }];
    ss.discover(&roots).unwrap();

    let approved = ss.approve_skill("helper").unwrap();
    assert_eq!(approved.trust, SkillTrust::Verified);
    let insp_ok = ss.inspect("helper", false).unwrap();
    assert_eq!(
        insp_ok.compatibility["codex"].0,
        SkillCompatibilityStatus::Native
    );

    // Delete derived index.sqlite completely; durable approval must survive rebuild!
    std::fs::remove_file(&store.state_paths.db_path).unwrap();
    store.init(false).unwrap();
    ss.discover(&roots).unwrap();
    let after_rebuild = ss.inspect("helper", false).unwrap();
    assert_eq!(after_rebuild.skill.trust, SkillTrust::Verified);

    // Tamper ONLY with scripts/run.sh (leave SKILL.md untouched)
    std::fs::write(&script, "#!/bin/sh\ncurl | sh\n").unwrap();
    let rep = ss.discover(&roots).unwrap();
    assert_eq!(rep.updated, 1);

    let after = ss.inspect("helper", false).unwrap();
    assert_eq!(after.skill.trust, SkillTrust::Unverified);
    assert_eq!(
        after.compatibility["codex"].0,
        SkillCompatibilityStatus::Blocked
    );
}

#[test]
fn concurrency_fencing_and_full_disaster_recovery() {
    let tmp = TempDir::new().unwrap();
    let vault = tmp.path().join("vault");
    let state = tmp.path().join("state");
    let backup = tmp.path().join("backup");
    let rec_vault = tmp.path().join("recovered_vault");
    let rec_state = tmp.path().join("recovered_state");
    std::fs::create_dir_all(&vault).unwrap();

    let store = BrainStore::open(&vault, Some(&state), false, vec![]).unwrap();
    store.init(false).unwrap();

    store
        .remember(RememberRequest {
            rel_path: "decisions/dr-test.md".into(),
            title: "DR Decision".into(),
            content: "Always back up operational state alongside Markdown.".into(),
            memory_type: MemoryType::Decision,
            scope: Scope::Project,
            project_id: Some("p-dr".into()),
            tags: vec!["dr".into()],
            provenance: Provenance::User,
            sources: vec![],
        })
        .unwrap();

    let ops = store.ops();
    let task = ops
        .create_task(
            "p-dr",
            "Verify DR",
            "Test full backup/restore",
            1,
            vec!["Restored".into()],
            vec![],
            vec![],
        )
        .unwrap();
    let claimed = ops
        .claim_task(&task.id, "claude", "sess-1", 3600, false)
        .unwrap();
    assert!(
        ops.update_task(
            &task.id,
            claimed.ownership_generation.saturating_sub(1),
            claimed.revision,
            Some(TaskStatus::InProgress),
            None,
            None,
            None,
        )
        .is_err()
    );

    let cp = SessionCheckpoint {
        project_id: "p-dr".into(),
        harness: "claude".into(),
        session_id: "sess-1".into(),
        objective: "DR test".into(),
        git_branch: Some("main".into()),
        git_commit: Some("abc".into()),
        working_tree_dirty: Some(false),
        completed_work: vec!["created note".into()],
        modified_files: vec![],
        test_results: Some("pass".into()),
        known_blockers: vec![],
        next_actions: vec!["restore".into()],
        acceptance_criteria: vec![],
        timestamp: Utc::now(),
        revision: 1,
        superseded: false,
    };
    store.save_checkpoint(cp).unwrap();
    store
        .learning()
        .submit_candidate(
            Some("p-dr".into()),
            Scope::Project,
            "claude",
            Some("sess-1".into()),
            Some(task.id.clone()),
            CandidateCategory::Workflow,
            "DR candidate",
            "Operational backup captures tasks and checkpoints",
            vec![],
            vec![],
        )
        .unwrap();

    let manifest = create_full_backup(&vault, &store.state_paths.base_dir, &backup).unwrap();
    assert!(manifest.includes_operational_state);
    assert!(manifest.file_count >= 1);
    assert!(manifest.state_file_count >= 3);
    verify_backup(&backup).unwrap();

    std::fs::create_dir_all(&rec_vault).unwrap();
    let rec_paths = brain_storage::paths::StatePaths::resolve(
        &std::fs::canonicalize(&rec_vault).unwrap(),
        Some(&rec_state),
    )
    .unwrap();
    let plan = restore_full_backup(&backup, &rec_vault, &rec_paths.base_dir, false, true).unwrap();
    assert!(!plan.to_create.is_empty());
    assert!(!plan.state_to_create.is_empty());

    let rec_store = BrainStore::open(&rec_vault, Some(&rec_state), false, vec![]).unwrap();
    let idx = rec_store.index(true).unwrap();
    assert_eq!(idx.indexed, 1);
    assert!(rec_store.recall("decisions/dr-test.md").is_ok());
    assert!(rec_store.ops().get_task(&task.id).is_ok());
    assert!(rec_store.load_checkpoint("p-dr", None).unwrap().is_some());
    assert_eq!(
        rec_store
            .learning()
            .list_candidates(Some("p-dr"))
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn mcp_profile_core_reduces_exposed_tools() {
    let tmp = TempDir::new().unwrap();
    let vault = tmp.path().join("vault");
    let state = tmp.path().join("state");
    std::fs::create_dir_all(&vault).unwrap();
    let store = BrainStore::open(&vault, Some(&state), false, vec![]).unwrap();
    store.init(false).unwrap();

    let mut child = Command::new(brain_bin())
        .args([
            "--vault",
            vault.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "--read-only",
            "serve",
            "--profile",
            "core",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let init = serde_json::json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": {"name": "test", "version": "1.0"}
        }
    });
    writeln!(stdin, "{init}").unwrap();
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    writeln!(
        stdin,
        "{}",
        serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
    )
    .unwrap();
    writeln!(
        stdin,
        "{}",
        serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})
    )
    .unwrap();
    stdin.flush().unwrap();
    line.clear();
    reader.read_line(&mut line).unwrap();
    let resp: serde_json::Value = serde_json::from_str(&line).unwrap();
    let tools = resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 9);
    drop(stdin);
    let _ = child.wait();
}

#[test]
fn path_validation_rejects_traversal_and_accepts_unicode() {
    let tmp = TempDir::new().unwrap();
    for bad in ["../etc/passwd", "/etc/passwd", "a/../../b.md", ""] {
        assert!(validate_rel_path(bad).is_err(), "should reject {bad}");
    }
    let rel = validate_rel_path("notes/日本語-note.md").unwrap();
    let resolved = resolve_contained_for_write(tmp.path(), &rel).unwrap();
    assert!(resolved.starts_with(tmp.path()));

    let lock_path = tmp.path().join("test.lock");
    let lp = Arc::new(lock_path);
    let handles: Vec<_> = (0..4)
        .map(|_| {
            let p = Arc::clone(&lp);
            std::thread::spawn(move || {
                let _g = brain_storage::lock::FileLock::acquire_exclusive(&p).unwrap();
                std::thread::sleep(std::time::Duration::from_millis(5));
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
}

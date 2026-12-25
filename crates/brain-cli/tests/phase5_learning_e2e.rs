use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use tempfile::TempDir;

use brain_core::learning::{CandidateCategory, CandidateStatus, EvidenceItem, EvidenceKind};
use brain_core::model::Scope;
use brain_core::security::CapabilityScope;
use brain_storage::BrainStore;

fn brain_bin() -> &'static str {
    env!("CARGO_BIN_EXE_brain")
}

#[test]
fn capability_scoped_mcp_enforces_boundaries() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let v = vault.path().to_str().unwrap();
    let s = state.path().to_str().unwrap();
    Command::new(brain_bin())
        .args(["--vault", v, "--state-dir", s, "init"])
        .status()
        .unwrap();

    // Launch with candidate-memory-write: allows brain_learn & brain_checkpoint, blocks brain_remember
    let mut child = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "--capability",
            "candidate-memory-write",
            "serve",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    writeln!(
        stdin,
        "{}",
        serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"cap-test","version":"1.0"}}})
    )
    .unwrap();
    stdin.flush().unwrap();
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    writeln!(
        stdin,
        "{}",
        serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"})
    )
    .unwrap();

    // 1. brain_learn succeeds
    writeln!(
        stdin,
        "{}",
        serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"brain_learn","arguments":{"title":"Useful fact","claim":"Always use --locked","harness":"agy"}}})
    )
    .unwrap();
    stdin.flush().unwrap();
    line.clear();
    reader.read_line(&mut line).unwrap();
    let learn_resp: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(learn_resp["result"]["isError"], false);

    // 2. brain_remember MUST be blocked under candidate-memory-write
    writeln!(
        stdin,
        "{}",
        serde_json::json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"brain_remember","arguments":{"rel_path":"x.md","title":"x","content":"y"}}})
    )
    .unwrap();
    stdin.flush().unwrap();
    line.clear();
    reader.read_line(&mut line).unwrap();
    let rem_resp: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert!(rem_resp["error"].is_object() || rem_resp["result"]["isError"] == true);

    drop(stdin);
    let _ = child.wait();
}

#[test]
fn continuous_learning_lifecycle_dedup_conflict_and_security() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let store = BrainStore::open(vault.path(), Some(state.path()), false, Vec::new())
        .unwrap()
        .with_capability(CapabilityScope::Administration);
    store.init(false).unwrap();
    let ls = store.learning();

    // 1. Secret rejection
    assert!(
        ls.submit_candidate(
            Some("p1".into()),
            Scope::Project,
            "agy",
            None,
            None,
            CandidateCategory::EnvironmentFact,
            "API key",
            "Use token ghp_secret1234567890",
            vec![],
            vec![],
        )
        .is_err()
    );

    // 2. Submit candidate without independent evidence -> cannot approve
    let c1 = ls
        .submit_candidate(
            Some("p1".into()),
            Scope::Project,
            "agy",
            None,
            None,
            CandidateCategory::VerifiedSolution,
            "Use fs4::FileExt::lock",
            "In Rust 2024 fs4 1.1 uses fs4::FileExt::lock instead of lock_exclusive",
            vec![],
            vec!["crates/brain-storage/src/lock.rs".into()],
        )
        .unwrap();
    assert_eq!(c1.status, CandidateStatus::Captured);
    assert!(ls.approve_candidate(&c1.candidate_id, c1.revision).is_err());

    // 3. Verify -> Approve -> Promote (idempotent)
    let c1v = ls
        .verify_candidate(
            &c1.candidate_id,
            c1.revision,
            EvidenceItem {
                kind: EvidenceKind::TestResult,
                reference: "cargo test passed".into(),
                content_hash: None,
                git_revision: None,
                verified_independently: true,
                timestamp: chrono::Utc::now(),
            },
        )
        .unwrap();
    let c1a = ls
        .approve_candidate(&c1v.candidate_id, c1v.revision)
        .unwrap();
    let c1p = ls
        .promote_candidate(&store, &c1a.candidate_id, "Brain/Solutions/fs4-lock.md")
        .unwrap();
    assert_eq!(c1p.status, CandidateStatus::Promoted);
    assert!(vault.path().join("Brain/Solutions/fs4-lock.md").exists());

    // Idempotent second promote
    let c1p2 = ls
        .promote_candidate(&store, &c1a.candidate_id, "Brain/Solutions/fs4-lock.md")
        .unwrap();
    assert_eq!(c1p2.status, CandidateStatus::Promoted);

    // 4. Contradiction detection: same title, different claim
    let _c2 = ls
        .submit_candidate(
            Some("p1".into()),
            Scope::Project,
            "codex",
            None,
            None,
            CandidateCategory::VerifiedSolution,
            "Use fs4::FileExt::lock",
            "Actually use std::fs::File::lock directly without fs4",
            vec![],
            vec![],
        )
        .unwrap();
    let conflicts = ls.detect_conflicts(Some("p1")).unwrap();
    assert_eq!(conflicts.len(), 1);

    // 5. Dry-run consolidation
    let plan = ls.consolidate(Some("p1"), true, false).unwrap();
    assert!(plan.dry_run);
    assert_eq!(plan.conflicts_flagged, 1);
}

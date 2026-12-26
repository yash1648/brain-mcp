use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use tempfile::TempDir;

fn brain_bin() -> &'static str {
    env!("CARGO_BIN_EXE_brain")
}

fn start_mcp(
    v: &str,
    s: &str,
    cap: Option<&str>,
    cwd: &Path,
    home: &Path,
) -> (Child, ChildStdin, BufReader<ChildStdout>) {
    let mut args = vec!["--vault", v, "--state-dir", s];
    if let Some(c) = cap {
        args.extend(["--capability", c]);
    } else {
        args.push("--read-only");
    }
    args.push("serve");
    let mut child = Command::new(brain_bin())
        .args(args)
        .current_dir(cwd)
        .env("HOME", home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);
    writeln!(
        stdin,
        "{}",
        serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"p3b","version":"1"}}})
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
    stdin.flush().unwrap();
    (child, stdin, reader)
}

fn call_tool(
    stdin: &mut ChildStdin,
    reader: &mut BufReader<ChildStdout>,
    id: u64,
    name: &str,
    args: serde_json::Value,
) -> serde_json::Value {
    writeln!(
        stdin,
        "{}",
        serde_json::json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":args}})
    )
    .unwrap();
    stdin.flush().unwrap();
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

fn tool_json(resp: &serde_json::Value) -> serde_json::Value {
    let text = resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("expected tool result JSON, got: {resp}"));
    serde_json::from_str(text).unwrap()
}

fn rejected(resp: &serde_json::Value) -> bool {
    resp["error"].is_object() || resp["result"]["isError"].as_bool().unwrap_or(false)
}

#[test]
fn six_harness_isolated_install_hooks_and_preservation() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let repo = home.path().join("repo-p3b");
    std::fs::create_dir_all(&repo).unwrap();
    Command::new("git")
        .args(["init", "-q"])
        .current_dir(&repo)
        .status()
        .unwrap();

    let v = vault.path().to_str().unwrap();
    let s = state.path().to_str().unwrap();
    let h = home.path().to_str().unwrap();

    assert!(
        Command::new(brain_bin())
            .args(["--vault", v, "--state-dir", s, "init"])
            .status()
            .unwrap()
            .success()
    );

    // Seed existing user instructions and hooks that MUST be preserved
    std::fs::create_dir_all(home.path().join(".claude")).unwrap();
    std::fs::write(
        home.path().join(".claude/CLAUDE.md"),
        "# User Custom Rules\nKeep this.\n",
    )
    .unwrap();
    std::fs::write(
        home.path().join(".claude/settings.json"),
        r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"echo user-hook"}]}]}}"#,
    )
    .unwrap();
    std::fs::create_dir_all(home.path().join(".codex")).unwrap();
    std::fs::write(home.path().join(".codex/AGENTS.md"), "# Codex User Rules\n").unwrap();

    // Install twice to verify idempotency and no duplicate hooks/blocks
    for _ in 0..2 {
        for harness in ["agy", "claude", "codex", "opencode", "hermes", "pi"] {
            let out = Command::new(brain_bin())
                .args([
                    "--vault",
                    v,
                    "--state-dir",
                    s,
                    "harness",
                    "install",
                    harness,
                    "--home",
                    h,
                    "--confirm",
                ])
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "install {harness} failed: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }

    // Verify existing user instructions & hooks preserved without duplication
    let claude_md = std::fs::read_to_string(home.path().join(".claude/CLAUDE.md")).unwrap();
    assert!(claude_md.contains("# User Custom Rules"));
    assert_eq!(claude_md.matches("BEGIN BRAIN LIFECYCLE").count(), 1);

    let settings: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(home.path().join(".claude/settings.json")).unwrap(),
    )
    .unwrap();
    let starts = settings["hooks"]["SessionStart"].as_array().unwrap();
    assert_eq!(
        starts.len(),
        2,
        "must have 1 user hook + 1 managed brain hook"
    );

    // Verify each harness independently via `brain harness test <name>`
    for harness in ["agy", "claude", "codex", "opencode", "hermes", "pi"] {
        let out = Command::new(brain_bin())
            .args([
                "--vault",
                v,
                "--state-dir",
                s,
                "--json",
                "harness",
                "test",
                harness,
                "--home",
                h,
            ])
            .output()
            .unwrap();
        assert!(out.status.success());
        let res_arr: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let res = &res_arr[0];
        assert_eq!(res["config_valid"], true, "{harness}");
        assert_eq!(res["registration_present"], true, "{harness}");
        assert_eq!(res["mcp_initialized"], true, "{harness}");
        assert_eq!(res["brain_health_ok"], true, "{harness}");
    }

    // Execute the generated Claude SessionStart hook command directly in sh:
    // 1. Normal execution succeeds (exit 0)
    let hook_cmd = starts[1]["hooks"][0]["command"].as_str().unwrap();
    let hook_ok = Command::new("sh")
        .args(["-c", hook_cmd])
        .current_dir(&repo)
        .env("HOME", h)
        .env("XDG_STATE_HOME", s)
        .output()
        .unwrap();
    assert!(hook_ok.status.success(), "SessionStart hook failed");

    // 2. Recursion guard: when BRAIN_HOOK_ACTIVE=1, hook is a no-op (no stdout)
    let hook_rec = Command::new("sh")
        .args(["-c", hook_cmd])
        .current_dir(&repo)
        .env("HOME", h)
        .env("BRAIN_HOOK_ACTIVE", "1")
        .output()
        .unwrap();
    assert!(hook_rec.status.success());
    assert!(hook_rec.stdout.is_empty(), "recursive hook must be skipped");

    // 3. Failure tolerance: missing binary/vault still exits 0 (non-blocking)
    let bad_cmd = hook_cmd.replace(brain_bin(), "/nonexistent/brain-missing");
    let hook_missing = Command::new("sh").args(["-c", &bad_cmd]).output().unwrap();
    assert!(
        hook_missing.status.success(),
        "missing binary hook must not fail"
    );
}

#[test]
fn lifecycle_context_isolation_checkpoints_dedup_and_learning_boundaries() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let repo_a = home.path().join("alpha-proj");
    let repo_b = home.path().join("beta-proj");
    std::fs::create_dir_all(&repo_a).unwrap();
    std::fs::create_dir_all(&repo_b).unwrap();
    Command::new("git")
        .args(["init", "-q"])
        .current_dir(&repo_a)
        .status()
        .unwrap();
    Command::new("git")
        .args(["init", "-q"])
        .current_dir(&repo_b)
        .status()
        .unwrap();

    let v = vault.path().to_str().unwrap();
    let s = state.path().to_str().unwrap();
    assert!(
        Command::new(brain_bin())
            .args(["--vault", v, "--state-dir", s, "init"])
            .status()
            .unwrap()
            .success()
    );

    // Seed project A memories (distinct topics) and project B memory
    assert!(
        Command::new(brain_bin())
            .args([
                "--vault",
                v,
                "--state-dir",
                s,
                "remember",
                "--path",
                "Alpha/db-migration.md",
                "--title",
                "Database Migration Rule",
                "--content",
                "Use expand-contract migrations for zero-downtime Postgres schema changes.",
                "--memory-type",
                "decision",
            ])
            .current_dir(&repo_a)
            .env("HOME", home.path())
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new(brain_bin())
            .args([
                "--vault",
                v,
                "--state-dir",
                s,
                "remember",
                "--path",
                "Alpha/auth-tokens.md",
                "--title",
                "Token Binding Security",
                "--content",
                "Store only BLAKE3 hashes of session binding tokens on disk.",
                "--memory-type",
                "decision",
            ])
            .current_dir(&repo_a)
            .env("HOME", home.path())
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new(brain_bin())
            .args([
                "--vault",
                v,
                "--state-dir",
                s,
                "remember",
                "--path",
                "Beta/secret-beta.md",
                "--title",
                "Beta Only Secret",
                "--content",
                "Beta-project-only fact xylophone-991.",
                "--memory-type",
                "decision",
            ])
            .current_dir(&repo_b)
            .env("HOME", home.path())
            .status()
            .unwrap()
            .success()
    );

    // 1. Read-only mode: context works, writes rejected
    let (mut ro_child, mut ro_in, mut ro_out) = start_mcp(v, s, None, &repo_a, home.path());
    let ctx_bare = call_tool(
        &mut ro_in,
        &mut ro_out,
        2,
        "brain_context",
        serde_json::json!({}),
    );
    assert!(!rejected(&ctx_bare));
    let ctx_j = tool_json(&ctx_bare);
    assert!(ctx_j["estimated_tokens"].as_u64().unwrap() <= 700);
    assert!(
        !ctx_j["rendered"]
            .as_str()
            .unwrap()
            .contains("xylophone-991"),
        "cross-project leak"
    );

    // Different objectives retrieve different relevant memories
    let ctx_db = call_tool(
        &mut ro_in,
        &mut ro_out,
        3,
        "brain_context",
        serde_json::json!({"objective": "Postgres database migration", "profile": "planning"}),
    );
    let ctx_auth = call_tool(
        &mut ro_in,
        &mut ro_out,
        4,
        "brain_context",
        serde_json::json!({"objective": "session binding token security", "profile": "security"}),
    );
    assert!(
        tool_json(&ctx_db)["rendered"]
            .as_str()
            .unwrap()
            .contains("Database Migration")
    );
    assert!(
        tool_json(&ctx_auth)["rendered"]
            .as_str()
            .unwrap()
            .contains("Token Binding")
    );

    // Read-only rejects writes
    assert!(rejected(&call_tool(
        &mut ro_in,
        &mut ro_out,
        5,
        "brain_session_start",
        serde_json::json!({"harness":"claude"})
    )));
    drop(ro_in);
    let _ = ro_child.wait();

    // 2. Candidate-memory-write mode: bound session, automatic harness default, checkpoint dedup, stale gen rejection, untrusted learning
    let (mut rw_child, mut rw_in, mut rw_out) =
        start_mcp(v, s, Some("candidate-memory-write"), &repo_a, home.path());
    let start = call_tool(
        &mut rw_in,
        &mut rw_out,
        10,
        "brain_session_start",
        serde_json::json!({"harness":"claude"}),
    );
    assert!(!rejected(&start));
    let started = tool_json(&start);
    let sid = started["session"]["session_id"]
        .as_str()
        .unwrap()
        .to_string();
    let tok = started["session_token"].as_str().unwrap().to_string();

    let pid = started["session"]["project_id"]
        .as_str()
        .unwrap()
        .to_string();

    // Create task + claim
    let task = brain_storage::BrainStore::open(vault.path(), Some(state.path()), false, Vec::new())
        .unwrap()
        .ops()
        .create_task(
            &pid,
            "Implement Phase 3B",
            "Auto memory",
            1,
            vec![],
            vec![],
            vec![],
        )
        .unwrap();
    let task_id = task.id;
    let claim_resp = call_tool(
        &mut rw_in,
        &mut rw_out,
        12,
        "brain_task_claim",
        serde_json::json!({"task_id": task_id, "harness": "claude", "session_id": sid, "session_token": tok}),
    );
    assert!(!rejected(&claim_resp));

    // Startup context now includes the active ops task
    let ctx_with_task = call_tool(
        &mut rw_in,
        &mut rw_out,
        13,
        "brain_context",
        serde_json::json!({}),
    );
    assert!(
        tool_json(&ctx_with_task)["rendered"]
            .as_str()
            .unwrap()
            .contains("Implement Phase 3B")
    );

    // Checkpoint with harness omitted (auto-populated from bound session!) + dedup on identical retry
    let cp1 = call_tool(
        &mut rw_in,
        &mut rw_out,
        14,
        "brain_checkpoint",
        serde_json::json!({
            "session_id": sid,
            "session_token": tok,
            "objective": "Implement Phase 3B",
            "completed_work": ["audited adapters"],
            "next_actions": ["run tests"]
        }),
    );
    assert!(
        !rejected(&cp1),
        "checkpoint without explicit harness failed: {cp1}"
    );
    assert_eq!(tool_json(&cp1)["harness"], "claude");
    assert_eq!(tool_json(&cp1)["revision"], 1);

    let cp2 = call_tool(
        &mut rw_in,
        &mut rw_out,
        15,
        "brain_checkpoint",
        serde_json::json!({
            "session_id": sid,
            "session_token": tok,
            "objective": "Implement Phase 3B",
            "completed_work": ["audited adapters"],
            "next_actions": ["run tests"]
        }),
    );
    assert_eq!(
        tool_json(&cp2)["revision"],
        1,
        "unchanged checkpoint must not bump revision"
    );

    // Stale ownership generation and forged session token rejected
    assert!(rejected(&call_tool(
        &mut rw_in,
        &mut rw_out,
        16,
        "brain_task_update",
        serde_json::json!({"task_id": task_id, "expected_generation": 0, "expected_revision": 2, "session_id": sid, "session_token": tok, "status": "in_progress"}),
    )));
    assert!(rejected(&call_tool(
        &mut rw_in,
        &mut rw_out,
        17,
        "brain_checkpoint",
        serde_json::json!({"session_id": sid, "session_token": "sbt_forged", "objective": "x"}),
    )));

    // Learning suggestion: deduplicates repeated claims and remains untrusted (not in vault)
    let l1 = call_tool(
        &mut rw_in,
        &mut rw_out,
        18,
        "brain_learn",
        serde_json::json!({
            "title": "Hook recursion guard",
            "claim": "Always guard SessionStart hooks with BRAIN_HOOK_ACTIVE=1.",
            "category": "verified_solution",
            "session_id": sid,
            "session_token": tok
        }),
    );
    assert!(!rejected(&l1), "learn failed: {l1}");
    let l1_j = tool_json(&l1);
    assert_eq!(l1_j["status"], "captured");
    assert!(l1_j["promoted_path"].is_null());

    let l2 = call_tool(
        &mut rw_in,
        &mut rw_out,
        19,
        "brain_learn",
        serde_json::json!({
            "title": "Hook recursion guard",
            "claim": "Always guard SessionStart hooks with BRAIN_HOOK_ACTIVE=1.",
            "category": "verified_solution",
            "session_id": sid,
            "session_token": tok
        }),
    );
    assert_eq!(
        tool_json(&l2)["candidate_id"],
        l1_j["candidate_id"],
        "duplicate learning must deduplicate"
    );

    // Must not appear in vault Markdown search until approved & promoted
    let srch = call_tool(
        &mut rw_in,
        &mut rw_out,
        20,
        "brain_search",
        serde_json::json!({"query": "BRAIN_HOOK_ACTIVE"}),
    );
    assert!(
        !srch["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("BRAIN_HOOK_ACTIVE")
    );

    drop(rw_in);
    let _ = rw_child.wait();
}

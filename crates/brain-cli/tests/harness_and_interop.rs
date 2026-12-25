use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use tempfile::TempDir;

fn brain_bin() -> &'static str {
    env!("CARGO_BIN_EXE_brain")
}

#[test]
fn harness_lifecycle_all_six_fixtures() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let v = vault.path().to_str().unwrap();
    let s = state.path().to_str().unwrap();
    let h = home.path().to_str().unwrap();

    // Seed existing configs with unrelated MCP servers that MUST be preserved
    std::fs::create_dir_all(home.path().join(".gemini")).unwrap();
    std::fs::write(
        home.path().join(".gemini/settings.json"),
        r#"{"mcpServers":{"reticle":{"command":"reticle"}},"theme":"dark"}"#,
    )
    .unwrap();
    std::fs::write(
        home.path().join(".claude.json"),
        r#"{"mcpServers":{"career-scout":{"command":"cs"}}}"#,
    )
    .unwrap();
    std::fs::create_dir_all(home.path().join(".codex")).unwrap();
    std::fs::write(
        home.path().join(".codex/config.toml"),
        "model = \"gpt-5\"\n[mcp_servers.rust-anything]\ncommand = \"ra\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(home.path().join(".config/opencode")).unwrap();
    std::fs::write(
        home.path().join(".config/opencode/opencode.json"),
        r#"{"mcp":{"context7":{"type":"local","command":["ctx7"]}}}"#,
    )
    .unwrap();
    std::fs::create_dir_all(home.path().join(".hermes")).unwrap();
    std::fs::write(
        home.path().join(".hermes/config.yaml"),
        "mcp_servers:\n  existing:\n    command: ex\n",
    )
    .unwrap();
    std::fs::create_dir_all(home.path().join(".pi/agent")).unwrap();
    std::fs::write(
        home.path().join(".pi/agent/mcp.json"),
        r#"{"mcpServers":{}}"#,
    )
    .unwrap();

    // 1. Install all 6 with --confirm
    let out = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "--json",
            "harness",
            "install",
            "--all",
            "--home",
            h,
            "--confirm",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // Verify unrelated servers preserved
    assert!(
        std::fs::read_to_string(home.path().join(".gemini/settings.json"))
            .unwrap()
            .contains("reticle")
    );
    assert!(
        std::fs::read_to_string(home.path().join(".claude.json"))
            .unwrap()
            .contains("career-scout")
    );
    assert!(
        std::fs::read_to_string(home.path().join(".codex/config.toml"))
            .unwrap()
            .contains("rust-anything")
    );
    assert!(
        std::fs::read_to_string(home.path().join(".config/opencode/opencode.json"))
            .unwrap()
            .contains("context7")
    );
    assert!(
        std::fs::read_to_string(home.path().join(".hermes/config.yaml"))
            .unwrap()
            .contains("existing")
    );
    for rel in [
        ".gemini/GEMINI.md",
        ".claude/CLAUDE.md",
        ".codex/AGENTS.md",
        ".config/opencode/AGENTS.md",
        ".hermes/SOUL.md",
        ".pi/agent/AGENTS.md",
    ] {
        let body = std::fs::read_to_string(home.path().join(rel)).unwrap();
        assert!(body.contains("BEGIN BRAIN LIFECYCLE"), "{rel}");
        assert!(body.contains("brain_session_start"), "{rel}");
    }
    for rel in [".claude/settings.json", ".codex/hooks.json"] {
        let body = std::fs::read_to_string(home.path().join(rel)).unwrap();
        let _: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert!(body.contains("context --startup"), "{rel}");
        assert!(body.contains("--read-only"), "{rel}");
    }

    // 2. Idempotent reinstall succeeds
    let out2 = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "--json",
            "harness",
            "install",
            "--all",
            "--home",
            h,
            "--confirm",
        ])
        .output()
        .unwrap();
    assert!(out2.status.success());

    // 3. Test all 6 (MCP handshake + tools/list + brain_health)
    let t_out = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "--json",
            "harness",
            "test",
            "--all",
            "--home",
            h,
        ])
        .output()
        .unwrap();
    assert!(t_out.status.success());
    let results: serde_json::Value = serde_json::from_slice(&t_out.stdout).unwrap();
    for r in results.as_array().unwrap() {
        assert_eq!(r["config_valid"], true);
        assert_eq!(r["mcp_initialized"], true);
        assert_eq!(r["tool_count"], 22);
        assert_eq!(r["brain_health_ok"], true);
    }

    // 4. Uninstall agy preserves reticle, removes brain
    let u_out = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "--json",
            "harness",
            "uninstall",
            "agy",
            "--home",
            h,
            "--confirm",
        ])
        .output()
        .unwrap();
    assert!(u_out.status.success());
    let agy_after = std::fs::read_to_string(home.path().join(".gemini/settings.json")).unwrap();
    assert!(agy_after.contains("reticle"));
    assert!(!agy_after.contains("\"brain\""));

    // 5. Rollback agy restores prior config
    let rb_out = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "--json",
            "harness",
            "rollback",
            "agy",
            "--home",
            h,
            "--confirm",
        ])
        .output()
        .unwrap();
    assert!(rb_out.status.success());
    let agy_rb = std::fs::read_to_string(home.path().join(".gemini/settings.json")).unwrap();
    assert!(agy_rb.contains("\"brain\""));
}

#[test]
fn harness_rejects_malformed_and_conflicting_configs() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let v = vault.path().to_str().unwrap();
    let s = state.path().to_str().unwrap();
    let h = home.path().to_str().unwrap();

    // Malformed JSON
    std::fs::create_dir_all(home.path().join(".gemini")).unwrap();
    std::fs::write(home.path().join(".gemini/settings.json"), "{broken json").unwrap();
    let out = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "harness",
            "install",
            "agy",
            "--home",
            h,
            "--confirm",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());

    // Conflicting brain registration
    std::fs::write(
        home.path().join(".claude.json"),
        r#"{"mcpServers":{"brain":{"command":"/other/brain","args":[]}}}"#,
    )
    .unwrap();
    let out_c = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "harness",
            "install",
            "claude",
            "--home",
            h,
            "--confirm",
        ])
        .output()
        .unwrap();
    assert!(!out_c.status.success());
}

#[test]
fn self_bin_refuses_unrelated_executable_and_supports_install_rollback() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let bin_dir = TempDir::new().unwrap();
    let v = vault.path().to_str().unwrap();
    let s = state.path().to_str().unwrap();

    // Unrelated executable named brain
    let target = bin_dir.path().join("brain");
    std::fs::write(&target, "#!/bin/sh\necho unrelated 1.0\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let fail = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "self-bin",
            "install",
            "--target",
            target.to_str().unwrap(),
            "--confirm",
        ])
        .output()
        .unwrap();
    assert!(!fail.status.success());

    // Clean target installs & upgrades & rolls back
    std::fs::remove_file(&target).unwrap();
    let ok1 = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "self-bin",
            "install",
            "--target",
            target.to_str().unwrap(),
            "--confirm",
        ])
        .output()
        .unwrap();
    assert!(ok1.status.success());
    let ok2 = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "self-bin",
            "install",
            "--target",
            target.to_str().unwrap(),
            "--confirm",
        ])
        .output()
        .unwrap();
    assert!(ok2.status.success());
    let rb = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "self-bin",
            "rollback",
            "--target",
            target.to_str().unwrap(),
            "--confirm",
        ])
        .output()
        .unwrap();
    assert!(rb.status.success());
}

#[test]
fn startup_context_budget_and_cross_harness_interop() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let v = vault.path().to_str().unwrap();
    let s = state.path().to_str().unwrap();

    // 1. Write memory via CLI (simulating harness A)
    assert!(
        Command::new(brain_bin())
            .args([
                "--vault",
                v,
                "--state-dir",
                s,
                "remember",
                "--path",
                "Brain/Decisions/interop.md",
                "--title",
                "Cross Harness Interop",
                "--content",
                "Shared memory written by harness A.",
                "--memory-type",
                "decision",
                "--harness",
                "claude",
            ])
            .status()
            .unwrap()
            .success()
    );

    // 2. Startup context respects <= 700 tokens and <= 3000 chars
    let ctx_out = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "--read-only",
            "--json",
            "context",
            "--startup",
            "--objective",
            "Check startup",
        ])
        .output()
        .unwrap();
    assert!(ctx_out.status.success());
    let ctx: serde_json::Value = serde_json::from_slice(&ctx_out.stdout).unwrap();
    assert!(ctx["estimated_tokens"].as_u64().unwrap() <= 700);
    assert!(ctx["rendered"].as_str().unwrap().chars().count() <= 3000);

    // 3. Retrieve via MCP stdio (simulating harness B)
    let mut child = Command::new(brain_bin())
        .args(["--vault", v, "--state-dir", s, "--read-only", "serve"])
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
        serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"codex","version":"0.180.0"}}})
    )
    .unwrap();
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    writeln!(
        stdin,
        "{}",
        serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"})
    )
    .unwrap();
    writeln!(
        stdin,
        "{}",
        serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"brain_search","arguments":{"query":"harness A"}}})
    )
    .unwrap();
    stdin.flush().unwrap();
    line.clear();
    reader.read_line(&mut line).unwrap();
    let resp: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(resp["result"]["isError"], false);
    assert!(
        resp["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("interop.md")
    );

    drop(stdin);
    let _ = child.wait();
}

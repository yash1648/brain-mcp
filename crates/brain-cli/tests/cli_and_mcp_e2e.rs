use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use tempfile::TempDir;

fn brain_bin() -> &'static str {
    env!("CARGO_BIN_EXE_brain")
}

#[test]
fn cli_full_workflow_and_read_only_exit_code() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let v = vault.path().to_str().unwrap();
    let s = state.path().to_str().unwrap();

    // init
    let out = Command::new(brain_bin())
        .args(["--vault", v, "--state-dir", s, "--json", "init"])
        .output()
        .unwrap();
    assert!(out.status.success());

    // remember
    let out = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "--json",
            "remember",
            "--path",
            "Brain/Decisions/rust.md",
            "--title",
            "Use Rust",
            "--content",
            "Rust binary with SQLite FTS5.",
            "--memory-type",
            "decision",
            "--tag",
            "rust",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());

    // search
    let out = Command::new(brain_bin())
        .args(["--vault", v, "--state-dir", s, "--json", "search", "SQLite"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let hits: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(hits.as_array().unwrap().len(), 1);

    // context
    let out = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "--json",
            "context",
            "--objective",
            "Verify CLI",
            "--max-tokens",
            "500",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    let ctx: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(ctx["estimated_tokens"].as_u64().unwrap() <= 500);

    // checkpoint & resume
    let out = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "--json",
            "checkpoint",
            "--harness",
            "agy",
            "--session",
            "s1",
            "--objective",
            "Test resume",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());

    let out = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "--json",
            "resume",
            "--session",
            "s1",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    let res: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(res["found"], true);

    // read-only violation returns exit code 3
    let out = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "--read-only",
            "remember",
            "--path",
            "Brain/x.md",
            "--title",
            "x",
            "--content",
            "y",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
}

#[test]
fn mcp_stdio_protocol_roundtrip() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let v = vault.path().to_str().unwrap();
    let s = state.path().to_str().unwrap();

    // Seed vault & index
    std::fs::create_dir_all(vault.path().join("Brain")).unwrap();
    std::fs::write(
        vault.path().join("Brain/Seed.md"),
        "# Seed\n\nMCP stdio test note.\n",
    )
    .unwrap();
    assert!(
        Command::new(brain_bin())
            .args(["--vault", v, "--state-dir", s, "index"])
            .status()
            .unwrap()
            .success()
    );

    let mut child = Command::new(brain_bin())
        .args(["--vault", v, "--state-dir", s, "--read-only", "serve"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);

    // 1. initialize
    let init_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "e2e-test", "version": "0.1.0" }
        }
    });
    writeln!(stdin, "{init_req}").unwrap();
    stdin.flush().unwrap();

    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let init_resp: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(init_resp["id"], 1);
    assert!(init_resp["result"]["serverInfo"].is_object());

    // 2. notifications/initialized
    let notif = serde_json::json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized"
    });
    writeln!(stdin, "{notif}").unwrap();
    stdin.flush().unwrap();

    // 3. tools/list
    let list_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/list",
        "params": {}
    });
    writeln!(stdin, "{list_req}").unwrap();
    stdin.flush().unwrap();

    line.clear();
    reader.read_line(&mut line).unwrap();
    let list_resp: serde_json::Value = serde_json::from_str(&line).unwrap();
    let tools = list_resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 31);

    // 4. tools/call brain_search
    let call_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {
            "name": "brain_search",
            "arguments": { "query": "stdio" }
        }
    });
    writeln!(stdin, "{call_req}").unwrap();
    stdin.flush().unwrap();

    line.clear();
    reader.read_line(&mut line).unwrap();
    let call_resp: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(call_resp["id"], 3);
    assert_eq!(call_resp["result"]["isError"], false);

    // 5. tools/call brain_remember in read-only mode must return error
    let ro_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "tools/call",
        "params": {
            "name": "brain_remember",
            "arguments": { "rel_path": "x.md", "title": "x", "content": "y" }
        }
    });
    writeln!(stdin, "{ro_req}").unwrap();
    stdin.flush().unwrap();

    line.clear();
    reader.read_line(&mut line).unwrap();
    let ro_resp: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert!(ro_resp["error"].is_object() || ro_resp["result"]["isError"] == true);

    // 6. tools/call brain_retrieval_status
    let st_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 5,
        "method": "tools/call",
        "params": {
            "name": "brain_retrieval_status",
            "arguments": {}
        }
    });
    writeln!(stdin, "{st_req}").unwrap();
    stdin.flush().unwrap();

    line.clear();
    reader.read_line(&mut line).unwrap();
    let st_resp: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(st_resp["id"], 5);
    assert_eq!(st_resp["result"]["isError"], false);

    // 7. tools/call brain_explain
    let ex_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 6,
        "method": "tools/call",
        "params": {
            "name": "brain_explain",
            "arguments": { "query": "stdio" }
        }
    });
    writeln!(stdin, "{ex_req}").unwrap();
    stdin.flush().unwrap();

    line.clear();
    reader.read_line(&mut line).unwrap();
    let ex_resp: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(ex_resp["id"], 6);
    assert_eq!(ex_resp["result"]["isError"], false);

    drop(stdin);
    let _ = child.wait();
}

#[test]
fn cli_evaluate_and_graph_commands() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let v = vault.path().to_str().unwrap();
    let s = state.path().to_str().unwrap();

    std::fs::write(vault.path().join("A.md"), "# A\n\nLinks to [[B]].\n").unwrap();
    std::fs::write(vault.path().join("B.md"), "# B\n\nTarget note.\n").unwrap();
    assert!(
        Command::new(brain_bin())
            .args(["--vault", v, "--state-dir", s, "index"])
            .status()
            .unwrap()
            .success()
    );

    let g = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "--json",
            "graph",
            "neighbors",
            "A.md",
        ])
        .output()
        .unwrap();
    assert!(g.status.success());
    let edges: serde_json::Value = serde_json::from_slice(&g.stdout).unwrap();
    assert_eq!(edges.as_array().unwrap().len(), 1);

    let ev = Command::new(brain_bin())
        .args(["--vault", v, "--state-dir", s, "--json", "evaluate"])
        .output()
        .unwrap();
    assert!(ev.status.success());
    let report: serde_json::Value = serde_json::from_slice(&ev.stdout).unwrap();
    assert_eq!(report["dataset_notes"], 14);
    assert_eq!(report["dev_queries"], 50);
    assert_eq!(report["held_out_queries"], 0);

    let external = state.path().join("private-evaluation.json");
    std::fs::write(&external, include_str!("../../../evaluation/dev-v1.json")).unwrap();
    let output = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "--json",
            "evaluate",
            "--dataset",
            external.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    let external_report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        external_report["dataset_hash_blake3"],
        report["dataset_hash_blake3"]
    );

    let mut invalid: serde_json::Value =
        serde_json::from_str(include_str!("../../../evaluation/dev-v1.json")).unwrap();
    invalid["questions"][1]["id"] = invalid["questions"][0]["id"].clone();
    std::fs::write(&external, serde_json::to_vec(&invalid).unwrap()).unwrap();
    let output = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "evaluate",
            "--dataset",
            external.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("duplicate"));
}

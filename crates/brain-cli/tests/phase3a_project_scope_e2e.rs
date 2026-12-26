use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use tempfile::TempDir;

fn brain_bin() -> &'static str {
    env!("CARGO_BIN_EXE_brain")
}

fn start_server_env(
    v: &str,
    s: &str,
    cap: &str,
    cwd: &Path,
    home: &Path,
    read_only: bool,
) -> (Child, ChildStdin, BufReader<ChildStdout>) {
    let mut args = vec!["--vault", v, "--state-dir", s];
    if read_only {
        args.push("--read-only");
    } else {
        args.extend(["--capability", cap]);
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
    let stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    (child, stdin, BufReader::new(stdout))
}

fn send_json(stdin: &mut ChildStdin, value: &serde_json::Value) {
    writeln!(stdin, "{}", serde_json::to_string(value).unwrap()).unwrap();
    stdin.flush().unwrap();
}

fn read_json(reader: &mut BufReader<ChildStdout>) -> serde_json::Value {
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}

fn init_mcp(stdin: &mut ChildStdin, reader: &mut BufReader<ChildStdout>) {
    send_json(
        stdin,
        &serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}),
    );
    let _ = read_json(reader);
    send_json(
        stdin,
        &serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    );
}

fn call_tool(
    stdin: &mut ChildStdin,
    reader: &mut BufReader<ChildStdout>,
    id: u64,
    name: &str,
    args: serde_json::Value,
) -> serde_json::Value {
    send_json(
        stdin,
        &serde_json::json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":name,"arguments":args}}),
    );
    read_json(reader)
}

fn rejected(resp: &serde_json::Value) -> bool {
    resp["error"].is_object() || resp["result"]["isError"].as_bool().unwrap_or(false)
}

fn tool_json(resp: &serde_json::Value) -> serde_json::Value {
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    serde_json::from_str(text).unwrap()
}

#[test]
fn project_scoped_saving_defaults_and_boundaries() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let repo = home.path().join("my-repo");
    let other_repo = home.path().join("other-repo");
    let non_git_under_home = home.path().join("scratch");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(&other_repo).unwrap();
    std::fs::create_dir_all(&non_git_under_home).unwrap();
    Command::new("git")
        .args(["init", "-q"])
        .current_dir(&repo)
        .status()
        .unwrap();
    Command::new("git")
        .args(["init", "-q"])
        .current_dir(&other_repo)
        .status()
        .unwrap();

    let v = vault.path().to_str().unwrap();
    let s = state.path().to_str().unwrap();
    Command::new(brain_bin())
        .args(["--vault", v, "--state-dir", s, "init"])
        .status()
        .unwrap();

    // 1. Authorized default under trusted-memory-write (scope omitted -> defaults to project!)
    let (mut c, mut stdin, mut reader) =
        start_server_env(v, s, "trusted-memory-write", &repo, home.path(), false);
    init_mcp(&mut stdin, &mut reader);

    let start = call_tool(
        &mut stdin,
        &mut reader,
        2,
        "brain_session_start",
        serde_json::json!({"harness":"agy"}),
    );
    let started = tool_json(&start);
    let sid = started["session"]["session_id"]
        .as_str()
        .unwrap()
        .to_string();
    let tok = started["session_token"].as_str().unwrap().to_string();
    let expected_pid = started["session"]["project_id"]
        .as_str()
        .unwrap()
        .to_string();

    let resp = call_tool(
        &mut stdin,
        &mut reader,
        3,
        "brain_remember",
        serde_json::json!({
            "rel_path": "Notes/default-proj.md",
            "title": "Default Project Note",
            "content": "Defaults to workspace project.",
            "session_id": sid,
            "session_token": tok
        }),
    );
    assert!(
        !rejected(&resp),
        "default project remember should succeed: {resp}"
    );
    let saved = tool_json(&resp);
    assert_eq!(saved["record"]["scope"], "project");
    assert_eq!(saved["record"]["project_id"], expected_pid);

    // 2. Cross-project project_id or cwd must be rejected
    let cross_pid = call_tool(
        &mut stdin,
        &mut reader,
        4,
        "brain_remember",
        serde_json::json!({
            "rel_path": "Notes/cross1.md",
            "title": "Cross",
            "content": "x",
            "project_id": "forged-other-project"
        }),
    );
    assert!(rejected(&cross_pid), "forged project_id must fail");

    let cross_cwd = call_tool(
        &mut stdin,
        &mut reader,
        5,
        "brain_remember",
        serde_json::json!({
            "rel_path": "Notes/cross2.md",
            "title": "Cross",
            "content": "x",
            "cwd": other_repo.to_str().unwrap()
        }),
    );
    assert!(rejected(&cross_cwd), "cross-project cwd must fail");

    // 3. Unauthorized global write under trusted-memory-write must be rejected
    let global_denied = call_tool(
        &mut stdin,
        &mut reader,
        6,
        "brain_remember",
        serde_json::json!({
            "rel_path": "Notes/global.md",
            "title": "Global",
            "content": "x",
            "scope": "global"
        }),
    );
    assert!(
        rejected(&global_denied),
        "global write requires administration"
    );

    drop(stdin);
    let _ = c.wait();

    // 4. Ambiguous workspace (non-git under HOME) must reject brain_remember
    let (mut c_amb, mut in_amb, mut out_amb) = start_server_env(
        v,
        s,
        "administration",
        &non_git_under_home,
        home.path(),
        false,
    );
    init_mcp(&mut in_amb, &mut out_amb);
    let amb_resp = call_tool(
        &mut in_amb,
        &mut out_amb,
        10,
        "brain_remember",
        serde_json::json!({
            "rel_path": "Notes/amb.md",
            "title": "Ambiguous",
            "content": "x"
        }),
    );
    assert!(rejected(&amb_resp), "ambiguous workspace must reject");
    drop(in_amb);
    let _ = c_amb.wait();

    // 5. Read-only mode must reject brain_remember
    let (mut c_ro, mut in_ro, mut out_ro) =
        start_server_env(v, s, "read", &repo, home.path(), true);
    init_mcp(&mut in_ro, &mut out_ro);
    let ro_resp = call_tool(
        &mut in_ro,
        &mut out_ro,
        11,
        "brain_remember",
        serde_json::json!({
            "rel_path": "Notes/ro.md",
            "title": "RO",
            "content": "x"
        }),
    );
    assert!(rejected(&ro_resp), "read-only mode must reject");
    drop(in_ro);
    let _ = c_ro.wait();

    // 6. CLI `brain restore --confirm` into fresh vault/state rebuilds index in the right place
    let bak = TempDir::new().unwrap();
    let fresh_v = TempDir::new().unwrap();
    let fresh_s = TempDir::new().unwrap();
    assert!(
        Command::new(brain_bin())
            .args([
                "--vault",
                v,
                "--state-dir",
                s,
                "backup",
                "--dest",
                bak.path().to_str().unwrap()
            ])
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new(brain_bin())
            .args([
                "--vault",
                fresh_v.path().to_str().unwrap(),
                "--state-dir",
                fresh_s.path().to_str().unwrap(),
                "restore",
                "--from",
                bak.path().to_str().unwrap(),
                "--confirm"
            ])
            .status()
            .unwrap()
            .success()
    );
    let st_out = Command::new(brain_bin())
        .args([
            "--vault",
            fresh_v.path().to_str().unwrap(),
            "--state-dir",
            fresh_s.path().to_str().unwrap(),
            "--json",
            "status",
        ])
        .output()
        .unwrap();
    let st_json: serde_json::Value = serde_json::from_slice(&st_out.stdout).unwrap();
    assert_eq!(st_json["note_count"], 2);

    // 7. Administration capability allows explicit scope: "global", rejects global + project_id and invalid scope
    let (mut c_adm, mut in_adm, mut out_adm) =
        start_server_env(v, s, "administration", &repo, home.path(), false);
    init_mcp(&mut in_adm, &mut out_adm);
    let glob_ok = call_tool(
        &mut in_adm,
        &mut out_adm,
        12,
        "brain_remember",
        serde_json::json!({
            "rel_path": "Notes/admin-global.md",
            "title": "Admin Global",
            "content": "Global note.",
            "scope": "global"
        }),
    );
    assert!(
        !rejected(&glob_ok),
        "admin global remember should succeed: {glob_ok}"
    );
    let glob_rec = tool_json(&glob_ok);
    assert_eq!(glob_rec["record"]["scope"], "global");
    assert!(glob_rec["record"]["project_id"].is_null());

    let glob_conflict = call_tool(
        &mut in_adm,
        &mut out_adm,
        13,
        "brain_remember",
        serde_json::json!({
            "rel_path": "Notes/admin-global-bad.md",
            "title": "Bad",
            "content": "x",
            "scope": "global",
            "project_id": expected_pid
        }),
    );
    assert!(
        rejected(&glob_conflict),
        "global scope with project_id must be rejected"
    );

    let bad_scope = call_tool(
        &mut in_adm,
        &mut out_adm,
        14,
        "brain_remember",
        serde_json::json!({
            "rel_path": "Notes/bad-scope.md",
            "title": "Bad",
            "content": "x",
            "scope": "bogus"
        }),
    );
    assert!(rejected(&bad_scope), "invalid scope must be rejected");
    drop(in_adm);
    let _ = c_adm.wait();

    // 8. CLI `brain remember` without --scope defaults to project in git repo, rejects in ambiguous dir
    let cli_ok = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "--json",
            "remember",
            "--path",
            "Notes/cli-default.md",
            "--title",
            "CLI Default",
            "--content",
            "body",
        ])
        .current_dir(&repo)
        .env("HOME", home.path())
        .output()
        .unwrap();
    assert!(
        cli_ok.status.success(),
        "CLI default project remember failed"
    );
    let cli_json: serde_json::Value = serde_json::from_slice(&cli_ok.stdout).unwrap();
    assert_eq!(cli_json["record"]["scope"], "project");
    assert_eq!(cli_json["record"]["project_id"], expected_pid);

    let cli_amb = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "remember",
            "--path",
            "Notes/cli-amb.md",
            "--title",
            "CLI Amb",
            "--content",
            "body",
        ])
        .current_dir(&non_git_under_home)
        .env("HOME", home.path())
        .output()
        .unwrap();
    assert!(
        !cli_amb.status.success(),
        "CLI remember in ambiguous dir must fail"
    );
}

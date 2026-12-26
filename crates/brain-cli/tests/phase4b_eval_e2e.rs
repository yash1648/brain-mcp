use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use brain_core::ops::HandoverStatus;
use brain_core::project::detect_project;
use brain_storage::BrainStore;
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
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    writeln!(
        stdin,
        "{}",
        serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"p4b","version":"1"}}})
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

fn rejected(resp: &serde_json::Value) -> bool {
    resp["error"].is_object() || resp["result"]["isError"].as_bool().unwrap_or(false)
}

fn tool_json(resp: &serde_json::Value) -> serde_json::Value {
    let text = resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("expected tool JSON, got: {resp}"));
    serde_json::from_str(text).unwrap_or_else(|e| panic!("invalid JSON ({e}): {text}"))
}

#[test]
fn phase4b_continuity_authorization_and_fencing() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let repo = home.path().join("eval-repo");
    let other_repo = home.path().join("other-repo");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(&other_repo).unwrap();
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
    assert!(
        Command::new(brain_bin())
            .args(["--vault", v, "--state-dir", s, "init"])
            .status()
            .unwrap()
            .success()
    );

    let proj = detect_project(&repo, &BTreeMap::new());
    let store = BrainStore::open(vault.path(), Some(state.path()), false, Vec::new()).unwrap();
    let task = store
        .ops()
        .create_task(
            &proj.id,
            "Phase 4B Task",
            "Verify cross-harness continuity",
            1,
            vec![],
            vec![],
            vec![],
        )
        .unwrap();

    // 1. Read-only assistant cannot start session, claim, checkpoint, or learn
    let (mut ro_c, mut ro_in, mut ro_out) = start_mcp(v, s, None, &repo, home.path());
    assert!(rejected(&call_tool(
        &mut ro_in,
        &mut ro_out,
        2,
        "brain_session_start",
        serde_json::json!({"harness":"claude"})
    )));
    assert!(rejected(&call_tool(
        &mut ro_in,
        &mut ro_out,
        3,
        "brain_learn",
        serde_json::json!({"title":"x","claim":"y","harness":"claude"})
    )));
    drop(ro_in);
    let _ = ro_c.wait();

    // 2. Claude bound session claims task, saves idempotent checkpoint, creates handover
    let (mut cl_c, mut cl_in, mut cl_out) =
        start_mcp(v, s, Some("candidate-memory-write"), &repo, home.path());
    let s1 = tool_json(&call_tool(
        &mut cl_in,
        &mut cl_out,
        4,
        "brain_session_start",
        serde_json::json!({"harness":"claude","task_id":task.id}),
    ));
    let sid1 = s1["session"]["session_id"].as_str().unwrap().to_string();
    let tok1 = s1["session_token"].as_str().unwrap().to_string();
    assert_eq!(s1["session"]["project_id"], proj.id);

    assert!(!rejected(&call_tool(
        &mut cl_in,
        &mut cl_out,
        5,
        "brain_task_claim",
        serde_json::json!({"task_id":task.id,"harness":"claude","session_id":sid1,"session_token":tok1}),
    )));

    // Authorized checkpoint + duplicate checkpoint deduplication
    let cp1 = tool_json(&call_tool(
        &mut cl_in,
        &mut cl_out,
        6,
        "brain_checkpoint",
        serde_json::json!({"session_id":sid1,"session_token":tok1,"objective":"handoff prep","completed_work":["step 1"]}),
    ));
    let cp2 = tool_json(&call_tool(
        &mut cl_in,
        &mut cl_out,
        7,
        "brain_checkpoint",
        serde_json::json!({"session_id":sid1,"session_token":tok1,"objective":"handoff prep","completed_work":["step 1"]}),
    ));
    assert_eq!(cp1["revision"], 1);
    assert_eq!(cp2["revision"], 1);

    // Learning candidate remains untrusted (Captured) and deduplicated
    let l1 = tool_json(&call_tool(
        &mut cl_in,
        &mut cl_out,
        8,
        "brain_learn",
        serde_json::json!({"title":"Rule","claim":"Verify continuity","session_id":sid1,"session_token":tok1}),
    ));
    let l2 = tool_json(&call_tool(
        &mut cl_in,
        &mut cl_out,
        9,
        "brain_learn",
        serde_json::json!({"title":"Rule","claim":"Verify continuity","session_id":sid1,"session_token":tok1}),
    ));
    assert_eq!(l1["status"], "captured");
    assert_eq!(l1["candidate_id"], l2["candidate_id"]);

    // Handover to codex
    let ho = tool_json(&call_tool(
        &mut cl_in,
        &mut cl_out,
        10,
        "brain_handoff",
        serde_json::json!({"source_harness":"claude","source_session_id":sid1,"source_session_token":tok1,"target_harness":"codex","task_id":task.id,"next_actions":["finish"]}),
    ));
    let ho_id = ho["handover"]["handover_id"].as_str().unwrap().to_string();
    let ho_tok = ho["acceptance_token"].as_str().unwrap().to_string();
    drop(cl_in);
    let _ = cl_c.wait();

    // 3. Codex bound session accepts handover; cross-project session is rejected
    let (mut other_c, mut other_in, mut other_out) =
        start_mcp(v, s, Some("operational-write"), &other_repo, home.path());
    let s_other = tool_json(&call_tool(
        &mut other_in,
        &mut other_out,
        11,
        "brain_session_start",
        serde_json::json!({"harness":"codex"}),
    ));
    assert!(rejected(&call_tool(
        &mut other_in,
        &mut other_out,
        12,
        "brain_handoff_accept",
        serde_json::json!({"handover_id":ho_id,"accepting_harness":"codex","new_session_id":s_other["session"]["session_id"],"new_session_token":s_other["session_token"],"acceptance_token":ho_tok}),
    )));
    drop(other_in);
    let _ = other_c.wait();

    let (mut cx_c, mut cx_in, mut cx_out) =
        start_mcp(v, s, Some("operational-write"), &repo, home.path());
    let s2 = tool_json(&call_tool(
        &mut cx_in,
        &mut cx_out,
        13,
        "brain_session_start",
        serde_json::json!({"harness":"codex","task_id":task.id}),
    ));
    let sid2 = s2["session"]["session_id"].as_str().unwrap().to_string();
    let tok2 = s2["session_token"].as_str().unwrap().to_string();

    let acc = tool_json(&call_tool(
        &mut cx_in,
        &mut cx_out,
        14,
        "brain_handoff_accept",
        serde_json::json!({"handover_id":ho_id,"accepting_harness":"codex","new_session_id":sid2,"new_session_token":tok2,"acceptance_token":ho_tok}),
    ));
    assert_eq!(acc["task"]["ownership_generation"], 2);
    assert_eq!(acc["task"]["assigned_harness"], "codex");
    assert_eq!(
        store.ops().inspect_handover(&ho_id).unwrap().status,
        HandoverStatus::Accepted
    );

    // Recoverable checkpoint in codex
    let res = tool_json(&call_tool(
        &mut cx_in,
        &mut cx_out,
        15,
        "brain_resume",
        serde_json::json!({}),
    ));
    assert_eq!(res["found"], true);
    assert_eq!(res["checkpoint"]["objective"], "handoff prep");

    drop(cx_in);
    let _ = cx_c.wait();
}

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use tempfile::TempDir;

fn brain_bin() -> &'static str {
    env!("CARGO_BIN_EXE_brain")
}

fn start_server(
    v: &str,
    s: &str,
    cap: &str,
    cwd: &Path,
) -> (Child, ChildStdin, BufReader<ChildStdout>) {
    let mut child = Command::new(brain_bin())
        .args(["--vault", v, "--state-dir", s, "--capability", cap, "serve"])
        .current_dir(cwd)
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

fn tool_json(resp: &serde_json::Value) -> serde_json::Value {
    let text = resp["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("expected tool result JSON, got: {resp}"));
    serde_json::from_str(text).unwrap_or_else(|_| panic!("invalid tool JSON: {text}"))
}

#[test]
fn authorization_scope_boundaries() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let repo = TempDir::new().unwrap();
    let v = vault.path().to_str().unwrap();
    let s = state.path().to_str().unwrap();
    let r = repo.path();
    Command::new(brain_bin())
        .args(["--vault", v, "--state-dir", s, "init"])
        .status()
        .unwrap();

    let (mut child, mut stdin, mut reader) = start_server(v, s, "candidate-memory-write", r);
    send_json(
        &mut stdin,
        &serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}),
    );
    let _ = read_json(&mut reader);
    send_json(
        &mut stdin,
        &serde_json::json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
    );

    // Server-issued, explicitly authorized session binding
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        2,
        "brain_session_start",
        serde_json::json!({"harness":"agy"}),
    );
    assert!(
        !resp["result"]["isError"].as_bool().unwrap_or(false),
        "session start failed: {resp}"
    );
    let started = tool_json(&resp);
    let session_id = started["session"]["session_id"]
        .as_str()
        .unwrap()
        .to_string();
    let session_token = started["session_token"].as_str().unwrap().to_string();
    assert!(!session_token.is_empty());

    // Authorized checkpoint
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        3,
        "brain_checkpoint",
        serde_json::json!({"harness":"agy","session_id":session_id,"session_token":session_token,"objective":"authorized"}),
    );
    assert!(
        !resp["result"]["isError"].as_bool().unwrap_or(false),
        "authorized checkpoint failed: {resp}"
    );

    // Cross-project cwd
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        4,
        "brain_checkpoint",
        serde_json::json!({"harness":"agy","session_id":session_id,"session_token":session_token,"objective":"x","cwd":"/tmp"}),
    );
    assert!(
        resp["error"].is_object(),
        "cross-project checkpoint should fail: {resp}"
    );

    // Unknown session / wrong token
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        5,
        "brain_checkpoint",
        serde_json::json!({"harness":"agy","session_id":"nope","session_token":session_token,"objective":"x"}),
    );
    assert!(
        resp["error"].is_object(),
        "unknown session checkpoint should fail: {resp}"
    );
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        6,
        "brain_checkpoint",
        serde_json::json!({"harness":"agy","session_id":session_id,"session_token":"wrong","objective":"x"}),
    );
    assert!(
        resp["error"].is_object(),
        "forged token checkpoint should fail: {resp}"
    );

    // Global learn
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        7,
        "brain_learn",
        serde_json::json!({"title":"t","claim":"c","harness":"agy","scope":"global"}),
    );
    assert!(
        resp["error"].is_object(),
        "global learn should fail: {resp}"
    );

    // Project-scoped learn attributed to the bound session
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        8,
        "brain_learn",
        serde_json::json!({"title":"t","claim":"c","harness":"agy","scope":"project","session_id":session_id,"session_token":session_token}),
    );
    assert!(
        !resp["result"]["isError"].as_bool().unwrap_or(false),
        "project learn should succeed: {resp}"
    );

    drop(stdin);
    let _ = child.wait();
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

fn rejected(resp: &serde_json::Value) -> bool {
    resp["error"].is_object()
        || resp["result"]["isError"].as_bool().unwrap_or(false)
        || resp.get("error").is_some()
}

fn start_bound(
    stdin: &mut ChildStdin,
    reader: &mut BufReader<ChildStdout>,
    id: u64,
    harness: &str,
) -> (String, String) {
    let resp = call_tool(
        stdin,
        reader,
        id,
        "brain_session_start",
        serde_json::json!({"harness": harness}),
    );
    assert!(!rejected(&resp), "session start failed: {resp}");
    let v = tool_json(&resp);
    (
        v["session"]["session_id"].as_str().unwrap().to_string(),
        v["session_token"].as_str().unwrap().to_string(),
    )
}

fn cli_json(v: &str, s: &str, args: &[&str]) -> serde_json::Value {
    let out = Command::new(brain_bin())
        .args(["--vault", v, "--state-dir", s, "--json"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "CLI failed {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn authorization_closure_matrix() {
    use brain_core::checkpoint::SessionCheckpoint;
    use brain_core::security::CapabilityScope;
    use brain_storage::BrainStore;

    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let repo = TempDir::new().unwrap();
    let repo2 = TempDir::new().unwrap();
    let home = TempDir::new().unwrap();
    let v = vault.path().to_str().unwrap();
    let s = state.path().to_str().unwrap();
    let r = repo.path();
    assert!(
        Command::new(brain_bin())
            .args(["--vault", v, "--state-dir", s, "init"])
            .status()
            .unwrap()
            .success()
    );

    // Storage-level capability enforcement on a read-only store and sub-admin scopes.
    let ro = BrainStore::open(vault.path(), Some(state.path()), true, Vec::new()).unwrap();
    assert!(
        ro.save_checkpoint(SessionCheckpoint {
            project_id: "p".into(),
            harness: "h".into(),
            session_id: "s".into(),
            objective: "o".into(),
            git_branch: None,
            git_commit: None,
            working_tree_dirty: None,
            completed_work: vec![],
            modified_files: vec![],
            test_results: None,
            known_blockers: vec![],
            next_actions: vec![],
            acceptance_criteria: vec![],
            timestamp: chrono::Utc::now(),
            revision: 1,
            superseded: false,
        })
        .is_err()
    );
    assert!(
        ro.learning()
            .submit_candidate(
                Some("p".into()),
                brain_core::model::Scope::Project,
                "h",
                None,
                None,
                brain_core::learning::CandidateCategory::TemporaryObservation,
                "t",
                "c",
                vec![],
                vec![]
            )
            .is_err()
    );
    assert!(
        ro.ops()
            .start_session("h", &detect_project_for(r), None)
            .is_err()
    );
    let op_store = BrainStore::open(vault.path(), Some(state.path()), false, Vec::new())
        .unwrap()
        .with_capability(CapabilityScope::OperationalWrite);
    assert!(
        op_store
            .learning()
            .submit_candidate(
                Some("p".into()),
                brain_core::model::Scope::Project,
                "h",
                None,
                None,
                brain_core::learning::CandidateCategory::TemporaryObservation,
                "t",
                "c",
                vec![],
                vec![]
            )
            .is_err()
    );
    let cand_store = BrainStore::open(vault.path(), Some(state.path()), false, Vec::new())
        .unwrap()
        .with_capability(CapabilityScope::CandidateMemoryWrite);
    assert!(
        cand_store
            .remember(brain_storage::RememberRequest {
                rel_path: "Brain/denied.md".into(),
                title: "Denied".into(),
                content: "x".into(),
                memory_type: brain_core::model::MemoryType::Semantic,
                scope: brain_core::model::Scope::Global,
                project_id: None,
                tags: vec![],
                provenance: brain_core::model::Provenance::User,
                sources: vec![],
            })
            .is_err()
    );

    let (mut child, mut stdin, mut reader) =
        start_server_env(v, s, "candidate-memory-write", r, home.path(), false);
    init_mcp(&mut stdin, &mut reader);

    // Three bound sessions in the same pinned project.
    let (s1, t1) = start_bound(&mut stdin, &mut reader, 2, "agy");
    let (s2, t2) = start_bound(&mut stdin, &mut reader, 3, "codex");
    let (s3, t3) = start_bound(&mut stdin, &mut reader, 4, "hermes");

    // Forged caller-supplied identity is not authorization.
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        5,
        "brain_checkpoint",
        serde_json::json!({"harness":"agy","session_id":"sess-forged","session_token":t1,"objective":"x"}),
    );
    assert!(rejected(&resp));
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        6,
        "brain_checkpoint",
        serde_json::json!({"harness":"codex","session_id":s1,"session_token":t2,"objective":"x"}),
    );
    assert!(
        rejected(&resp),
        "same-project cross-session token swap must fail: {resp}"
    );

    // Create a task through local CLI, then claim it under the bound session s1.
    let task = cli_json(
        v,
        s,
        &[
            "task",
            "create",
            "--cwd",
            r.to_str().unwrap(),
            "--title",
            "Ownership",
            "--objective",
            "Own",
        ],
    );
    let task_id = task["id"].as_str().unwrap().to_string();
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        7,
        "brain_task_claim",
        serde_json::json!({"task_id":task_id,"harness":"agy","session_id":s1,"session_token":t1}),
    );
    assert!(!rejected(&resp), "authorized claim failed: {resp}");
    let claimed = tool_json(&resp);
    assert_eq!(claimed["ownership_generation"], 1);

    // Forged task ownership: another session cannot claim or update an active owned task.
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        8,
        "brain_task_claim",
        serde_json::json!({"task_id":task_id,"harness":"codex","session_id":s2,"session_token":t2,"force_expired_takeover":true}),
    );
    assert!(rejected(&resp), "active lease takeover must fail: {resp}");
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        9,
        "brain_task_update",
        serde_json::json!({"task_id":task_id,"session_id":s2,"session_token":t2,"expected_generation":1,"expected_revision":claimed["revision"],"status":"in_progress"}),
    );
    assert!(rejected(&resp), "non-owner task update must fail: {resp}");
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        10,
        "brain_task_update",
        serde_json::json!({"task_id":task_id,"session_id":s1,"session_token":t2,"expected_generation":1,"expected_revision":claimed["revision"],"status":"in_progress"}),
    );
    assert!(
        rejected(&resp),
        "cross-session impersonated task update must fail: {resp}"
    );

    // Authorized own-task update works.
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        11,
        "brain_task_update",
        serde_json::json!({"task_id":task_id,"session_id":s1,"session_token":t1,"expected_generation":1,"expected_revision":claimed["revision"],"status":"in_progress"}),
    );
    assert!(!rejected(&resp), "owner update failed: {resp}");

    // Unauthorized source handoff from non-owning session fails.
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        12,
        "brain_handoff",
        serde_json::json!({"source_harness":"codex","target_harness":"hermes","task_id":task_id,"source_session_id":s2,"source_session_token":t2}),
    );
    assert!(
        rejected(&resp),
        "non-owner handoff creation must fail: {resp}"
    );
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        13,
        "brain_handoff",
        serde_json::json!({"source_harness":"agy","target_harness":"hermes","task_id":task_id,"source_session_id":s1,"source_session_token":t1}),
    );
    assert!(!rejected(&resp), "owner handoff creation failed: {resp}");
    let ho = tool_json(&resp);
    let handover_id = ho["handover"]["handover_id"].as_str().unwrap().to_string();
    let accept_token = ho["acceptance_token"].as_str().unwrap().to_string();

    // Unauthorized handover acceptance: wrong harness/session/token are rejected.
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        14,
        "brain_handoff_accept",
        serde_json::json!({"handover_id":handover_id,"accepting_harness":"hermes","new_session_id":s3,"new_session_token":t3,"acceptance_token":"wrong"}),
    );
    assert!(rejected(&resp), "wrong acceptance token must fail: {resp}");
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        15,
        "brain_handoff_accept",
        serde_json::json!({"handover_id":handover_id,"accepting_harness":"codex","new_session_id":s2,"new_session_token":t2,"acceptance_token":accept_token}),
    );
    assert!(
        rejected(&resp),
        "non-target harness acceptance must fail: {resp}"
    );
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        16,
        "brain_handoff_accept",
        serde_json::json!({"handover_id":handover_id,"accepting_harness":"hermes","new_session_id":s3,"new_session_token":t1,"acceptance_token":accept_token}),
    );
    assert!(
        rejected(&resp),
        "wrong target session token must fail: {resp}"
    );

    // Authorized acceptance transfers ownership and increments generation.
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        17,
        "brain_handoff_accept",
        serde_json::json!({"handover_id":handover_id,"accepting_harness":"hermes","new_session_id":s3,"new_session_token":t3,"acceptance_token":accept_token}),
    );
    assert!(!rejected(&resp), "authorized acceptance failed: {resp}");
    let accepted = tool_json(&resp);
    assert_eq!(accepted["task"]["ownership_generation"], 2);
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        18,
        "brain_handoff_accept",
        serde_json::json!({"handover_id":handover_id,"accepting_harness":"hermes","new_session_id":s3,"new_session_token":t3,"acceptance_token":accept_token}),
    );
    assert!(rejected(&resp), "double acceptance must fail: {resp}");

    // Stale generation ownership fences old owners out.
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        19,
        "brain_task_update",
        serde_json::json!({"task_id":task_id,"session_id":s1,"session_token":t1,"expected_generation":1,"expected_revision":claimed["revision"],"status":"blocked"}),
    );
    assert!(rejected(&resp), "stale owner task update must fail: {resp}");
    let stale = Command::new(brain_bin())
        .args([
            "--vault",
            v,
            "--state-dir",
            s,
            "--json",
            "task",
            "complete",
            &task_id,
            "--generation",
            "1",
            "--revision",
            "2",
            "--evidence",
            "stale",
        ])
        .output()
        .unwrap();
    assert!(
        !stale.status.success(),
        "storage generation fence must reject stale generation"
    );

    // Cross-project candidate/task operations are rejected by pinned binding.
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        20,
        "brain_learn",
        serde_json::json!({"title":"x","claim":"y","harness":"agy","project_id":"other-project"}),
    );
    assert!(rejected(&resp));
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        21,
        "brain_learn",
        serde_json::json!({"title":"x","claim":"y","harness":"agy","cwd":repo2.path().to_str().unwrap()}),
    );
    assert!(rejected(&resp));
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        22,
        "brain_learn",
        serde_json::json!({"title":"x","claim":"y","harness":"agy","task_id":task_id,"session_id":s1,"session_token":t1}),
    );
    assert!(
        rejected(&resp),
        "old owner task attribution must fail: {resp}"
    );
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        23,
        "brain_tasks",
        serde_json::json!({"project_id":"other-project"}),
    );
    assert!(rejected(&resp));
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        24,
        "brain_memory_conflicts",
        serde_json::json!({"project_id":"other-project"}),
    );
    assert!(rejected(&resp));
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        25,
        "brain_memory_review",
        serde_json::json!({"project_id":"other-project"}),
    );
    assert!(rejected(&resp));
    // Shared process cannot serve another workspace through cwd arguments.
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        26,
        "brain_context",
        serde_json::json!({"cwd":repo2.path().to_str().unwrap()}),
    );
    assert!(rejected(&resp));
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        27,
        "brain_project",
        serde_json::json!({"cwd":repo2.path().to_str().unwrap()}),
    );
    assert!(rejected(&resp));

    // Project-scoped learning works for the pinned project under the new owner.
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        28,
        "brain_learn",
        serde_json::json!({"title":"pinned","claim":"project fact","harness":"hermes","scope":"project","session_id":s3,"session_token":t3,"task_id":task_id}),
    );
    assert!(
        !rejected(&resp),
        "owned project candidate should succeed: {resp}"
    );

    // Capability escalation is blocked: candidate write cannot write canonical trusted memory.
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        29,
        "brain_remember",
        serde_json::json!({"rel_path":"Brain/denied.md","title":"Denied","content":"x","scope":"global"}),
    );
    assert!(
        rejected(&resp),
        "candidate scope must not write global note: {resp}"
    );
    let resp = call_tool(
        &mut stdin,
        &mut reader,
        30,
        "brain_remember",
        serde_json::json!({"rel_path":"Brain/denied.md","title":"Denied","content":"x","scope":"project","project_id":detect_project_for(r).id}),
    );
    assert!(
        rejected(&resp),
        "candidate scope must not write canonical note: {resp}"
    );

    drop(stdin);
    let _ = child.wait();

    // Operational-write cannot submit candidates; read-only cannot bind/write.
    let (mut op_child, mut op_in, mut op_out) =
        start_server_env(v, s, "operational-write", r, home.path(), false);
    init_mcp(&mut op_in, &mut op_out);
    let (_sid, op_tok) = start_bound(&mut op_in, &mut op_out, 40, "agy");
    let resp = call_tool(
        &mut op_in,
        &mut op_out,
        41,
        "brain_learn",
        serde_json::json!({"title":"nope","claim":"nope","harness":"agy"}),
    );
    assert!(
        rejected(&resp),
        "operational-write must not submit candidates: {resp}"
    );
    let _ = op_tok;
    drop(op_in);
    let _ = op_child.wait();

    let (mut ro_child, mut ro_in, mut ro_out) =
        start_server_env(v, s, "read", r, home.path(), true);
    init_mcp(&mut ro_in, &mut ro_out);
    let resp = call_tool(
        &mut ro_in,
        &mut ro_out,
        50,
        "brain_session_start",
        serde_json::json!({"harness":"agy"}),
    );
    assert!(rejected(&resp), "read-only must not bind sessions: {resp}");
    drop(ro_in);
    let _ = ro_child.wait();

    // HOME-pinned and unrelated-directory servers cannot mutate the target project.
    let (mut home_child, mut home_in, mut home_out) = start_server_env(
        v,
        s,
        "candidate-memory-write",
        home.path(),
        home.path(),
        false,
    );
    init_mcp(&mut home_in, &mut home_out);
    let resp = call_tool(
        &mut home_in,
        &mut home_out,
        60,
        "brain_session_start",
        serde_json::json!({"harness":"agy"}),
    );
    assert!(
        rejected(&resp),
        "HOME server must not bind sessions: {resp}"
    );
    let resp = call_tool(
        &mut home_in,
        &mut home_out,
        61,
        "brain_learn",
        serde_json::json!({"title":"x","claim":"y","harness":"agy"}),
    );
    assert!(
        rejected(&resp),
        "HOME server must not submit candidates: {resp}"
    );
    let resp = call_tool(
        &mut home_in,
        &mut home_out,
        62,
        "brain_checkpoint",
        serde_json::json!({"harness":"agy","session_id":s1,"session_token":t1,"objective":"x","cwd":r.to_str().unwrap()}),
    );
    assert!(rejected(&resp));
    drop(home_in);
    let _ = home_child.wait();

    let (mut unrel_child, mut unrel_in, mut unrel_out) = start_server_env(
        v,
        s,
        "candidate-memory-write",
        repo2.path(),
        home.path(),
        false,
    );
    init_mcp(&mut unrel_in, &mut unrel_out);
    let (u_sess, u_tok) = start_bound(&mut unrel_in, &mut unrel_out, 70, "agy");
    let resp = call_tool(
        &mut unrel_in,
        &mut unrel_out,
        71,
        "brain_learn",
        serde_json::json!({"title":"x","claim":"y","harness":"agy","project_id":"other"}),
    );
    assert!(rejected(&resp));
    let resp = call_tool(
        &mut unrel_in,
        &mut unrel_out,
        72,
        "brain_learn",
        serde_json::json!({"title":"x","claim":"y","harness":"agy","session_id":u_sess,"session_token":u_tok,"task_id":task_id}),
    );
    assert!(rejected(&resp));
    let resp = call_tool(
        &mut unrel_in,
        &mut unrel_out,
        73,
        "brain_context",
        serde_json::json!({"cwd":r.to_str().unwrap()}),
    );
    assert!(rejected(&resp));
    drop(unrel_in);
    let _ = unrel_child.wait();
}

fn detect_project_for(p: &Path) -> brain_core::project::ProjectIdentity {
    brain_core::project::detect_project(p, &std::collections::BTreeMap::new())
}

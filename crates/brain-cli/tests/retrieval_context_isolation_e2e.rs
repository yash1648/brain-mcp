use std::collections::BTreeMap;
use std::process::Command;

use brain_core::project::detect_project;
use tempfile::TempDir;

fn brain_bin() -> &'static str {
    env!("CARGO_BIN_EXE_brain")
}

fn run_json(args: &[&str]) -> serde_json::Value {
    let output = Command::new(brain_bin()).args(args).output().unwrap();
    assert!(
        output.status.success(),
        "command failed: {:?}\nstderr: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn context_assembly_includes_project_and_global_but_not_other_projects() {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let repo = TempDir::new().unwrap();
    let v = vault.path().to_str().unwrap();
    let s = state.path().to_str().unwrap();
    let cwd = repo.path().to_str().unwrap();
    let project_id = detect_project(repo.path(), &BTreeMap::new()).id;

    run_json(&["--vault", v, "--state-dir", s, "--json", "init"]);

    let remember = |path: &str, title: &str, content: &str, scope: &str, project: Option<&str>| {
        let mut args = vec![
            "--vault",
            v,
            "--state-dir",
            s,
            "--json",
            "remember",
            "--path",
            path,
            "--title",
            title,
            "--content",
            content,
            "--memory-type",
            "semantic",
            "--scope",
            scope,
        ];
        if let Some(pid) = project {
            args.extend(["--project", pid]);
        }
        run_json(&args);
    };

    remember(
        "p1/context.md",
        "P1 Shared Alpha",
        "sharedalpha P1_ONLY_FACT owned by the active project.",
        "project",
        Some(&project_id),
    );
    remember(
        "p2/context.md",
        "P2 Shared Alpha",
        "sharedalpha P2_ONLY_FACT belongs to a different project.",
        "project",
        Some("other-project"),
    );
    remember(
        "global/context.md",
        "Global Shared Alpha",
        "sharedalpha GLOBAL_ONLY_FACT is explicitly global knowledge.",
        "global",
        None,
    );

    let ctx = run_json(&[
        "--vault",
        v,
        "--state-dir",
        s,
        "--json",
        "context",
        "--cwd",
        cwd,
        "--query",
        "sharedalpha",
        "--max-tokens",
        "2000",
    ]);

    let rendered = ctx["rendered"].as_str().unwrap();
    assert!(rendered.contains("P1_ONLY_FACT"), "{rendered}");
    assert!(rendered.contains("GLOBAL_ONLY_FACT"), "{rendered}");
    assert!(!rendered.contains("P2_ONLY_FACT"), "{rendered}");

    let included = ctx["included"].as_array().unwrap();
    let sources: Vec<&str> = included
        .iter()
        .filter_map(|item| item["source"].as_str())
        .collect();
    assert!(sources.contains(&"p1/context.md"), "{sources:?}");
    assert!(sources.contains(&"global/context.md"), "{sources:?}");
    assert!(!sources.contains(&"p2/context.md"), "{sources:?}");
}

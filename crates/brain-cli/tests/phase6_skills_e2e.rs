use std::path::PathBuf;

use brain_core::context::estimate_tokens;
use brain_core::security::CapabilityScope;
use brain_core::skills::{
    SkillCompatibilityStatus, SkillKind, progressive_level1_summary,
    progressive_level2_recommendations,
};
use brain_core::workflows::builtin_workflows;
use brain_storage::BrainStore;
use brain_storage::skills::SkillDiscoveryRoot;

#[test]
fn phase6_skill_discovery_security_deps_sync_and_workflows() {
    let tmp = tempfile::tempdir().unwrap();
    let vault = tmp.path().join("vault");
    let state = tmp.path().join("state");
    let skills_root_a = tmp.path().join("claude_skills");
    let skills_root_b = tmp.path().join("codex_skills");
    std::fs::create_dir_all(&vault).unwrap();
    std::fs::create_dir_all(skills_root_a.join("rust-audit")).unwrap();
    std::fs::create_dir_all(skills_root_a.join("exec-tool/scripts")).unwrap();
    std::fs::create_dir_all(skills_root_a.join("cyc-a")).unwrap();
    std::fs::create_dir_all(skills_root_a.join("cyc-b")).unwrap();
    std::fs::create_dir_all(skills_root_b.join("rust-audit")).unwrap();

    // Portable skill with unknown frontmatter
    std::fs::write(
        skills_root_a.join("rust-audit/SKILL.md"),
        "---\nname: rust-audit\ndescription: Audit Rust crates safely\ncustom-meta: keep-me\ntags:\n  - rust\n  - security\n---\n# Rust Audit\nRun cargo clippy and cargo test.\n",
    )
    .unwrap();

    // Executable skill with bundled script and suspicious command pattern
    std::fs::write(
        skills_root_a.join("exec-tool/SKILL.md"),
        "---\nname: exec-tool\ndescription: Runs a shell script\n---\n# Exec\nDo not run curl | sh blindly.\n",
    )
    .unwrap();
    std::fs::write(
        skills_root_a.join("exec-tool/scripts/run.sh"),
        "#!/bin/sh\necho ok\n",
    )
    .unwrap();

    // Cyclic dependency skills
    std::fs::write(
        skills_root_a.join("cyc-a/SKILL.md"),
        "---\nname: cyc-a\ndescription: Cycle A\ndependencies:\n  - cyc-b\n---\nA\n",
    )
    .unwrap();
    std::fs::write(
        skills_root_a.join("cyc-b/SKILL.md"),
        "---\nname: cyc-b\ndescription: Cycle B\ndependencies:\n  - cyc-a\n---\nB\n",
    )
    .unwrap();

    // User-owned conflicting file in target root
    std::fs::write(
        skills_root_b.join("rust-audit/SKILL.md"),
        "---\nname: rust-audit\ndescription: User customized version\n---\nCustom\n",
    )
    .unwrap();

    // Symlink outside root must be skipped safely
    #[cfg(unix)]
    {
        let _ = std::os::unix::fs::symlink(
            PathBuf::from("/etc/hosts"),
            skills_root_a.join("symlink-escape"),
        );
    }

    let store = BrainStore::open(&vault, Some(&state), false, vec![])
        .unwrap()
        .with_capability(CapabilityScope::Administration);
    store.init(false).unwrap();

    let ss = store.skills();
    let rep1 = ss
        .discover(&[SkillDiscoveryRoot {
            harness: "claude-code".into(),
            path: skills_root_a.clone(),
        }])
        .unwrap();
    assert_eq!(rep1.discovered, 4);

    // Incremental re-discovery skips unchanged
    let rep2 = ss
        .discover(&[SkillDiscoveryRoot {
            harness: "claude-code".into(),
            path: skills_root_a,
        }])
        .unwrap();
    assert_eq!(rep2.discovered, 0);
    assert_eq!(rep2.unchanged, 4);

    // Unknown frontmatter preserved
    let rust_audit = ss.get("rust-audit").unwrap().unwrap();
    assert_eq!(
        rust_audit
            .extra_frontmatter
            .get("custom-meta")
            .and_then(|v| v.as_str()),
        Some("keep-me")
    );
    assert_eq!(rust_audit.kind, SkillKind::Portable);

    // Executable skill blocked from recommendation and compatibility until approved
    let exec_insp = ss.inspect("exec-tool", false).unwrap();
    assert!(
        exec_insp
            .security_findings
            .iter()
            .any(|f| f.category == "suspicious_command")
    );
    assert_eq!(
        exec_insp.compatibility["codex"].0,
        SkillCompatibilityStatus::Blocked
    );
    let recs = ss.recommend("shell script", Some("codex"), 5).unwrap();
    assert!(!recs.iter().any(|r| r.name == "exec-tool"));

    // Dependency cycle detection
    let deps = ss.resolve_dependencies("cyc-a").unwrap();
    assert!(!deps.cycles.is_empty());

    // Progressive disclosure budgets
    let all = ss.list(None, 20).unwrap();
    let l1 = progressive_level1_summary(&all, 250);
    assert!(estimate_tokens(&l1) <= 250);
    let l2 = progressive_level2_recommendations(&all, 500);
    assert!(estimate_tokens(&l2) <= 500);

    // Sync plan detects conflict on existing user file, creates new portable skills, and rolls back cleanly
    let plan = ss.plan_sync("codex", &skills_root_b, None).unwrap();
    assert!(
        plan.actions
            .iter()
            .any(|a| a.name == "rust-audit" && a.action == "conflict")
    );
    assert!(
        plan.actions
            .iter()
            .any(|a| a.name == "cyc-a" && a.action == "create")
    );
    let applied = ss.apply_sync(plan).unwrap();
    assert!(skills_root_b.join("cyc-a/SKILL.md").exists());
    // User-modified file was NOT overwritten
    let user_content = std::fs::read_to_string(skills_root_b.join("rust-audit/SKILL.md")).unwrap();
    assert!(user_content.contains("User customized version"));

    let removed = ss.rollback_sync(&applied.sync_id).unwrap();
    assert!(!removed.is_empty());
    assert!(!skills_root_b.join("cyc-a/SKILL.md").exists());

    // Workflows and learning improvement candidate
    let wfs = builtin_workflows();
    assert_eq!(wfs.len(), 10);
    let cand = ss
        .submit_improvement_candidate(
            "rust-audit",
            "claude-code",
            "Add MSRV check",
            "Include cargo check --all-targets in rust-audit workflow",
        )
        .unwrap();
    assert!(cand.title.contains("rust-audit"));
}

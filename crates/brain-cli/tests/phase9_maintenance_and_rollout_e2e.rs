use std::collections::{BTreeMap, HashSet};
use std::process::Command;

use tempfile::TempDir;

use brain_core::context::{ContextBudget, estimate_tokens};
use brain_core::project::detect_project;
use brain_storage::BrainStore;
use brain_storage::maintenance::MaintenanceCadence;

fn brain_bin() -> &'static str {
    env!("CARGO_BIN_EXE_brain")
}

#[test]
fn cross_workspace_project_isolation_and_startup_budgets() {
    let tmp = TempDir::new().unwrap();
    let vault = tmp.path().join("vault");
    let state = tmp.path().join("state");
    std::fs::create_dir_all(&vault).unwrap();

    let store = BrainStore::open(&vault, Some(&state), false, vec![]).unwrap();
    store.init(false).unwrap();
    store.index(false).unwrap();

    let workspaces = [
        ("rust_app", "Cargo.toml", "[package]\nname = \"rust_app\"\n"),
        ("py_app", "pyproject.toml", "[project]\nname = \"py_app\"\n"),
        (
            "java_app",
            "pom.xml",
            "<project><artifactId>java_app</artifactId></project>\n",
        ),
        ("node_app", "package.json", "{\"name\":\"node_app\"}\n"),
        ("plain_dir", "README.md", "# Plain non-git directory\n"),
    ];

    let mut seen_ids = HashSet::new();
    for (dir_name, manifest, content) in workspaces {
        let ws = tmp.path().join(dir_name);
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::write(ws.join(manifest), content).unwrap();

        let proj = detect_project(&ws, &BTreeMap::new());
        assert!(
            seen_ids.insert(proj.id.clone()),
            "duplicate project id {} for {}",
            proj.id,
            dir_name
        );
        assert_ne!(proj.name, "brain-mcp");

        // Startup context stays within 700 tokens and 2800 chars
        let out = Command::new(brain_bin())
            .args([
                "--vault",
                vault.to_str().unwrap(),
                "--state-dir",
                state.to_str().unwrap(),
                "context",
                "--startup",
                "--cwd",
                ws.to_str().unwrap(),
            ])
            .output()
            .unwrap();
        assert!(out.status.success());
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(stdout.chars().count() <= 2800);
        assert!(estimate_tokens(&stdout) <= 700);
    }
}

#[test]
fn maintenance_daily_weekly_monthly_and_systemd_schedule() {
    let tmp = TempDir::new().unwrap();
    let vault = tmp.path().join("vault");
    let state = tmp.path().join("state");
    let sysd = tmp.path().join("systemd_user");
    std::fs::create_dir_all(&vault).unwrap();
    std::fs::write(vault.join("note.md"), "# Note\nMaintenance test.\n").unwrap();

    let store = BrainStore::open(&vault, Some(&state), false, vec![]).unwrap();
    store.init(false).unwrap();

    // Dry-run does not mutate or create backups
    let mr = store.maintenance();
    let dry = mr.run(MaintenanceCadence::Daily, true).unwrap();
    assert!(dry.dry_run);
    assert!(!dry.skipped_actions.is_empty());
    assert!(mr.status().last_run.is_none());

    // Daily run indexes and creates verified backup
    let daily = mr.run(MaintenanceCadence::Daily, false).unwrap();
    assert_eq!(daily.overall_health, "healthy");
    assert_eq!(daily.indexed_notes, 1);
    assert!(daily.last_verified_backup.is_some());

    // Weekly and Monthly (includes recovery drill in temp dir)
    let weekly = mr.run(MaintenanceCadence::Weekly, false).unwrap();
    assert_eq!(weekly.overall_health, "healthy");
    let monthly = mr.run(MaintenanceCadence::Monthly, false).unwrap();
    assert_eq!(monthly.overall_health, "healthy");
    assert_eq!(monthly.recovery_drill_ok, Some(true));
    assert_eq!(mr.status().history_count, 3);

    // Read-only store rejects non-dry-run maintenance
    let ro = BrainStore::open(&vault, Some(&state), true, vec![]).unwrap();
    assert!(
        ro.maintenance()
            .run(MaintenanceCadence::Daily, false)
            .is_err()
    );

    // CLI schedule & disable in isolated systemd_dir
    let sched_out = Command::new(brain_bin())
        .args([
            "--vault",
            vault.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "maintenance",
            "schedule",
            "--confirm",
            "--systemd-dir",
            sysd.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(sched_out.status.success());
    assert!(sysd.join("brain-maintenance-daily.timer").exists());
    assert!(sysd.join("brain-maintenance-weekly.service").exists());
    assert!(sysd.join("brain-maintenance-monthly.timer").exists());

    let dis_out = Command::new(brain_bin())
        .args([
            "--vault",
            vault.to_str().unwrap(),
            "--state-dir",
            state.to_str().unwrap(),
            "maintenance",
            "disable",
            "--confirm",
            "--systemd-dir",
            sysd.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(dis_out.status.success());
    assert!(!sysd.join("brain-maintenance-daily.timer").exists());
    let _ = ContextBudget::from_tokens(700);
}

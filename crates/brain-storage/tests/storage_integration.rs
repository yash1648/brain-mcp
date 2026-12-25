use std::sync::Arc;
use std::thread;

use proptest::prelude::*;
use tempfile::TempDir;

use brain_core::CoreError;
use brain_core::checkpoint::{SessionCheckpoint, evaluate_resume_drift};
use brain_core::model::{MemoryType, Provenance, Scope, VerificationStatus};
use brain_core::project::detect_project;
use brain_core::security::validate_rel_path;
use brain_storage::backup::{create_backup, restore_backup, verify_backup};
use brain_storage::search::{SearchQuery, sanitize_fts_query};
use brain_storage::{BrainStore, RememberRequest, StorageError, UpdateRequest};

fn setup_temp_store(read_only: bool) -> (TempDir, TempDir, BrainStore) {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let store = BrainStore::open(vault.path(), Some(state.path()), read_only, Vec::new()).unwrap();
    (vault, state, store)
}

#[test]
fn legacy_note_indexing_and_rebuild_recovery() {
    let (vault, state, store) = setup_temp_store(false);
    std::fs::create_dir_all(vault.path().join("Brain/Memory")).unwrap();
    std::fs::write(
        vault.path().join("Brain/Memory/Legacy.md"),
        "# Legacy Note\n\nSee [[TargetNote]] and #project/alpha.\n",
    )
    .unwrap();
    std::fs::write(vault.path().join(".env"), "SECRET_KEY=do_not_index\n").unwrap();

    store.init(false).unwrap();
    let stats = store.index(false).unwrap();
    assert_eq!(stats.indexed, 1);
    assert_eq!(stats.excluded, 1);

    let hits = store
        .search(&SearchQuery {
            query: "Legacy".into(),
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].path, "Brain/Memory/Legacy.md");

    // Simulate crash / DB loss and rebuild from canonical Markdown
    drop(store);
    std::fs::remove_file(
        state
            .path()
            .join("vaults")
            .read_dir()
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path()
            .join("index.sqlite"),
    )
    .unwrap();

    let store2 = BrainStore::open(vault.path(), Some(state.path()), false, Vec::new()).unwrap();
    let rebuild_stats = store2.index(true).unwrap();
    assert_eq!(rebuild_stats.indexed, 1);
    let hits2 = store2
        .search(&SearchQuery {
            query: "TargetNote".into(),
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    // "TargetNote" is in body text, so FTS5 finds it
    assert_eq!(hits2.len(), 1);
}

#[test]
fn revision_and_external_edit_conflict_detection() {
    let (vault, _state, store) = setup_temp_store(false);
    store.init(false).unwrap();

    let (path, rec) = store
        .remember(RememberRequest {
            rel_path: "Brain/Decisions/adr.md".into(),
            title: "ADR 1".into(),
            content: "Use SQLite FTS5.".into(),
            memory_type: MemoryType::Decision,
            scope: Scope::Global,
            project_id: None,
            tags: vec!["decision".into()],
            provenance: Provenance::User,
            sources: vec![],
        })
        .unwrap();
    assert_eq!(rec.revision, 1);

    // Wrong revision fails
    let err = store
        .update(UpdateRequest {
            rel_path: path.clone(),
            expected_revision: 99,
            title: None,
            content: Some("Overwrite".into()),
            tags: None,
            verification_status: None,
            archived: None,
        })
        .unwrap_err();
    assert!(matches!(
        err,
        StorageError::Core(CoreError::RevisionConflict { .. })
    ));

    // Correct revision succeeds
    let rec2 = store
        .update(UpdateRequest {
            rel_path: path.clone(),
            expected_revision: 1,
            title: None,
            content: Some("Use SQLite FTS5 + BLAKE3.".into()),
            tags: None,
            verification_status: Some(VerificationStatus::Verified),
            archived: None,
        })
        .unwrap();
    assert_eq!(rec2.revision, 2);

    // External Obsidian edit triggers ExternalConflict
    std::fs::write(vault.path().join(&path), "# Edited externally\n").unwrap();
    let ext_err = store
        .update(UpdateRequest {
            rel_path: path,
            expected_revision: 2,
            title: None,
            content: Some("Clobber".into()),
            tags: None,
            verification_status: None,
            archived: None,
        })
        .unwrap_err();
    assert!(matches!(
        ext_err,
        StorageError::Core(CoreError::ExternalConflict { .. })
    ));
}

#[test]
fn concurrent_writes_preserve_all_records() {
    let (vault, state, store) = setup_temp_store(false);
    store.init(false).unwrap();
    let store = Arc::new(store);

    let mut handles = Vec::new();
    for i in 0..8 {
        let v = vault.path().to_path_buf();
        let s = state.path().to_path_buf();
        handles.push(thread::spawn(move || {
            let st = BrainStore::open(&v, Some(&s), false, Vec::new()).unwrap();
            st.remember(RememberRequest {
                rel_path: format!("Brain/Concurrent/note-{i}.md"),
                title: format!("Concurrent Note {i}"),
                content: format!("Payload {i}"),
                memory_type: MemoryType::Episodic,
                scope: Scope::Session,
                project_id: None,
                tags: vec![],
                provenance: Provenance::Agent("test".into()),
                sources: vec![],
            })
            .unwrap();
        }));
    }
    for h in handles {
        h.join().unwrap();
    }

    let status = store.status().unwrap();
    assert_eq!(status.note_count, 8);
}

#[test]
fn security_symlink_escape_and_read_only_enforced() {
    let (vault, state, store) = setup_temp_store(false);
    let outside = TempDir::new().unwrap();
    let secret_file = outside.path().join("secret.md");
    std::fs::write(&secret_file, "TOP SECRET").unwrap();

    #[cfg(unix)]
    std::os::unix::fs::symlink(&secret_file, vault.path().join("escape.md")).unwrap();

    store.init(false).unwrap();
    let stats = store.index(false).unwrap();
    assert_eq!(stats.indexed, 0);

    // Direct recall of symlink outside vault must fail
    #[cfg(unix)]
    assert!(store.recall("escape.md").is_err());

    // Read-only store rejects mutations
    let ro = BrainStore::open(vault.path(), Some(state.path()), true, Vec::new()).unwrap();
    let err = ro
        .remember(RememberRequest {
            rel_path: "Brain/test.md".into(),
            title: "t".into(),
            content: "c".into(),
            memory_type: MemoryType::Semantic,
            scope: Scope::Global,
            project_id: None,
            tags: vec![],
            provenance: Provenance::User,
            sources: vec![],
        })
        .unwrap_err();
    assert!(matches!(
        err,
        StorageError::Core(CoreError::ReadOnlyViolation(_))
    ));
}

#[test]
fn backup_verify_and_restore_roundtrip() {
    let (vault, _state, store) = setup_temp_store(false);
    store.init(false).unwrap();
    store
        .remember(RememberRequest {
            rel_path: "Brain/Note1.md".into(),
            title: "Note 1".into(),
            content: "Important durable fact.".into(),
            memory_type: MemoryType::Semantic,
            scope: Scope::Global,
            project_id: None,
            tags: vec![],
            provenance: Provenance::User,
            sources: vec![],
        })
        .unwrap();

    let backup_dir = TempDir::new().unwrap();
    let manifest = create_backup(vault.path(), backup_dir.path()).unwrap();
    assert_eq!(manifest.file_count, 1);
    verify_backup(backup_dir.path()).unwrap();

    let target_vault = TempDir::new().unwrap();
    // Unconfirmed restore must fail
    assert!(matches!(
        restore_backup(backup_dir.path(), target_vault.path(), false, false),
        Err(StorageError::RestoreNotConfirmed)
    ));

    // Dry-run succeeds without writing
    let dry = restore_backup(backup_dir.path(), target_vault.path(), true, false).unwrap();
    assert_eq!(dry.to_create.len(), 1);
    assert!(!target_vault.path().join("Brain/Note1.md").exists());

    // Confirmed restore writes and matches
    let real = restore_backup(backup_dir.path(), target_vault.path(), false, true).unwrap();
    assert_eq!(real.to_create.len(), 1);
    assert!(target_vault.path().join("Brain/Note1.md").exists());
}

#[test]
fn checkpoint_and_drift_detection() {
    let (_vault, _state, store) = setup_temp_store(false);
    let repo_dir = TempDir::new().unwrap();
    let proj = detect_project(repo_dir.path(), &Default::default());

    let cp = SessionCheckpoint {
        project_id: proj.id.clone(),
        harness: "agy".into(),
        session_id: "sess-1".into(),
        objective: "Ship Phase 1".into(),
        git_branch: Some("old-branch".into()),
        git_commit: Some("0000000".into()),
        working_tree_dirty: Some(false),
        completed_work: vec!["Phase 0".into()],
        modified_files: vec!["nonexistent.rs".into()],
        test_results: None,
        known_blockers: vec![],
        next_actions: vec!["Run tests".into()],
        acceptance_criteria: vec![],
        timestamp: chrono::Utc::now(),
        revision: 1,
        superseded: false,
    };
    store.save_checkpoint(cp).unwrap();

    let (loaded, others) = store
        .load_checkpoint(&proj.id, Some("sess-1"))
        .unwrap()
        .unwrap();
    let drift = evaluate_resume_drift(&loaded, &proj, others);
    assert_eq!(drift.missing_files, vec!["nonexistent.rs"]);
}

proptest! {
    #[test]
    fn fts_sanitizer_never_produces_unbalanced_quotes(s in ".*") {
        if let Some(q) = sanitize_fts_query(&s, false) {
            let quote_count = q.chars().filter(|&c| c == '"').count();
            prop_assert_eq!(quote_count % 2, 0);
        }
    }

    #[test]
    fn path_validator_rejects_parent_segments(seg in "[a-zA-Z0-9_-]{1,10}") {
        let bad = format!("{seg}/../etc/passwd");
        prop_assert!(validate_rel_path(&bad).is_err());
    }
}

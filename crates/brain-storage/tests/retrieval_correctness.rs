use tempfile::TempDir;

use brain_core::markdown::render_note;
use brain_core::model::{
    MemoryRecord, MemoryType, Provenance, Relationship, Scope, VerificationStatus,
};
use brain_core::ranking::RetrievalMode;
use brain_storage::search::{AdvancedSearchRequest, SearchQuery};
use brain_storage::{BrainStore, RememberRequest, StorageError, UpdateRequest};

fn setup_store() -> (TempDir, TempDir, BrainStore) {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let store = BrainStore::open(vault.path(), Some(state.path()), false, Vec::new()).unwrap();
    store.init(false).unwrap();
    (vault, state, store)
}

fn remember_verified(
    store: &BrainStore,
    rel_path: &str,
    title: &str,
    content: &str,
    scope: Scope,
    project_id: Option<&str>,
    tags: Vec<&str>,
) {
    let (path, rec) = store
        .remember(RememberRequest {
            rel_path: rel_path.into(),
            title: title.into(),
            content: content.into(),
            memory_type: MemoryType::Project,
            scope,
            project_id: project_id.map(str::to_string),
            tags: tags.into_iter().map(str::to_string).collect(),
            provenance: Provenance::User,
            sources: vec![],
        })
        .unwrap();
    store
        .update(UpdateRequest {
            rel_path: path,
            expected_revision: rec.revision,
            title: None,
            content: None,
            tags: None,
            verification_status: Some(VerificationStatus::Verified),
            archived: None,
        })
        .unwrap();
}

fn seed_projects(store: &BrainStore) {
    remember_verified(
        store,
        "p1/deploy.md",
        "P1 Deploy",
        "alphaomega project one deploy uses cluster-moon facts.",
        Scope::Project,
        Some("p1"),
        vec!["deploy"],
    );
    remember_verified(
        store,
        "p2/deploy.md",
        "P2 Deploy",
        "alphaomega project two deploy uses cluster-mars facts.",
        Scope::Project,
        Some("p2"),
        vec!["deploy"],
    );
    remember_verified(
        store,
        "global/preferences.md",
        "Global Preferences",
        "alphaomega global preference uses cluster-global facts.",
        Scope::Global,
        None,
        vec!["preference"],
    );
    // Paths deliberately sort p2 before p1 so fallback filtering must happen
    // before applying the result limit.
    remember_verified(
        store,
        "a-p2/fallback.md",
        "P2 Fallback",
        "omega.beta p2 only conflict fact.",
        Scope::Project,
        Some("p2"),
        vec!["fallback"],
    );
    remember_verified(
        store,
        "m-global/fallback.md",
        "Global Fallback",
        "omega.beta global shared fact.",
        Scope::Global,
        None,
        vec!["fallback"],
    );
    remember_verified(
        store,
        "z-p1/fallback.md",
        "P1 Fallback",
        "omega.beta p1 only conflict fact.",
        Scope::Project,
        Some("p1"),
        vec!["fallback"],
    );
}

#[test]
fn direct_and_fallback_search_enforce_project_visibility() {
    let (_vault, _state, store) = setup_store();
    seed_projects(&store);

    let direct = store
        .search(&SearchQuery {
            query: "alphaomega".into(),
            project_id: Some("p1".into()),
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(direct.len(), 1);
    assert_eq!(direct[0].path, "p1/deploy.md");
    assert_eq!(direct[0].project_id.as_deref(), Some("p1"));

    let direct_global = store
        .search(&SearchQuery {
            query: "alphaomega".into(),
            project_id: Some("p1".into()),
            include_global: true,
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    let global_paths: Vec<_> = direct_global.iter().map(|h| h.path.as_str()).collect();
    assert_eq!(global_paths, vec!["global/preferences.md", "p1/deploy.md"]);
    assert!(
        !global_paths.iter().any(|p| p.starts_with("p2/")),
        "p2 must not leak into p1 search"
    );

    let unscoped = store
        .search(&SearchQuery {
            query: "alphaomega".into(),
            limit: 10,
            ..Default::default()
        })
        .unwrap();
    let unscoped_paths: Vec<_> = unscoped.iter().map(|h| h.path.as_str()).collect();
    assert_eq!(
        unscoped_paths,
        vec!["global/preferences.md", "p1/deploy.md", "p2/deploy.md"]
    );

    // Add an unindexed note so FTS has no entries for it and the ripgrep
    // fallback path is exercised with real project metadata.
    let unindexed_dir = _vault.path().join("unindexed");
    std::fs::create_dir_all(&unindexed_dir).unwrap();
    std::fs::write(
        unindexed_dir.join("p1.md"),
        "---\nid: rg-p1\nproject_id: p1\nscope: project\nverification_status: verified\n---\n\nomina omega.beta p1 only conflict fact.\n",
    )
    .unwrap();
    std::fs::write(
        unindexed_dir.join("p2.md"),
        "---\nid: rg-p2\nproject_id: p2\nscope: project\nverification_status: verified\n---\n\nomina omega.beta p2 only conflict fact.\n",
    )
    .unwrap();
    std::fs::write(
        unindexed_dir.join("global.md"),
        "---\nid: rg-global\nscope: global\nverification_status: verified\n---\n\nomina omega.beta global shared fact.\n",
    )
    .unwrap();
    let fallback_q = SearchQuery {
        query: "omina omega.beta".into(),
        project_id: Some("p1".into()),
        limit: 1,
        allow_rg_fallback: true,
        ..Default::default()
    };
    let fallback = brain_storage::search::search_ripgrep_fallback(_vault.path(), &[], &fallback_q);
    assert_eq!(fallback.len(), 1);
    assert_eq!(fallback[0].path, "unindexed/p1.md");
    assert_eq!(fallback[0].project_id.as_deref(), Some("p1"));
    assert_eq!(fallback[0].scope, "project");
    assert_eq!(fallback[0].verification_status, "verified");
    assert_eq!(fallback[0].source_backend, "ripgrep_fallback");

    let fallback_with_global = brain_storage::search::search_ripgrep_fallback(
        _vault.path(),
        &[],
        &SearchQuery {
            query: "omina omega.beta".into(),
            project_id: Some("p1".into()),
            include_global: true,
            limit: 10,
            allow_rg_fallback: true,
            ..Default::default()
        },
    );
    let fallback_paths: Vec<_> = fallback_with_global
        .iter()
        .map(|h| h.path.as_str())
        .collect();
    assert_eq!(
        fallback_paths,
        vec!["unindexed/global.md", "unindexed/p1.md"]
    );
    assert!(
        !fallback_paths
            .iter()
            .any(|p| p.starts_with("unindexed/p2.md"))
    );

    let fallback_metadata_filter = brain_storage::search::search_ripgrep_fallback(
        _vault.path(),
        &[],
        &SearchQuery {
            query: "omina omega.beta".into(),
            project_id: Some("p2".into()),
            verification_status: Some("observed".into()),
            limit: 10,
            allow_rg_fallback: true,
            ..Default::default()
        },
    );
    assert!(fallback_metadata_filter.is_empty());
}

#[test]
fn semantic_and_hybrid_filter_before_candidate_limits() {
    let (_vault, _state, store) = setup_store();
    remember_verified(
        &store,
        "p1/semantic.md",
        "P1 Semantic",
        "P1SEM semantic cluster conflict fact one.",
        Scope::Project,
        Some("p1"),
        vec!["semantic"],
    );
    for idx in 0..3 {
        remember_verified(
            &store,
            &format!("p2/semantic-{idx}.md"),
            &format!("P2 Semantic {idx}"),
            &format!("P2SEM semantic cluster conflict fact two {idx}."),
            Scope::Project,
            Some("p2"),
            vec!["semantic"],
        );
    }

    let stats = store
        .index_embeddings_with("test-model", "rev-1", 4, 8, true, |batch| {
            let out: Result<Vec<Vec<f32>>, StorageError> = Ok(batch
                .iter()
                .map(|text| {
                    if text.contains("P1SEM") {
                        vec![0.8, 0.6, 0.0, 0.0]
                    } else if text.contains("P2SEM") {
                        vec![1.0, 0.0, 0.0, 0.0]
                    } else {
                        vec![0.0, 0.0, 1.0, 0.0]
                    }
                })
                .collect());
            out
        })
        .unwrap();
    assert_eq!(stats.embedded, 4);

    let query_vec = [1.0, 0.0, 0.0, 0.0];
    let semantic = store
        .advanced_search_with_vec(
            &AdvancedSearchRequest {
                query: "semantic cluster".into(),
                mode: RetrievalMode::Semantic,
                project_id: Some("p1".into()),
                memory_type: None,
                tag: None,
                after: None,
                before: None,
                verification_status: None,
                limit: 1,
                explain: true,
                allow_rg_fallback: false,
            },
            Some(&query_vec),
            "test-model",
        )
        .unwrap();
    assert_eq!(semantic.hits.len(), 1);
    assert_eq!(semantic.hits[0].path, "p1/semantic.md");
    assert!(
        semantic.hits[0]
            .backends
            .iter()
            .any(|b| b == "semantic_cosine")
    );

    let hybrid = store
        .advanced_search_with_vec(
            &AdvancedSearchRequest {
                query: "semantic cluster".into(),
                mode: RetrievalMode::Hybrid,
                project_id: Some("p1".into()),
                memory_type: None,
                tag: None,
                after: None,
                before: None,
                verification_status: None,
                limit: 1,
                explain: true,
                allow_rg_fallback: false,
            },
            Some(&query_vec),
            "test-model",
        )
        .unwrap();
    assert!(!hybrid.hits.is_empty());
    assert!(hybrid.hits.iter().all(|h| h.path.starts_with("p1/")));
    assert_eq!(hybrid.hits[0].path, "p1/semantic.md");
    assert!(
        hybrid.hits[0]
            .backends
            .iter()
            .any(|b| b == "semantic_cosine")
    );
}

#[test]
fn graph_expansion_filters_cross_project_neighbors() {
    let (vault, _state, store) = setup_store();
    let mut source = MemoryRecord::new(
        "P1 Source",
        "Source note content.",
        MemoryType::Project,
        Provenance::User,
    );
    source.scope = Scope::Project;
    source.project_id = Some("p1".into());
    source.verification_status = VerificationStatus::Verified;
    source.relationships = vec![
        Relationship {
            target: "p1/neighbor.md".into(),
            kind: "references".into(),
        },
        Relationship {
            target: "p2/target.md".into(),
            kind: "references".into(),
        },
        Relationship {
            target: "global/shared.md".into(),
            kind: "references".into(),
        },
    ];
    let mut p1_neighbor = MemoryRecord::new(
        "P1 Neighbor",
        "P1 neighbor content.",
        MemoryType::Project,
        Provenance::User,
    );
    p1_neighbor.scope = Scope::Project;
    p1_neighbor.project_id = Some("p1".into());
    let mut p2_target = MemoryRecord::new(
        "P2 Target",
        "P2 target content.",
        MemoryType::Project,
        Provenance::User,
    );
    p2_target.scope = Scope::Project;
    p2_target.project_id = Some("p2".into());
    let mut global_shared = MemoryRecord::new(
        "Global Shared",
        "Global shared content.",
        MemoryType::Semantic,
        Provenance::User,
    );
    global_shared.scope = Scope::Global;

    for (path, record) in [
        ("p1/source.md", &source),
        ("p1/neighbor.md", &p1_neighbor),
        ("p2/target.md", &p2_target),
        ("global/shared.md", &global_shared),
    ] {
        let full = vault.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, render_note(record).unwrap()).unwrap();
    }
    store.index(false).unwrap();

    let scoped = store
        .graph_neighbors_scoped("p1/source.md", 1, 20, None, Some("p1"), false)
        .unwrap();
    let targets: Vec<_> = scoped.iter().map(|e| e.target.as_str()).collect();
    assert!(targets.contains(&"p1/neighbor.md"));
    assert!(!targets.contains(&"p2/target.md"));
    assert!(!targets.contains(&"global/shared.md"));

    let with_global = store
        .graph_neighbors_scoped("p1/source.md", 1, 20, None, Some("p1"), true)
        .unwrap();
    let targets_with_global: Vec<_> = with_global.iter().map(|e| e.target.as_str()).collect();
    assert!(targets_with_global.contains(&"p1/neighbor.md"));
    assert!(targets_with_global.contains(&"global/shared.md"));
    assert!(!targets_with_global.contains(&"p2/target.md"));

    let wrong_start = store
        .graph_neighbors_scoped("p2/target.md", 1, 20, None, Some("p1"), true)
        .unwrap();
    assert!(wrong_start.is_empty());
}

#[test]
fn adaptive_lexical_handles_filler_tokenization_phrases_and_ranking() {
    let (_vault, _state, store) = setup_store();
    remember_verified(
        &store,
        "a/common.md",
        "Common Words",
        "project uses the standard cache and the plan.",
        Scope::Project,
        Some("p1"),
        vec![],
    );
    remember_verified(
        &store,
        "b/specific.md",
        "Specific Incident",
        "A Rust build failed with error[E0599]: no method named lock_exclusive found for struct File. \
         The verified replacement was to import fs4::FileExt and use fs4::FileExt::lock on the file.",
        Scope::Project,
        Some("p1"),
        vec![],
    );
    remember_verified(
        &store,
        "c/ident.md",
        "Hardware Token",
        "rare identifier XYZ_987_DELTA maps to libcublas.so.12 on a GTX 1650 Ti.",
        Scope::Project,
        Some("p1"),
        vec![],
    );

    // All-word AND would fail because of natural-language filler and paraphrase.
    let paraphrase = store
        .search(&SearchQuery {
            query: "What replacement solved the unavailable lock_exclusive method?".into(),
            project_id: Some("p1".into()),
            limit: 5,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(paraphrase[0].path, "b/specific.md");
    assert!(paraphrase[0].snippet.contains("lock_exclusive"));
    assert!(paraphrase[0].passage.contains("fs4::FileExt::lock"));
    assert_eq!(paraphrase[0].heading.as_deref(), Some("Specific Incident"));
    assert_eq!(
        paraphrase[0].passage_location.as_deref(),
        Some("title: Specific Incident")
    );
    assert!(paraphrase[0].created_at.is_some());
    assert!(paraphrase[0].updated_at.is_some());
    // last_verified_at is not stored in the SQLite notes table; None means
    // unavailable in the index (distinct from a known verification date).
    assert_eq!(paraphrase[0].last_verified_at, None);

    // Punctuation/identifier tokenization keeps dot-separated and bracketed tokens.
    for token in ["libcublas.so.12", "error[E0599]", "XYZ_987_DELTA"] {
        let hits = store
            .search(&SearchQuery {
                query: token.into(),
                project_id: Some("p1".into()),
                limit: 5,
                ..Default::default()
            })
            .unwrap();
        assert!(!hits.is_empty(), "no hit for identifier {token}");
        assert!(
            hits.iter().any(|h| h.passage.contains(token)),
            "token {token} missing from passages: {:?}",
            hits.iter().map(|h| h.passage.as_str()).collect::<Vec<_>>()
        );
    }

    // BM25 + rarity coverage must prefer the specific incident over common filler.
    let ranked = store
        .search(&SearchQuery {
            query: "What replaced the unavailable lock_exclusive method in the Rust build?".into(),
            project_id: Some("p1".into()),
            limit: 5,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(ranked[0].path, "b/specific.md");

    // Insufficient meaningful overlap must not invent a result.
    let none = store
        .search(&SearchQuery {
            query: "Which Kubernetes ingress controller was chosen for this project?".into(),
            project_id: Some("p1".into()),
            limit: 5,
            ..Default::default()
        })
        .unwrap();
    assert!(none.is_empty());
}

#[test]
fn exact_mode_preserves_phrase_semantics_and_visibility_filters_before_limit() {
    let (_vault, _state, store) = setup_store();
    remember_verified(
        &store,
        "a-p2/exact.md",
        "P2 Exact",
        "alpha beta gamma exact marker.",
        Scope::Project,
        Some("p2"),
        vec![],
    );
    remember_verified(
        &store,
        "z-p1/exact.md",
        "P1 Exact",
        "alpha beta gamma exact marker.",
        Scope::Project,
        Some("p1"),
        vec![],
    );
    let scoped = store
        .search(&SearchQuery {
            query: "alpha beta gamma exact marker".into(),
            project_id: Some("p1".into()),
            limit: 1,
            exact_phrase: true,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(scoped.len(), 1);
    assert_eq!(scoped[0].path, "z-p1/exact.md");

    let unmatched = store
        .search(&SearchQuery {
            query: "alpha gamma beta exact marker".into(),
            project_id: Some("p1".into()),
            limit: 5,
            exact_phrase: true,
            allow_rg_fallback: false,
            ..Default::default()
        })
        .unwrap();
    assert!(unmatched.is_empty());
}

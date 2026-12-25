use criterion::{Criterion, criterion_group, criterion_main};
use tempfile::TempDir;

use brain_storage::BrainStore;
use brain_storage::search::SearchQuery;

fn create_synthetic_vault(count: usize) -> (TempDir, TempDir, BrainStore) {
    let vault = TempDir::new().unwrap();
    let state = TempDir::new().unwrap();
    let dir = vault.path().join("notes");
    std::fs::create_dir_all(&dir).unwrap();
    for i in 0..count {
        let content = format!(
            "---\ntitle: Synthetic Note {i}\ntags: [bench, topic-{}]\n---\n\n# Synthetic Note {i}\n\nThis note records benchmark payload item {i} about Rust SQLite FTS5 indexing.\n",
            i % 20
        );
        std::fs::write(dir.join(format!("note-{i:06}.md")), content).unwrap();
    }
    let store = BrainStore::open(vault.path(), Some(state.path()), false, Vec::new()).unwrap();
    store.index(false).unwrap();
    (vault, state, store)
}

fn bench_search_1k_and_10k(c: &mut Criterion) {
    let (_v1, _s1, store1k) = create_synthetic_vault(1_000);
    c.bench_function("fts5_search_1k_notes", |b| {
        b.iter(|| {
            let hits = store1k
                .search(&SearchQuery {
                    query: "SQLite FTS5".into(),
                    limit: 10,
                    ..Default::default()
                })
                .unwrap();
            assert!(!hits.is_empty());
        });
    });

    let (_v10, _s10, store10k) = create_synthetic_vault(10_000);
    c.bench_function("fts5_search_10k_notes", |b| {
        b.iter(|| {
            let hits = store10k
                .search(&SearchQuery {
                    query: "SQLite FTS5".into(),
                    limit: 10,
                    ..Default::default()
                })
                .unwrap();
            assert!(!hits.is_empty());
        });
    });
}

criterion_group!(benches, bench_search_1k_and_10k);
criterion_main!(benches);

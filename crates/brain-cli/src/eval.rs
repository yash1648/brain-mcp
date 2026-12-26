use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, ensure};
use serde::{Deserialize, Serialize};
use tempfile::TempDir;

use brain_core::model::{MemoryType, Provenance, Scope, VerificationStatus};
use brain_core::ranking::RetrievalMode;
use brain_storage::search::AdvancedSearchRequest;
use brain_storage::{BrainStore, RememberRequest, UpdateRequest};

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Dataset {
    version: u32,
    notes: Vec<Note>,
    questions: Vec<Question>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Note {
    id: String,
    path: String,
    title: String,
    content: String,
    memory_type: String,
    project_id: Option<String>,
    verification_status: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Passage {
    note_id: String,
    contains: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Question {
    id: String,
    question: String,
    category: String,
    project_scope: Option<String>,
    expected_note_ids: Vec<String>,
    expected_passages: Vec<Passage>,
    answerable: bool,
    acceptable_sources: Vec<String>,
}

fn validate(dataset: &Dataset) -> anyhow::Result<()> {
    ensure!(
        dataset.version == 1,
        "unsupported evaluation dataset version"
    );
    ensure!(!dataset.notes.is_empty(), "dataset has no notes");
    ensure!(!dataset.questions.is_empty(), "dataset has no questions");
    let mut note_ids = HashSet::new();
    let mut paths = HashSet::new();
    let mut by_id = HashMap::new();
    let mut projects = HashSet::new();
    for note in &dataset.notes {
        ensure!(!note.id.trim().is_empty(), "empty note id");
        ensure!(note_ids.insert(&note.id), "duplicate note id: {}", note.id);
        ensure!(
            paths.insert(&note.path) && !note.path.is_empty(),
            "duplicate or empty note path: {}",
            note.path
        );
        ensure!(
            !note.path.starts_with('/')
                && !note.path.split('/').any(|part| part == "." || part == ".."),
            "unsafe note path: {}",
            note.path
        );
        ensure!(
            MemoryType::parse(&note.memory_type).is_some(),
            "invalid memory type: {}",
            note.memory_type
        );
        ensure!(
            VerificationStatus::parse(&note.verification_status).is_some(),
            "invalid verification status: {}",
            note.verification_status
        );
        if let Some(project) = &note.project_id {
            ensure!(!project.trim().is_empty(), "empty note project id");
            projects.insert(project.as_str());
        }
        by_id.insert(note.id.as_str(), note);
    }
    let mut question_ids = HashSet::new();
    for q in &dataset.questions {
        ensure!(
            !q.id.trim().is_empty() && question_ids.insert(&q.id),
            "duplicate or empty question id: {}",
            q.id
        );
        ensure!(
            !q.question.trim().is_empty() && !q.category.trim().is_empty(),
            "empty question or category: {}",
            q.id
        );
        if let Some(scope) = &q.project_scope {
            ensure!(
                projects.contains(scope.as_str()),
                "invalid project scope in {}: {}",
                q.id,
                scope
            );
        }
        ensure!(
            q.answerable == !q.expected_note_ids.is_empty(),
            "inconsistent answerability in {}",
            q.id
        );
        ensure!(
            q.answerable == !q.acceptable_sources.is_empty(),
            "inconsistent acceptable sources in {}",
            q.id
        );
        ensure!(
            q.answerable == !q.expected_passages.is_empty(),
            "inconsistent expected passages in {}",
            q.id
        );
        let mut expected = HashSet::new();
        for id in &q.expected_note_ids {
            ensure!(
                expected.insert(id),
                "duplicate expected note id in {}",
                q.id
            );
            let note = by_id
                .get(id.as_str())
                .with_context(|| format!("missing expected note {id} in {}", q.id))?;
            ensure!(
                q.project_scope
                    .as_ref()
                    .is_none_or(|scope| note.project_id.as_ref() == Some(scope)),
                "expected note outside project scope in {}",
                q.id
            );
            ensure!(
                q.acceptable_sources.contains(&note.path),
                "expected note missing acceptable source in {}",
                q.id
            );
        }
        for source in &q.acceptable_sources {
            let note = dataset.notes.iter().find(|n| n.path == *source);
            ensure!(
                note.is_some(),
                "missing acceptable source {source} in {}",
                q.id
            );
            ensure!(
                q.project_scope
                    .as_ref()
                    .is_none_or(|scope| note.and_then(|n| n.project_id.as_ref()) == Some(scope)),
                "acceptable source outside project scope in {}",
                q.id
            );
        }
        for passage in &q.expected_passages {
            let note = by_id
                .get(passage.note_id.as_str())
                .with_context(|| format!("missing passage note in {}", q.id))?;
            ensure!(
                expected.contains(&passage.note_id)
                    && !passage.contains.is_empty()
                    && note.content.contains(&passage.contains),
                "invalid passage reference in {}",
                q.id
            );
        }
    }
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct Ratio {
    pub numerator: f64,
    pub denominator: usize,
    pub percentage: f64,
}

impl Ratio {
    fn new(numerator: f64, denominator: usize) -> Self {
        Self {
            numerator,
            denominator,
            percentage: if denominator == 0 {
                0.0
            } else {
                numerator * 100.0 / denominator as f64
            },
        }
    }
}

#[derive(Debug, Serialize)]
pub struct CategoryReport {
    pub questions: usize,
    pub recall_at_1: Ratio,
    pub recall_at_5: Ratio,
    pub no_result_accuracy: Ratio,
    pub failures: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct ModeMetrics {
    pub mode: String,
    pub total_queries: usize,
    pub recall_at_1: Ratio,
    pub recall_at_5: Ratio,
    pub mrr_at_10: Ratio,
    pub ndcg_at_10: Ratio,
    pub no_result_accuracy: Ratio,
    pub project_isolation_violations: Ratio,
    pub source_correctness: Ratio,
    pub passage_reference_hits: Ratio,
    pub categories: BTreeMap<String, CategoryReport>,
    pub queries: Vec<QueryTrace>,
}

#[derive(Debug, Serialize)]
pub struct QueryTrace {
    pub id: String,
    pub category: String,
    pub answerable: bool,
    pub project_scope: Option<String>,
    pub hits: Vec<TraceHit>,
}

#[derive(Debug, Serialize)]
pub struct TraceHit {
    pub rank: usize,
    pub id: String,
    pub path: String,
    pub score: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantic_score: Option<f64>,
    pub backends: Vec<String>,
    pub authorized: bool,
    pub explanation: Option<brain_core::ranking::ScoreBreakdown>,
}

#[derive(Debug, Serialize)]
pub struct EvalReport {
    pub dataset_version: u32,
    pub dataset_hash_blake3: String,
    pub fixture_corpus_hash_blake3: String,
    pub dataset_notes: usize,
    pub dev_queries: usize,
    pub held_out_queries: usize,
    pub model_id: String,
    pub model_configuration: String,
    pub modes: Vec<ModeMetrics>,
}

#[derive(Default)]
struct Counts {
    questions: usize,
    positive: usize,
    negative: usize,
    r1: f64,
    r5: f64,
    mrr: f64,
    ndcg: f64,
    no_result: f64,
    source_ok: f64,
    source_total: usize,
    passage_ok: f64,
    passage_total: usize,
    violations: f64,
    hits: usize,
    failures: Vec<String>,
}

fn is_authorized(
    q: &Question,
    path: &str,
    path_projects: &HashMap<String, Option<String>>,
) -> bool {
    q.project_scope
        .as_ref()
        .is_none_or(|scope| path_projects.get(path).and_then(Option::as_ref) == Some(scope))
}

impl Counts {
    fn record(
        &mut self,
        q: &Question,
        hits: &[brain_storage::search::RankedHit],
        id_paths: &HashMap<String, String>,
        path_projects: &HashMap<String, Option<String>>,
    ) {
        self.questions += 1;
        if q.project_scope.is_some() {
            self.hits += hits.len();
        }
        let violations = hits
            .iter()
            .filter(|hit| !is_authorized(q, &hit.path, path_projects))
            .count();
        self.violations += violations as f64;
        if violations > 0 {
            self.failures.push(format!(
                "{}: {violations} project isolation violations",
                q.id
            ));
        }
        if !q.answerable {
            self.negative += 1;
            if hits.is_empty() {
                self.no_result += 1.0;
            } else {
                self.failures.push(format!("{}: unexpected result", q.id));
            }
            return;
        }
        self.positive += 1;
        self.source_total += 1;
        if hits
            .first()
            .is_some_and(|hit| q.acceptable_sources.contains(&hit.path))
        {
            self.source_ok += 1.0;
        } else {
            self.failures
                .push(format!("{}: top source not acceptable", q.id));
        }
        let expected: HashSet<&str> = q
            .expected_note_ids
            .iter()
            .filter_map(|id| id_paths.get(id).map(String::as_str))
            .collect();
        let ranks: Vec<usize> = hits
            .iter()
            .enumerate()
            .filter_map(|(i, h)| expected.contains(h.path.as_str()).then_some(i))
            .collect();
        if ranks.first() == Some(&0) {
            self.r1 += 1.0;
        } else {
            self.failures
                .push(format!("{}: expected source absent at 1", q.id));
        }
        if ranks.iter().any(|i| *i < 5) {
            self.r5 += 1.0;
        } else {
            self.failures
                .push(format!("{}: expected source absent at 5", q.id));
        }
        if let Some(first) = ranks.first() {
            self.mrr += 1.0 / (*first + 1) as f64;
        }
        let dcg: f64 = ranks.iter().map(|i| 1.0 / (*i as f64 + 2.0).log2()).sum();
        let ideal: f64 = (0..expected.len().min(10))
            .map(|i| 1.0 / (i as f64 + 2.0).log2())
            .sum();
        if ideal > 0.0 {
            self.ndcg += dcg / ideal;
        }
        self.passage_total += 1;
        if hits.iter().any(|hit| {
            q.expected_passages.iter().any(|p| {
                id_paths.get(&p.note_id) == Some(&hit.path) && hit.snippet.contains(&p.contains)
            })
        }) {
            self.passage_ok += 1.0;
        } else {
            self.failures.push(format!(
                "{}: expected passage not in returned snippets",
                q.id
            ));
        }
    }
}

fn embed_bow(text: &str) -> Vec<f32> {
    const VOCAB: &[&str] = &[
        "error",
        "lock",
        "sqlite",
        "markdown",
        "canonical",
        "xdg",
        "career",
        "mcp",
        "reelforge",
        "nvenc",
        "preferences",
        "secrets",
        "chunking",
        "graph",
        "hybrid",
        "obsidian",
        "wikilinks",
        "xyz_987_delta",
        "cuda",
        "libcublas",
        "onnx",
        "fastembed",
        "harnesses",
        "agy",
        "codex",
        "opencode",
        "hermes",
        "prompt",
        "injection",
    ];
    let lower = text.to_ascii_lowercase();
    let mut v: Vec<f32> = VOCAB
        .iter()
        .map(|word| if lower.contains(word) { 1.0 } else { 0.0 })
        .collect();
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in &mut v {
            *x /= norm;
        }
    }
    v
}

pub fn run_evaluation_with_options(
    real_bge: bool,
    model_dir: Option<&Path>,
    split_filter: Option<&str>,
    dataset_path: Option<&Path>,
) -> anyhow::Result<EvalReport> {
    let bytes = if let Some(path) = dataset_path {
        std::fs::read(path).with_context(|| format!("reading dataset {}", path.display()))?
    } else {
        include_bytes!("../../../evaluation/dev-v1.json").to_vec()
    };
    let dataset: Dataset = serde_json::from_slice(&bytes).context("parsing evaluation dataset")?;
    validate(&dataset)?;
    let prefix = match split_filter {
        Some("dev") => Some("d"),
        Some("held_out") => Some("h"),
        other => other,
    };
    let selected: Vec<&Question> = dataset
        .questions
        .iter()
        .filter(|q| prefix.is_none_or(|split| q.id.starts_with(split)))
        .collect();
    ensure!(!selected.is_empty(), "no questions selected");
    let vault = TempDir::new()?;
    let state = TempDir::new()?;
    let store = BrainStore::open(vault.path(), Some(state.path()), false, Vec::new())?;
    store.init(false)?;
    let mut id_paths = HashMap::new();
    let mut path_to_id = HashMap::new();
    let mut path_projects = HashMap::new();
    for note in &dataset.notes {
        let memory_type = MemoryType::parse(&note.memory_type).context("validated memory type")?;
        let status =
            VerificationStatus::parse(&note.verification_status).context("validated status")?;
        let (_, record) = store.remember(RememberRequest {
            rel_path: note.path.clone(),
            title: note.title.clone(),
            content: note.content.clone(),
            memory_type,
            scope: if note.project_id.is_some() {
                Scope::Project
            } else {
                Scope::Global
            },
            project_id: note.project_id.clone(),
            tags: Vec::new(),
            provenance: Provenance::User,
            sources: Vec::new(),
        })?;
        if record.verification_status != status {
            store.update(UpdateRequest {
                rel_path: note.path.clone(),
                expected_revision: 1,
                title: None,
                content: None,
                tags: None,
                verification_status: Some(status),
                archived: None,
            })?;
        }
        id_paths.insert(note.id.clone(), note.path.clone());
        path_to_id.insert(note.path.clone(), note.id.clone());
        path_projects.insert(note.path.clone(), note.project_id.clone());
    }
    #[cfg(feature = "semantic")]
    let embedder = if real_bge {
        let dir = model_dir
            .map(Path::to_path_buf)
            .unwrap_or_else(|| brain_storage::semantic::model_dir(&store.state_paths.models_dir));
        Some(brain_storage::semantic::onnx::LocalEmbedder::load_offline(
            &dir,
        )?)
    } else {
        None
    };
    #[cfg(not(feature = "semantic"))]
    if real_bge {
        let _ = model_dir;
        anyhow::bail!("--real-bge requires compiling brain-cli with `--features semantic`");
    }
    let model_id = if real_bge {
        brain_storage::semantic::DEFAULT_MODEL_ID
    } else {
        "eval-bow"
    };
    if real_bge {
        #[cfg(feature = "semantic")]
        if let Some(ref emb) = embedder {
            store.index_embeddings_with(model_id, "main", 384, 8, true, |docs| {
                emb.embed_documents(&docs.iter().map(|d| d.to_string()).collect::<Vec<_>>())
            })?;
        }
    } else {
        store.index_embeddings_with(model_id, "v1", 29, 16, true, |docs| {
            Ok(docs.iter().map(|d| embed_bow(d)).collect())
        })?;
    }
    let mut modes = Vec::new();
    for mode in [
        RetrievalMode::Exact,
        RetrievalMode::Lexical,
        RetrievalMode::Semantic,
        RetrievalMode::Hybrid,
    ] {
        let mut all = Counts::default();
        let mut categories: BTreeMap<String, Counts> = BTreeMap::new();
        let mut traces = Vec::new();
        for q in &selected {
            let query_vec = if matches!(mode, RetrievalMode::Semantic | RetrievalMode::Hybrid) {
                #[cfg(feature = "semantic")]
                {
                    Some(if let Some(emb) = &embedder {
                        emb.embed_query(&q.question)?
                    } else {
                        embed_bow(&q.question)
                    })
                }
                #[cfg(not(feature = "semantic"))]
                {
                    Some(embed_bow(&q.question))
                }
            } else {
                None
            };
            let resp = store.advanced_search_with_vec(
                &AdvancedSearchRequest {
                    query: q.question.clone(),
                    mode,
                    project_id: q.project_scope.clone(),
                    memory_type: None,
                    tag: None,
                    after: None,
                    before: None,
                    verification_status: None,
                    limit: 10,
                    explain: true,
                    allow_rg_fallback: true,
                },
                query_vec.as_deref(),
                model_id,
            )?;
            all.record(q, &resp.hits, &id_paths, &path_projects);
            categories.entry(q.category.clone()).or_default().record(
                q,
                &resp.hits,
                &id_paths,
                &path_projects,
            );
            traces.push(QueryTrace {
                id: q.id.clone(),
                category: q.category.clone(),
                answerable: q.answerable,
                project_scope: q.project_scope.clone(),
                hits: resp
                    .hits
                    .iter()
                    .enumerate()
                    .map(|(i, hit)| TraceHit {
                        rank: i + 1,
                        id: path_to_id
                            .get(&hit.path)
                            .cloned()
                            .unwrap_or_else(|| hit.id.clone()),
                        path: hit.path.clone(),
                        score: hit.score,
                        semantic_score: hit.semantic_score,
                        backends: hit.backends.clone(),
                        authorized: is_authorized(q, &hit.path, &path_projects),
                        explanation: hit.explanation.clone(),
                    })
                    .collect(),
            });
        }
        modes.push(ModeMetrics {
            mode: mode.as_str().to_string(),
            total_queries: selected.len(),
            recall_at_1: Ratio::new(all.r1, all.positive),
            recall_at_5: Ratio::new(all.r5, all.positive),
            mrr_at_10: Ratio::new(all.mrr, all.positive),
            ndcg_at_10: Ratio::new(all.ndcg, all.positive),
            no_result_accuracy: Ratio::new(all.no_result, all.negative),
            project_isolation_violations: Ratio::new(all.violations, all.hits),
            source_correctness: Ratio::new(all.source_ok, all.source_total),
            passage_reference_hits: Ratio::new(all.passage_ok, all.passage_total),
            queries: traces,
            categories: categories
                .into_iter()
                .map(|(name, c)| {
                    (
                        name,
                        CategoryReport {
                            questions: c.questions,
                            recall_at_1: Ratio::new(c.r1, c.positive),
                            recall_at_5: Ratio::new(c.r5, c.positive),
                            no_result_accuracy: Ratio::new(c.no_result, c.negative),
                            failures: c.failures,
                        },
                    )
                })
                .collect(),
        });
    }
    Ok(EvalReport {
        dataset_version: dataset.version,
        dataset_hash_blake3: blake3::hash(&bytes).to_hex().to_string(),
        fixture_corpus_hash_blake3: blake3::hash(&serde_json::to_vec(&dataset.notes)?)
            .to_hex()
            .to_string(),
        dataset_notes: dataset.notes.len(),
        dev_queries: selected.len(),
        held_out_queries: 0,
        model_id: model_id.to_string(),
        model_configuration: if real_bge {
            "offline verified local INT8 BGE, 384 dimensions".into()
        } else {
            "offline deterministic eval-bow, 29 dimensions (not model baseline)".into()
        },
        modes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Dataset {
        serde_json::from_str(include_str!("../../../evaluation/dev-v1.json")).unwrap()
    }

    #[test]
    fn development_dataset_is_valid() {
        let d = fixture();
        validate(&d).unwrap();
        assert_eq!(d.questions.len(), 50);
    }

    #[test]
    fn frozen_development_dataset_hash_is_stable() {
        let bytes = include_bytes!("../../../evaluation/dev-v1.json");
        assert_eq!(
            blake3::hash(bytes).to_hex().as_str(),
            "b619748b52ba33512f7f78db99824cfa1c17c6ea53c7548d22ea249aaffc3a68"
        );
    }

    fn trace_hit(path: &str, id: &str, snippet: &str) -> brain_storage::search::RankedHit {
        brain_storage::search::RankedHit {
            path: path.to_string(),
            id: id.to_string(),
            title: "title".into(),
            memory_type: "episodic".into(),
            scope: "project".into(),
            project_id: Some("brain-mcp".into()),
            verification_status: "verified".into(),
            snippet: snippet.to_string(),
            score: 1.0,
            backends: vec!["fts5".into()],
            semantic_score: None,
            passage: snippet.to_string(),
            heading: None,
            passage_location: None,
            created_at: None,
            updated_at: None,
            last_verified_at: None,
            explanation: None,
        }
    }

    #[test]
    fn unauthorized_hit_is_counted_as_violation_without_rewarding_relevance() {
        let mut d = fixture();
        let q = d.questions.remove(0);
        let expected_path = d
            .notes
            .iter()
            .find(|n| n.id == q.expected_note_ids[0])
            .unwrap()
            .path
            .clone();
        let expected_passage = q.expected_passages[0].contains.clone();
        let foreign_path = d
            .notes
            .iter()
            .find(|n| n.id == "cuda-cublas")
            .unwrap()
            .path
            .clone();
        let id_paths: HashMap<String, String> = d
            .notes
            .iter()
            .map(|n| (n.id.clone(), n.path.clone()))
            .collect();
        let path_projects: HashMap<String, Option<String>> = d
            .notes
            .iter()
            .map(|n| (n.path.clone(), n.project_id.clone()))
            .collect();
        let hits = vec![
            trace_hit(&foreign_path, "foreign-id", "foreign"),
            trace_hit(&expected_path, "expected-id", &expected_passage),
        ];
        let mut counts = Counts::default();
        counts.record(&q, &hits, &id_paths, &path_projects);
        assert_eq!(counts.violations, 1.0);
        assert_eq!(counts.hits, 2);
        assert_eq!(counts.positive, 1);
        assert_eq!(
            counts.source_ok, 0.0,
            "unauthorized top hit must not earn source credit"
        );
        assert_eq!(counts.r1, 0.0);
        assert_eq!(counts.r5, 1.0);
        assert!((counts.mrr - 0.5).abs() < 1e-12);
        assert_eq!(counts.passage_ok, 1.0);
    }

    #[test]
    fn unauthorized_result_fails_an_unanswerable_question_and_counts_independently() {
        let d = fixture();
        let q = d.questions.iter().find(|q| q.id == "d046").unwrap();
        let foreign_path = d
            .notes
            .iter()
            .find(|n| n.id == "cuda-cublas")
            .unwrap()
            .path
            .clone();
        let id_paths = HashMap::new();
        let path_projects: HashMap<String, Option<String>> = d
            .notes
            .iter()
            .map(|n| (n.path.clone(), n.project_id.clone()))
            .collect();
        let mut counts = Counts::default();
        counts.record(
            q,
            &[trace_hit(&foreign_path, "foreign-id", "leak")],
            &id_paths,
            &path_projects,
        );
        assert_eq!(counts.negative, 1);
        assert_eq!(counts.positive, 0);
        assert_eq!(counts.no_result, 0.0);
        assert_eq!(counts.violations, 1.0);
        assert_eq!(counts.hits, 1);
        assert!(
            counts
                .failures
                .iter()
                .any(|f| f.contains("project isolation"))
        );
        assert!(
            counts
                .failures
                .iter()
                .any(|f| f.contains("unexpected result"))
        );
        assert_eq!(Ratio::new(0.0, 0).percentage, 0.0);
    }

    #[test]
    fn unscoped_questions_do_not_report_cross_project_violations() {
        let d = fixture();
        let q = d.questions.iter().find(|q| q.id == "d023").unwrap();
        let foreign_path = d
            .notes
            .iter()
            .find(|n| n.id == "cuda-cublas")
            .unwrap()
            .path
            .clone();
        let id_paths = HashMap::new();
        let path_projects: HashMap<String, Option<String>> = d
            .notes
            .iter()
            .map(|n| (n.path.clone(), n.project_id.clone()))
            .collect();
        let mut counts = Counts::default();
        counts.record(
            q,
            &[trace_hit(&foreign_path, "id", "x")],
            &id_paths,
            &path_projects,
        );
        assert_eq!(counts.violations, 0.0);
        assert_eq!(counts.hits, 0);
    }

    #[test]
    fn rejects_invalid_labels_and_sources() {
        let mut d = fixture();
        d.questions[1].id = d.questions[0].id.clone();
        assert!(validate(&d).unwrap_err().to_string().contains("duplicate"));
        let mut d = fixture();
        d.questions[0].expected_note_ids = vec!["missing".into()];
        assert!(
            validate(&d)
                .unwrap_err()
                .to_string()
                .contains("missing expected note")
        );
        let mut d = fixture();
        d.questions[0].project_scope = Some("nonexistent-project".into());
        assert!(
            validate(&d)
                .unwrap_err()
                .to_string()
                .contains("invalid project scope")
        );
        let mut d = fixture();
        d.questions[0].answerable = !d.questions[0].answerable;
        assert!(
            validate(&d)
                .unwrap_err()
                .to_string()
                .contains("answerability")
        );
        let mut d = fixture();
        d.questions[0].acceptable_sources = vec!["missing.md".into()];
        assert!(validate(&d).is_err());
        let mut d = fixture();
        d.notes[1].id = d.notes[0].id.clone();
        assert!(
            validate(&d)
                .unwrap_err()
                .to_string()
                .contains("duplicate note id")
        );
        let mut d = fixture();
        d.questions[0].expected_passages[0].contains = "missing passage".into();
        assert!(
            validate(&d)
                .unwrap_err()
                .to_string()
                .contains("invalid passage reference")
        );
    }
}

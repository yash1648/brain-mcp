mod adapters;
mod context_loader;
mod eval;
mod installer;
mod mcp;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use clap::{Parser, Subcommand};

use brain_core::CoreError;
use brain_core::checkpoint::{SessionCheckpoint, evaluate_resume_drift};
use brain_core::context::ContextBudget;
use brain_core::model::{MemoryType, Provenance, Scope, VerificationStatus};
use brain_core::project::detect_project;
use brain_storage::backup::{create_full_backup, restore_full_backup, verify_backup};
use brain_storage::search::SearchQuery;
use brain_storage::{BrainStore, RememberRequest, StorageError, UpdateRequest};

#[derive(Parser)]
#[command(
    name = "brain",
    version,
    about = "Universal local-first Second Brain CLI & MCP server"
)]
struct Cli {
    /// Path to the Obsidian Markdown vault
    #[arg(long, global = true, env = "BRAIN_VAULT", default_value_t = default_vault())]
    vault: String,

    /// Override XDG state directory for SQLite index, locks, checkpoints, and backups
    #[arg(long, global = true, env = "BRAIN_STATE_DIR")]
    state_dir: Option<PathBuf>,

    /// Emit structured JSON to stdout
    #[arg(long, global = true)]
    json: bool,

    /// Enforce read-only mode (reject all mutating operations)
    #[arg(long, global = true)]
    read_only: bool,

    /// Scoped capability level (read, operational-write, candidate-memory-write, trusted-memory-write)
    #[arg(long, global = true)]
    capability: Option<String>,

    #[command(subcommand)]
    cmd: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Initialize vault (if missing), state directory, and SQLite migrations
    Init {
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        no_starter: bool,
    },
    /// Inspect vault, index, and 6-harness compatibility
    Doctor,
    /// Show vault and derived SQLite index status
    Status,
    /// Incrementally index (or rebuild) the vault into SQLite FTS5
    Index {
        #[arg(long)]
        rebuild: bool,
    },
    /// Search notes using FTS5 with filters and ripgrep fallback
    Search {
        query: String,
        #[arg(long)]
        project: Option<String>,
        #[arg(long, rename_all = "snake_case")]
        memory_type: Option<String>,
        #[arg(long)]
        tag: Option<String>,
        #[arg(long)]
        status: Option<String>,
        #[arg(long)]
        after: Option<String>,
        #[arg(long)]
        before: Option<String>,
        #[arg(long)]
        exact: bool,
        #[arg(long, default_value_t = 10)]
        limit: usize,
        #[arg(long)]
        mode: Option<String>,
        #[arg(long)]
        explain: bool,
    },
    /// Recall a specific note by vault-relative path or id
    Recall { path_or_id: String },
    /// Create a new canonical Markdown memory note
    Remember {
        #[arg(long)]
        path: String,
        #[arg(long)]
        title: String,
        #[arg(long)]
        content: String,
        #[arg(long, default_value = "semantic")]
        memory_type: String,
        #[arg(long)]
        scope: Option<String>,
        #[arg(long)]
        project: Option<String>,
        #[arg(long = "tag")]
        tags: Vec<String>,
        #[arg(long)]
        harness: Option<String>,
    },
    /// Update an existing memory note with optimistic revision check
    Update {
        #[arg(long)]
        path: String,
        #[arg(long)]
        revision: u64,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        content: Option<String>,
        #[arg(long)]
        verification_status: Option<String>,
        #[arg(long)]
        archived: Option<bool>,
    },
    /// Assemble token-budgeted context for the current project
    Context {
        #[arg(long)]
        cwd: Option<PathBuf>,
        #[arg(long)]
        objective: Option<String>,
        #[arg(long)]
        query: Option<String>,
        #[arg(long, default_value_t = 2000)]
        max_tokens: usize,
        #[arg(long)]
        profile: Option<String>,
        #[arg(long)]
        budget: Option<usize>,
        /// Compact startup context mode (<= 700 tokens and <= 3000 chars)
        #[arg(long)]
        startup: bool,
    },
    /// Save an atomic per-session checkpoint
    Checkpoint {
        #[arg(long)]
        cwd: Option<PathBuf>,
        #[arg(long)]
        harness: String,
        #[arg(long)]
        session: String,
        #[arg(long)]
        objective: String,
        #[arg(long = "next")]
        next_actions: Vec<String>,
        #[arg(long = "blocker")]
        blockers: Vec<String>,
        #[arg(long = "file")]
        modified_files: Vec<String>,
    },
    /// Resume latest (or specific) session checkpoint and evaluate live drift
    Resume {
        #[arg(long)]
        cwd: Option<PathBuf>,
        #[arg(long)]
        session: Option<String>,
    },
    /// Create and verify a BLAKE3-manifested vault + operational state backup
    Backup {
        #[arg(long)]
        dest: Option<PathBuf>,
        #[arg(long)]
        verify: Option<PathBuf>,
    },
    /// Verify and restore a backup (dry-run by default; requires --confirm to mutate)
    Restore {
        #[arg(long)]
        from: PathBuf,
        #[arg(long)]
        target: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        confirm: bool,
    },
    /// Run quick in-process indexing and search latency benchmark
    Benchmark {
        #[arg(long, default_value = "brain")]
        query: String,
        #[arg(long, default_value_t = 20)]
        iterations: usize,
    },
    /// Start the MCP stdio server
    Serve {
        #[arg(long, default_value = "full")]
        profile: String,
    },
    /// Manage local embedding models (explicit install/verify only)
    Models {
        #[command(subcommand)]
        sub: ModelsCmd,
    },
    /// Inspect or build incremental chunk embeddings
    Embeddings {
        #[command(subcommand)]
        sub: EmbeddingsCmd,
    },
    /// Query the derived SQLite relationship graph
    Graph {
        #[command(subcommand)]
        sub: GraphCmd,
    },
    /// Run reproducible retrieval evaluation suite
    Evaluate {
        #[arg(long)]
        real_bge: bool,
        #[arg(long)]
        model_dir: Option<PathBuf>,
        #[arg(long)]
        split: Option<String>,
        /// Versioned JSON dataset outside the repository is accepted
        #[arg(long)]
        dataset: Option<PathBuf>,
    },
    /// Manage stable user-local brain executable (~/.local/bin/brain)
    SelfBin {
        #[command(subcommand)]
        sub: SelfBinCmd,
    },
    /// Manage universal harness integrations (AGY, Claude, Codex, OpenCode, Hermes, Pi)
    Harness {
        #[command(subcommand)]
        sub: HarnessCmd,
    },
    /// List persistent tasks
    Tasks {
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        cwd: Option<PathBuf>,
    },
    /// Manage individual persistent tasks and cooperative leases
    Task {
        #[command(subcommand)]
        sub: TaskCmd,
    },
    /// Manage persistent harness sessions
    Session {
        #[command(subcommand)]
        sub: SessionCmd,
    },
    /// Manage cross-harness handover packages
    Handoff {
        #[command(subcommand)]
        sub: HandoffCmd,
    },
    /// Manage continuous learning candidates
    Learn {
        #[command(subcommand)]
        sub: LearnCmd,
    },
    /// Memory consolidation, conflicts, duplicates, and staleness
    Memory {
        #[command(subcommand)]
        sub: MemoryCmd,
    },
    /// Submit retrieval usefulness feedback
    Feedback {
        #[command(subcommand)]
        sub: FeedbackCmd,
    },
    /// Universal skill registry, compatibility, and synchronization
    Skills {
        #[command(subcommand)]
        sub: SkillsCmd,
    },
    /// Deterministic daily/weekly/monthly maintenance and opt-in user timers
    Maintenance {
        #[command(subcommand)]
        sub: MaintenanceCmd,
    },
    /// Declarative engineering workflows
    Workflows {
        #[command(subcommand)]
        sub: WorkflowsCmd,
    },
    /// Combined vault, index, and continuous learning health report
    Health,
}

#[derive(Subcommand)]
enum SkillsCmd {
    Discover {
        #[arg(long)]
        cwd: Option<PathBuf>,
        #[arg(long)]
        root: Vec<String>,
    },
    List {
        #[arg(long)]
        harness: Option<String>,
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
    Search {
        query: String,
        #[arg(long)]
        harness: Option<String>,
        #[arg(long, default_value_t = 10)]
        limit: usize,
    },
    Inspect {
        skill: String,
        #[arg(long)]
        instructions: bool,
    },
    Recommend {
        query: String,
        #[arg(long)]
        harness: Option<String>,
        #[arg(long, default_value_t = 5)]
        limit: usize,
    },
    Deps {
        skill: String,
    },
    Approve {
        skill: String,
        #[arg(long)]
        confirm: bool,
    },
    Sync {
        #[arg(long)]
        target: String,
        #[arg(long)]
        target_root: PathBuf,
        #[arg(long)]
        skill: Vec<String>,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        confirm: bool,
    },
    Rollback {
        sync_id: String,
        #[arg(long)]
        confirm: bool,
    },
    Stats {
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    Improve {
        skill: String,
        #[arg(long)]
        harness: String,
        #[arg(long)]
        title: String,
        #[arg(long)]
        claim: String,
    },
}

#[derive(Subcommand)]
enum WorkflowsCmd {
    List {
        #[arg(long)]
        project_type: Option<String>,
    },
    Inspect {
        workflow_id: String,
    },
    Recommend {
        query: String,
    },
}

#[derive(Subcommand)]
enum MaintenanceCmd {
    Status,
    Plan,
    Run {
        #[arg(long)]
        daily: bool,
        #[arg(long)]
        weekly: bool,
        #[arg(long)]
        monthly: bool,
        #[arg(long)]
        dry_run: bool,
    },
    Report,
    Schedule {
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        confirm: bool,
        #[arg(long)]
        systemd_dir: Option<PathBuf>,
    },
    Disable {
        #[arg(long)]
        confirm: bool,
        #[arg(long)]
        systemd_dir: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum LearnCmd {
    Submit {
        #[arg(long)]
        title: String,
        #[arg(long)]
        claim: String,
        #[arg(long, default_value = "temporary_observation")]
        category: String,
        #[arg(long, default_value = "project")]
        scope: String,
        #[arg(long)]
        harness: String,
        #[arg(long)]
        cwd: Option<PathBuf>,
        #[arg(long = "ref")]
        source_refs: Vec<String>,
    },
    List {
        #[arg(long)]
        project: Option<String>,
    },
    Inspect {
        id: String,
    },
    Verify {
        id: String,
        #[arg(long)]
        revision: u64,
        #[arg(long)]
        reference: String,
    },
    Approve {
        id: String,
        #[arg(long)]
        revision: u64,
    },
    Reject {
        id: String,
        #[arg(long)]
        revision: u64,
        #[arg(long)]
        reason: String,
    },
    Promote {
        id: String,
        #[arg(long)]
        path: String,
    },
    Status,
}

#[derive(Subcommand)]
enum MemoryCmd {
    Conflicts {
        #[arg(long)]
        project: Option<String>,
    },
    Duplicates {
        #[arg(long)]
        project: Option<String>,
    },
    Stale {
        #[arg(long)]
        project: Option<String>,
    },
    Consolidate {
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        confirm: bool,
    },
    History,
}

#[derive(Subcommand)]
enum FeedbackCmd {
    Submit {
        #[arg(long)]
        query: String,
        #[arg(long)]
        useful: bool,
        #[arg(long)]
        harness: String,
        #[arg(long = "id")]
        retrieved_ids: Vec<String>,
    },
}

#[derive(Subcommand)]
enum TaskCmd {
    Show {
        id: String,
    },
    Create {
        #[arg(long)]
        title: String,
        #[arg(long)]
        objective: String,
        #[arg(long, default_value_t = 2)]
        priority: u8,
        #[arg(long)]
        cwd: Option<PathBuf>,
        #[arg(long = "dep")]
        deps: Vec<String>,
        #[arg(long = "file")]
        files: Vec<String>,
    },
    Claim {
        id: String,
        #[arg(long)]
        harness: String,
        #[arg(long)]
        session: String,
        #[arg(long, default_value_t = 3600)]
        lease_secs: i64,
        #[arg(long)]
        takeover: bool,
    },
    Release {
        id: String,
        #[arg(long)]
        generation: u64,
    },
    Block {
        id: String,
        #[arg(long)]
        generation: u64,
        #[arg(long)]
        revision: u64,
        #[arg(long)]
        reason: String,
    },
    Complete {
        id: String,
        #[arg(long)]
        generation: u64,
        #[arg(long)]
        revision: u64,
        #[arg(long)]
        evidence: String,
    },
}

#[derive(Subcommand)]
enum SessionCmd {
    Start {
        #[arg(long)]
        harness: String,
        #[arg(long)]
        cwd: Option<PathBuf>,
        #[arg(long)]
        task: Option<String>,
    },
    Status {
        id: String,
    },
    List {
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        cwd: Option<PathBuf>,
    },
    Recover {
        id: String,
        #[arg(long)]
        cwd: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum HandoffCmd {
    Create {
        #[arg(long)]
        from: String,
        #[arg(long)]
        to: String,
        #[arg(long)]
        task: String,
        #[arg(long)]
        cwd: Option<PathBuf>,
        #[arg(long = "next")]
        next_actions: Vec<String>,
        #[arg(long)]
        test_status: Option<String>,
        #[arg(long, default_value_t = 86400)]
        ttl_secs: i64,
    },
    Inspect {
        id: String,
    },
    Accept {
        id: String,
        #[arg(long)]
        harness: String,
        #[arg(long)]
        session: String,
        #[arg(long = "acceptance-token", default_value = "")]
        acceptance_token: String,
    },
    Reject {
        id: String,
        #[arg(long)]
        reason: Option<String>,
    },
}

#[derive(Subcommand)]
enum SelfBinCmd {
    Status {
        #[arg(long)]
        target: Option<PathBuf>,
    },
    Install {
        #[arg(long)]
        target: Option<PathBuf>,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        confirm: bool,
    },
    Rollback {
        #[arg(long)]
        target: Option<PathBuf>,
        #[arg(long)]
        confirm: bool,
    },
}

#[derive(Subcommand)]
enum HarnessCmd {
    List,
    Inspect {
        name: Option<String>,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        home: Option<PathBuf>,
    },
    Plan {
        name: Option<String>,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        home: Option<PathBuf>,
        #[arg(long)]
        write_enabled: bool,
    },
    Install {
        name: Option<String>,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        home: Option<PathBuf>,
        #[arg(long)]
        write_enabled: bool,
        #[arg(long)]
        confirm: bool,
    },
    Status {
        name: Option<String>,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        home: Option<PathBuf>,
    },
    Test {
        name: Option<String>,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        home: Option<PathBuf>,
    },
    Repair {
        name: Option<String>,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        home: Option<PathBuf>,
        #[arg(long)]
        write_enabled: bool,
        #[arg(long)]
        confirm: bool,
    },
    Uninstall {
        name: Option<String>,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        home: Option<PathBuf>,
        #[arg(long)]
        confirm: bool,
    },
    Rollback {
        name: Option<String>,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        home: Option<PathBuf>,
        #[arg(long)]
        confirm: bool,
    },
    Bootstrap,
}

#[derive(Subcommand)]
enum ModelsCmd {
    List,
    Verify,
    Install {
        #[arg(long)]
        confirm: bool,
    },
}

#[derive(Subcommand)]
enum EmbeddingsCmd {
    Status,
    Index {
        #[arg(long, default_value_t = 32)]
        batch_size: usize,
    },
    Rebuild {
        #[arg(long, default_value_t = 32)]
        batch_size: usize,
    },
}

#[derive(Subcommand)]
enum GraphCmd {
    Neighbors {
        node: String,
        #[arg(long, default_value_t = 2)]
        depth: usize,
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long)]
        rel_type: Option<String>,
    },
    Path {
        from: String,
        to: String,
        #[arg(long, default_value_t = 4)]
        depth: usize,
    },
    Stats,
}

fn default_vault() -> String {
    std::env::var("HOME")
        .map(|h| format!("{h}/Documents/Brain"))
        .unwrap_or_else(|_| ".".into())
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive(tracing::Level::WARN.into()),
        )
        .init();

    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let code = exit_code_for(&e);
            eprintln!("error: {e}");
            ExitCode::from(code)
        }
    }
}

fn exit_code_for(err: &anyhow::Error) -> u8 {
    if let Some(se) = err.downcast_ref::<StorageError>() {
        return match se {
            StorageError::Core(CoreError::ReadOnlyViolation(_))
            | StorageError::Core(CoreError::PathTraversal(_))
            | StorageError::Core(CoreError::SymlinkEscape(_)) => 3,
            StorageError::Core(CoreError::RevisionConflict { .. })
            | StorageError::Core(CoreError::ExternalConflict { .. })
            | StorageError::Core(CoreError::NotFound(_)) => 4,
            StorageError::Core(CoreError::InvalidInput(_)) | StorageError::RestoreNotConfirmed => 2,
            _ => 1,
        };
    }
    1
}

fn print_out<T: serde::Serialize>(
    json_mode: bool,
    val: &T,
    human: impl FnOnce(),
) -> anyhow::Result<()> {
    if json_mode {
        println!("{}", serde_json::to_string_pretty(val)?);
    } else {
        human();
    }
    Ok(())
}

fn resolve_root_state_dir(state_dir_override: Option<&std::path::Path>) -> anyhow::Result<PathBuf> {
    if let Some(override_dir) = state_dir_override {
        return Ok(override_dir.to_path_buf());
    }
    if let Ok(xdg) = std::env::var("XDG_STATE_HOME") {
        return Ok(PathBuf::from(xdg).join("brain-mcp"));
    }
    if let Ok(home) = std::env::var("HOME") {
        return Ok(PathBuf::from(home).join(".local/state/brain-mcp"));
    }
    anyhow::bail!("neither XDG_STATE_HOME nor HOME is set")
}

fn dir_has_markdown(dir: &std::path::Path, depth: usize) -> bool {
    if depth == 0 {
        return false;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let p = entry.path();
        if ft.is_file() && p.extension().and_then(|s| s.to_str()) == Some("md") {
            return true;
        }
        if ft.is_dir() && dir_has_markdown(&p, depth - 1) {
            return true;
        }
    }
    false
}

fn seed_starter_vault_if_empty(vault_path: &std::path::Path) -> anyhow::Result<bool> {
    if dir_has_markdown(vault_path, 3) {
        return Ok(false);
    }
    let welcome = vault_path.join("Welcome.md");
    if welcome.exists() {
        return Ok(false);
    }
    let starter = "---\ntitle: Welcome to Brain MCP\nmemory_type: semantic\nscope: global\ntags:\n  - onboarding\n  - example\nverification_status: verified\n---\n\n# Welcome to Brain MCP\n\nThis is a minimal starter note in your local Markdown knowledge vault.\n\n- **Plain Markdown**: Edit notes in any editor or Obsidian; your vault remains yours.\n- **Search & Context**: Run `brain index` then `brain search \"onboarding\"` or `brain context --objective \"explore vault\"`.\n- **Add Memories**: Run `brain remember --path \"Decisions/example.md\" --title \"Example Decision\" --content \"Prefer simple, reversible defaults.\"`.\n";
    brain_storage::lock::atomic_write(&welcome, starter.as_bytes())?;
    Ok(true)
}

fn run(cli: Cli) -> anyhow::Result<()> {
    let vault_path = PathBuf::from(&cli.vault);

    // Commands that do not require an existing vault directory
    if let Command::SelfBin { sub } = &cli.cmd {
        let state_base = resolve_root_state_dir(cli.state_dir.as_deref())?;
        match sub {
            SelfBinCmd::Status { target } => {
                let tgt = target
                    .clone()
                    .unwrap_or_else(installer::default_install_target);
                let st = installer::inspect_binary(&tgt, &state_base);
                print_out(cli.json, &st, || {
                    println!(
                        "Target: {} (installed={}, is_brain_mcp={}, current={}, semantic={})",
                        st.target_path,
                        st.installed,
                        st.is_brain_mcp,
                        st.current_version,
                        st.semantic_feature_enabled
                    );
                })?;
            }
            SelfBinCmd::Install {
                target,
                dry_run,
                confirm,
            } => {
                if cli.read_only && *confirm && !*dry_run {
                    return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                        "cannot install binary in read-only mode".into(),
                    ))
                    .into());
                }
                let tgt = target
                    .clone()
                    .unwrap_or_else(installer::default_install_target);
                let st = installer::install_binary(&tgt, &state_base, *dry_run, *confirm)?;
                print_out(cli.json, &st, || {
                    println!(
                        "Binary status at {}: installed={}",
                        st.target_path, st.installed
                    );
                })?;
            }
            SelfBinCmd::Rollback { target, confirm } => {
                if cli.read_only && *confirm {
                    return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                        "cannot rollback binary in read-only mode".into(),
                    ))
                    .into());
                }
                let tgt = target
                    .clone()
                    .unwrap_or_else(installer::default_install_target);
                let st = installer::rollback_binary(&tgt, &state_base, *confirm)?;
                print_out(cli.json, &st, || {
                    println!("Rolled back {}", st.target_path);
                })?;
            }
        }
        return Ok(());
    }

    if let Command::Init {
        dry_run,
        no_starter,
    } = cli.cmd
    {
        if dry_run && !vault_path.exists() {
            let res = serde_json::json!({
                "dry_run": true,
                "vault_exists": false,
                "would_create_vault": true,
                "migrations": [1, 2, 3],
            });
            print_out(cli.json, &res, || {
                println!(
                    "Dry run: would create vault at {} and initialize SQLite state",
                    vault_path.display()
                );
            })?;
            return Ok(());
        }
        if !dry_run && !cli.read_only && !vault_path.exists() {
            std::fs::create_dir_all(&vault_path)?;
        }
        let store = BrainStore::open(
            &vault_path,
            cli.state_dir.as_deref(),
            cli.read_only,
            Vec::new(),
        )?;
        let pending = store.init(dry_run)?;
        let seeded = if !dry_run && !cli.read_only && !no_starter {
            seed_starter_vault_if_empty(&store.vault_root)?
        } else {
            false
        };
        print_out(
            cli.json,
            &serde_json::json!({
                "dry_run": dry_run,
                "vault_root": store.vault_root,
                "starter_seeded": seeded,
                "migrations": pending,
            }),
            || {
                println!(
                    "Initialized brain vault {} and state at {} (starter_seeded={}, migrations={:?})",
                    store.vault_root.display(),
                    store.state_paths.base_dir.display(),
                    seeded,
                    pending
                );
            },
        )?;
        return Ok(());
    }

    let mut raw_store = BrainStore::open(
        &vault_path,
        cli.state_dir.as_deref(),
        cli.read_only,
        Vec::new(),
    )?;
    if let Some(cap_str) = cli.capability.as_deref()
        && !cli.read_only
    {
        let cap = brain_core::security::CapabilityScope::parse(cap_str)
            .ok_or_else(|| anyhow::anyhow!("invalid capability scope: {cap_str}"))?;
        raw_store = raw_store.with_capability(cap);
    }
    let store = Arc::new(raw_store);

    match cli.cmd {
        Command::Init { .. } | Command::SelfBin { .. } => unreachable!(),
        Command::Doctor => {
            let status = store.status()?;
            let bin = std::env::current_exe()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| "brain".into());
            let harnesses = adapters::diagnose_harnesses(&bin, &status.vault_root);
            let report = serde_json::json!({ "status": status, "harnesses": harnesses });
            print_out(cli.json, &report, || {
                println!(
                    "Vault: {} ({} indexed notes, schema v{})",
                    status.vault_root, status.note_count, status.schema_version
                );
                for h in &harnesses {
                    println!(
                        "  - {:8} installed={:<5} configured={:<5} capability={} cfg={}",
                        h.harness, h.installed, h.brain_configured, h.capability, h.config_path
                    );
                }
            })?;
        }
        Command::Status => {
            let status = store.status()?;
            print_out(cli.json, &status, || {
                println!("Vault: {}", status.vault_root);
                println!("State: {}", status.state_dir);
                println!(
                    "DB: {} ({} bytes, schema v{})",
                    status.db_path, status.db_size_bytes, status.schema_version
                );
                println!(
                    "Notes: {}, Checkpoints: {}, Read-only: {}",
                    status.note_count, status.checkpoint_count, status.read_only
                );
            })?;
        }
        Command::Index { rebuild } => {
            let stats = store.index(rebuild)?;
            print_out(cli.json, &stats, || {
                println!(
                    "Indexed {} notes (scanned {}, skipped {}, removed {}, excluded {})",
                    stats.indexed,
                    stats.scanned,
                    stats.skipped_unchanged,
                    stats.removed,
                    stats.excluded
                );
            })?;
        }
        Command::Search {
            query,
            project,
            memory_type,
            tag,
            status,
            after,
            before,
            exact,
            limit,
            mode,
            explain,
        } => {
            if mode.is_some() || explain {
                let rmode = mode
                    .as_deref()
                    .and_then(brain_core::ranking::RetrievalMode::parse)
                    .unwrap_or(brain_core::ranking::RetrievalMode::Auto);
                let resp =
                    store.advanced_search(&brain_storage::search::AdvancedSearchRequest {
                        query,
                        mode: rmode,
                        project_id: project,
                        memory_type,
                        tag,
                        after,
                        before,
                        verification_status: status,
                        limit,
                        explain,
                        allow_rg_fallback: true,
                    })?;
                print_out(cli.json, &resp, || {
                    println!(
                        "Mode: requested={} effective={} class={:?} semantic_used={}",
                        resp.requested_mode,
                        resp.effective_mode,
                        resp.query_class,
                        resp.semantic_used
                    );
                    if let Some(d) = &resp.degraded_reason {
                        println!("Note: {d}");
                    }
                    for h in &resp.hits {
                        println!(
                            "[{:?} score={:.4}] {} ({}) — {}\n  {}",
                            h.backends, h.score, h.path, h.title, h.verification_status, h.snippet
                        );
                    }
                })?;
            } else {
                let hits = store.search(&SearchQuery {
                    query,
                    project_id: project,
                    memory_type,
                    tag,
                    after,
                    before,
                    verification_status: status,
                    limit,
                    exact_phrase: exact,
                    allow_rg_fallback: true,
                    include_global: false,
                })?;
                print_out(cli.json, &hits, || {
                    for h in &hits {
                        println!(
                            "[{}] {} ({}) — {}\n  {}",
                            h.source_backend, h.path, h.title, h.verification_status, h.snippet
                        );
                    }
                })?;
            }
        }
        Command::Recall { path_or_id } => {
            let parsed = store.recall(&path_or_id)?;
            print_out(cli.json, &parsed.record, || {
                println!(
                    "# {} [{} | rev {}]",
                    parsed.record.title, parsed.record.id, parsed.record.revision
                );
                println!("{}", parsed.record.content);
            })?;
        }
        Command::Remember {
            path,
            title,
            content,
            memory_type,
            scope,
            project,
            tags,
            harness,
        } => {
            store.require_capability(brain_core::security::CapabilityScope::TrustedMemoryWrite)?;
            let mt = MemoryType::parse(&memory_type).unwrap_or(MemoryType::Semantic);
            let sc = match scope.as_deref() {
                Some(raw) => Scope::parse(raw).ok_or_else(|| {
                    anyhow::anyhow!("invalid scope; expected 'project' or 'global'")
                })?,
                None => Scope::Project,
            };
            let project_id = match sc {
                Scope::Project | Scope::Session => {
                    if let Some(provided) = project {
                        if !store
                            .capability
                            .allows(brain_core::security::CapabilityScope::Administration)
                        {
                            let cwd = std::env::current_dir()?;
                            let detected = detect_project(&cwd, &BTreeMap::new());
                            if provided != detected.id {
                                anyhow::bail!(
                                    "project '{provided}' does not match workspace project '{}'",
                                    detected.id
                                );
                            }
                        }
                        Some(provided)
                    } else {
                        let cwd = std::env::current_dir()?;
                        let detected = detect_project(&cwd, &BTreeMap::new());
                        let home = std::env::var_os("HOME").map(PathBuf::from);
                        let ambiguous = detected.root == std::path::Path::new("/")
                            || home.as_ref().is_some_and(|h| {
                                let h = std::fs::canonicalize(h).unwrap_or_else(|_| h.clone());
                                detected.root == h
                                    || h.starts_with(&detected.root)
                                    || (detected.git_root.is_none()
                                        && detected.root.starts_with(&h))
                            });
                        if ambiguous {
                            anyhow::bail!(
                                "workspace '{}' is ambiguous for project-scoped remember; run inside a project repository or pass --scope global",
                                detected.root.display()
                            );
                        }
                        Some(detected.id)
                    }
                }
                Scope::Global => {
                    store.require_capability(
                        brain_core::security::CapabilityScope::Administration,
                    )?;
                    if project.is_some() {
                        anyhow::bail!("global-scope memory writes must not specify --project");
                    }
                    None
                }
                Scope::Legacy => {
                    anyhow::bail!("legacy scope cannot be used for new memory writes");
                }
            };
            let prov = harness.map(Provenance::Agent).unwrap_or(Provenance::User);
            let (rel, rec) = store.remember(RememberRequest {
                rel_path: path,
                title,
                content,
                memory_type: mt,
                scope: sc,
                project_id,
                tags,
                provenance: prov,
                sources: Vec::new(),
            })?;
            print_out(
                cli.json,
                &serde_json::json!({ "path": rel, "record": rec }),
                || {
                    println!("Saved {} (id={}, rev={})", rel, rec.id, rec.revision);
                },
            )?;
        }
        Command::Update {
            path,
            revision,
            title,
            content,
            verification_status,
            archived,
        } => {
            let vs = verification_status
                .as_deref()
                .and_then(VerificationStatus::parse);
            let rec = store.update(UpdateRequest {
                rel_path: path.clone(),
                expected_revision: revision,
                title,
                content,
                tags: None,
                verification_status: vs,
                archived,
            })?;
            print_out(cli.json, &rec, || {
                println!("Updated {} -> rev {}", path, rec.revision);
            })?;
        }
        Command::Context {
            cwd,
            objective,
            query,
            max_tokens,
            profile,
            budget,
            startup,
        } => {
            let cwd = cwd
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
            let proj = detect_project(&cwd, &BTreeMap::new());
            let mut cbudget = ContextBudget::from_tokens(budget.unwrap_or(max_tokens));
            if startup {
                cbudget.max_estimated_tokens = cbudget.max_estimated_tokens.min(700);
                cbudget.max_chars = cbudget.max_chars.min(2800);
            }
            let ctx = if let Some(prof_str) = profile.as_deref() {
                let prof = brain_core::context::ContextProfile::parse(prof_str)
                    .unwrap_or(brain_core::context::ContextProfile::Coding);
                context_loader::build_context_for_project_v2(
                    &store,
                    &proj,
                    objective.as_deref(),
                    query.as_deref(),
                    prof,
                    cbudget,
                )?
            } else {
                context_loader::build_context_for_project(
                    &store,
                    &proj,
                    objective.as_deref(),
                    query.as_deref(),
                    cbudget,
                )?
            };
            print_out(cli.json, &ctx, || {
                println!("{}", ctx.rendered);
                eprintln!(
                    "[estimated_tokens={}/{}, included={}, dropped={}]",
                    ctx.estimated_tokens,
                    ctx.budget_tokens,
                    ctx.included.len(),
                    ctx.dropped_count
                );
            })?;
        }
        Command::Checkpoint {
            cwd,
            harness,
            session,
            objective,
            next_actions,
            blockers,
            modified_files,
        } => {
            let cwd = cwd
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
            let proj = detect_project(&cwd, &BTreeMap::new());
            let saved = store.save_checkpoint(SessionCheckpoint {
                project_id: proj.id,
                harness,
                session_id: session,
                objective,
                git_branch: proj.branch,
                git_commit: proj.commit,
                working_tree_dirty: proj.is_dirty,
                completed_work: Vec::new(),
                modified_files,
                test_results: None,
                known_blockers: blockers,
                next_actions,
                acceptance_criteria: Vec::new(),
                timestamp: chrono::Utc::now(),
                revision: 1,
                superseded: false,
            })?;
            print_out(cli.json, &saved, || {
                println!(
                    "Checkpoint saved: project={} session={} rev={}",
                    saved.project_id, saved.session_id, saved.revision
                );
            })?;
        }
        Command::Resume { cwd, session } => {
            let cwd = cwd
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
            let proj = detect_project(&cwd, &BTreeMap::new());
            let loaded = store.load_checkpoint(&proj.id, session.as_deref())?;
            match loaded {
                Some((cp, others)) => {
                    let drift = evaluate_resume_drift(&cp, &proj, others);
                    print_out(
                        cli.json,
                        &serde_json::json!({ "found": true, "checkpoint": cp, "drift": drift }),
                        || {
                            println!(
                                "Resume session={} objective={}",
                                cp.session_id, cp.objective
                            );
                            for w in &drift.warnings {
                                println!("  WARNING: {w}");
                            }
                        },
                    )?;
                }
                None => {
                    print_out(
                        cli.json,
                        &serde_json::json!({ "found": false, "project_id": proj.id }),
                        || {
                            println!("No checkpoint found for project {}", proj.id);
                        },
                    )?;
                }
            }
        }
        Command::Backup { dest, verify } => {
            if let Some(vpath) = verify {
                let manifest = verify_backup(&vpath)?;
                print_out(cli.json, &manifest, || {
                    println!(
                        "Backup verified at {} ({} vault files, {} state files)",
                        vpath.display(),
                        manifest.file_count,
                        manifest.state_file_count
                    );
                })?;
                return Ok(());
            }
            if cli.read_only {
                return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                    "cannot create backup in read-only mode".into(),
                ))
                .into());
            }
            let dest_dir = dest.unwrap_or_else(|| {
                store
                    .state_paths
                    .backups_dir
                    .join(chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string())
            });
            let manifest =
                create_full_backup(&store.vault_root, &store.state_paths.base_dir, &dest_dir)?;
            verify_backup(&dest_dir)?;
            print_out(cli.json, &manifest, || {
                println!(
                    "Backup created and verified at {} ({} vault files, {} state files)",
                    dest_dir.display(),
                    manifest.file_count,
                    manifest.state_file_count
                );
            })?;
        }
        Command::Restore {
            from,
            target,
            dry_run,
            confirm,
        } => {
            let target_vault = target.unwrap_or_else(|| store.vault_root.clone());
            let effective_dry = dry_run || !confirm;
            if !dry_run && !confirm && cli.read_only {
                return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                    "cannot restore in read-only mode".into(),
                ))
                .into());
            }
            let target_store = if !effective_dry {
                std::fs::create_dir_all(&target_vault)?;
                Some(BrainStore::open(
                    &target_vault,
                    cli.state_dir.as_deref(),
                    false,
                    Vec::new(),
                )?)
            } else {
                None
            };
            let target_state_base = target_store
                .as_ref()
                .map(|s| s.state_paths.base_dir.clone())
                .unwrap_or_else(|| store.state_paths.base_dir.clone());
            let plan = restore_full_backup(
                &from,
                &target_vault,
                &target_state_base,
                effective_dry,
                confirm,
            )?;
            if let Some(ts) = target_store {
                let _ = ts.index(true)?;
            }
            print_out(cli.json, &plan, || {
                println!(
                    "Restore (dry_run={}): vault create={}, overwrite={}, unchanged={} | state create={}, overwrite={}, unchanged={}",
                    plan.dry_run,
                    plan.to_create.len(),
                    plan.to_overwrite.len(),
                    plan.unchanged,
                    plan.state_to_create.len(),
                    plan.state_to_overwrite.len(),
                    plan.state_unchanged
                );
            })?;
        }
        Command::Benchmark { query, iterations } => {
            let mut latencies_us = Vec::with_capacity(iterations);
            for _ in 0..iterations {
                let t0 = Instant::now();
                let _ = store.search(&SearchQuery {
                    query: query.clone(),
                    limit: 10,
                    allow_rg_fallback: true,
                    ..Default::default()
                })?;
                latencies_us.push(t0.elapsed().as_micros() as u64);
            }
            latencies_us.sort_unstable();
            let p50 = latencies_us
                .get(latencies_us.len() / 2)
                .copied()
                .unwrap_or(0);
            let p95 = latencies_us
                .get((latencies_us.len() * 95) / 100)
                .copied()
                .unwrap_or(0);
            let p99 = latencies_us
                .get((latencies_us.len() * 99) / 100)
                .copied()
                .unwrap_or(0);
            let res = serde_json::json!({
                "iterations": iterations,
                "p50_us": p50,
                "p95_us": p95,
                "p99_us": p99,
            });
            print_out(cli.json, &res, || {
                println!(
                    "Search benchmark ({iterations} iters): p50={p50}µs p95={p95}µs p99={p99}µs"
                );
            })?;
        }
        Command::Serve { profile } => {
            let prof = mcp::McpProfile::parse(&profile)
                .ok_or_else(|| anyhow::anyhow!("unknown MCP profile: {profile}"))?;
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()?;
            rt.block_on(mcp::run_mcp_stdio(store, prof))?;
        }
        Command::Models { sub } => {
            let mdir = brain_storage::semantic::model_dir(&store.state_paths.models_dir);
            match sub {
                ModelsCmd::List => {
                    let st = store.embedding_status()?;
                    print_out(cli.json, &st, || {
                        println!(
                            "Model: {} (compiled={}, installed={}, verified={}, dir={})",
                            st.model_id,
                            st.semantic_feature_compiled,
                            st.model_installed,
                            st.model_verified,
                            st.model_dir
                        );
                    })?;
                }
                ModelsCmd::Verify => {
                    let manifest = brain_storage::semantic::verify_model_dir(&mdir)?;
                    print_out(cli.json, &manifest, || {
                        println!(
                            "Verified model {} ({}, dim={}, files={})",
                            manifest.model_id,
                            manifest.model_revision,
                            manifest.dim,
                            manifest.files.len()
                        );
                    })?;
                }
                ModelsCmd::Install { confirm } => {
                    if cli.read_only {
                        return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                            "cannot install models in read-only mode".into(),
                        ))
                        .into());
                    }
                    if !confirm {
                        anyhow::bail!("model installation requires explicit --confirm flag");
                    }
                    std::fs::create_dir_all(&mdir)?;
                    let files = [
                        (
                            "model.onnx",
                            "https://huggingface.co/Xenova/bge-small-en-v1.5/resolve/main/onnx/model_quantized.onnx",
                        ),
                        (
                            "tokenizer.json",
                            "https://huggingface.co/BAAI/bge-small-en-v1.5/resolve/main/tokenizer.json",
                        ),
                        (
                            "config.json",
                            "https://huggingface.co/BAAI/bge-small-en-v1.5/resolve/main/config.json",
                        ),
                        (
                            "special_tokens_map.json",
                            "https://huggingface.co/BAAI/bge-small-en-v1.5/resolve/main/special_tokens_map.json",
                        ),
                        (
                            "tokenizer_config.json",
                            "https://huggingface.co/BAAI/bge-small-en-v1.5/resolve/main/tokenizer_config.json",
                        ),
                    ];
                    let mut checksums = Vec::new();
                    for (name, url) in files {
                        let dest = mdir.join(name);
                        let status = std::process::Command::new("curl")
                            .args(["-fsSL", "-o"])
                            .arg(&dest)
                            .arg(url)
                            .status()?;
                        if !status.success() {
                            anyhow::bail!("failed to download {url}");
                        }
                        let data = std::fs::read(&dest)?;
                        checksums.push(brain_storage::semantic::ModelFileChecksum {
                            name: name.to_string(),
                            blake3: blake3::hash(&data).to_hex().to_string(),
                            size_bytes: data.len() as u64,
                        });
                    }
                    let manifest = brain_storage::semantic::ModelManifest {
                        model_id: brain_storage::semantic::DEFAULT_MODEL_ID.to_string(),
                        model_revision: "main".to_string(),
                        dim: brain_storage::semantic::DEFAULT_MODEL_DIM,
                        files: checksums,
                    };
                    brain_storage::lock::atomic_write(
                        &mdir.join("manifest.json"),
                        &serde_json::to_vec_pretty(&manifest)?,
                    )?;
                    print_out(cli.json, &manifest, || {
                        println!(
                            "Installed & verified {} at {}",
                            manifest.model_id,
                            mdir.display()
                        );
                    })?;
                }
            }
        }
        Command::Embeddings { sub } => match sub {
            EmbeddingsCmd::Status => {
                let st = store.embedding_status()?;
                print_out(cli.json, &st, || {
                    println!(
                        "Embeddings: total={} embedded={} stale={} semantic_compiled={} model_verified={}",
                        st.total_chunks,
                        st.embedded_chunks,
                        st.stale_chunks,
                        st.semantic_feature_compiled,
                        st.model_verified
                    );
                })?;
            }
            EmbeddingsCmd::Index { batch_size } | EmbeddingsCmd::Rebuild { batch_size } => {
                let _ = batch_size;
                #[cfg(feature = "semantic")]
                {
                    let rebuild = matches!(sub, EmbeddingsCmd::Rebuild { .. });
                    let st = store.index_embeddings_onnx(batch_size, rebuild)?;
                    print_out(cli.json, &st, || {
                        println!(
                            "Embedded {} chunks (cached {}, deleted_stale {})",
                            st.embedded, st.skipped_cached, st.deleted_stale
                        );
                    })?;
                }
                #[cfg(not(feature = "semantic"))]
                {
                    return Err(StorageError::SemanticUnavailable(
                        "binary compiled without `semantic` feature; rebuild with `--features semantic`".into(),
                    )
                    .into());
                }
            }
        },
        Command::Graph { sub } => match sub {
            GraphCmd::Neighbors {
                node,
                depth,
                limit,
                rel_type,
            } => {
                let edges = store.graph_neighbors(&node, depth, limit, rel_type.as_deref())?;
                print_out(cli.json, &edges, || {
                    for e in &edges {
                        println!(
                            "[d={} {} ({})] {} -> {}",
                            e.depth, e.rel_type, e.origin, e.source_path, e.target
                        );
                    }
                })?;
            }
            GraphCmd::Path { from, to, depth } => {
                let path = store.graph_path(&from, &to, depth)?;
                print_out(cli.json, &path, || match &path {
                    Some(p) => println!("{}", p.join(" -> ")),
                    None => println!("No path found within depth {depth}"),
                })?;
            }
            GraphCmd::Stats => {
                let st = store.graph_stats()?;
                print_out(cli.json, &st, || {
                    println!(
                        "Graph: total_edges={} explicit={} inferred={} sources={} targets={}",
                        st.total_edges,
                        st.explicit_edges,
                        st.inferred_edges,
                        st.unique_sources,
                        st.unique_targets
                    );
                })?;
            }
        },
        Command::Evaluate {
            real_bge,
            model_dir,
            split,
            dataset,
        } => {
            let report = eval::run_evaluation_with_options(
                real_bge,
                model_dir.as_deref(),
                split.as_deref(),
                dataset.as_deref(),
            )?;
            print_out(cli.json, &report, || {
                println!(
                    "Evaluation ({} notes, {} questions; model={}):",
                    report.dataset_notes, report.dev_queries, report.model_id
                );
                for m in &report.modes {
                    println!(
                        "  {:8} R@1={:.1}% ({}/{}) R@5={:.1}% ({}/{}) MRR@10={:.1}% ({:.3}/{}) nDCG@10={:.1}% ({:.3}/{}) NoRes={:.1}% ({}/{}) CrossViol={:.1}% ({}/{}) Source={:.1}% ({}/{}) Passage={:.1}% ({}/{})",
                        m.mode,
                        m.recall_at_1.percentage,
                        m.recall_at_1.numerator,
                        m.recall_at_1.denominator,
                        m.recall_at_5.percentage,
                        m.recall_at_5.numerator,
                        m.recall_at_5.denominator,
                        m.mrr_at_10.percentage,
                        m.mrr_at_10.numerator,
                        m.mrr_at_10.denominator,
                        m.ndcg_at_10.percentage,
                        m.ndcg_at_10.numerator,
                        m.ndcg_at_10.denominator,
                        m.no_result_accuracy.percentage,
                        m.no_result_accuracy.numerator,
                        m.no_result_accuracy.denominator,
                        m.project_isolation_violations.percentage,
                        m.project_isolation_violations.numerator,
                        m.project_isolation_violations.denominator,
                        m.source_correctness.percentage,
                        m.source_correctness.numerator,
                        m.source_correctness.denominator,
                        m.passage_reference_hits.percentage,
                        m.passage_reference_hits.numerator,
                        m.passage_reference_hits.denominator,
                    );
                }
            })?;
        }
        Command::Harness { sub } => {
            let bin = std::env::current_exe()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_else(|_| "brain".into());
            let vault_str = store.vault_root.to_string_lossy().to_string();
            let select =
                |name: Option<String>, all: bool| -> anyhow::Result<Vec<adapters::HarnessKind>> {
                    if all || name.is_none() {
                        return Ok(adapters::HarnessKind::ALL.to_vec());
                    }
                    let n = name.unwrap();
                    let k = adapters::HarnessKind::parse(&n)
                        .ok_or_else(|| anyhow::anyhow!("unknown harness: {n}"))?;
                    Ok(vec![k])
                };
            match sub {
                HarnessCmd::List => {
                    let list: Vec<&str> = adapters::HarnessKind::ALL
                        .iter()
                        .map(|k| k.as_str())
                        .collect();
                    print_out(cli.json, &list, || {
                        println!("Supported harnesses: {}", list.join(", "));
                    })?;
                }
                HarnessCmd::Inspect { name, all, home }
                | HarnessCmd::Status { name, all, home } => {
                    let h = home.unwrap_or_else(adapters::default_home);
                    let kinds = select(name, all)?;
                    let diags: Vec<_> = kinds
                        .iter()
                        .map(|k| adapters::inspect_harness(*k, &h, &bin, &vault_str))
                        .collect();
                    print_out(cli.json, &diags, || {
                        for d in &diags {
                            println!(
                                "{:8} installed={:<5} configured={:<5} conflict={:<5} level={} path={}",
                                d.harness,
                                d.installed,
                                d.brain_configured,
                                d.conflict_detected,
                                d.highest_verified_level,
                                d.config_path
                            );
                        }
                    })?;
                }
                HarnessCmd::Plan {
                    name,
                    all,
                    home,
                    write_enabled,
                } => {
                    let h = home.unwrap_or_else(adapters::default_home);
                    let kinds = select(name, all)?;
                    let plans: Vec<_> = kinds
                        .iter()
                        .map(|k| {
                            adapters::plan_harness(
                                *k,
                                &h,
                                &store.state_paths.base_dir,
                                &bin,
                                &vault_str,
                                !write_enabled,
                            )
                        })
                        .collect();
                    print_out(cli.json, &plans, || {
                        for p in &plans {
                            println!(
                                "{:8} action={} writable={} conflict={}",
                                p.harness, p.action, p.writable, p.conflict_detected
                            );
                        }
                    })?;
                }
                HarnessCmd::Install {
                    name,
                    all,
                    home,
                    write_enabled,
                    confirm,
                } => {
                    if cli.read_only && confirm {
                        return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                            "cannot modify harness configs in read-only mode".into(),
                        ))
                        .into());
                    }
                    let h = home.unwrap_or_else(adapters::default_home);
                    let kinds = select(name, all)?;
                    let mut out = Vec::new();
                    for k in kinds {
                        out.push(adapters::install_harness(
                            k,
                            &h,
                            &store.state_paths.base_dir,
                            &bin,
                            &vault_str,
                            !write_enabled,
                            confirm,
                            false,
                        )?);
                    }
                    print_out(cli.json, &out, || {
                        for p in &out {
                            println!("{:8} action={} dry_run={}", p.harness, p.action, p.dry_run);
                        }
                    })?;
                }
                HarnessCmd::Repair {
                    name,
                    all,
                    home,
                    write_enabled,
                    confirm,
                } => {
                    if cli.read_only && confirm {
                        return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                            "cannot repair harness configs in read-only mode".into(),
                        ))
                        .into());
                    }
                    let h = home.unwrap_or_else(adapters::default_home);
                    let kinds = select(name, all)?;
                    let mut out = Vec::new();
                    for k in kinds {
                        out.push(adapters::install_harness(
                            k,
                            &h,
                            &store.state_paths.base_dir,
                            &bin,
                            &vault_str,
                            !write_enabled,
                            confirm,
                            true,
                        )?);
                    }
                    print_out(cli.json, &out, || {
                        for p in &out {
                            println!("{:8} action={} dry_run={}", p.harness, p.action, p.dry_run);
                        }
                    })?;
                }
                HarnessCmd::Test { name, all, home } => {
                    let h = home.unwrap_or_else(adapters::default_home);
                    let kinds = select(name, all)?;
                    let results: Vec<_> = kinds
                        .iter()
                        .map(|k| {
                            adapters::test_harness(
                                *k,
                                &h,
                                &bin,
                                &vault_str,
                                cli.state_dir.as_deref(),
                            )
                        })
                        .collect();
                    print_out(cli.json, &results, || {
                        for r in &results {
                            println!(
                                "{:8} valid={} mcp_init={} tools={} health={} level={}",
                                r.harness,
                                r.config_valid,
                                r.mcp_initialized,
                                r.tool_count,
                                r.brain_health_ok,
                                r.highest_verified_level
                            );
                        }
                    })?;
                }
                HarnessCmd::Uninstall {
                    name,
                    all,
                    home,
                    confirm,
                } => {
                    if cli.read_only && confirm {
                        return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                            "cannot uninstall harness configs in read-only mode".into(),
                        ))
                        .into());
                    }
                    let h = home.unwrap_or_else(adapters::default_home);
                    let kinds = select(name, all)?;
                    let mut out = Vec::new();
                    for k in kinds {
                        out.push(adapters::uninstall_harness(
                            k,
                            &h,
                            &store.state_paths.base_dir,
                            confirm,
                        )?);
                    }
                    print_out(cli.json, &out, || {
                        for p in &out {
                            println!("{:8} action={} dry_run={}", p.harness, p.action, p.dry_run);
                        }
                    })?;
                }
                HarnessCmd::Rollback {
                    name,
                    all,
                    home,
                    confirm,
                } => {
                    if cli.read_only && confirm {
                        return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                            "cannot rollback harness configs in read-only mode".into(),
                        ))
                        .into());
                    }
                    let h = home.unwrap_or_else(adapters::default_home);
                    let kinds = select(name, all)?;
                    let mut restored = Vec::new();
                    for k in kinds {
                        restored.push(adapters::rollback_harness(
                            k,
                            &h,
                            &store.state_paths.base_dir,
                            confirm,
                        )?);
                    }
                    print_out(cli.json, &restored, || {
                        for r in &restored {
                            println!("Rolled back {r}");
                        }
                    })?;
                }
                HarnessCmd::Bootstrap => {
                    let msg = include_str!("../../../docs/BOOTSTRAP_INSTRUCTIONS.md");
                    print_out(cli.json, &serde_json::json!({ "bootstrap": msg }), || {
                        println!("{msg}");
                    })?;
                }
            }
        }
        Command::Tasks { project, cwd } => {
            let pid = match project {
                Some(p) => Some(p),
                None => cwd.map(|c| detect_project(&c, &BTreeMap::new()).id),
            };
            let tasks = store.ops().list_tasks(pid.as_deref())?;
            print_out(cli.json, &tasks, || {
                for t in &tasks {
                    println!(
                        "{} [{:?}] gen={} rev={} {} ({})",
                        t.id,
                        t.status,
                        t.ownership_generation,
                        t.revision,
                        t.title,
                        t.assigned_harness.as_deref().unwrap_or("unassigned")
                    );
                }
            })?;
        }
        Command::Task { sub } => {
            let ops = store.ops();
            match sub {
                TaskCmd::Show { id } => {
                    let t = ops.get_task(&id)?;
                    print_out(cli.json, &t, || {
                        println!("{} [{:?}] {}", t.id, t.status, t.title);
                    })?;
                }
                TaskCmd::Create {
                    title,
                    objective,
                    priority,
                    cwd,
                    deps,
                    files,
                } => {
                    if cli.read_only {
                        return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                            "read-only mode".into(),
                        ))
                        .into());
                    }
                    let c = cwd.unwrap_or_else(|| {
                        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
                    });
                    let proj = detect_project(&c, &BTreeMap::new());
                    let t = ops.create_task(
                        &proj.id,
                        &title,
                        &objective,
                        priority,
                        Vec::new(),
                        deps,
                        files,
                    )?;
                    print_out(cli.json, &t, || println!("Created {} ({})", t.id, t.title))?;
                }
                TaskCmd::Claim {
                    id,
                    harness,
                    session,
                    lease_secs,
                    takeover,
                } => {
                    if cli.read_only {
                        return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                            "read-only mode".into(),
                        ))
                        .into());
                    }
                    let t = ops.claim_task(&id, &harness, &session, lease_secs, takeover)?;
                    print_out(cli.json, &t, || {
                        println!(
                            "Claimed {} gen={} rev={}",
                            t.id, t.ownership_generation, t.revision
                        )
                    })?;
                }
                TaskCmd::Release { id, generation } => {
                    if cli.read_only {
                        return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                            "read-only mode".into(),
                        ))
                        .into());
                    }
                    let t = ops.release_task(&id, generation)?;
                    print_out(cli.json, &t, || println!("Released {}", t.id))?;
                }
                TaskCmd::Block {
                    id,
                    generation,
                    revision,
                    reason,
                } => {
                    if cli.read_only {
                        return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                            "read-only mode".into(),
                        ))
                        .into());
                    }
                    let t = ops.update_task(
                        &id,
                        generation,
                        revision,
                        Some(brain_core::ops::TaskStatus::Blocked),
                        Some(reason),
                        None,
                        None,
                    )?;
                    print_out(cli.json, &t, || println!("Blocked {}", t.id))?;
                }
                TaskCmd::Complete {
                    id,
                    generation,
                    revision,
                    evidence,
                } => {
                    if cli.read_only {
                        return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                            "read-only mode".into(),
                        ))
                        .into());
                    }
                    let t = ops.update_task(
                        &id,
                        generation,
                        revision,
                        Some(brain_core::ops::TaskStatus::Completed),
                        None,
                        Some(evidence),
                        None,
                    )?;
                    print_out(cli.json, &t, || println!("Completed {}", t.id))?;
                }
            }
        }
        Command::Session { sub } => {
            let ops = store.ops();
            match sub {
                SessionCmd::Start { harness, cwd, task } => {
                    if cli.read_only {
                        return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                            "read-only mode".into(),
                        ))
                        .into());
                    }
                    let c = cwd.unwrap_or_else(|| {
                        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
                    });
                    let proj = detect_project(&c, &BTreeMap::new());
                    let s = ops.start_session(&harness, &proj, task)?;
                    print_out(cli.json, &s, || {
                        println!("Started session {} ({})", s.session_id, s.harness)
                    })?;
                }
                SessionCmd::Status { id } => {
                    let s = ops.get_session(&id)?;
                    print_out(cli.json, &s, || {
                        println!("{} [{}] {:?}", s.session_id, s.harness, s.state)
                    })?;
                }
                SessionCmd::List { project, cwd } => {
                    let pid = match project {
                        Some(p) => Some(p),
                        None => cwd.map(|c| detect_project(&c, &BTreeMap::new()).id),
                    };
                    let list = ops.list_sessions(pid.as_deref())?;
                    print_out(cli.json, &list, || {
                        for s in &list {
                            println!(
                                "{} [{}] {:?} project={}",
                                s.session_id, s.harness, s.state, s.project_id
                            );
                        }
                    })?;
                }
                SessionCmd::Recover { id, cwd } => {
                    let s = ops.get_session(&id)?;
                    let c = cwd.unwrap_or_else(|| PathBuf::from(&s.workspace_root));
                    let proj = detect_project(&c, &BTreeMap::new());
                    let drift = brain_core::ops::evaluate_git_drift(
                        s.git_branch.as_deref(),
                        s.git_commit.as_deref(),
                        &s.working_tree_fingerprint,
                        &[],
                        &proj,
                    );
                    print_out(
                        cli.json,
                        &serde_json::json!({ "session": s, "drift": drift }),
                        || {
                            println!("Session {} drift={:?}", s.session_id, drift.classification);
                        },
                    )?;
                }
            }
        }
        Command::Handoff { sub } => {
            let ops = store.ops();
            match sub {
                HandoffCmd::Create {
                    from,
                    to,
                    task,
                    cwd,
                    next_actions,
                    test_status,
                    ttl_secs,
                } => {
                    if cli.read_only {
                        return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                            "read-only mode".into(),
                        ))
                        .into());
                    }
                    let c = cwd.unwrap_or_else(|| {
                        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
                    });
                    let proj = detect_project(&c, &BTreeMap::new());
                    let (pkg, acceptance_token) = ops.create_handover(
                        &from,
                        &to,
                        &task,
                        &proj,
                        next_actions,
                        Vec::new(),
                        test_status,
                        ttl_secs,
                    )?;
                    let mut out = serde_json::to_value(&pkg).unwrap_or_default();
                    if let Some(obj) = out.as_object_mut() {
                        obj.insert(
                            "acceptance_token".into(),
                            serde_json::Value::String(acceptance_token.clone()),
                        );
                    }
                    print_out(cli.json, &out, || {
                        println!(
                            "Created handover {} ({} -> {}) acceptance_token={}",
                            pkg.handover_id,
                            pkg.source_harness,
                            pkg.target_harness,
                            acceptance_token
                        )
                    })?;
                }
                HandoffCmd::Inspect { id } => {
                    let pkg = ops.inspect_handover(&id)?;
                    print_out(cli.json, &pkg, || {
                        println!(
                            "{} [{:?}] {} -> {}",
                            pkg.handover_id, pkg.status, pkg.source_harness, pkg.target_harness
                        )
                    })?;
                }
                HandoffCmd::Accept {
                    id,
                    harness,
                    session,
                    acceptance_token,
                } => {
                    if cli.read_only {
                        return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                            "read-only mode".into(),
                        ))
                        .into());
                    }
                    let (pkg, task) =
                        ops.accept_handover(&id, &harness, &session, &acceptance_token)?;
                    print_out(
                        cli.json,
                        &serde_json::json!({ "handover": pkg, "task": task }),
                        || {
                            println!(
                                "Accepted {} -> task {} now gen={}",
                                pkg.handover_id, task.id, task.ownership_generation
                            );
                        },
                    )?;
                }
                HandoffCmd::Reject { id, reason } => {
                    if cli.read_only {
                        return Err(StorageError::Core(CoreError::ReadOnlyViolation(
                            "read-only mode".into(),
                        ))
                        .into());
                    }
                    let pkg = ops.reject_handover(&id, reason)?;
                    print_out(cli.json, &pkg, || println!("Rejected {}", pkg.handover_id))?;
                }
            }
        }
        Command::Learn { sub } => {
            let ls = store.learning();
            match sub {
                LearnCmd::Submit {
                    title,
                    claim,
                    category,
                    scope,
                    harness,
                    cwd,
                    source_refs,
                } => {
                    store.require_capability(
                        brain_core::security::CapabilityScope::CandidateMemoryWrite,
                    )?;
                    let pid = cwd.map(|c| detect_project(&c, &BTreeMap::new()).id);
                    let cat = brain_core::learning::CandidateCategory::parse(&category)
                        .unwrap_or(brain_core::learning::CandidateCategory::TemporaryObservation);
                    let sc = Scope::parse(&scope).unwrap_or(Scope::Project);
                    let c = ls.submit_candidate(
                        pid,
                        sc,
                        &harness,
                        None,
                        None,
                        cat,
                        &title,
                        &claim,
                        Vec::new(),
                        source_refs,
                    )?;
                    print_out(cli.json, &c, || {
                        println!("Submitted {} ({:?})", c.candidate_id, c.status)
                    })?;
                }
                LearnCmd::List { project } => {
                    let list = ls.list_candidates(project.as_deref())?;
                    print_out(cli.json, &list, || {
                        for c in &list {
                            println!(
                                "{} [{:?}] {} ({})",
                                c.candidate_id,
                                c.status,
                                c.title,
                                c.category.as_str()
                            );
                        }
                    })?;
                }
                LearnCmd::Inspect { id } => {
                    let c = ls.get_candidate(&id)?;
                    print_out(cli.json, &c, || {
                        println!("{} [{:?}] {}", c.candidate_id, c.status, c.claim)
                    })?;
                }
                LearnCmd::Verify {
                    id,
                    revision,
                    reference,
                } => {
                    store.require_capability(
                        brain_core::security::CapabilityScope::Administration,
                    )?;
                    let ev = brain_core::learning::EvidenceItem {
                        kind: brain_core::learning::EvidenceKind::TestResult,
                        reference,
                        content_hash: None,
                        git_revision: None,
                        verified_independently: true,
                        timestamp: chrono::Utc::now(),
                    };
                    let c = ls.verify_candidate(&id, revision, ev)?;
                    print_out(cli.json, &c, || {
                        println!("Verified {} rev={}", c.candidate_id, c.revision)
                    })?;
                }
                LearnCmd::Approve { id, revision } => {
                    store.require_capability(
                        brain_core::security::CapabilityScope::Administration,
                    )?;
                    let c = ls.approve_candidate(&id, revision)?;
                    print_out(cli.json, &c, || {
                        println!("Approved {} rev={}", c.candidate_id, c.revision)
                    })?;
                }
                LearnCmd::Reject {
                    id,
                    revision,
                    reason,
                } => {
                    store.require_capability(
                        brain_core::security::CapabilityScope::Administration,
                    )?;
                    let c = ls.reject_candidate(&id, revision, &reason)?;
                    print_out(cli.json, &c, || println!("Rejected {}", c.candidate_id))?;
                }
                LearnCmd::Promote { id, path } => {
                    store.require_capability(
                        brain_core::security::CapabilityScope::TrustedMemoryWrite,
                    )?;
                    let c = ls.promote_candidate(&store, &id, &path)?;
                    print_out(cli.json, &c, || {
                        println!("Promoted {} -> {:?}", c.candidate_id, c.promoted_path)
                    })?;
                }
                LearnCmd::Status => {
                    let h = ls.health()?;
                    print_out(cli.json, &h, || {
                        println!(
                            "Learning: total={} pending={} verified={} approved={} promoted={} stale={}",
                            h.total_candidates,
                            h.pending_verification,
                            h.verified,
                            h.approved,
                            h.promoted,
                            h.stale_candidates
                        );
                    })?;
                }
            }
        }
        Command::Memory { sub } => {
            let ls = store.learning();
            match sub {
                MemoryCmd::Conflicts { project } => {
                    let c = ls.detect_conflicts(project.as_deref())?;
                    print_out(cli.json, &c, || println!("Conflicts: {}", c.len()))?;
                }
                MemoryCmd::Duplicates { project } => {
                    let d = ls.detect_duplicates(project.as_deref())?;
                    print_out(cli.json, &d, || {
                        println!(
                            "Exact dups: {}, Near dups: {}",
                            d.exact_duplicates.len(),
                            d.near_duplicates.len()
                        );
                    })?;
                }
                MemoryCmd::Stale { project } => {
                    let cands = ls.list_candidates(project.as_deref())?;
                    let now = chrono::Utc::now();
                    let stale: Vec<_> = cands
                        .into_iter()
                        .filter(|c| {
                            let age = (now - c.created_at).num_seconds() as f64 / 86400.0;
                            matches!(
                                brain_core::learning::evaluate_freshness(
                                    c.category,
                                    age,
                                    false,
                                    c.status == brain_core::learning::CandidateStatus::Archived
                                ),
                                brain_core::learning::FreshnessState::Stale
                                    | brain_core::learning::FreshnessState::NeedsVerification
                            )
                        })
                        .collect();
                    print_out(cli.json, &stale, || {
                        println!("Stale candidates: {}", stale.len())
                    })?;
                }
                MemoryCmd::Consolidate {
                    project,
                    dry_run,
                    confirm,
                } => {
                    let eff_dry = dry_run || !confirm;
                    if !eff_dry {
                        store.require_capability(
                            brain_core::security::CapabilityScope::Administration,
                        )?;
                    }
                    let plan = ls.consolidate(project.as_deref(), eff_dry, confirm)?;
                    print_out(cli.json, &plan, || {
                        println!(
                            "Consolidate (dry_run={}): archive={}, dups={}, conflicts={}",
                            plan.dry_run,
                            plan.to_archive_expired.len(),
                            plan.to_mark_duplicate.len(),
                            plan.conflicts_flagged
                        );
                    })?;
                }
                MemoryCmd::History => {
                    let audit_p = ls.learning_dir.join("audit.jsonl");
                    let content = if audit_p.exists() {
                        std::fs::read_to_string(&audit_p)?
                    } else {
                        String::new()
                    };
                    let lines: Vec<&str> = content.lines().rev().take(50).collect();
                    print_out(cli.json, &lines, || {
                        for l in &lines {
                            println!("{l}");
                        }
                    })?;
                }
            }
        }
        Command::Feedback { sub } => match sub {
            FeedbackCmd::Submit {
                query,
                useful,
                harness,
                retrieved_ids,
            } => {
                store.require_capability(
                    brain_core::security::CapabilityScope::CandidateMemoryWrite,
                )?;
                let fb = brain_core::learning::RetrievalFeedback {
                    feedback_id: format!("fb-{}", &uuid::Uuid::now_v7().to_string()[..12]),
                    query_hash: blake3::hash(query.as_bytes()).to_hex()[..16].to_string(),
                    retrieved_ids,
                    selected_ids: Vec::new(),
                    useful,
                    missing_knowledge: None,
                    incorrect_or_stale: None,
                    source_correct: true,
                    project_scope_correct: true,
                    harness,
                    timestamp: chrono::Utc::now(),
                };
                store.learning().submit_feedback(fb.clone())?;
                print_out(cli.json, &fb, || {
                    println!("Recorded feedback {}", fb.feedback_id)
                })?;
            }
        },
        Command::Skills { sub } => {
            let ss = store.skills();
            match sub {
                SkillsCmd::Discover { cwd, root } => {
                    let mut roots = if root.is_empty() {
                        brain_storage::skills::SkillRegistryStore::default_roots(cwd.as_deref())
                    } else {
                        Vec::new()
                    };
                    for r in root {
                        let (h, p) = if let Some((h, p)) = r.split_once(':') {
                            (h, p)
                        } else {
                            ("portable", r.as_str())
                        };
                        roots.push(brain_storage::skills::SkillDiscoveryRoot {
                            harness: h.to_string(),
                            path: PathBuf::from(p),
                        });
                    }
                    let report = ss.discover(&roots)?;
                    print_out(cli.json, &report, || {
                        println!(
                            "Discovered: {} new, {} updated, {} unchanged, {} removed ({} roots)",
                            report.discovered,
                            report.updated,
                            report.unchanged,
                            report.removed,
                            report.scanned_roots
                        );
                    })?;
                }
                SkillsCmd::List { harness, limit } => {
                    let list = ss.list(harness.as_deref(), limit)?;
                    print_out(cli.json, &list, || {
                        for s in &list {
                            println!("{} [{}] ({:?})", s.name, s.origin_harness, s.kind);
                        }
                    })?;
                }
                SkillsCmd::Search {
                    query,
                    harness,
                    limit,
                } => {
                    let list = ss.search(&query, harness.as_deref(), limit)?;
                    print_out(cli.json, &list, || {
                        for s in &list {
                            println!("{} [{}]: {}", s.name, s.origin_harness, s.description);
                        }
                    })?;
                }
                SkillsCmd::Inspect {
                    skill,
                    instructions,
                } => {
                    let report = ss.inspect(&skill, instructions)?;
                    print_out(cli.json, &report, || {
                        println!(
                            "{} ({}) findings={} deps_missing={}",
                            report.skill.name,
                            report.skill.skill_id,
                            report.security_findings.len(),
                            report.dependencies.missing.len()
                        );
                    })?;
                }
                SkillsCmd::Recommend {
                    query,
                    harness,
                    limit,
                } => {
                    let list = ss.recommend(&query, harness.as_deref(), limit)?;
                    let l2 = brain_core::skills::progressive_level2_recommendations(&list, 500);
                    print_out(cli.json, &list, || {
                        println!("{l2}");
                    })?;
                }
                SkillsCmd::Deps { skill } => {
                    let rep = ss.resolve_dependencies(&skill)?;
                    print_out(cli.json, &rep, || {
                        println!(
                            "Order: {:?}, Missing: {:?}, Cycles: {:?}",
                            rep.resolved_order, rep.missing, rep.cycles
                        );
                    })?;
                }
                SkillsCmd::Approve { skill, confirm } => {
                    if !confirm {
                        anyhow::bail!("approving a skill requires --confirm");
                    }
                    let rec = ss.approve_skill(&skill)?;
                    print_out(cli.json, &rec, || {
                        println!("Approved skill {} ({})", rec.name, rec.skill_id);
                    })?;
                }
                SkillsCmd::Sync {
                    target,
                    target_root,
                    skill,
                    dry_run,
                    confirm,
                } => {
                    let filter = if skill.is_empty() {
                        None
                    } else {
                        Some(skill.as_slice())
                    };
                    let plan = ss.plan_sync(&target, &target_root, filter)?;
                    if dry_run || !confirm {
                        print_out(cli.json, &plan, || {
                            println!(
                                "Sync plan {} for {} ({} actions, dry_run=true)",
                                plan.sync_id,
                                plan.target_harness,
                                plan.actions.len()
                            );
                        })?;
                    } else {
                        let applied = ss.apply_sync(plan)?;
                        print_out(cli.json, &applied, || {
                            println!(
                                "Applied sync {} ({} files created)",
                                applied.sync_id,
                                applied.backup_files.len()
                            );
                        })?;
                    }
                }
                SkillsCmd::Rollback { sync_id, confirm } => {
                    if !confirm {
                        anyhow::bail!("rolling back skill sync requires --confirm");
                    }
                    let removed = ss.rollback_sync(&sync_id)?;
                    print_out(cli.json, &removed, || {
                        println!("Rolled back {} file(s) from {}", removed.len(), sync_id);
                    })?;
                }
                SkillsCmd::Stats { limit } => {
                    let stats = ss.usage_stats(limit)?;
                    print_out(cli.json, &stats, || {
                        for st in &stats {
                            println!("{} [{}]: {} uses", st.skill_id, st.harness, st.count);
                        }
                    })?;
                }
                SkillsCmd::Improve {
                    skill,
                    harness,
                    title,
                    claim,
                } => {
                    let cand = ss.submit_improvement_candidate(&skill, &harness, &title, &claim)?;
                    print_out(cli.json, &cand, || {
                        println!("Submitted improvement candidate {}", cand.candidate_id);
                    })?;
                }
            }
        }
        Command::Workflows { sub } => {
            let wfs = brain_core::workflows::builtin_workflows();
            match sub {
                WorkflowsCmd::List { project_type } => {
                    let filtered: Vec<_> = wfs
                        .into_iter()
                        .filter(|w| {
                            project_type.as_ref().is_none_or(|pt| {
                                w.project_types.iter().any(|t| t.eq_ignore_ascii_case(pt))
                            })
                        })
                        .collect();
                    print_out(cli.json, &filtered, || {
                        for w in &filtered {
                            println!("{} — {}", w.workflow_id, w.objective);
                        }
                    })?;
                }
                WorkflowsCmd::Inspect { workflow_id } => {
                    let wf = wfs
                        .into_iter()
                        .find(|w| w.workflow_id == workflow_id)
                        .ok_or_else(|| anyhow::anyhow!("workflow not found: {workflow_id}"))?;
                    print_out(cli.json, &wf, || {
                        println!("{} ({} steps): {}", wf.name, wf.steps.len(), wf.objective);
                    })?;
                }
                WorkflowsCmd::Recommend { query } => {
                    let qlow = query.to_ascii_lowercase();
                    let matched: Vec<_> = wfs
                        .into_iter()
                        .filter(|w| {
                            w.workflow_id.to_ascii_lowercase().contains(&qlow)
                                || w.name.to_ascii_lowercase().contains(&qlow)
                                || w.objective.to_ascii_lowercase().contains(&qlow)
                        })
                        .collect();
                    print_out(cli.json, &matched, || {
                        for w in &matched {
                            println!("{} — {}", w.workflow_id, w.objective);
                        }
                    })?;
                }
            }
        }
        Command::Maintenance { sub } => {
            let mr = store.maintenance();
            match sub {
                MaintenanceCmd::Status => {
                    let st = mr.status();
                    print_out(cli.json, &st, || {
                        println!(
                            "Maintenance: history={}, last_run={}",
                            st.history_count,
                            st.last_run
                                .as_ref()
                                .map(|r| format!("{} ({})", r.cadence.as_str(), r.overall_health))
                                .unwrap_or_else(|| "never".into())
                        );
                    })?;
                }
                MaintenanceCmd::Plan => {
                    let rep =
                        mr.run(brain_storage::maintenance::MaintenanceCadence::Weekly, true)?;
                    print_out(cli.json, &rep, || {
                        println!(
                            "Maintenance plan (dry-run): skipped={:?}, recs={:?}",
                            rep.skipped_actions, rep.recommendations
                        );
                    })?;
                }
                MaintenanceCmd::Run {
                    daily: _,
                    weekly,
                    monthly,
                    dry_run,
                } => {
                    let cadence = if monthly {
                        brain_storage::maintenance::MaintenanceCadence::Monthly
                    } else if weekly {
                        brain_storage::maintenance::MaintenanceCadence::Weekly
                    } else {
                        brain_storage::maintenance::MaintenanceCadence::Daily
                    };
                    let rep = mr.run(cadence, dry_run)?;
                    print_out(cli.json, &rep, || {
                        println!(
                            "Maintenance ({}, dry_run={}): {} in {}ms | actions={}, recs={}",
                            rep.cadence.as_str(),
                            rep.dry_run,
                            rep.overall_health,
                            rep.duration_ms,
                            rep.actions_taken.len(),
                            rep.recommendations.len()
                        );
                    })?;
                }
                MaintenanceCmd::Report => {
                    let st = mr.status();
                    print_out(cli.json, &st, || {
                        if let Some(ref r) = st.last_run {
                            println!(
                                "Last report ({}): {} | actions={:?} | recs={:?}",
                                r.cadence.as_str(),
                                r.overall_health,
                                r.actions_taken,
                                r.recommendations
                            );
                        } else {
                            println!("No maintenance report recorded yet.");
                        }
                    })?;
                }
                MaintenanceCmd::Schedule {
                    dry_run,
                    confirm,
                    systemd_dir,
                } => {
                    let custom_dir = systemd_dir.is_some();
                    let target_dir = systemd_dir.unwrap_or_else(|| {
                        let home = std::env::var_os("HOME")
                            .map(PathBuf::from)
                            .unwrap_or_else(|| PathBuf::from("."));
                        home.join(".config/systemd/user")
                    });
                    let bin = std::env::current_exe()
                        .unwrap_or_else(|_| PathBuf::from("brain"))
                        .to_string_lossy()
                        .to_string();
                    let vault_str = store.vault_root.to_string_lossy().to_string();
                    let units = [
                        ("daily", "daily"),
                        ("weekly", "weekly"),
                        ("monthly", "monthly"),
                    ];
                    let eff_dry = dry_run || !confirm;
                    let mut files = Vec::new();
                    for (cad, cal) in units {
                        let svc_name = format!("brain-maintenance-{cad}.service");
                        let tmr_name = format!("brain-maintenance-{cad}.timer");
                        let svc = format!(
                            "[Unit]\nDescription=Brain MCP {cad} maintenance\n\n[Service]\nType=oneshot\nTimeoutStartSec=120\nExecStart={bin} --vault {vault_str} maintenance run --{cad}\n"
                        );
                        let tmr = format!(
                            "[Unit]\nDescription=Brain MCP {cad} maintenance timer\n\n[Timer]\nOnCalendar={cal}\nPersistent=false\nWakeSystem=false\nRandomizedDelaySec=300\n\n[Install]\nWantedBy=timers.target\n"
                        );
                        if !eff_dry {
                            std::fs::create_dir_all(&target_dir)?;
                            brain_storage::lock::atomic_write(
                                &target_dir.join(&svc_name),
                                svc.as_bytes(),
                            )?;
                            brain_storage::lock::atomic_write(
                                &target_dir.join(&tmr_name),
                                tmr.as_bytes(),
                            )?;
                        }
                        files.push(target_dir.join(&svc_name).to_string_lossy().to_string());
                        files.push(target_dir.join(&tmr_name).to_string_lossy().to_string());
                    }
                    if !eff_dry && !custom_dir {
                        let _ = std::process::Command::new("systemctl")
                            .args(["--user", "daemon-reload"])
                            .status();
                        for (cad, _) in units {
                            let _ = std::process::Command::new("systemctl")
                                .args([
                                    "--user",
                                    "enable",
                                    "--now",
                                    &format!("brain-maintenance-{cad}.timer"),
                                ])
                                .status();
                        }
                    }
                    let out = serde_json::json!({
                        "dry_run": eff_dry,
                        "systemd_dir": target_dir.to_string_lossy(),
                        "units": files
                    });
                    print_out(cli.json, &out, || {
                        println!(
                            "Maintenance schedule (dry_run={}): {} unit files in {}",
                            eff_dry,
                            files.len(),
                            target_dir.display()
                        );
                    })?;
                }
                MaintenanceCmd::Disable {
                    confirm,
                    systemd_dir,
                } => {
                    if !confirm {
                        anyhow::bail!("disabling maintenance schedule requires --confirm");
                    }
                    let custom_dir = systemd_dir.is_some();
                    let target_dir = systemd_dir.unwrap_or_else(|| {
                        let home = std::env::var_os("HOME")
                            .map(PathBuf::from)
                            .unwrap_or_else(|| PathBuf::from("."));
                        home.join(".config/systemd/user")
                    });
                    let mut removed = Vec::new();
                    for cad in ["daily", "weekly", "monthly"] {
                        if !custom_dir {
                            let _ = std::process::Command::new("systemctl")
                                .args([
                                    "--user",
                                    "disable",
                                    "--now",
                                    &format!("brain-maintenance-{cad}.timer"),
                                ])
                                .status();
                        }
                        for ext in ["service", "timer"] {
                            let p = target_dir.join(format!("brain-maintenance-{cad}.{ext}"));
                            if p.exists() {
                                std::fs::remove_file(&p)?;
                                removed.push(p.to_string_lossy().to_string());
                            }
                        }
                    }
                    if !custom_dir {
                        let _ = std::process::Command::new("systemctl")
                            .args(["--user", "daemon-reload"])
                            .status();
                    }
                    print_out(cli.json, &removed, || {
                        println!(
                            "Disabled maintenance schedule ({} files removed)",
                            removed.len()
                        );
                    })?;
                }
            }
        }
        Command::Health => {
            let st = store.status()?;
            let lh = store.learning().health()?;
            let emb = store.embedding_status()?;
            let report = serde_json::json!({ "store": st, "learning": lh, "embeddings": emb });
            print_out(cli.json, &report, || {
                println!(
                    "Health: notes={}, candidates={}, promoted={}, stale={}",
                    st.note_count, lh.total_candidates, lh.promoted, lh.stale_candidates
                );
            })?;
        }
    }

    Ok(())
}

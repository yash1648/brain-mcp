use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowStep {
    pub order: usize,
    pub title: String,
    pub action: String,
    pub verification_gate: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowRecord {
    pub workflow_id: String,
    pub name: String,
    pub objective: String,
    pub project_types: Vec<String>,
    pub preconditions: Vec<String>,
    pub required_skills: Vec<String>,
    pub required_tools: Vec<String>,
    pub steps: Vec<WorkflowStep>,
    pub expected_outputs: Vec<String>,
    pub failure_handling: String,
    pub approval_boundaries: Vec<String>,
    pub estimated_context_tokens: usize,
    pub version: String,
    pub verified: bool,
}

pub fn builtin_workflows() -> Vec<WorkflowRecord> {
    vec![
        wf(
            "repo-discovery",
            "Repository Discovery",
            "Map unfamiliar codebase structure, manifests, and entry points",
            &["rust", "python", "ts"],
            &["explore"],
            &["brain_project", "brain_search"],
            &[
                (
                    "Locate manifests",
                    "Inspect Cargo.toml/pyproject.toml/package.json",
                    "Manifests read",
                ),
                (
                    "Map entry points",
                    "Identify binaries, libraries, and test suites",
                    "Entry points documented",
                ),
            ],
        ),
        wf(
            "feature-impl",
            "Feature Implementation",
            "Implement scoped feature with tests and verification",
            &["rust", "python", "ts"],
            &["tdd-workflow"],
            &["brain_context", "brain_checkpoint"],
            &[
                (
                    "Load context",
                    "Run brain_context for project state and decisions",
                    "Context <= 2000t",
                ),
                (
                    "Implement & test",
                    "Write minimal diff and run unit/integration tests",
                    "All tests pass",
                ),
            ],
        ),
        wf(
            "debugging",
            "Systematic Debugging",
            "Isolate root cause from error logs and stack traces",
            &["rust", "python", "ts"],
            &["debugging-wizard"],
            &["brain_search", "brain_learn"],
            &[
                (
                    "Reproduce",
                    "Run failing command and capture exact error",
                    "Failure reproduced",
                ),
                (
                    "Isolate & fix",
                    "Fix root cause and add regression test",
                    "Regression test green",
                ),
            ],
        ),
        wf(
            "code-review",
            "Code Review",
            "Audit diff for correctness, edge cases, and over-engineering",
            &["rust", "python", "ts"],
            &["ponytail-review"],
            &["brain_context"],
            &[(
                "Check diff",
                "Inspect git diff and test coverage",
                "Zero critical findings",
            )],
        ),
        wf(
            "security-audit",
            "Security Audit",
            "Audit dependencies, path containment, secrets, and permissions",
            &["rust", "python", "ts"],
            &["security-review"],
            &["cargo-audit", "cargo-deny"],
            &[
                (
                    "Scan deps",
                    "Run cargo audit and cargo deny check",
                    "0 unmitigated vulns",
                ),
                (
                    "Audit boundaries",
                    "Verify path traversal, symlink, and capability tests",
                    "Security suite passes",
                ),
            ],
        ),
        wf(
            "tdd",
            "Test-Driven Development",
            "Red-green-refactor cycle with real runner verification",
            &["rust", "python", "ts"],
            &["tdd-workflow"],
            &["brain_checkpoint"],
            &[
                ("Red", "Write failing test first", "Test fails as expected"),
                ("Green", "Implement smallest fix", "All tests pass"),
            ],
        ),
        wf(
            "perf-opt",
            "Performance Optimization",
            "Measure baseline, optimize bottleneck, verify correctness",
            &["rust", "python"],
            &["benchmark-optimization-loop"],
            &["brain_benchmark"],
            &[
                (
                    "Baseline",
                    "Record p50/p95/p99 and RSS",
                    "Baseline recorded",
                ),
                (
                    "Verify",
                    "Re-measure after change with zero regressions",
                    "Target met or documented",
                ),
            ],
        ),
        wf(
            "docs",
            "Documentation Sync",
            "Keep README, ADRs, and guides aligned with verified code",
            &["rust", "python", "ts"],
            &["doc-updater"],
            &["brain_recall"],
            &[(
                "Verify commands",
                "Run documented commands and record exact outputs",
                "Docs match reality",
            )],
        ),
        wf(
            "release-prep",
            "Release Preparation",
            "Run fmt, clippy, full tests, release build, and changelog",
            &["rust", "python"],
            &["git-workflow"],
            &["brain_health"],
            &[(
                "Quality gates",
                "Run fmt, clippy -D warnings, tests, release build",
                "All gates exit 0",
            )],
        ),
        wf(
            "cross-harness-handover",
            "Cross-Harness Handover",
            "Transfer task ownership cleanly between harnesses",
            &["any"],
            &[],
            &["brain_handoff", "brain_handoff_accept", "brain_resume"],
            &[
                (
                    "Create handover",
                    "Save CheckpointV2 and create handover package",
                    "Package created",
                ),
                (
                    "Accept & resume",
                    "Target harness accepts handover and checks Git drift",
                    "Ownership transferred",
                ),
            ],
        ),
    ]
}

fn wf(
    id: &str,
    name: &str,
    objective: &str,
    ptypes: &[&str],
    skills: &[&str],
    tools: &[&str],
    steps: &[(&str, &str, &str)],
) -> WorkflowRecord {
    WorkflowRecord {
        workflow_id: id.to_string(),
        name: name.to_string(),
        objective: objective.to_string(),
        project_types: ptypes.iter().map(|s| s.to_string()).collect(),
        preconditions: Vec::new(),
        required_skills: skills.iter().map(|s| s.to_string()).collect(),
        required_tools: tools.iter().map(|s| s.to_string()).collect(),
        steps: steps
            .iter()
            .enumerate()
            .map(|(i, (t, a, g))| WorkflowStep {
                order: i + 1,
                title: (*t).to_string(),
                action: (*a).to_string(),
                verification_gate: (*g).to_string(),
            })
            .collect(),
        expected_outputs: vec!["Verified artifacts and updated checkpoint".to_string()],
        failure_handling: "Stop on 3 failed attempts; save checkpoint and report blocker"
            .to_string(),
        approval_boundaries: vec![
            "No destructive ops or remote publish without approval".to_string(),
        ],
        estimated_context_tokens: 180,
        version: "1.0.0".to_string(),
        verified: true,
    }
}

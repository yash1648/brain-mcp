# Release Candidate: `v0.1.0-rc.1` (`docs/RELEASE_CANDIDATE.md`)

## Release Readiness Matrix

| Gate | Status | Evidence |
|---|---|---|
| No unresolved critical/high findings | PASS | `docs/AUDIT_PHASE7.md` + durable `skills_state/approvals.json` + backup privacy separation |
| Default & semantic test suites pass | PASS | `cargo test --workspace` (42 passed / 12 suites) & `--all-features` (54 checks) |
| Dependency audit passes | PASS | `cargo audit` (0 vulns), `cargo deny check advisories licenses` |
| Full durable-state recovery verified | PASS | `phase7_security_dr_e2e` (including `index.sqlite` deletion survival) |
| Long-running soak test (30m) | PASS | `1,800.97s`, 6 workers, `41,829` calls, `0` unexpected errors, `13.84 MB` max RSS |
| Clean HOME/XDG install verified | PASS | `install_rc=0`, `brain 0.1.0` |
| Release archives & SHA256SUMS verified | PASS | `dist/SHA256SUMS` (`sha256sum -c` OK) |
| Private data excluded | PASS | `docs/PRIVACY.md` |
| Vault integrity preserved | PASS | `obsidian-health.sh` (40 notes, 0 orphaned links) |

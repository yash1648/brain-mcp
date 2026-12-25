# Continuous Learning Architecture — `brain-mcp` Phase 5

## Pipeline

`Observation -> Candidate -> Verification -> Consolidation -> Review / Promotion -> Canonical Memory`

- **Storage boundary**: Operational learning candidates (`learning/candidates/*.json`), retrieval feedback (`learning/feedback/*.json`), and append-only audit logs (`learning/audit.jsonl`) live under `$XDG_STATE_HOME/brain-mcp/vaults/<key>/learning/`, completely separate from canonical Markdown (`~/Documents/Brain`) and rebuildable SQLite (`index.sqlite`).
- **Zero automatic promotion**: Agent observations enter as `Captured` (`Unverified`) and never auto-promote into canonical Markdown without independent evidence + approval.
- **Secret & size guards**: Candidates containing secret patterns (`ghp_`, `sk-`, `AKIA`, private keys, `password=`, etc.) or exceeding `8192` chars are rejected before persistence.

# Quickstart Guide (`docs/QUICKSTART.md`)

1. **Install Brain**: `cargo build --release --locked && ./target/release/brain self-bin install --confirm`
2. **Connect Existing Vault**: `brain --vault ~/Documents/Brain init`
3. **Build Index**: `brain --vault ~/Documents/Brain index`
4. **Inspect Harness Compatibility**: `brain harness list`
5. **Generate Integration Plan**: `brain harness plan --all`
6. **Register Authorized Harness**: `brain harness install <name> --confirm`
7. **Retrieve Project Context**: `brain context --objective "start work"`
8. **Create a Task**: `brain task create --title "Task" --objective "Goal"`
9. **Save a Checkpoint**: `brain checkpoint --harness codex --session s1 --objective "Goal"`
10. **Transfer Work (Handover)**: `brain handoff create --task <id> --from codex --to claude`
11. **Submit Learning Candidate**: `brain learn submit --title "Fact" --claim "Verified behavior" --harness codex`
12. **Review & Promote**: `brain learn approve <id> --revision 1 && brain learn promote <id> --path notes/fact.md`
13. **Discover Skills**: `brain skills discover && brain skills recommend "rust"`
14. **Create & Verify Backup**: `brain backup` and `brain backup --verify <dir>`

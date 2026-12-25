# Release Process (`docs/RELEASE_PROCESS.md`)

1. Verify `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `--all-features`.
2. Run `cargo test --workspace` and `cargo test --workspace --all-features`.
3. Run `cargo audit` and `cargo deny check advisories licenses`.
4. Build Core (`cargo build --release --locked`) and Semantic (`cargo build --release --locked --features semantic --target-dir target-semantic`).
5. Package `dist/` archives (`core` and `semantic`), generate `SBOM-cargo-metadata.json` and `SHA256SUMS`, and verify with `sha256sum -c SHA256SUMS`.
6. Tag locally (`git tag -a v0.1.0-rc.1 -m "..."`) only after all release gates pass.

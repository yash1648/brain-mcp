# Brain Core vs. Brain Semantic

Brain MCP ships in two compile-time editions from the same workspace. **Brain Core is recommended for most users.**

## Comparison

| Capability | Brain Core (Default) | Brain Semantic (`--features semantic`) |
|---|---|---|
| **Runtime dependencies** | None (single static-ish Rust binary + bundled SQLite) | Embedded ONNX runtime (`fastembed` / `ort`) |
| **Model download required?** | No | Yes, explicit opt-in (`brain models install --confirm`) |
| **Cloud API key required?** | No | No (100% local CPU inference) |
| **Cold CLI startup** | ~3.5 ms | ~3.5 ms (model is never loaded at ordinary startup) |
| **Peak memory** | ~15 MB RSS | ~15 MB idle; ~2.1 GB peak during batch ONNX embedding |
| **Lexical FTS5 & Graph** | Yes | Yes |
| **Context, Tasks, Sessions, Handovers, Skills, Backups** | Yes | Yes |
| **Dense vector & Hybrid RRF search** | Falls back cleanly to lexical FTS5 | Yes (384-dim vectors + Reciprocal Rank Fusion) |

## Embedding Model Identity & License

When using the Semantic edition, Brain MCP defaults to the INT8 quantized BGE-small English model:

- **Default model**: `Xenova/bge-small-en-v1.5-int8` (384 dimensions)
- **Model files**: `model.onnx` (from `Xenova/bge-small-en-v1.5/resolve/main/onnx/model_quantized.onnx`) + tokenizer/config files from `BAAI/bge-small-en-v1.5` (`main` revision)
- **License**: MIT
- **Storage location**: `$XDG_STATE_HOME/brain-mcp/models/` (`~/.local/state/brain-mcp/models/`)

## Installing & Verifying the Model (Explicit Opt-In)

Brain MCP **never** downloads embedding models automatically during startup or normal search.

```bash
# 1. Install the Semantic binary
./scripts/install.sh --from-dir ./dist --edition semantic --yes

# 2. Explicitly download and manifest-verify the INT8 BGE model
brain models install --confirm

# 3. Verify BLAKE3 checksums of the local model files
brain models verify

# 4. Build chunk embeddings for your vault
brain embeddings build
```

## Offline Operation & Lexical Fallback

- Once `brain models install --confirm` completes, all embedding generation and semantic/hybrid queries run **100% offline** with no network calls.
- If the Semantic binary is run without an installed model, or if you run the Core binary, `--mode semantic` and `--mode hybrid` gracefully fall back to lexical FTS5 search without failing.
- Note that all 6 AI harnesses share the single installed `brain` binary and local SQLite/vector index — each harness does not load its own separate ONNX model.

## Known Retrieval Accuracy Limitations

- `bge-small-en-v1.5` is an English-focused 384-dim embedding model; non-English notes or exact identifier lookups (`foo_bar_baz`, error codes) are better served by lexical FTS5 (`--mode lexical` or `--exact`).
- Batch embedding a large vault on CPU can spike RSS above 2 GB; run `brain embeddings build` intentionally rather than inside latency-sensitive hooks.

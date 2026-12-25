# Local Semantic Embeddings — `brain-mcp`

## 1. Crate & Model Selection

- **Cargo Feature**: `semantic` (off by default so lexical-only builds stay minimal, `<5 ms` startup, `<15 MB` RSS).
- **Runtime**: `fastembed 8.1` (`default-features = false`, `features = ["onnx", "ort-download-binaries-native-tls"]`) wrapping `ort` + `tokenizers`.
- **Initial Model**: `BAAI/bge-small-en-v1.5` (384 dimensions, MIT license).
  - Query encoding uses the model-specific prefix: `"Represent this sentence for searching relevant passages: "`.
  - Document chunks are encoded without the query prefix.

## 2. Offline & Integrity Guarantees

1. **Zero automatic network downloads**: Normal CLI startup, `index`, `search`, `context`, and `serve` never contact HuggingFace or external APIs.
2. **Explicit installation**: `brain models install --confirm` downloads `model.onnx`, `tokenizer.json`, `config.json`, `special_tokens_map.json`, and `tokenizer_config.json` into `$XDG_STATE_HOME/brain-mcp/models/bge-small-en-v1.5/` and writes a BLAKE3 `manifest.json`.
3. **Offline verification**: `brain models verify` and `LocalEmbedder::load_offline` verify every artifact's BLAKE3 digest before loading into ONNX Runtime.
4. **Incremental & crash-safe indexing**: `chunk_embeddings` keys by `(chunk_id, model_id)` and checks `content_hash` + `model_revision`. Unchanged chunks are skipped; stale/deleted chunks are pruned; batches of 32 commit atomically.
5. **Corrupt/invalid vector guards**: Non-finite floats (`NaN`/`Inf`) and dimension mismatches are rejected on both write and read.

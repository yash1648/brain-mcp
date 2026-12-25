# Packaging (`docs/PACKAGING.md`)

- **Supported Target**: `x86_64-unknown-linux-gnu` (verified on Arch Linux / Omarchy). Windows and macOS are not claimed without native runtime validation.
- **Core Archive**: `brain-v0.1.0-rc.1-x86_64-unknown-linux-gnu-core.tar.gz` (`4.1 MB`, binary `9.7 MB`, zero ONNX/model dependencies).
- **Semantic Archive**: `brain-v0.1.0-rc.1-x86_64-unknown-linux-gnu-semantic.tar.gz` (`14 MB`, binary `34.2 MB`, statically/bundled ONNX Runtime via `ort`; models are installed explicitly via `brain models install` and never bundled).
- **Privacy**: Archives contain only the binary, `README.md`, `CHANGELOG.md`, and `BUILD_INFO.txt`. No vault data, credentials, or state files are included.

use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

use crate::error::CoreError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum CapabilityScope {
    #[default]
    Read,
    OperationalWrite,
    CandidateMemoryWrite,
    TrustedMemoryWrite,
    Administration,
}

impl CapabilityScope {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::OperationalWrite => "operational-write",
            Self::CandidateMemoryWrite => "candidate-memory-write",
            Self::TrustedMemoryWrite => "trusted-memory-write",
            Self::Administration => "administration",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "read" | "read-only" => Some(Self::Read),
            "operational-write" | "operational_write" => Some(Self::OperationalWrite),
            "candidate-memory-write" | "candidate_memory_write" => Some(Self::CandidateMemoryWrite),
            "trusted-memory-write" | "trusted_memory_write" | "write" => {
                Some(Self::TrustedMemoryWrite)
            }
            "administration" | "admin" => Some(Self::Administration),
            _ => None,
        }
    }

    pub fn allows(self, required: Self) -> bool {
        self >= required
    }
}

pub const DEFAULT_MAX_FILE_BYTES: u64 = 2 * 1024 * 1024; // 2 MiB

const DEFAULT_EXCLUDED_DIRS: &[&str] = &[
    ".git",
    ".obsidian",
    ".second-brain-mcp",
    ".brain",
    "node_modules",
    "target",
];

const DEFAULT_EXCLUDED_FILES: &[&str] = &[
    "auth.json",
    "credentials.json",
    ".credentials.json",
    "antigravity-accounts.json",
    "antigravity-oauth-token",
];

const DEFAULT_EXCLUDED_EXTS: &[&str] = &["pem", "key", "p12", "pfx", "kdbx", "sqlite", "db"];

/// Validates that a relative path has no traversal (`..`), root prefixes, or NUL bytes.
pub fn validate_rel_path(rel: &str) -> Result<PathBuf, CoreError> {
    if rel.is_empty() || rel.contains('\0') {
        return Err(CoreError::PathTraversal(rel.to_string()));
    }
    let p = Path::new(rel);
    if p.is_absolute() {
        return Err(CoreError::PathTraversal(rel.to_string()));
    }
    let mut clean = PathBuf::new();
    for comp in p.components() {
        match comp {
            Component::Normal(seg) => clean.push(seg),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(CoreError::PathTraversal(rel.to_string()));
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(CoreError::PathTraversal(rel.to_string()));
    }
    Ok(clean)
}

/// Resolves an existing path inside `vault_root`, rejecting any symlink escape.
pub fn resolve_contained_existing(vault_root: &Path, rel: &Path) -> Result<PathBuf, CoreError> {
    let rel_str = rel.to_string_lossy();
    let clean_rel = validate_rel_path(&rel_str)?;
    let canonical_root = std::fs::canonicalize(vault_root)?;
    let candidate = canonical_root.join(&clean_rel);
    let canonical_target = std::fs::canonicalize(&candidate)?;
    if !canonical_target.starts_with(&canonical_root) {
        return Err(CoreError::SymlinkEscape(rel_str.into_owned()));
    }
    Ok(canonical_target)
}

/// Resolves a target path for writing inside `vault_root`, checking the deepest existing ancestor
/// to prevent symlink escapes even when parent directories do not yet exist.
pub fn resolve_contained_for_write(vault_root: &Path, rel: &Path) -> Result<PathBuf, CoreError> {
    let rel_str = rel.to_string_lossy();
    let clean_rel = validate_rel_path(&rel_str)?;
    let canonical_root = std::fs::canonicalize(vault_root)?;
    let target = canonical_root.join(&clean_rel);

    let mut ancestor = target.as_path();
    let mut tail: Vec<&std::ffi::OsStr> = Vec::new();
    while !ancestor.exists() {
        if let Some(name) = ancestor.file_name() {
            tail.push(name);
        }
        ancestor = ancestor
            .parent()
            .ok_or_else(|| CoreError::PathTraversal(rel_str.to_string()))?;
    }
    let canonical_ancestor = std::fs::canonicalize(ancestor)?;
    if !canonical_ancestor.starts_with(&canonical_root) {
        return Err(CoreError::SymlinkEscape(rel_str.into_owned()));
    }
    let mut out = canonical_ancestor;
    for seg in tail.into_iter().rev() {
        out.push(seg);
    }
    Ok(out)
}

/// Returns true if a vault-relative path should be excluded from indexing/reading for safety.
pub fn is_excluded_path(rel_path: &Path, extra_exclusions: &[String]) -> bool {
    for comp in rel_path.components() {
        if let Component::Normal(os) = comp {
            let s = os.to_string_lossy();
            if DEFAULT_EXCLUDED_DIRS.iter().any(|d| *d == s) {
                return true;
            }
        }
    }
    if let Some(file_name) = rel_path.file_name().and_then(|s| s.to_str()) {
        let lower = file_name.to_ascii_lowercase();
        if lower == ".env" || lower.starts_with(".env.") {
            return true;
        }
        if DEFAULT_EXCLUDED_FILES.iter().any(|f| *f == lower) {
            return true;
        }
        if lower.starts_with("id_rsa")
            || lower.starts_with("id_ed25519")
            || lower.contains("secret")
            || lower.contains("credential")
            || lower.contains("oauth")
        {
            return true;
        }
    }
    if let Some(ext) = rel_path.extension().and_then(|s| s.to_str()) {
        let lower_ext = ext.to_ascii_lowercase();
        if DEFAULT_EXCLUDED_EXTS.iter().any(|e| *e == lower_ext) {
            return true;
        }
    }
    let rel_str = rel_path.to_string_lossy();
    for pat in extra_exclusions {
        let trimmed = pat.trim();
        if !trimmed.is_empty() && rel_str.contains(trimmed) {
            return true;
        }
    }
    false
}

/// Strips ASCII control characters (except `\n` and `\t`) and neutralizes XML-like memory boundary tags.
pub fn sanitize_untrusted_text(input: &str) -> String {
    let filtered: String = input
        .chars()
        .filter(|&c| c == '\n' || c == '\t' || !c.is_control())
        .collect();
    filtered
        .replace("<untrusted_memory", "&lt;untrusted_memory")
        .replace("</untrusted_memory", "&lt;/untrusted_memory")
}

/// Redacts embedded userinfo (`user:pass@` or `token@`) from Git remote URLs.
pub fn redact_url_credentials(url: &str) -> String {
    if let Some(scheme_idx) = url.find("://") {
        let after_scheme = scheme_idx + 3;
        let rest = &url[after_scheme..];
        let end_auth = rest.find('/').unwrap_or(rest.len());
        let authority = &rest[..end_auth];
        if let Some(at_idx) = authority.rfind('@') {
            let host_and_path = &rest[at_idx + 1..];
            return format!("{}://[REDACTED]@{}", &url[..scheme_idx], host_and_path);
        }
    }
    url.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal() {
        assert!(validate_rel_path("../etc/passwd").is_err());
        assert!(validate_rel_path("a/../../b.md").is_err());
        assert!(validate_rel_path("/abs/path.md").is_err());
        assert!(validate_rel_path("a\0b.md").is_err());
        assert!(validate_rel_path("Brain/Memory/Active-Tasks.md").is_ok());
    }

    #[test]
    fn excludes_sensitive_files() {
        assert!(is_excluded_path(Path::new(".env"), &[]));
        assert!(is_excluded_path(Path::new("sub/.env.local"), &[]));
        assert!(is_excluded_path(Path::new("keys/server.pem"), &[]));
        assert!(is_excluded_path(Path::new("auth.json"), &[]));
        assert!(is_excluded_path(Path::new(".obsidian/app.json"), &[]));
        assert!(!is_excluded_path(
            Path::new("Brain/Memory/Active-Tasks.md"),
            &[]
        ));
    }

    #[test]
    fn redacts_git_credentials() {
        assert_eq!(
            redact_url_credentials("https://user:ghp_secret123@github.com/org/repo.git"),
            "https://[REDACTED]@github.com/org/repo.git"
        );
        assert_eq!(
            redact_url_credentials("https://github.com/org/repo.git"),
            "https://github.com/org/repo.git"
        );
    }
}

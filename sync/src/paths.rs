//! Canonical cross-platform path algebra shared conceptually with
//! `src/lib/sync/paths.ts`.
//!
//! Guarantees:
//! - Always converts `\` to `/` BEFORE trimming slashes.
//! - Rejects empty paths, absolute paths, Windows drive letters (`C:`),
//!   UNC prefixes, `..`, `.`, trailing dots/spaces, control characters,
//!   forbidden Windows characters (`<>:"|?*`), and DOS reserved names
//!   (`CON`, `PRN`, `AUX`, `NUL`, `COM1`-`COM9`, `LPT1`-`LPT9`).
//! - Strips Windows verbatim `\\?\` prefixes consistently so `Path::starts_with`
//!   and string comparisons match across canonicalized and plain paths.

use std::fmt;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{SyncError, SyncResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShareScopeKind {
    Vault,
    Folder,
    File,
}

/// Normalize path separators (`\` -> `/`) first, then trim leading/trailing `/`.
/// Matches `src/lib/sync/paths.ts::cleanRel` verbatim.
pub fn clean_rel(path: &str) -> String {
    path.replace('\\', "/").trim_matches('/').to_string()
}

/// Strip Windows verbatim extended-length prefixes (`\\?\`, `\\?\UNC\`) for
/// consistent comparisons and UI display. No-op on Unix/Android/iOS.
pub fn normalize_fs_path(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = raw.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path.to_path_buf()
}

/// Convert a filesystem path to a slash-normalized string without `\\?\`.
pub fn normalize_fs_path_str(path: &Path) -> String {
    normalize_fs_path(path).to_string_lossy().replace('\\', "/")
}

/// Returns `true` if a single path segment matches a reserved Windows DOS device
/// name (case-insensitive, with or without an extension, e.g. `CON`, `nul.txt`).
pub fn is_reserved_windows_name(segment: &str) -> bool {
    let stem = segment.split('.').next().unwrap_or(segment);
    let upper = stem.to_ascii_uppercase();
    if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    let bytes = upper.as_bytes();
    if bytes.len() == 4
        && (upper.starts_with("COM") || upper.starts_with("LPT"))
        && matches!(bytes[3], b'1'..=b'9')
    {
        return true;
    }
    false
}

/// Validate a single file/folder/id segment for cross-platform safety.
pub fn validate_segment(raw: &str) -> SyncResult<()> {
    if raw.is_empty() {
        return Err(SyncError::InvalidPath("empty path segment".to_string()));
    }
    if raw == "." || raw == ".." {
        return Err(SyncError::InvalidPath(format!("dot segment rejected: {raw}")));
    }
    if raw.ends_with('.') || raw.ends_with(' ') {
        return Err(SyncError::InvalidPath(format!(
            "trailing dot or space rejected: {raw}"
        )));
    }
    if raw.contains('/') || raw.contains('\\') || raw.contains('\0') {
        return Err(SyncError::InvalidPath(format!(
            "separator or NUL in segment: {raw}"
        )));
    }
    if raw
        .chars()
        .any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
    {
        return Err(SyncError::InvalidPath(format!(
            "forbidden character in segment: {raw}"
        )));
    }
    if is_reserved_windows_name(raw) {
        return Err(SyncError::InvalidPath(format!(
            "reserved Windows filename: {raw}"
        )));
    }
    Ok(())
}

/// A validated, slash-normalized, vault/share-relative path.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RelPath(String);

impl RelPath {
    pub fn parse(raw: &str) -> SyncResult<Self> {
        if raw.contains('\0') {
            return Err(SyncError::InvalidPath("NUL byte in path".to_string()));
        }
        let replaced = raw.replace('\\', "/");
        if replaced.starts_with('/') || replaced.starts_with("//") {
            return Err(SyncError::InvalidPath(format!(
                "absolute path rejected: {raw}"
            )));
        }
        // Reject Windows drive prefix like "C:/..." or "C:foo" before cleaning.
        let bytes = replaced.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return Err(SyncError::InvalidPath(format!(
                "drive-letter path rejected: {raw}"
            )));
        }
        for comp in Path::new(&replaced).components() {
            match comp {
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err(SyncError::InvalidPath(format!(
                        "unsafe path component in: {raw}"
                    )));
                }
                _ => {}
            }
        }
        let cleaned = replaced.trim_matches('/').to_string();
        if cleaned.is_empty() {
            return Err(SyncError::InvalidPath("empty relative path".to_string()));
        }
        let mut normalized_parts = Vec::new();
        for seg in cleaned.split('/') {
            if seg.is_empty() {
                continue;
            }
            validate_segment(seg)?;
            normalized_parts.push(seg);
        }
        if normalized_parts.is_empty() {
            return Err(SyncError::InvalidPath("empty relative path".to_string()));
        }
        Ok(Self(normalized_parts.join("/")))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Lowercase ASCII/Unicode fold key for detecting Windows/macOS collisions.
    pub fn case_fold_key(&self) -> String {
        self.0.to_lowercase()
    }

    /// Join onto a root directory using native separators (safe against `\\?\` mixed `/` bugs).
    pub fn join_onto(&self, root: &Path) -> PathBuf {
        let mut out = normalize_fs_path(root);
        for seg in self.0.split('/') {
            out.push(seg);
        }
        out
    }
}

impl fmt::Display for RelPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for RelPath {
    type Error = SyncError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        RelPath::parse(&value)
    }
}

impl From<RelPath> for String {
    fn from(p: RelPath) -> Self {
        p.0
    }
}

/// Safe cross-platform rename plan for remote/local renames.
///
/// Prevents the catastrophic Windows bug where renaming `foo.md` -> `Foo.md`
/// makes both `old_abs.exists()` and `new_abs.exists()` return `true`, which
/// previously caused `remove_file(&old_abs)` to destroy the file!
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RenamePlan {
    Noop,
    Direct,
    TwoStepCaseRename { temp_name: String },
    DestinationConflict,
}

pub fn plan_rename(
    old_rel: &str,
    new_rel: &str,
    old_exists: bool,
    new_exists: bool,
    case_insensitive_fs: bool,
    temp_token: &str,
) -> RenamePlan {
    let old_c = clean_rel(old_rel);
    let new_c = clean_rel(new_rel);
    if !old_exists || old_c == new_c {
        return RenamePlan::Noop;
    }
    if old_c.eq_ignore_ascii_case(&new_c) {
        return RenamePlan::TwoStepCaseRename {
            temp_name: format!(".rn-case-{temp_token}"),
        };
    }
    if new_exists {
        return if case_insensitive_fs && old_c.to_lowercase() == new_c.to_lowercase() {
            RenamePlan::TwoStepCaseRename {
                temp_name: format!(".rn-case-{temp_token}"),
            }
        } else {
            RenamePlan::DestinationConflict
        };
    }
    RenamePlan::Direct
}

pub fn local_root_for_share(
    scope: ShareScopeKind,
    target_path: &str,
    local_root: &str,
    owner_node_id: &str,
    local_node_id: &str,
) -> String {
    if owner_node_id == local_node_id {
        match scope {
            ShareScopeKind::Folder => clean_rel(target_path),
            ShareScopeKind::Vault | ShareScopeKind::File => String::new(),
        }
    } else {
        clean_rel(local_root)
    }
}

pub fn effective_vault_scope_path(
    scope: ShareScopeKind,
    target_path: &str,
    local_root: &str,
    owner_node_id: &str,
    local_node_id: &str,
) -> String {
    let root = local_root_for_share(scope, target_path, local_root, owner_node_id, local_node_id);
    if scope == ShareScopeKind::File {
        let target = clean_rel(target_path);
        if root.is_empty() {
            target
        } else if target.is_empty() {
            root
        } else {
            format!("{root}/{target}")
        }
    } else {
        root
    }
}

pub fn vault_rel_to_share_rel(
    scope: ShareScopeKind,
    target_path: &str,
    local_root: &str,
    owner_node_id: &str,
    local_node_id: &str,
    vault_rel: &str,
) -> Option<String> {
    let clean = clean_rel(vault_rel);
    if clean.is_empty() {
        return None;
    }
    let root = local_root_for_share(scope, target_path, local_root, owner_node_id, local_node_id);
    let rel_in_root = if root.is_empty() {
        clean
    } else if clean == root {
        return None;
    } else if let Some(rest) = clean.strip_prefix(&format!("{root}/")) {
        rest.to_string()
    } else {
        return None;
    };
    if scope == ShareScopeKind::File {
        let target = clean_rel(target_path);
        if rel_in_root != target {
            return None;
        }
    }
    Some(rel_in_root)
}

pub fn share_rel_to_vault_rel(
    scope: ShareScopeKind,
    target_path: &str,
    local_root: &str,
    owner_node_id: &str,
    local_node_id: &str,
    share_rel: &str,
) -> String {
    let root = local_root_for_share(scope, target_path, local_root, owner_node_id, local_node_id);
    let clean = clean_rel(share_rel);
    if root.is_empty() {
        clean
    } else if clean.is_empty() {
        root
    } else {
        format!("{root}/{clean}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_rel_replaces_backslashes_before_trimming() {
        assert_eq!(clean_rel(r"\foo\bar\"), "foo/bar");
        assert_eq!(clean_rel(r"///foo\bar\\\"), "foo/bar");
        assert_eq!(clean_rel("note.md"), "note.md");
    }

    #[test]
    fn rel_path_rejects_traversal_drives_and_windows_reserved_names() {
        assert!(RelPath::parse("../secret.md").is_err());
        assert!(RelPath::parse("a/../../b.md").is_err());
        assert!(RelPath::parse("C:/Windows/win.ini").is_err());
        assert!(RelPath::parse(r"C:\foo\bar").is_err());
        assert!(RelPath::parse("/etc/passwd").is_err());
        assert!(RelPath::parse("CON").is_err());
        assert!(RelPath::parse("dir/nul.txt").is_err());
        assert!(RelPath::parse("dir/COM1.md").is_err());
        assert!(RelPath::parse("dir/trailing.").is_err());
        assert!(RelPath::parse("dir/trailing ").is_err());
        assert!(RelPath::parse("dir/bad:name.md").is_err());
        assert!(RelPath::parse(".").is_err());
        assert!(RelPath::parse("").is_err());
        assert_eq!(RelPath::parse(r"Notes\Daily\2026-12-25.md").unwrap().as_str(), "Notes/Daily/2026-12-25.md");
    }

    #[test]
    fn normalize_fs_path_strips_verbatim_prefix() {
        let p = Path::new(r"\\?\C:\Users\dev\Vault");
        assert_eq!(normalize_fs_path(p), PathBuf::from(r"C:\Users\dev\Vault"));
        let unc = Path::new(r"\\?\UNC\server\share\Vault");
        assert_eq!(normalize_fs_path(unc), PathBuf::from(r"\\server\share\Vault"));
    }

    #[test]
    fn case_only_rename_never_plans_delete_or_conflict() {
        assert_eq!(
            plan_rename("foo.md", "Foo.md", true, true, true, "t1"),
            RenamePlan::TwoStepCaseRename {
                temp_name: ".rn-case-t1".to_string()
            }
        );
        assert_eq!(
            plan_rename("foo.md", "bar.md", true, true, true, "t1"),
            RenamePlan::DestinationConflict
        );
        assert_eq!(
            plan_rename("foo.md", "bar.md", true, false, true, "t1"),
            RenamePlan::Direct
        );
    }
}

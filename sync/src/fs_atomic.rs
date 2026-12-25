//! Atomic cross-platform file I/O, Windows sharing-violation retry, UTF-8 safe
//! log truncation, and `(size, mtime_ns, blake3)` stat caching.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::{SyncError, SyncResult};

/// Atomically write `bytes` to `path` using a unique sibling temp file,
/// `sync_all()`, and rename with bounded retries for transient Windows
/// antivirus / indexer sharing violations (`ERROR_SHARING_VIOLATION` / `AccessDenied`).
pub fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> SyncResult<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;

    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file");
    let tmp_path = parent.join(format!(".{file_name}.rn-tmp-{}", Uuid::now_v7()));

    {
        let mut f = File::create(&tmp_path)?;
        if let Err(e) = f.write_all(bytes).and_then(|()| f.sync_all()) {
            let _ = fs::remove_file(&tmp_path);
            return Err(e.into());
        }
    }

    let mut last_err = None;
    let backoffs = [5u64, 15, 40, 80, 150];
    for attempt in 0..=backoffs.len() {
        match fs::rename(&tmp_path, path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                if attempt < backoffs.len() {
                    thread::sleep(Duration::from_millis(backoffs[attempt]));
                }
            }
        }
    }

    let _ = fs::remove_file(&tmp_path);
    Err(SyncError::Io(format!(
        "atomic rename failed for {}: {}",
        path.display(),
        last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "unknown error".to_string())
    )))
}

/// UTF-8 safe tail slice starting on a valid character boundary (and preferring
/// the next newline). Fixes the `append_sync_log` mid-codepoint panic in v1.
pub fn utf8_safe_log_tail(existing: &str, keep_bytes: usize) -> &str {
    if existing.len() <= keep_bytes {
        return existing;
    }
    let mut start = existing.len() - keep_bytes;
    while start < existing.len() && !existing.is_char_boundary(start) {
        start += 1;
    }
    existing[start..]
        .find('\n')
        .map(|idx| &existing[start + idx + 1..])
        .unwrap_or(&existing[start..])
}

/// Streaming BLAKE3 hash without buffering the whole file in RAM.
pub fn blake3_hash_file(path: &Path) -> SyncResult<String> {
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedFileHash {
    pub size: u64,
    pub mtime_ns: u128,
    pub blake3: String,
}

/// Avoids re-reading and hashing unchanged large binaries every reconcile cycle.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct FileHashCache {
    entries: HashMap<String, CachedFileHash>,
}

impl FileHashCache {
    pub fn hash_or_cached(&mut self, key: &str, path: &Path) -> SyncResult<String> {
        let meta = fs::metadata(path)?;
        let size = meta.len();
        let mtime_ns = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        if let Some(hit) = self.entries.get(key) {
            if hit.size == size && hit.mtime_ns == mtime_ns && mtime_ns != 0 {
                return Ok(hit.blake3.clone());
            }
        }
        let digest = blake3_hash_file(path)?;
        self.entries.insert(
            key.to_string(),
            CachedFileHash {
                size,
                mtime_ns,
                blake3: digest.clone(),
            },
        );
        Ok(digest)
    }

    pub fn remove(&mut self, key: &str) {
        self.entries.remove(key);
    }

    pub fn retain_keys<F: FnMut(&str) -> bool>(&mut self, mut keep: F) {
        self.entries.retain(|k, _| keep(k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_safe_log_tail_handles_multibyte_chars() {
        let sample = "alpha\n🚀✨🔥\nbeta\ngamma\n";
        for k in 0..=sample.len() {
            let tail = utf8_safe_log_tail(sample, k);
            assert!(sample.ends_with(tail));
        }
    }

    #[test]
    fn atomic_write_and_hash_cache_work() {
        let dir = std::env::temp_dir().join(format!("rn-fs-atomic-{}", Uuid::now_v7()));
        let file = dir.join("note.md");
        write_bytes_atomic(&file, b"hello world").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), "hello world");

        let mut cache = FileHashCache::default();
        let h1 = cache.hash_or_cached("note.md", &file).unwrap();
        let h2 = cache.hash_or_cached("note.md", &file).unwrap();
        assert_eq!(h1, h2);
        let _ = fs::remove_dir_all(&dir);
    }
}

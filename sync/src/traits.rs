//! Hexagonal trait boundaries separating the sync core from Tauri, `iroh`,
//! OS filesystems (POSIX/Win32/Android SAF), SQLite databases, and UI events.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::SyncResult;
use crate::paths::RelPath;

/// Injectable clock for deterministic tests (clock skew, backoff, scheduling).
pub trait Clock: Send + Sync {
    fn now_ms(&self) -> u64;
    fn now_secs(&self) -> u64 {
        self.now_ms() / 1000
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

/// Abstract vault filesystem so sync logic works on desktop Win32/POSIX,
/// Android SAF (`content://`), and in-memory test harnesses.
pub trait VaultFs: Send + Sync {
    fn read_bytes(&self, rel: &RelPath) -> SyncResult<Vec<u8>>;
    fn write_bytes_atomic(&self, rel: &RelPath, bytes: &[u8]) -> SyncResult<()>;
    fn remove_file(&self, rel: &RelPath) -> SyncResult<()>;
    fn remove_dir_all(&self, rel: &RelPath) -> SyncResult<()>;
    fn rename(&self, old_rel: &RelPath, new_rel: &RelPath, is_dir: bool) -> SyncResult<()>;
    fn exists(&self, rel: &RelPath) -> bool;
    fn list_files(&self) -> SyncResult<Vec<RelPath>>;
}

/// Database sync adapter keeping `riddlenote-sync` free of `rusqlite` internals.
/// Implementations must enforce per-device `node_id` on open and advance
/// `_rn_members` via `record_peer_ack` so GC never drops offline deletes.
pub trait DbSyncAdapter: Send + Sync {
    fn export_ops_since(&self, db_rel: &RelPath, peer_frontier: &BTreeMap<String, i64>) -> SyncResult<Vec<u8>>;
    fn apply_remote_ops(&self, db_rel: &RelPath, ops_payload: &[u8]) -> SyncResult<usize>;
    fn record_peer_ack(&self, db_rel: &RelPath, peer_node_id: &str, frontier: &BTreeMap<String, i64>) -> SyncResult<()>;
    fn maybe_gc(&self, db_rel: &RelPath, online_only: bool) -> SyncResult<usize>;
}

/// Outbound transport abstraction (`IrohTransport` in production,
/// `InMemoryTransport` in deterministic multi-peer tests).
pub trait Transport: Send + Sync {
    fn local_node_id(&self) -> &str;
    fn send_ephemeral(&self, peer_node_id: &str, payload: &[u8]) -> SyncResult<()>;
    fn send_reliable(&self, peer_node_id: &str, payload: &[u8]) -> SyncResult<()>;
}

/// UI / host event sink (Tauri `Emitter` in production, `TestEventSink` in tests).
pub trait EventSink: Send + Sync {
    fn emit(&self, event_name: &str, payload: serde_json::Value);
}

/// Describes how a file extension maps to CRDT vs blob synchronization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocSchema {
    Text { normalize_crlf: bool },
    Json { candidate_roots: Vec<String> },
    Database,
    BinaryBlob,
}

impl DocSchema {
    pub fn for_rel_path(rel: &str) -> Self {
        let ext = std::path::Path::new(rel)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match ext.as_str() {
            "md" | "markdown" | "typ" => DocSchema::Text {
                normalize_crlf: true,
            },
            "excalidraw" => DocSchema::Json {
                candidate_roots: vec!["root".to_string(), "excalidraw-elements".to_string()],
            },
            "json" => DocSchema::Json {
                candidate_roots: vec!["root".to_string()],
            },
            "rdb" => DocSchema::Database,
            _ => DocSchema::BinaryBlob,
        }
    }
}

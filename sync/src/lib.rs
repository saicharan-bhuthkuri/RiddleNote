//! `riddlenote-sync` — Platform-agnostic synchronization core for RiddleNote.
//!
//! This crate intentionally has zero Tauri, WebView, or UI dependencies so
//! path validation, conflict resolution, CRDT semantics, auth rules, atomic
//! storage, and scheduling can be verified in headless multi-peer tests.

pub mod auth;
pub mod crdt;
pub mod doc_registry;
pub mod error;
pub mod fs_atomic;
pub mod json_crdt;
pub mod paths;
pub mod protocol;
pub mod scheduler;
pub mod tombstones;
pub mod traits;

#[cfg(test)]
pub mod test_support;

pub use error::{SyncError, SyncResult};
pub use paths::{
    RelPath, RenamePlan, ShareScopeKind, clean_rel, effective_vault_scope_path,
    is_reserved_windows_name, local_root_for_share, normalize_fs_path, plan_rename,
    share_rel_to_vault_rel, vault_rel_to_share_rel,
};
pub use protocol::{next_op_id, KeyV2};
pub use scheduler::{PeerBackoff, SchedulerConfig, SchedulerState};
pub use traits::{Clock, DbSyncAdapter, DocSchema, EventSink, SystemClock, Transport, VaultFs};

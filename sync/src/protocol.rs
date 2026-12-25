//! Exact-key `v2/` protocol schema and globally unique operation IDs.
//!
//! Fixes two critical v1 bugs:
//! 1. `next_op_id` previously used a process-local counter resetting to 1 on
//!    every launch + 1-second timestamp -> collisions across peers & restarts.
//!    Now uses UUIDv7 (`uuid::Uuid::now_v7()`), which is globally unique and
//!    time-ordered.
//! 2. `iroh-docs` `doc.del(author, key)` deletes by **prefix**, not exact key.
//!    Deleting `crdt/note` wiped `crdt/note.md` and `crdt/notes/a.md`; deleting
//!    `del/del-123-1` wiped `del/del-123-10`. Every `v2/` key hashes the
//!    canonical path (fixed 64-char hex) and terminates variable IDs with `/`.

use uuid::Uuid;

use crate::paths::RelPath;

pub const SYNC_ALPN_V2: &[u8] = b"riddlenote/sync/2";
pub const SYNC_ALPN_V1: &[u8] = b"riddlenote/sync/1";

pub fn next_op_id(prefix: &str) -> String {
    let id = Uuid::now_v7();
    let clean = prefix.trim().trim_end_matches('-');
    if clean.is_empty() {
        id.to_string()
    } else {
        format!("{clean}-{id}")
    }
}

pub fn path_digest_hex(rel: &RelPath) -> String {
    blake3::hash(rel.as_str().as_bytes()).to_hex().to_string()
}

/// Exact-key builders for `iroh-docs` v2 namespaces.
/// Every generated key is prefix-disjoint from every other key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyV2 {
    MembersManifest,
    MemberAdd { node_id: String },
    AuthorClaim { node_id: String },
    Crdt { rel: RelPath },
    Blob { rel: RelPath },
    Dir { rel: RelPath },
    DeleteOp { op_id: String },
    DeleteAck { op_id: String, peer_node_id: String },
    RenameOp { op_id: String },
    DbOpsChunk { db_id: String, origin: String, from_seq: i64, to_seq: i64 },
}

impl KeyV2 {
    pub fn encode(&self) -> String {
        match self {
            KeyV2::MembersManifest => "v2/meta/members/".to_string(),
            KeyV2::MemberAdd { node_id } => format!("v2/meta/member-add/{node_id}/"),
            KeyV2::AuthorClaim { node_id } => format!("v2/meta/author/{node_id}/"),
            KeyV2::Crdt { rel } => format!("v2/crdt/{}/", path_digest_hex(rel)),
            KeyV2::Blob { rel } => format!("v2/blob/{}/", path_digest_hex(rel)),
            KeyV2::Dir { rel } => format!("v2/dir/{}/", path_digest_hex(rel)),
            KeyV2::DeleteOp { op_id } => format!("v2/del/{op_id}/"),
            KeyV2::DeleteAck { op_id, peer_node_id } => {
                format!("v2/del-ack/{op_id}/{peer_node_id}/")
            }
            KeyV2::RenameOp { op_id } => format!("v2/ren/{op_id}/"),
            KeyV2::DbOpsChunk {
                db_id,
                origin,
                from_seq,
                to_seq,
            } => format!("v2/dbops/{db_id}/{origin}/{from_seq:020}-{to_seq:020}/"),
        }
    }
}

/// Safe prefix boundary check for v1 legacy keys when deleting entries.
/// Only returns `true` when `candidate_key` is an exact match for `target_key`.
pub fn is_exact_key_match(candidate_key: &[u8], target_key: &[u8]) -> bool {
    candidate_key == target_key
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn op_ids_are_unique_and_prefixed() {
        let a = next_op_id("del");
        let b = next_op_id("del");
        assert!(a.starts_with("del-"));
        assert_ne!(a, b);
    }

    #[test]
    fn v2_keys_are_prefix_disjoint() {
        let k1 = KeyV2::Crdt {
            rel: RelPath::parse("note").unwrap(),
        }
        .encode();
        let k2 = KeyV2::Crdt {
            rel: RelPath::parse("note.md").unwrap(),
        }
        .encode();
        assert!(!k2.starts_with(&k1) && !k1.starts_with(&k2));

        let d1 = KeyV2::DeleteOp {
            op_id: "del-123-1".to_string(),
        }
        .encode();
        let d2 = KeyV2::DeleteOp {
            op_id: "del-123-10".to_string(),
        }
        .encode();
        assert!(!d2.starts_with(&d1) && !d1.starts_with(&d2));

        let c1 = KeyV2::DbOpsChunk {
            db_id: "db1".to_string(),
            origin: "nodeA".to_string(),
            from_seq: 1,
            to_seq: 50,
        }
        .encode();
        let c2 = KeyV2::DbOpsChunk {
            db_id: "db1".to_string(),
            origin: "nodeA".to_string(),
            from_seq: 1,
            to_seq: 500,
        }
        .encode();
        assert!(!c2.starts_with(&c1) && !c1.starts_with(&c2));
    }
}

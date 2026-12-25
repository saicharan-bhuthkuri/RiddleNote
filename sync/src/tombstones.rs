//! Strict `op_id`-matched delete tombstone lifecycle.
//!
//! Fixes the v1 bug where a late ack for `op-1` could match a newly created
//! tombstone `op-2` at the same `rel_path`, prematurely marking `op-2` acked.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

pub fn path_matches_delete(rel_path: &str, del_path: &str, is_dir: bool) -> bool {
    rel_path == del_path || (is_dir && rel_path.starts_with(&format!("{del_path}/")))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TombstoneStatus {
    Pending,
    Acked,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteTombstone {
    pub op_id: String,
    pub share_id: String,
    pub rel_path: String,
    pub is_dir: bool,
    pub created_at: u64,
    pub pending_peers: Vec<String>,
    pub accepted_peers: Vec<String>,
    pub rejected_peers: Vec<String>,
    pub status: TombstoneStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteAck {
    pub op_id: String,
    pub share_id: String,
    pub rel_path: String,
    pub peer_node_id: String,
    pub accepted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AckOutcome {
    AllAccepted,
    MarkedRejected,
    Updated,
    Ignored,
}

/// Strictly match by `op_id` when present; only fall back to `rel_path` when
/// BOTH the incoming ack and the stored tombstone are legacy entries with empty
/// `op_id`.
pub fn matches_tombstone_for_ack(t: &DeleteTombstone, ack: &DeleteAck) -> bool {
    if t.share_id != ack.share_id {
        return false;
    }
    if !ack.op_id.is_empty() || !t.op_id.is_empty() {
        !ack.op_id.is_empty() && t.op_id == ack.op_id
    } else {
        t.rel_path == ack.rel_path
    }
}

pub fn apply_ack(tombstones: &mut [DeleteTombstone], ack: &DeleteAck) -> AckOutcome {
    let Some(t) = tombstones
        .iter_mut()
        .find(|t| matches_tombstone_for_ack(t, ack))
    else {
        return AckOutcome::Ignored;
    };
    let mut changed = false;
    if let Some(pos) = t.pending_peers.iter().position(|p| p == &ack.peer_node_id) {
        t.pending_peers.remove(pos);
        changed = true;
    }
    if ack.accepted {
        if !t.accepted_peers.contains(&ack.peer_node_id) {
            t.accepted_peers.push(ack.peer_node_id.clone());
            changed = true;
        }
        t.rejected_peers.retain(|p| p != &ack.peer_node_id);
        if t.pending_peers.is_empty() && t.rejected_peers.is_empty() {
            t.status = TombstoneStatus::Acked;
            AckOutcome::AllAccepted
        } else if changed {
            AckOutcome::Updated
        } else {
            AckOutcome::Ignored
        }
    } else {
        if !t.rejected_peers.contains(&ack.peer_node_id) {
            t.rejected_peers.push(ack.peer_node_id.clone());
            changed = true;
        }
        t.accepted_peers.retain(|p| p != &ack.peer_node_id);
        if t.status != TombstoneStatus::Rejected {
            t.status = TombstoneStatus::Rejected;
            changed = true;
        }
        if changed {
            AckOutcome::MarkedRejected
        } else {
            AckOutcome::Ignored
        }
    }
}

pub fn gc_acked_when_clean(
    tombstones: &mut Vec<DeleteTombstone>,
    share_id: &str,
    existing_rels: &HashSet<String>,
) -> Vec<String> {
    let mut removed_op_ids = Vec::new();
    let mut idx = 0;
    while idx < tombstones.len() {
        let should_gc = {
            let t = &tombstones[idx];
            t.share_id == share_id
                && t.status == TombstoneStatus::Acked
                && !existing_rels
                    .iter()
                    .any(|rel| path_matches_delete(rel, &t.rel_path, t.is_dir))
        };
        if should_gc {
            removed_op_ids.push(tombstones.remove(idx).op_id);
        } else {
            idx += 1;
        }
    }
    removed_op_ids
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_ack_for_old_op_cannot_close_new_delete_at_same_path() {
        let mut tombstones = vec![DeleteTombstone {
            op_id: "del-new".to_string(),
            share_id: "s1".to_string(),
            rel_path: "note.md".to_string(),
            is_dir: false,
            created_at: 200,
            pending_peers: vec!["peer-b".to_string()],
            accepted_peers: Vec::new(),
            rejected_peers: Vec::new(),
            status: TombstoneStatus::Pending,
        }];
        let stale_ack = DeleteAck {
            op_id: "del-old".to_string(),
            share_id: "s1".to_string(),
            rel_path: "note.md".to_string(),
            peer_node_id: "peer-b".to_string(),
            accepted: true,
        };
        assert_eq!(apply_ack(&mut tombstones, &stale_ack), AckOutcome::Ignored);
        assert_eq!(tombstones[0].status, TombstoneStatus::Pending);
    }
}

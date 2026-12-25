//! `yrs` text CRDT helpers with:
//! - CRLF -> LF normalization so Windows and Unix/mobile peers never produce
//!   full-file diffs on line-ending mismatches.
//! - Checked update decoding (`apply_updates_checked`) so corrupt blobs are
//!   reported instead of silently swallowed and permanently marked applied.

use yrs::updates::decoder::Decode;
use yrs::{Doc, GetString, ReadTxn, StateVector, Text, Transact, Update};

use crate::error::{SyncError, SyncResult};

pub fn normalize_line_endings(text: &str) -> String {
    if text.contains("\r\n") || text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.to_string()
    }
}

pub fn seed_client_id(share_id: &str, share_rel_path: &str) -> u64 {
    let hash = blake3::hash(format!("riddlenote-seed|{share_id}|{share_rel_path}").as_bytes());
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&hash.as_bytes()[..8]);
    let raw = u64::from_le_bytes(bytes) & ((1u64 << 53) - 1);
    if raw == 0 { 1 } else { raw }
}

pub fn device_client_id(node_id: &str, share_id: &str, share_rel_path: &str) -> u64 {
    let hash = blake3::hash(format!("riddlenote-dev|{node_id}|{share_id}|{share_rel_path}").as_bytes());
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&hash.as_bytes()[..8]);
    let raw = u64::from_le_bytes(bytes) & ((1u64 << 53) - 1);
    if raw <= 1 { 2 } else { raw }
}

pub fn new_device_doc(node_id: &str, share_id: &str, share_rel_path: &str) -> Doc {
    Doc::with_client_id(device_client_id(node_id, share_id, share_rel_path))
}

pub fn doc_text(doc: &Doc) -> String {
    let txt = doc.get_or_insert_text("content");
    let txn = doc.transact();
    txt.get_string(&txn)
}

pub fn doc_full_state(doc: &Doc) -> Vec<u8> {
    let txn = doc.transact();
    txn.encode_state_as_update_v1(&StateVector::default())
}

pub fn doc_diff_since(doc: &Doc, sv: &StateVector) -> Vec<u8> {
    let txn = doc.transact();
    txn.encode_state_as_update_v1(sv)
}

pub fn doc_is_empty_sv(doc: &Doc) -> bool {
    let txn = doc.transact();
    txn.state_vector().is_empty()
}

pub fn seed_doc_if_empty(doc: &Doc, share_id: &str, share_rel_path: &str, initial_text: &str) -> bool {
    let normalized = normalize_line_endings(initial_text);
    if normalized.is_empty() || !doc_is_empty_sv(doc) {
        return false;
    }
    let seed_doc = Doc::with_client_id(seed_client_id(share_id, share_rel_path));
    {
        let txt = seed_doc.get_or_insert_text("content");
        let mut txn = seed_doc.transact_mut();
        txt.insert(&mut txn, 0, &normalized);
    }
    let update = doc_full_state(&seed_doc);
    apply_updates_checked(doc, &[update])
        .map(|(changed, _, _)| changed)
        .unwrap_or(false)
}

/// Strictly decode and apply all `yrs` v1 updates. Returns an error if any
/// update fails to decode or apply, preventing callers from permanently marking
/// a corrupted blob hash as applied.
pub fn apply_updates_checked(doc: &Doc, updates: &[Vec<u8>]) -> SyncResult<(bool, Vec<u8>, String)> {
    let mut decoded = Vec::with_capacity(updates.len());
    for (idx, bytes) in updates.iter().enumerate() {
        let u = Update::decode_v1(bytes)
            .map_err(|e| SyncError::CorruptData(format!("update[{idx}] decode failed: {e}")))?;
        decoded.push(u);
    }
    let before_sv = {
        let txn = doc.transact();
        txn.state_vector()
    };
    let (had_deletes, had_inserts) = {
        let mut txn = doc.transact_mut();
        for (idx, u) in decoded.into_iter().enumerate() {
            txn.apply_update(u)
                .map_err(|e| SyncError::CorruptData(format!("update[{idx}] apply failed: {e}")))?;
        }
        (!txn.delete_set().is_empty(), !txn.insert_set().is_empty())
    };
    let txn = doc.transact();
    let after_sv = txn.state_vector();
    let changed = after_sv != before_sv || had_deletes || had_inserts;
    let delta = if changed {
        txn.encode_state_as_update_v1(&before_sv)
    } else {
        Vec::new()
    };
    let text = txn
        .get_text("content")
        .map(|t| t.get_string(&txn))
        .unwrap_or_default();
    Ok((changed, delta, text))
}

/// Apply a UTF-8 safe minimal diff onto `doc`, normalizing CRLF to LF first.
pub fn apply_text_diff(doc: &Doc, next_text: &str) -> bool {
    let normalized = normalize_line_endings(next_text);
    let cur = doc_text(doc);
    if cur == normalized {
        return false;
    }
    let (from, to, insert) = minimal_utf8_diff(&cur, &normalized);
    let txt = doc.get_or_insert_text("content");
    let mut txn = doc.transact_mut();
    if to > from {
        txt.remove_range(&mut txn, from as u32, (to - from) as u32);
    }
    if !insert.is_empty() {
        txt.insert(&mut txn, from as u32, insert);
    }
    true
}

fn minimal_utf8_diff<'a>(prev: &str, next: &'a str) -> (usize, usize, &'a str) {
    let p_bytes = prev.as_bytes();
    let n_bytes = next.as_bytes();
    let min_len = p_bytes.len().min(n_bytes.len());
    let mut prefix = 0usize;
    while prefix < min_len && p_bytes[prefix] == n_bytes[prefix] {
        prefix += 1;
    }
    while prefix > 0 && (!prev.is_char_boundary(prefix) || !next.is_char_boundary(prefix)) {
        prefix -= 1;
    }

    let mut suffix = 0usize;
    let max_suffix = min_len.saturating_sub(prefix);
    while suffix < max_suffix
        && p_bytes[p_bytes.len() - 1 - suffix] == n_bytes[n_bytes.len() - 1 - suffix]
    {
        suffix += 1;
    }
    while suffix > 0
        && (!prev.is_char_boundary(prev.len() - suffix)
            || !next.is_char_boundary(next.len() - suffix))
    {
        suffix -= 1;
    }

    let to = prev.len() - suffix;
    let insert = &next[prefix..(next.len() - suffix)];
    (prefix, to, insert)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crlf_and_lf_do_not_trigger_spurious_diffs() {
        let doc = new_device_doc("node-A", "s", "note.md");
        assert!(seed_doc_if_empty(&doc, "s", "note.md", "a\r\nb\r\nc"));
        assert!(!apply_text_diff(&doc, "a\nb\nc"));
        assert_eq!(doc_text(&doc), "a\nb\nc");
    }

    #[test]
    fn corrupt_update_returns_error_instead_of_silent_skip() {
        let doc = new_device_doc("node-A", "s", "note.md");
        let err = apply_updates_checked(&doc, &[vec![0xFF, 0xFE, 0xFD]]).unwrap_err();
        assert!(matches!(err, SyncError::CorruptData(_)));
    }
}

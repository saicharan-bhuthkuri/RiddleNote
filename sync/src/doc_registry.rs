//! Bounded in-memory CRDT document registry with LRU eviction for mobile RAM safety.

use std::collections::HashMap;

use crate::crdt::{apply_updates_checked, new_device_doc};
use crate::error::SyncResult;
use crate::tombstones::path_matches_delete;

pub type DocKey = (String, String, String);

struct DocEntry {
    doc: yrs::Doc,
    dirty: bool,
    remote_only: bool,
    last_disk_hash: Option<String>,
    last_flush_at: u64,
    last_access_tick: u64,
}

pub struct CrdtDocRegistry {
    entries: HashMap<DocKey, DocEntry>,
    max_cached_docs: usize,
    access_tick: u64,
}

impl Default for CrdtDocRegistry {
    fn default() -> Self {
        Self::new(64)
    }
}

impl CrdtDocRegistry {
    pub fn new(max_cached_docs: usize) -> Self {
        Self {
            entries: HashMap::new(),
            max_cached_docs: max_cached_docs.max(4),
            access_tick: 0,
        }
    }

    fn next_tick(&mut self) -> u64 {
        self.access_tick = self.access_tick.wrapping_add(1);
        self.access_tick
    }

    fn evict_if_over_capacity(&mut self) {
        while self.entries.len() > self.max_cached_docs {
            // Only evict clean entries so unsaved local edits are never dropped.
            let victim = self
                .entries
                .iter()
                .filter(|(_, e)| !e.dirty)
                .min_by_key(|(_, e)| e.last_access_tick)
                .map(|(k, _)| k.clone());
            let Some(key) = victim else {
                break;
            };
            self.entries.remove(&key);
        }
    }

    fn entry_mut(&mut self, key: &DocKey, local_node_id: &str) -> &mut DocEntry {
        let tick = self.next_tick();
        if !self.entries.contains_key(key) {
            self.evict_if_over_capacity();
            self.entries.insert(
                key.clone(),
                DocEntry {
                    doc: new_device_doc(local_node_id, &key.1, &key.2),
                    dirty: false,
                    remote_only: false,
                    last_disk_hash: None,
                    last_flush_at: 0,
                    last_access_tick: tick,
                },
            );
        }
        let entry = self.entries.get_mut(key).expect("just inserted or present");
        entry.last_access_tick = tick;
        entry
    }

    pub fn open_or_create(&mut self, key: &DocKey, local_node_id: &str) -> yrs::Doc {
        self.entry_mut(key, local_node_id).doc.clone()
    }

    pub fn get(&mut self, key: &DocKey) -> Option<yrs::Doc> {
        let tick = self.next_tick();
        let entry = self.entries.get_mut(key)?;
        entry.last_access_tick = tick;
        Some(entry.doc.clone())
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn is_dirty(&self, key: &DocKey) -> bool {
        self.entries.get(key).map(|e| e.dirty).unwrap_or(false)
    }

    pub fn is_remote_only(&self, key: &DocKey) -> bool {
        self.entries.get(key).map(|e| e.remote_only).unwrap_or(false)
    }

    pub fn apply_local_updates(
        &mut self,
        key: &DocKey,
        local_node_id: &str,
        updates: &[Vec<u8>],
    ) -> SyncResult<(bool, Vec<u8>, String)> {
        let entry = self.entry_mut(key, local_node_id);
        let res = apply_updates_checked(&entry.doc, updates)?;
        if res.0 {
            entry.dirty = true;
            entry.remote_only = false;
        }
        Ok(res)
    }

    pub fn apply_remote_updates(
        &mut self,
        key: &DocKey,
        local_node_id: &str,
        updates: &[Vec<u8>],
    ) -> SyncResult<(bool, Vec<u8>, String)> {
        let is_new = !self.entries.contains_key(key);
        let entry = self.entry_mut(key, local_node_id);
        let res = apply_updates_checked(&entry.doc, updates)?;
        if is_new && res.0 {
            entry.remote_only = true;
        }
        Ok(res)
    }

    pub fn ack_disk_hash(&mut self, key: &DocKey, local_node_id: &str, hash: String) {
        self.entry_mut(key, local_node_id).last_disk_hash = Some(hash);
    }

    pub fn last_disk_hash(&self, key: &DocKey) -> Option<String> {
        self.entries.get(key).and_then(|e| e.last_disk_hash.clone())
    }

    pub fn claim_due_flushes<F>(&mut self, now: u64, interval_for: F) -> Vec<(DocKey, yrs::Doc)>
    where
        F: Fn(&DocKey) -> u64,
    {
        let mut ready = Vec::new();
        for (key, entry) in self.entries.iter_mut() {
            if !entry.dirty {
                continue;
            }
            if now.saturating_sub(entry.last_flush_at) < interval_for(key) {
                continue;
            }
            entry.dirty = false;
            entry.last_flush_at = now;
            ready.push((key.clone(), entry.doc.clone()));
        }
        ready
    }

    pub fn forget_share(&mut self, vault_path: &str, share_id: &str) {
        self.entries
            .retain(|k, _| !(k.0 == vault_path && k.1 == share_id));
    }

    pub fn forget_vault(&mut self, vault_path: &str) {
        self.entries.retain(|k, _| k.0 != vault_path);
    }

    pub fn forget_paths(&mut self, vault_path: &str, share_id: &str, rel_path: &str, is_dir: bool) {
        self.entries.retain(|k, _| {
            !(k.0 == vault_path && k.1 == share_id && path_matches_delete(&k.2, rel_path, is_dir))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evicts_oldest_clean_doc_and_preserves_dirty_docs() {
        let mut reg = CrdtDocRegistry::new(4);
        let k_dirty = ("v".into(), "s".into(), "dirty.md".into());
        let doc = reg.open_or_create(&k_dirty, "me");
        crate::crdt::apply_text_diff(&doc, "unsaved");
        reg.entry_mut(&k_dirty, "me").dirty = true;

        for i in 0..6 {
            let k = ("v".into(), "s".into(), format!("clean-{i}.md"));
            let _ = reg.open_or_create(&k, "me");
        }
        assert!(reg.entries.contains_key(&k_dirty));
        assert!(reg.len() <= 5);
    }
}

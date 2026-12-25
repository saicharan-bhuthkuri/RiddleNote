use std::collections::BTreeMap;
use std::sync::Mutex;

use crate::error::{SyncError, SyncResult};
use crate::paths::RelPath;
use crate::traits::{EventSink, VaultFs};

#[derive(Default)]
pub struct MemoryVaultFs {
    files: Mutex<BTreeMap<String, Vec<u8>>>,
}

impl VaultFs for MemoryVaultFs {
    fn read_bytes(&self, rel: &RelPath) -> SyncResult<Vec<u8>> {
        self.files
            .lock()
            .map_err(|_| SyncError::Io("mutex poisoned".into()))?
            .get(rel.as_str())
            .cloned()
            .ok_or_else(|| SyncError::NotFound(rel.to_string()))
    }

    fn write_bytes_atomic(&self, rel: &RelPath, bytes: &[u8]) -> SyncResult<()> {
        self.files
            .lock()
            .map_err(|_| SyncError::Io("mutex poisoned".into()))?
            .insert(rel.to_string(), bytes.to_vec());
        Ok(())
    }

    fn remove_file(&self, rel: &RelPath) -> SyncResult<()> {
        self.files
            .lock()
            .map_err(|_| SyncError::Io("mutex poisoned".into()))?
            .remove(rel.as_str());
        Ok(())
    }

    fn remove_dir_all(&self, rel: &RelPath) -> SyncResult<()> {
        let prefix = format!("{}/", rel.as_str());
        self.files
            .lock()
            .map_err(|_| SyncError::Io("mutex poisoned".into()))?
            .retain(|k, _| k != rel.as_str() && !k.starts_with(&prefix));
        Ok(())
    }

    fn rename(&self, old_rel: &RelPath, new_rel: &RelPath, is_dir: bool) -> SyncResult<()> {
        let mut guard = self
            .files
            .lock()
            .map_err(|_| SyncError::Io("mutex poisoned".into()))?;
        if !is_dir {
            if let Some(bytes) = guard.remove(old_rel.as_str()) {
                guard.insert(new_rel.to_string(), bytes);
            }
            return Ok(());
        }
        let prefix = format!("{}/", old_rel.as_str());
        let to_move: Vec<(String, Vec<u8>)> = guard
            .iter()
            .filter(|(k, _)| k.starts_with(&prefix))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (old_k, val) in to_move {
            guard.remove(&old_k);
            let rest = old_k.strip_prefix(&prefix).unwrap_or("");
            guard.insert(format!("{}/{rest}", new_rel.as_str()), val);
        }
        Ok(())
    }

    fn exists(&self, rel: &RelPath) -> bool {
        self.files
            .lock()
            .map(|g| g.contains_key(rel.as_str()))
            .unwrap_or(false)
    }

    fn list_files(&self) -> SyncResult<Vec<RelPath>> {
        let guard = self
            .files
            .lock()
            .map_err(|_| SyncError::Io("mutex poisoned".into()))?;
        guard
            .keys()
            .map(|k| RelPath::parse(k))
            .collect::<SyncResult<Vec<_>>>()
    }
}

#[derive(Default)]
pub struct TestEventSink {
    pub events: Mutex<Vec<(String, serde_json::Value)>>,
}

impl EventSink for TestEventSink {
    fn emit(&self, event_name: &str, payload: serde_json::Value) {
        if let Ok(mut g) = self.events.lock() {
            g.push((event_name.to_string(), payload));
        }
    }
}

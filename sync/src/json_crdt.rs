//! Deletion-aware structured JSON CRDT over `yrs`.
//!
//! Fixes the critical v1 bugs in `src-tauri/src/collab/json_crdt.rs`:
//! 1. Hard-deleted object keys and deleted `{ id }` array items are now
//!    removed from the `Y.Map` so they do not resurrect on subsequent syncs.
//! 2. Root JSON arrays (`[...]`) are preserved via a tagged `__rn_root_array__`
//!    wrapper instead of silently ignored.
//! 3. Empty `[]` -> non-empty `{ id }` array transitions overwrite the prior
//!    leaf value cleanly instead of leaving conflicting representations.
//! 4. Serialization supports pluggable root map keys (`DocSchema`) so plugin
//!    documents like Excalidraw (`excalidraw-elements`) can flush cleanly when
//!    not open in the UI.

use std::collections::HashSet;

use serde_json::{Map, Value};
use yrs::{Any, Doc, Map as _, ReadTxn, Transact};

use crate::crdt::{apply_updates_checked, doc_full_state, doc_is_empty_sv, seed_client_id};

const ID_ARRAY_TAG: &str = "__rn_id_array__";
const ROOT_ARRAY_TAG: &str = "__rn_root_array__";

pub fn is_json_rel_path(rel_path: &str) -> bool {
    let ext = std::path::Path::new(rel_path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(ext.as_str(), "json" | "excalidraw")
}

fn is_id_object_array(arr: &[Value]) -> bool {
    !arr.is_empty()
        && arr
            .iter()
            .all(|v| v.as_object().and_then(|o| o.get("id")).and_then(|id| id.as_str()).is_some())
}

fn write_json_object_into_map(
    txn: &mut yrs::TransactionMut<'_>,
    map: &yrs::MapRef,
    obj: &Map<String, Value>,
    prune_absent: bool,
) -> bool {
    let mut changed = false;

    if prune_absent {
        let existing_keys: Vec<String> = map
            .iter(txn)
            .map(|(k, _)| k.to_string())
            .filter(|k| k != ID_ARRAY_TAG && k != ROOT_ARRAY_TAG)
            .collect();
        for k in existing_keys {
            if !obj.contains_key(&k) {
                map.remove(txn, k.as_str());
                changed = true;
            }
        }
    }

    for (k, v) in obj {
        match v {
            Value::Object(child_obj) => {
                let child_map = match map.get(txn, k) {
                    Some(yrs::Out::YMap(existing)) => existing,
                    _ => {
                        changed = true;
                        map.insert(txn, k.as_str(), yrs::MapPrelim::default())
                    }
                };
                if write_json_object_into_map(txn, &child_map, child_obj, prune_absent) {
                    changed = true;
                }
            }
            Value::Array(arr) if is_id_object_array(arr) => {
                let arr_map = match map.get(txn, k) {
                    Some(yrs::Out::YMap(existing)) => existing,
                    _ => {
                        changed = true;
                        map.insert(txn, k.as_str(), yrs::MapPrelim::default())
                    }
                };
                if !matches!(
                    arr_map.get(txn, ID_ARRAY_TAG),
                    Some(yrs::Out::Any(Any::Bool(true)))
                ) {
                    arr_map.insert(txn, ID_ARRAY_TAG, Any::Bool(true));
                    changed = true;
                }
                let live_ids: HashSet<&str> = arr
                    .iter()
                    .filter_map(|item| item.as_object()?.get("id")?.as_str())
                    .collect();
                if prune_absent {
                    let existing_ids: Vec<String> = arr_map
                        .iter(txn)
                        .map(|(ek, _)| ek.to_string())
                        .filter(|ek| ek != ID_ARRAY_TAG)
                        .collect();
                    for ek in existing_ids {
                        if !live_ids.contains(ek.as_str()) {
                            arr_map.remove(txn, ek.as_str());
                            changed = true;
                        }
                    }
                }
                for item in arr {
                    if let Some(item_obj) = item.as_object() {
                        if let Some(id) = item_obj.get("id").and_then(|val| val.as_str()) {
                            let item_map = match arr_map.get(txn, id) {
                                Some(yrs::Out::YMap(existing)) => existing,
                                _ => {
                                    changed = true;
                                    arr_map.insert(txn, id, yrs::MapPrelim::default())
                                }
                            };
                            if write_json_object_into_map(txn, &item_map, item_obj, prune_absent) {
                                changed = true;
                            }
                        }
                    }
                }
            }
            other => {
                let encoded = serde_json::to_string(other).unwrap_or_else(|_| "null".to_string());
                let cur = map.get(txn, k).and_then(|out| match out {
                    yrs::Out::Any(Any::String(s)) => Some(s.to_string()),
                    _ => None,
                });
                if cur.as_deref() != Some(encoded.as_str()) {
                    map.insert(txn, k.as_str(), encoded);
                    changed = true;
                }
            }
        }
    }
    changed
}

fn read_map_to_json(txn: &impl ReadTxn, map: &yrs::MapRef) -> Value {
    let is_id_array = matches!(
        map.get(txn, ID_ARRAY_TAG),
        Some(yrs::Out::Any(Any::Bool(true)))
    );
    if is_id_array {
        let mut items: Vec<(String, Value)> = Vec::new();
        for (k, out) in map.iter(txn) {
            if k == ID_ARRAY_TAG {
                continue;
            }
            let val = match out {
                yrs::Out::YMap(sub) => read_map_to_json(txn, &sub),
                yrs::Out::Any(Any::String(s)) => {
                    serde_json::from_str::<Value>(&s).unwrap_or(Value::Null)
                }
                _ => Value::Null,
            };
            items.push((k.to_string(), val));
        }
        items.sort_by(|(ka, va), (kb, vb)| {
            let ia = va.get("index").and_then(|v| v.as_str()).unwrap_or("");
            let ib = vb.get("index").and_then(|v| v.as_str()).unwrap_or("");
            ia.cmp(ib).then_with(|| ka.cmp(kb))
        });
        return Value::Array(items.into_iter().map(|(_, v)| v).collect());
    }

    if let Some(yrs::Out::Any(Any::String(raw_arr))) = map.get(txn, ROOT_ARRAY_TAG) {
        if let Ok(val) = serde_json::from_str::<Value>(&raw_arr) {
            return val;
        }
    }

    let mut obj = Map::new();
    for (k, out) in map.iter(txn) {
        if k == ROOT_ARRAY_TAG {
            continue;
        }
        let val = match out {
            yrs::Out::YMap(sub) => read_map_to_json(txn, &sub),
            yrs::Out::Any(Any::String(s)) => {
                serde_json::from_str::<Value>(&s).unwrap_or(Value::Null)
            }
            yrs::Out::Any(Any::Bool(b)) => Value::Bool(b),
            _ => Value::Null,
        };
        obj.insert(k.to_string(), val);
    }
    Value::Object(obj)
}

pub fn seed_json_doc_if_empty(
    doc: &Doc,
    share_id: &str,
    share_rel_path: &str,
    json_str: &str,
) -> bool {
    if !doc_is_empty_sv(doc) {
        return false;
    }
    let Ok(value) = serde_json::from_str::<Value>(json_str) else {
        return false;
    };
    let seed = Doc::with_client_id(seed_client_id(share_id, share_rel_path));
    {
        let root = seed.get_or_insert_map("root");
        let mut txn = seed.transact_mut();
        match value {
            Value::Object(obj) => {
                write_json_object_into_map(&mut txn, &root, &obj, false);
            }
            Value::Array(_) => {
                let encoded = serde_json::to_string(&value).unwrap_or_else(|_| "[]".to_string());
                root.insert(&mut txn, ROOT_ARRAY_TAG, encoded);
            }
            _ => return false,
        }
    }
    let update = doc_full_state(&seed);
    apply_updates_checked(doc, &[update])
        .map(|(changed, _, _)| changed)
        .unwrap_or(false)
}

/// Apply a JSON diff onto `doc`'s `Y.Map("root")`, removing absent keys and
/// absent `{ id }` array items so deletions converge across peers.
pub fn apply_json_diff(doc: &Doc, next_json: &str) -> bool {
    let Ok(value) = serde_json::from_str::<Value>(next_json) else {
        return false;
    };
    let root = doc.get_or_insert_map("root");
    let mut txn = doc.transact_mut();
    match value {
        Value::Object(obj) => {
            let mut changed = false;
            if root.get(&txn, ROOT_ARRAY_TAG).is_some() {
                root.remove(&mut txn, ROOT_ARRAY_TAG);
                changed = true;
            }
            write_json_object_into_map(&mut txn, &root, &obj, true) || changed
        }
        Value::Array(_) => {
            let encoded = serde_json::to_string(&value).unwrap_or_else(|_| "[]".to_string());
            let cur = root.get(&txn, ROOT_ARRAY_TAG).and_then(|out| match out {
                yrs::Out::Any(Any::String(s)) => Some(s.to_string()),
                _ => None,
            });
            if cur.as_deref() == Some(encoded.as_str()) {
                false
            } else {
                root.insert(&mut txn, ROOT_ARRAY_TAG, encoded);
                true
            }
        }
        _ => false,
    }
}

/// Serialize `doc`'s primary root map (trying `root`, then any custom fallback
/// map names like `"excalidraw-elements"`) back into canonical JSON.
pub fn json_doc_to_string_with_roots(doc: &Doc, candidate_roots: &[&str]) -> Option<String> {
    let txn = doc.transact();
    for root_name in candidate_roots {
        if let Some(map) = txn.get_map(root_name) {
            let val = read_map_to_json(&txn, &map);
            return serde_json::to_string_pretty(&val).ok();
        }
    }
    None
}

pub fn json_doc_to_string(doc: &Doc) -> Option<String> {
    json_doc_to_string_with_roots(doc, &["root"])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crdt::new_device_doc;

    #[test]
    fn deleted_keys_and_id_items_do_not_resurrect() {
        let doc = new_device_doc("node-A", "s1", "state.json");
        assert!(seed_json_doc_if_empty(
            &doc,
            "s1",
            "state.json",
            r#"{"keep":1,"drop":2,"items":[{"id":"a","x":1},{"id":"b","x":2}]}"#
        ));
        assert!(apply_json_diff(
            &doc,
            r#"{"keep":1,"items":[{"id":"b","x":2}]}"#
        ));
        let parsed: Value = serde_json::from_str(&json_doc_to_string(&doc).unwrap()).unwrap();
        assert!(parsed.get("drop").is_none());
        let items = parsed["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["id"], "b");
    }

    #[test]
    fn root_arrays_roundtrip() {
        let doc = new_device_doc("node-A", "s1", "list.json");
        assert!(seed_json_doc_if_empty(&doc, "s1", "list.json", r#"[1,2,3]"#));
        assert_eq!(
            serde_json::from_str::<Value>(&json_doc_to_string(&doc).unwrap()).unwrap(),
            serde_json::json!([1, 2, 3])
        );
    }

    #[test]
    fn custom_plugin_root_map_serializes() {
        let doc = new_device_doc("node-A", "s1", "board.excalidraw");
        {
            let map = doc.get_or_insert_map("excalidraw-elements");
            let mut txn = doc.transact_mut();
            map.insert(&mut txn, "el-1", r#"{"id":"el-1","type":"rectangle"}"#);
        }
        let out = json_doc_to_string_with_roots(&doc, &["root", "excalidraw-elements"]).unwrap();
        assert!(out.contains("el-1"));
    }
}

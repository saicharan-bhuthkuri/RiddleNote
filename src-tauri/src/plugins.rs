use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredPluginManifest {
    pub folder_id: String,
    pub manifest_json: String,
    pub entry_abs_path: String,
}

fn plugins_root(vault_path: &str) -> PathBuf {
    Path::new(vault_path).join(".riddlenote").join("plugins")
}

fn is_safe_plugin_id(id: &str) -> bool {
    !id.is_empty()
        && id != "."
        && id != ".."
        && !id.ends_with('.')
        && !id.ends_with(' ')
        && !id.contains('/')
        && !id.contains('\\')
        && !id.contains("..")
        && !riddlenote_sync::is_reserved_windows_name(id)
        && id.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("failed to create {}: {e}", dst.display()))?;
    for entry in fs::read_dir(src).map_err(|e| format!("failed to read {}: {e}", src.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if matches!(name_str.as_ref(), "local" | "cache" | "node_modules" | ".git") {
            continue;
        }
        let from = entry.path();
        let to = dst.join(&name);
        let ft = entry.file_type().map_err(|e| e.to_string())?;
        if ft.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if ft.is_file() {
            fs::copy(&from, &to)
                .map_err(|e| format!("failed to copy {} -> {}: {e}", from.display(), to.display()))?;
        }
    }
    Ok(())
}

fn entry_path_for(dir: &Path, manifest_json: &str) -> String {
    let main_file = serde_json::from_str::<serde_json::Value>(manifest_json)
        .ok()
        .and_then(|v| v.get("main").and_then(|m| m.as_str()).map(|s| s.to_string()))
        .unwrap_or_else(|| "main.js".to_string());
    let safe = riddlenote_sync::RelPath::parse(&main_file)
        .map(|p| p.as_str().to_string())
        .unwrap_or_else(|_| "main.js".to_string());
    dir.join(safe).to_string_lossy().to_string()
}

#[tauri::command]
pub fn list_plugin_manifests(vault_path: String) -> Result<Vec<DiscoveredPluginManifest>, String> {
    let root = plugins_root(&vault_path);
    if !root.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in fs::read_dir(&root).map_err(|e| format!("failed to scan plugins dir: {e}"))? {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let folder_id = entry.file_name().to_string_lossy().to_string();
        if !is_safe_plugin_id(&folder_id) {
            continue;
        }
        let manifest_path = path.join("manifest.json");
        if !manifest_path.is_file() {
            continue;
        }
        let Ok(manifest_json) = fs::read_to_string(&manifest_path) else {
            continue;
        };
        let entry_abs_path = entry_path_for(&path, &manifest_json);
        out.push(DiscoveredPluginManifest {
            folder_id,
            manifest_json,
            entry_abs_path,
        });
    }
    out.sort_by(|a, b| a.folder_id.cmp(&b.folder_id));
    Ok(out)
}

fn import_plugin_folder_inner(
    pool: Option<&crate::plugin_db::PluginDbPool>,
    vault_path: String,
    source_dir: String,
) -> Result<DiscoveredPluginManifest, String> {
    let src = Path::new(&source_dir);
    let manifest_path = src.join("manifest.json");
    if !manifest_path.is_file() {
        return Err("Selected folder does not contain a manifest.json file.".to_string());
    }
    let manifest_json = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("failed to read manifest.json: {e}"))?;
    let parsed: serde_json::Value = serde_json::from_str(&manifest_json)
        .map_err(|e| format!("invalid manifest.json: {e}"))?;
    let id = parsed
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "manifest.json is missing required field \"id\"".to_string())?;
    let _name = parsed
        .get("name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "manifest.json is missing required field \"name\"".to_string())?;
    let _version = parsed
        .get("version")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "manifest.json is missing required field \"version\"".to_string())?;
    if !is_safe_plugin_id(id) {
        return Err(format!("Invalid plugin id \"{id}\""));
    }

    let root = plugins_root(&vault_path);
    fs::create_dir_all(&root).map_err(|e| format!("failed to create plugins dir: {e}"))?;
    let dst = root.join(id);
    let staging = root.join(format!(".{id}.rn-staging-{}", uuid::Uuid::now_v7()));
    if let Err(e) = copy_dir_recursive(src, &staging) {
        let _ = fs::remove_dir_all(&staging);
        return Err(e);
    }
    let local_dir = dst.join("local");
    let staging_local = staging.join("local");
    if let Some(p) = pool {
        p.evict_under(&dst);
    }
    if local_dir.is_dir() && !staging_local.exists() {
        let _ = fs::rename(&local_dir, &staging_local);
    }
    let backup = root.join(format!(".{id}.rn-bak-{}", uuid::Uuid::now_v7()));
    let had_dst = dst.exists();
    if had_dst {
        fs::rename(&dst, &backup)
            .map_err(|e| format!("failed to move previous plugin aside: {e}"))?;
    }
    if let Err(e) = fs::rename(&staging, &dst) {
        if had_dst {
            let _ = fs::rename(&backup, &dst);
        }
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("failed to activate imported plugin: {e}"));
    }
    if had_dst {
        let _ = fs::remove_dir_all(&backup);
    }
    let entry_abs_path = entry_path_for(&dst, &manifest_json);
    Ok(DiscoveredPluginManifest {
        folder_id: id.to_string(),
        manifest_json,
        entry_abs_path,
    })
}

#[tauri::command]
pub fn import_plugin_folder(
    pool: tauri::State<'_, crate::plugin_db::PluginDbPool>,
    vault_path: String,
    source_dir: String,
) -> Result<DiscoveredPluginManifest, String> {
    import_plugin_folder_inner(Some(&pool), vault_path, source_dir)
}

#[tauri::command]
pub fn read_plugin_file(
    vault_path: String,
    plugin_id: String,
    rel_file: String,
) -> Result<String, String> {
    if !is_safe_plugin_id(&plugin_id) {
        return Err(format!("Invalid plugin id \"{plugin_id}\""));
    }
    let safe = riddlenote_sync::RelPath::parse(&rel_file)
        .map_err(|_| format!("Invalid plugin file path \"{rel_file}\""))?;
    let plugin_dir = plugins_root(&vault_path).join(&plugin_id);
    let abs = safe.join_onto(&plugin_dir);
    let canon_dir = plugin_dir
        .canonicalize()
        .map_err(|e| format!("failed to resolve plugin dir: {e}"))?;
    let canon_abs = abs
        .canonicalize()
        .map_err(|e| format!("failed to read {}: {e}", abs.display()))?;
    if !canon_abs.starts_with(&canon_dir) {
        return Err(format!("Plugin file path escapes plugin directory: {rel_file}"));
    }
    fs::read_to_string(&canon_abs).map_err(|e| format!("failed to read {}: {e}", canon_abs.display()))
}

fn remove_plugin_folder_inner(
    pool: Option<&crate::plugin_db::PluginDbPool>,
    vault_path: String,
    plugin_id: String,
) -> Result<(), String> {
    if !is_safe_plugin_id(&plugin_id) {
        return Err(format!("Invalid plugin id \"{plugin_id}\""));
    }
    let dst = plugins_root(&vault_path).join(&plugin_id);
    if let Some(p) = pool {
        p.evict_under(&dst);
    }
    if dst.exists() {
        fs::remove_dir_all(&dst).map_err(|e| format!("failed to remove plugin: {e}"))?;
    }
    Ok(())
}

#[tauri::command]
pub fn remove_plugin_folder(
    pool: tauri::State<'_, crate::plugin_db::PluginDbPool>,
    vault_path: String,
    plugin_id: String,
) -> Result<(), String> {
    remove_plugin_folder_inner(Some(&pool), vault_path, plugin_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_list_and_remove_plugin_folder() {
        let base = std::env::temp_dir().join(format!(
            "rn_plugins_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let vault = base.join("vault");
        let src = base.join("my-plugin");
        fs::create_dir_all(&vault).unwrap();
        fs::create_dir_all(src.join("node_modules")).unwrap();
        fs::write(
            src.join("manifest.json"),
            r#"{"id":"my-plugin","name":"My Plugin","version":"0.1.0","activatesOn":["command:hi"]}"#,
        )
        .unwrap();
        fs::write(src.join("main.js"), "export default {};").unwrap();
        fs::write(src.join("node_modules").join("skip.js"), "skip").unwrap();

        let imported = import_plugin_folder_inner(
            None,
            vault.to_string_lossy().to_string(),
            src.to_string_lossy().to_string(),
        )
        .unwrap();
        assert_eq!(imported.folder_id, "my-plugin");
        assert!(!vault
            .join(".riddlenote/plugins/my-plugin/node_modules")
            .exists());

        let listed = list_plugin_manifests(vault.to_string_lossy().to_string()).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].folder_id, "my-plugin");

        remove_plugin_folder_inner(
            None,
            vault.to_string_lossy().to_string(),
            "my-plugin".to_string(),
        )
        .unwrap();
        let listed_after = list_plugin_manifests(vault.to_string_lossy().to_string()).unwrap();
        assert!(listed_after.is_empty());

        let _ = fs::remove_dir_all(&base);
    }
}

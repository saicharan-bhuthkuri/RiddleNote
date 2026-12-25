# RiddleNote — Issues Found & Fixes Applied

This document maps the issues identified during the codebase audit (`4880bb1`) to the fixes implemented in commit `de7b834` (plus the new separate sync folders `sync/` and `src/lib/sync/`).

---

## 1. Separate Sync Architecture

| Issue | What Was Fixed | Files |
| :--- | :--- | :--- |
| Sync logic was tightly coupled across 17 files inside `src-tauri/src/collab/` with Tauri `AppHandle`, vault I/O, DB internals, and UI events mixed together | Created a dedicated, platform-agnostic Rust crate **`sync/`** (`riddlenote-sync`, zero Tauri dependencies) wired via path dependency in `src-tauri/Cargo.toml` (keeping `src-tauri/target/` intact for Tauri CLI, Android Gradle, and CI) | `sync/Cargo.toml`, `sync/README.md`, `sync/src/*.rs`, `src-tauri/Cargo.toml` |
| No shared frontend sync path/lifecycle module | Created a dedicated **`src/lib/sync/`** module with Rust-parity path algebra (`paths.ts`), a unified `FlushCoordinator` (`flushCoordinator.ts`), and `bun test` unit tests | `src/lib/sync/paths.ts`, `src/lib/sync/flushCoordinator.ts`, `src/lib/sync/index.ts`, `src/lib/sync/*.test.ts` |

---

## 2. Sync & Data Integrity

| Issue | Severity | What Was Fixed | Files |
| :--- | :--- | :--- | :--- |
| Blob-synced `.rdb` databases overwrote the local device's `node_id` from `_rn_local_state`, causing colliding `(origin, seq)` keys and silently dropped concurrent ops | Critical | Enforced caller's requested `node_id` on `Database::open_with`, resetting `next_seq = 1` while preserving monotonic HLC timestamps | `src-tauri/src/database/mod.rs` |
| Redelivered already-applied bundles leaked indefinitely inside `_rn_inbox` | High | Deleted stale `_rn_inbox` rows when `already > 0` before returning `Ok(false)` | `src-tauri/src/database/ops.rs` |
| `collab_sync_now` ran database tombstone/changed-index GC even when peers were offline (and `_rn_members` is unpopulated in production), risking resurrecting deleted rows | Critical | Gated `gc_share_databases` on `offline_peers.is_empty()` | `src-tauri/src/collab/commands.rs` |
| `next_op_id` used a process-local counter resetting to `1` on restart + 1-second timestamp, causing collisions across peers/restarts | High | Switched `next_op_id` to globally unique, time-ordered UUIDv7 (`uuid::Uuid::now_v7()`) via `riddlenote_sync::next_op_id` | `sync/src/protocol.rs`, `src-tauri/src/collab/store.rs` |
| `iroh-docs` `doc.del(author, prefix)` deletes by prefix, risking wiping sibling files (`note` vs `note.md`) and delete ops (`del-1` vs `del-10`) | Critical | Designed prefix-disjoint `v2/` exact-key builders in `riddlenote-sync` (hashed canonical paths + trailing `/` boundaries + immutable chunked `dbops` keys) ready for v2 migration | `sync/src/protocol.rs` |
| Late delete ack for an old `op_id` could match a new delete tombstone at the same `rel_path` | High | Enforced strict `op_id` matching whenever either side has a non-empty `op_id` (falling back to `rel_path` only when both are legacy empty entries) | `sync/src/tombstones.rs`, `src-tauri/src/collab/tombstones.rs` |
| Predictable non-CSPRNG Ed25519 identity key (`blake3(secs \|\| pid \|\| subsec_nanos)`) written non-atomically | Critical | Replaced with OS CSPRNG (`getrandom::fill`) + atomic write + `0o600` permissions on Unix via `riddlenote_sync::auth::load_or_create_secret_key_bytes` | `sync/src/auth.rs`, `src-tauri/src/collab/mod.rs` |
| `JoinNotify` trusted sender-supplied `owner_node_id`/`peers` (spoofing/share overwrite) | Critical | Required `JoinNotify` sender to match a locally recorded pending `outgoing_joins` entry (`inviter_node_id` or `owner_node_id`) | `sync/src/auth.rs`, `src-tauri/src/collab/wire.rs` |
| Fail-open authorization checks on `CollabDocSync`, `DocUpdate`, `Awareness`, `LivePreview`, `Presence`, and missing check on `DbCursor` | Critical | Converted all handlers to fail closed when vault state, share, or peer membership is missing or unauthorized | `src-tauri/src/collab/wire.rs`, `src-tauri/src/collab/transport.rs` |
| Unsaved edits lost on window close, reload, tab close, or mobile backgrounding (`visibilitychange` / `pagehide` only saved layout) | Critical | Wired `syncFlushCoordinator` to flush dirty tabs and layout on `beforeunload`, `pagehide`, `visibilitychange:hidden`, and `onDestroy` | `src/lib/sync/flushCoordinator.ts`, `src/lib/components/Workspace.svelte` |
| External file reload mutated `Y.Text` with origin `"external-reload"`, which `sessionCore.ts` echoed back to peers | High | Suppressed `"external-reload"` origin in `onDocUpdate` | `src/lib/collab/sessionCore.ts` |
| Silent `yrs` update decode/apply failures with zero diagnostics | High | Logged decode/apply failures in `collab/crdt.rs` and added strict error-propagating `apply_updates_checked` in `sync/src/crdt.rs` | `src-tauri/src/collab/crdt.rs`, `sync/src/crdt.rs` |
| Non-open Excalidraw/plugin `Y.Map` docs (`excalidraw-elements`) returned `None` from `json_doc_to_string` | Critical | Added fallback root map serialization (`["root", "excalidraw-elements"]`) and fixed JSON key/item deletions + root array support in `sync/src/json_crdt.rs` | `sync/src/json_crdt.rs`, `src-tauri/src/collab/json_crdt.rs` |
| `append_sync_log` sliced `existing.len() / 2` without UTF-8 boundary check (panic/abort under `panic = "abort"`) | High | Replaced with `utf8_safe_log_tail` + atomic write | `sync/src/fs_atomic.rs`, `src-tauri/src/collab/store.rs` |
| Non-atomic `fs::write` and colliding fixed `.json.tmp` paths risked truncated configs/notes/sync state | High | Switched `save_config`, `write_vault_settings`, `write_vault_file`, `write_vault_binary_file`, `import_file_bytes`, `save_collab_file`, `save_docs_sync_state`, and secret key writes to temp-UUID + `sync_all` + rename with Windows retry | `sync/src/fs_atomic.rs`, `src-tauri/src/vault/config.rs`, `src-tauri/src/vault/mod.rs`, `src-tauri/src/collab/store.rs` |
| Unchecked varint/slice indexing in `database/codec.rs` could abort the process on corrupt `_rn_ver` blobs | High | Added bounds checks and shift-width overflow guards to `get_varint` and `ver_decode` | `src-tauri/src/database/codec.rs` |
| `dbBridge.ts` silently dropped SQL `_params` on shared `.rdb` `exec()` | High | Forwarded `params` to `dbExec(absPath, sql, params)` | `src/lib/plugins/dbBridge.ts` |
| `typstPlugin.ts` hardcoded `"desktop"` for load/save settings | Medium | Added viewport-based device detection (`desktop` / `mobile` / `tablet`) with optional override parameter | `src/lib/settings/typstPlugin.ts` |
| Leaked Tauri listeners in `Workspace.svelte` (`collab-share-revoked`, `onOpenUrl`), `Onboarding.svelte` (`onOpenUrl`), and `runtimeHost.ts` (`plugin-sync-conflict` race) | High | Tracked unlisten handles, added disposed/generation guards, cleaned up on destroy, and added `.catch()` recovery | `src/lib/components/Workspace.svelte`, `src/lib/components/Onboarding.svelte`, `src/lib/plugins/runtimeHost.ts` |
| Disabling a plugin mid-`activate()` still registered it as loaded | Medium | Re-checked `this.isEnabled(pluginId)` after `await mod.activate?.(ctx)` and disposed/deactivated if disabled | `src/lib/plugins/manager.svelte.ts` |
| `import_plugin_folder` deleted existing plugin directory before copying (wiping `local/` DBs on upgrade or losing the plugin on failed copy) | High | Staged into temp sibling directory, evicted open plugin DB handles, preserved `local/`, and swapped via backup rename with rollback | `src-tauri/src/plugins.rs` |
| Typst vault fonts hijacked indices `0..vault_font_count` in `World::font()` while `World::book()` ignored them | Critical | Built a single coherent `FontStore` combining embedded, system, and vault fonts so `book()` and `font(index)` always match | `src-tauri/src/typst_engine/world.rs` |

---

## 3. Security

| Issue | Severity | What Was Fixed | Files |
| :--- | :--- | :--- | :--- |
| `app.security.csp` was `null` | Critical | Added a strict baseline CSP (no `'unsafe-inline'` in `script-src`, `object-src 'none'`, `base-uri 'self'`) | `src-tauri/tauri.conf.json` |
| `opener:allow-open-path` allowed `**`, `/**`, `$HOME/**`, and `open_folder` accepted arbitrary paths | Critical | Narrowed capability paths to `$HOME/**`, `$DOCUMENT/**`, `$DESKTOP/**`, `$DOWNLOAD/**` and verified target in `open_folder` canonicalizes to an existing directory | `src-tauri/capabilities/default.json`, `src-tauri/src/lib.rs` |
| `devtools` feature and `toggle_devtools` were enabled unconditionally in release builds | Critical | Removed `devtools` feature from release `tauri` dependency and gated `toggle_devtools` behind `cfg(debug_assertions)` | `src-tauri/Cargo.toml`, `src-tauri/src/lib.rs` |
| Unrestricted plugin SQL allowed `ATTACH`, `DETACH`, `PRAGMA`, `VACUUM INTO`, and `load_extension` | Critical | Added `sqlparser` `SQLiteDialect` validation blocking disallowed statements and `load_extension` | `src-tauri/src/plugin_db.rs` |
| Path traversal bypasses: symlink-grandparent escape in `resolve_scoped_path`, drive-letter bypass (`C:/...`), unscoped `get_file_metadata`, `plugins.rs`, `create_vault`, `typst_init_template`, `riddle.ts:normalizeDbCreateRel`, and remote `reconcile.rs` renames | Critical | Validated paths with `RelPath::parse` / `validate_segment`, walked `ancestors()` in `resolve_scoped_path`, scoped `get_file_metadata` & `typst_init_template`, canonicalized `read_plugin_file`, and reused `normalizeVaultOutRel` in `riddle.ts` | `sync/src/paths.rs`, `src-tauri/src/vault/mod.rs`, `src-tauri/src/vault/config.rs`, `src-tauri/src/plugins.rs`, `src-tauri/src/typst_engine/commands.rs`, `src-tauri/src/collab/paths.rs`, `src-tauri/src/collab/reconcile.rs`, `src-tauri/src/lib.rs`, `src/lib/markdown/riddle.ts` |
| Regex HTML sanitizer (`sanitizeHtmlForNoJs`) was bypassable via `<img/onerror=...>`, entities, `<svg><animate>`, `<iframe srcdoc>`, etc. | Critical | Replaced with `DOMParser`-based sanitizer blocking dangerous tags (`script`, `iframe`, `object`, `embed`, `applet`, `meta`, `base`, `link`, `foreignobject`, `animate`, `set`), `on*`/`srcdoc` attrs, and `javascript:`/`vbscript:`/`data:text/html` URLs | `src/lib/markdown/htmlUtils.ts` |
| Clipboard paste parsed HTML via `tmp.innerHTML` (executes inline `onerror` handlers) | High | Switched to `new DOMParser().parseFromString(html, "text/html")` | `src/lib/editor/tableWidget.ts` |
| Mermaid ran with `securityLevel: "loose"` | High | Switched to `securityLevel: "strict"` | `src/lib/markdown/mermaidUtils.ts` |
| `openExternalUrl()` never called `isExternalUrl()` | High | Enforced `isExternalUrl(trimmed)` before calling Tauri `openUrl()` | `src/lib/utils/openExternal.ts` |
| `escapeHtml()` did not escape single quote `'` | Medium | Added `.replace(/'/g, "&#39;")` | `src/lib/markdown/escapeHtml.ts` |
| Malformed `%` escape in markdown links threw `URIError` in `decodeURIComponent` | Medium | Wrapped `decodeURIComponent` in `try/catch` | `src/lib/markdown/links.ts` |
| Uncaught renderer crashes showed a blank page | Medium | Added SvelteKit error boundary with reload button | `src/routes/+error.svelte` |

---

## 4. Windows Compatibility

| Issue | Severity | What Was Fixed | Files |
| :--- | :--- | :--- | :--- |
| `TempDb::drop` called `remove_file` before closing `Connection`, leaking every SQL temp file into `%TEMP%` | Critical | Wrapped `Connection` in `Option<Connection>` and called `drop(self.conn.take())` before removing files | `src-tauri/src/database/sql.rs` |
| Remote case-only rename (`foo.md` → `Foo.md`) made both `exists()` checks true on NTFS and deleted the file via `remove_file`/`remove_dir_all` | Critical | Replaced with `riddlenote_sync::plan_rename` (2-step temp rename for case-only renames; never deletes on `DestinationConflict`) | `sync/src/paths.rs`, `src-tauri/src/collab/reconcile.rs` |
| `forget_vault(..., delete_files: true)` failed silently comparing `\\?\C:\...` vs `C:\...` | High | Normalized verbatim `\\?\` prefixes on both sides via `normalize_fs_path` | `src-tauri/src/vault/config.rs` |
| Open SQLite handles blocked delete/rename/move/forget/close/plugin-remove on Windows | High | Added `evict_under` to `DatabasePool` and `PluginDbPool` and called before dir delete, rename, move, close vault, forget vault, and plugin upgrade/removal | `src-tauri/src/database/commands.rs`, `src-tauri/src/plugin_db.rs`, `src-tauri/src/vault/mod.rs`, `src-tauri/src/vault/config.rs`, `src-tauri/src/plugins.rs` |
| Mixed `\\?\` verbatim prefixes, `/` vs `\`, and `trim_matches('/').replace('\\', "/")` ordering bugs | High | Standardized `\`→`/` before trimming and stripped `\\?\` in Rust (`sync/src/paths.rs`, `vault/mod.rs`, `collab/paths.rs`) and TS (`src/lib/sync/paths.ts`, `sharePaths.ts`, `database.ts`, `tabSaveState.ts`, `embeds.ts`, `vaultFonts.ts`, `format.ts`, `Workspace.svelte`) | Multiple |
| Local case-only rename could overwrite distinct existing files on case-sensitive FS or fail on NTFS | High | Checked `src.canonicalize() == dst.canonicalize()` and used 2-step temp rename for true case-only renames; marked local writes to prevent watcher echo | `src-tauri/src/vault/mod.rs` |
| Missing reserved DOS name (`CON`/`PRN`/`AUX`/`NUL`/`COM1-9`/`LPT1-9`) and forbidden char checks | High | Enforced validation in `sync/src/paths.rs`, `src/lib/sync/paths.ts`, `plugins.rs`, `plugin_db.rs`, `vault/config.rs`, `vault/mod.rs`, and `Workspace.svelte:confirmRenameFile` | Multiple |
| `liveSession.ts` computed concurrent-open diff against un-normalized `beforeDoc` while `Y.Text` was LF-normalized, shifting indices per CRLF line | High | Normalized both `beforeDoc` and `currentDoc` (`\r\n` → `\n`) before `computeMinimalDiff` | `src/lib/collab/liveSession.ts` |
| AltGr (`ctrlKey && altKey`) on European Windows keyboards triggered `mod+alt+*` shortcuts; `cmd`/`meta` mapped to `"ctrl"` never matched on Windows | High | Ignored `AltGraph` events and mapped `cmd`/`command`/`meta` to `mod` cross-platform | `src/lib/hotkeys/registry.svelte.ts` |
| `TabSaveState` retried failed writes (locked Windows file / full disk) recursively with zero backoff | High | Added bounded exponential backoff (max 5 retries, capped at 15 s) and pruned `lastLocalWrites` | `src/lib/workspace/tabSaveState.ts` |
| Multi-monitor HiDPI drag-and-drop cached `dragDropScaleFactor` only when `=== 1` | Medium | Refreshed `scaleFactor()` on every `enter` event | `src/lib/components/Workspace.svelte` |
| `plugins/*/package.json` used POSIX-only `mkdir -p` and `cp` | Medium | Added cross-platform `scripts/copy-plugin.mjs` and updated both plugin `build` scripts | `scripts/copy-plugin.mjs`, `plugins/daily-notes/package.json`, `plugins/excalidraw/package.json` |
| `plugin_db.rs` unit test asserted hardcoded `/` separator (failed on Windows) | Low | Normalized separators before `ends_with` | `src-tauri/src/plugin_db.rs` |
| `watch_vault` path comparison was case-sensitive | Low | Switched to `eq_ignore_ascii_case` | `src-tauri/src/vault/mod.rs` |

---

## 5. Android & Mobile Compatibility

| Issue | Severity | What Was Fixed | Files |
| :--- | :--- | :--- | :--- |
| R8 optimization enabled in release APK with empty `proguard-rules.pro` (could strip reflectively registered Tauri plugins) | Critical | Added `-keep` rules for `MainActivity`, `StatusBarPlugin`, `StoragePermissionPlugin`, `@TauriPlugin`/`@Command`/`@ActivityCallback`/`@PermissionCallback`, and `app.tauri.**` | `src-tauri/gen/android/app/proguard-rules.pro` |
| Android 10 (API 29) scoped storage broke raw folder access | Critical | Added `android:requestLegacyExternalStorage="true"` | `src-tauri/gen/android/app/src/main/AndroidManifest.xml` |
| Missing `windowSoftInputMode="adjustResize"`, `ACCESS_NETWORK_STATE`, and `WAKE_LOCK` | High | Added to `AndroidManifest.xml` | `src-tauri/gen/android/app/src/main/AndroidManifest.xml` |
| `storeFile` resolved relative to `app/` with possible NPE; Java/Kotlin targeted 1.8 under AGP 9.5 / compileSdk 36 | High | Null-checked keystore properties, resolved `storeFile` via `rootProject.file(...)`, and upgraded Java/Kotlin target to 17 | `src-tauri/gen/android/app/build.gradle.kts` |
| Dark-mode startup white flash (`values-night/themes.xml` was empty) | Medium | Added dark `android:windowBackground` (`#111318`) | `src-tauri/gen/android/app/src/main/res/values-night/themes.xml` |
| `StatusBarPlugin.kt` called `invoke.resolve()` outside `runOnUiThread` | Medium | Moved `invoke.resolve(JSObject())` inside `activity.runOnUiThread` | `src-tauri/gen/android/app/src/main/java/com/snauts/riddlenote/StatusBarPlugin.kt` |
| `StoragePermissionPlugin.kt` never called `takePersistableUriPermission` and ran base64 decode + write synchronously on plugin thread | High | Added `takePersistableUriPermission` (with `SecurityException` fallback) and moved `writeContentUri` to a background thread with `flush()` | `src-tauri/gen/android/app/src/main/java/com/snauts/riddlenote/StoragePermissionPlugin.kt` |
| Multi-page Typst SVG export silently dropped pages 2..N for Android `content://` paths | High | Combined multi-page SVGs vertically into a single SVG document when exporting to `content://` | `src-tauri/src/typst_engine/commands.rs` |
| `NoteEditor.svelte` virtual keyboard detection mutated `lastHeight` (missed gradual IME animations) and double-counted `env(safe-area-inset-bottom)` when keyboard was open | High | Compared against baseline `restingHeight` and omitted `safe-area-inset-bottom` when `keyboardInset > 0` | `src/lib/components/NoteEditor.svelte` |
| `src/app.html` locked zoom (`maximum-scale=1, user-scalable=no`) | Medium | Removed zoom restrictions | `src/app.html` |
| QR scanner lacked `getUserMedia` check, used `Promise.resolve()` instead of `tick()`, leaked camera if closed during permission prompt, and ran full-res `jsQR` at 60 fps | High | Added feature check, `await tick()`, cancellation release after permission prompt, `willReadFrequently: true`, 640px downscaling, and 150 ms throttling | `src/lib/components/SharePanel.svelte` |
| `plugins/excalidraw/src/gestures.ts` left an untracked `setTimeout` on unmount | Medium | Tracked and cleared `quickTapTimer` in cleanup | `plugins/excalidraw/src/gestures.ts` |

---

## 6. Performance & CI/CD

| Issue | Severity | What Was Fixed | Files |
| :--- | :--- | :--- | :--- |
| Production Excalidraw (8.1 MB JS) loaded via `fetch → text → Blob URL → import()` (2–3× RAM spike, no bytecode caching) and unloaded after 30 s idle | High | Used direct static ES module `import()` in production (keeping Blob busting in dev only) and set `idleUnloadMs: 10 * 60 * 1000` | `src/lib/plugins/corePlugins.ts` |
| `PdfViewer.svelte` cached rendered base64 PNG pages forever with no eviction (mobile OOM risk) | High | Capped `pageImages` cache at 24 entries | `src/lib/components/PdfViewer.svelte` |
| Redundant `PRAGMA wal_checkpoint(TRUNCATE)` ran on every DB write despite `journal_mode=DELETE` | Medium | Made `checkpoint()` a no-op under `DELETE` journal mode | `src-tauri/src/database/mod.rs` |
| Writing vault settings unconditionally booted the Iroh P2P node even when sync was disabled | Medium | Gated `collab::notify_fs_change` in `vault/config.rs` and `vault/mod.rs` on `cfg.sync.enabled` | `src-tauri/src/vault/config.rs`, `src-tauri/src/vault/mod.rs` |
| `collect_entries` aborted the whole vault tree on one broken symlink/metadata error and followed symlink dirs | Medium | Skipped symlinks and entries whose `file_type()`/`metadata()` fails | `src-tauri/src/vault/mod.rs` |
| `release.yml` used invalid Windows ARM64 runner label `windows-11-arm64` | Critical | Changed to `windows-11-arm` | `.github/workflows/release.yml` |
| Both CI workflows interpolated secrets directly into bash scripts and installed `build-tools;35.0.0` for `compileSdk 36`; `nightly.yml` deleted existing release assets before builds succeeded and had wrong homepage URL | High | Moved secrets to `env:` + `printf`, bumped to `build-tools;36.0.0`, guarded empty `APP_PATH`, removed pre-build asset deletion in `nightly.yml`, and fixed homepage URL to `saicharan-bhuthkuri/RiddleNote` | `.github/workflows/release.yml`, `.github/workflows/nightly.yml` |

---

## 7. Verification Summary

- **`bun test`:** **9 pass, 0 fail** (`src/lib/sync/paths.test.ts`, `flushCoordinator.test.ts`, `tabSaveState.test.ts`).
- **`bun run check` (`svelte-check`):** **0 errors** (163 pre-existing Svelte deprecation warnings).
- **`bun run build`:** Transformed all **3,574 modules**; final CSS minification failed locally only because `bun 1.3.5` ignores `bun.lock` (`lockfileVersion: 2`) and resolved Vite 8.4.6 without `lightningcss`.
- **Not verified locally:** `cargo test` / `cargo check` for `sync/` and `src-tauri/`, and Android Gradle builds (no `rustc`/`cargo` or Android SDK installed on this machine; `Cargo.lock` will update on the first Cargo run for `riddlenote-sync`).

---

## 8. Remaining Open Issues (Not Yet Fixed)

These were documented in the audit and remain recommended next steps:

- **Finish `sync/` migration:** Migrate `src-tauri/src/collab/{docs_sync,reconcile,db_sync,sync_loop}.rs` onto `sync/`'s `v2/` exact-key schema, single-writer `.riddlenote/sync-state.db` store (eliminating `collab.json` / `collab-docs-state.json` RMW races), `(size, mtime_ns, blake3)` stat cache, parallel backoff pings, and per-peer DB cursor ack tracking calling `set_member_ack`.
- **Run Rust & Android verification:** Execute `cargo test` in `sync/` and `src-tauri/`, add networked multi-node integration tests using `InMemoryTransport`, and run Android release build/lint to verify R8 and Gradle 9.
- **Mobile lifecycle & iOS:** Wire `RunEvent` pause/resume/network-change hooks into `sync/src/scheduler.rs`, fix `typst_init_template` mobile package downloader (`reqwest` fallback + app data/cache dirs), fix `gestures.ts` duplicate touch+pointer listeners, make edit-mode links / `DatabaseGrid` / `riddle.ts` resize / footnote popovers touch-friendly, and commit `src-tauri/gen/apple/` (iOS builds require macOS/Xcode).
- **Security hardening:** Always run `allowInlineJs` HTML/JS blocks inside sandboxed iframes (currently still injected directly in `renderer.ts` / `livePreview.ts`), authenticate iframe `postMessage` (`event.source` + random nonce token), sanitize inline SVGs (`TypstPreview`, `MarkdownPreview`, `embeds.ts`, `hydrate.ts`, `typst.ts`), and validate `vaultThemes.ts` CSS injection.
- **Performance & architecture:** Wire up dead `deltaCodec.ts` in Excalidraw, replace JSON `number[]` binary IPC with raw binary channels, convert `JetBrainsMono-*.ttf` to WOFF2, defer `katex.min.css`, scope `livePreview.ts` decorations to `view.visibleRanges`, fix `folding.ts` O(N²) and `GlobalGraph` O(N³), wrap blocking `pdf.rs`/`tag_index.rs` calls in `spawn_blocking`, add `light-dark()` CSS fallbacks, and decompose god components (`Workspace.svelte`, `NoteEditor.svelte`, `DatabaseGrid.svelte`, `livePreview.ts`, `tableWidget.ts`, `riddle.ts`, `reconcile.rs`).
- **Minor fixes:** Flush active `DatabaseGrid` cell edit on `onDestroy`, fix `daily-notes` midnight stale `now` / vault-tree rescanning / blur-only settings save, fix `cache.ts` disk key collision, fix `pluginSettings.ts` RMW race, fix split-pane singletons (`vim.ts`, `PdfViewer`), and fix `tagIndex.ts` `LIKE` wildcard escaping + `in_html_tag` reset.

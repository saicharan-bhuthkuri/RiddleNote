# RiddleNote Sync (`sync/` — `riddlenote-sync`)

Dedicated, platform-agnostic synchronization module for RiddleNote. Zero Tauri, UI, WebView, or plugin-format dependencies.

## Why a Separate Folder?

Keeping synchronization isolated in `sync/` enforces clean compile-time boundaries:

- **No Tauri runtime coupling** — runs anywhere Rust compiles, including fast headless multi-peer tests via `MemoryVaultFs`, `InMemoryTransport`, and `TestEventSink`.
- **Cross-platform path safety** — one canonical `RelPath` validator (`paths.rs`) shared conceptually with `src/lib/sync/paths.ts` (Windows reserved names, `\` normalization, `\\?\` verbatim stripping, safe 2-step case-only renames).
- **Collision-free `v2/` protocol** — exact-key `iroh-docs` namespaces with trailing `/` delimiters (`protocol.rs`) so `doc.del` prefix matching can never wipe sibling files or delete ops.
- **UUIDv7 op IDs & strict ack matching** — eliminates cross-peer/post-restart `next_op_id` collisions and late-ack path collisions (`tombstones.rs`).
- **CSPRNG identity & fail-closed ACL** — OS entropy key generation with atomic writes and strict `JoinNotify` pinning (`auth.rs`).
- **Error-propagating CRDTs & JSON tombstone fixes** — CRLF normalization, state-vector diff sync, and fixed JSON map/array deletions with pluggable root map keys for Excalidraw (`crdt.rs`, `json_crdt.rs`).
- **Mobile-friendly adaptive scheduler** — pause/resume/flush/network-change state machine with exponential peer backoff (`scheduler.rs`).
- **Atomic cross-platform persistence** — temp-UUID + `sync_all` + rename with Windows sharing-violation retries and `(size, mtime_ns, blake3)` stat cache (`fs_atomic.rs`).

## Module Map

| File | Responsibility |
| :--- | :--- |
| `src/lib.rs` | Public re-exports and crate documentation |
| `src/error.rs` | Typed `SyncError` enum (`SyncResult<T>`) |
| `src/paths.rs` | Canonical `RelPath`, `normalize_fs_path`, reserved names, `plan_rename`, share path algebra |
| `src/protocol.rs` | `v2/` exact-key builders/parsers, UUIDv7 `next_op_id`, immutable `dbops` chunk keys |
| `src/auth.rs` | CSPRNG 32-byte key generation/persistence, fail-closed ACL helpers, pinned `JoinNotify` validation |
| `src/fs_atomic.rs` | Atomic file writes with Windows lock retry, `truncate_utf8_tail`, `(size, mtime_ns, blake3)` stat cache |
| `src/crdt.rs` | `yrs` text CRDT, CRLF normalization, strict decoding (`apply_updates_checked`), UTF-8 minimal diff |
| `src/json_crdt.rs` | Deletion-aware `Y.Map` CRDT supporting root arrays, plain arrays, `{ id }` arrays, and pluggable root keys |
| `src/doc_registry.rs` | Bounded LRU `CrdtDocRegistry`, `remote_only` tracking, flush claiming |
| `src/tombstones.rs` | `op_id`-strict delete ack handling, tombstone lifecycle, GC helpers |
| `src/traits.rs` | Hexagonal boundaries: `VaultFs`, `Transport`, `DbSyncAdapter`, `EventSink`, `Clock`, `DocSchema` |
| `src/scheduler.rs` | Adaptive foreground/background scheduler & per-peer exponential backoff |
| `src/test_support.rs` | In-memory fakes (`MemoryVaultFs`, `TestEventSink`) for headless testing |

## Frontend Counterpart

See `src/lib/sync/` for the matching TypeScript modules (`paths.ts`, `flushCoordinator.ts`, tests runnable via `bun test`).

## Migration Status

`src-tauri/Cargo.toml` references `riddlenote-sync = { path = "../sync" }` while keeping `src-tauri/target/` untouched for full compatibility with Tauri CLI, Android Gradle `RustPlugin.kt`, and existing CI workflows. `src-tauri/src/collab/` acts as the Tauri/Iroh integration adapter and progressively delegates core primitives to `riddlenote-sync`.

import type { ShareEntry } from "$lib/types";

/**
 * Share path algebra — the single statement of how a Share maps between
 * vault-relative paths and the share-relative paths on the wire.
 *
 * The Rust sibling is `src-tauri/src/collab/paths.rs`. The case table:
 *
 *   scope  | owner              | receiver
 *   -------+--------------------+----------------------------
 *   vault  | "" (targetPath)    | localRoot (TS: localRoot || targetPath)
 *   folder | targetPath         | localRoot (TS: localRoot || targetPath)
 *   file   | ""                 | localRoot
 *
 * Preserved intentional differences from the Rust implementation:
 * - Receiver folder/vault: TypeScript falls back to `targetPath` when
 *   `localRoot` is empty (pre-mount UI matching); Rust returns `localRoot`
 *   only. For vault shares `targetPath` is "" so the answers coincide.
 * - Cleaning order: TypeScript `cleanScopePath` converts `\` to `/` first,
 *   then strips leading/trailing slashes. Rust `clean_rel` strips slashes
 *   first, then converts. Edge inputs with backslashes at the ends can
 *   therefore differ. Both orders are preserved verbatim.
 *
 * Edge cases preserved as-is: empty `ownerNodeId` counts as receiver;
 * empty root means the whole vault; a path equal to the root maps to "".
 */

import { cleanRel } from "$lib/sync/paths";

/** Local root of a share: the owner uses the target, a receiver uses its mount. */
export function shareLocalRoot(share: ShareEntry, localNodeId: string): string {
  if (share.scope === "file") {
    if (share.ownerNodeId && share.ownerNodeId === localNodeId) {
      return "";
    }
    return cleanRel(share.localRoot ?? "");
  }
  const target = cleanRel(share.targetPath ?? "");
  if (share.ownerNodeId && share.ownerNodeId === localNodeId) {
    return target;
  }
  const local = cleanRel(share.localRoot ?? "");
  return local || target;
}

export function cleanScopePath(p: string): string {
  return cleanRel(p ?? "");
}

export function effectiveShareScopePath(
  scope: "vault" | "folder" | "file",
  localRoot: string,
  targetPath: string
): string {
  const root = cleanScopePath(localRoot);
  const target = cleanScopePath(targetPath);
  if (scope === "file") {
    if (root && target) return `${root}/${target}`;
    return root || target;
  }
  if (scope === "folder") {
    return root || target;
  }
  return root;
}

/** Local vault path -> path relative to the share root (the wire format). */
export function shareRelativePath(
  share: ShareEntry,
  localNodeId: string,
  relPath: string
): string {
  const root = shareLocalRoot(share, localNodeId);
  const clean = cleanRel(relPath ?? "");
  if (root && (clean === root || clean.startsWith(`${root}/`))) {
    return clean === root ? "" : clean.slice(root.length + 1);
  }
  return clean;
}

/** Share-relative path -> local vault path. */
export function shareLocalPath(
  share: ShareEntry,
  localNodeId: string,
  relPath: string
): string {
  const root = shareLocalRoot(share, localNodeId);
  const clean = cleanRel(relPath ?? "");
  if (!root) return clean;
  return clean ? `${root}/${clean}` : root;
}

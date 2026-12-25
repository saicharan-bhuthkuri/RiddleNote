/**
 * Canonical cross-platform path algebra for RiddleNote frontend sync.
 * Mirrors `sync/src/paths.rs` so Rust and TypeScript agree on every edge case.
 */

const RESERVED_WINDOWS_RE = /^(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])(\..*)?$/i;
const FORBIDDEN_WINDOWS_CHARS_RE = /[<>:"|?*\x00-\x1f]/;

/**
 * Replace `\` with `/` FIRST, then trim leading/trailing `/`.
 * Matches `sync/src/paths.rs::clean_rel`.
 */
export function cleanRel(path: string): string {
  return path.replace(/\\/g, "/").replace(/^\/+|\/+$/g, "");
}

/**
 * Strip Windows verbatim extended-length prefixes (`\\?\`, `\\?\UNC\`)
 * and normalize separators to `/`.
 */
export function normalizeFsPath(path: string): string {
  if (path.startsWith("\\\\?\\UNC\\")) {
    return "//" + path.slice(8).replace(/\\/g, "/");
  }
  if (path.startsWith("\\\\?\\")) {
    return path.slice(4).replace(/\\/g, "/");
  }
  return path.replace(/\\/g, "/");
}

/**
 * Join a vault root (Windows `C:\...`, `\\?\C:\...`, or POSIX `/...`)
 * with a relative path using clean `/` separators and no double slashes.
 */
export function joinVaultPath(vaultPath: string, relPath: string): string {
  const base = normalizeFsPath(vaultPath).replace(/\/+$/, "");
  const rel = cleanRel(relPath);
  if (!base) return rel;
  if (!rel) return base;
  return `${base}/${rel}`;
}

export function isWindowsPath(path: string): boolean {
  const norm = normalizeFsPath(path);
  return /^[A-Za-z]:\//.test(norm) || norm.startsWith("//");
}

/**
 * Compare two paths for equality or prefix match, folding ASCII case on
 * Windows paths (`C:\Vault` vs `c:/vault`).
 */
export function pathsEqual(a: string, b: string): boolean {
  const na = normalizeFsPath(a).replace(/\/+$/, "");
  const nb = normalizeFsPath(b).replace(/\/+$/, "");
  if (isWindowsPath(na) || isWindowsPath(nb)) {
    return na.toLowerCase() === nb.toLowerCase();
  }
  return na === nb;
}

export function stripVaultPrefix(absPath: string, vaultPath: string): string | null {
  const normAbs = normalizeFsPath(absPath);
  const prefix = `${normalizeFsPath(vaultPath).replace(/\/+$/, "")}/`;
  const fold = isWindowsPath(normAbs) || isWindowsPath(prefix);
  const matches = fold
    ? normAbs.toLowerCase().startsWith(prefix.toLowerCase())
    : normAbs.startsWith(prefix);
  if (!matches) return null;
  return cleanRel(normAbs.slice(prefix.length));
}

export function validateRelPath(raw: string): string {
  if (!raw || raw.includes("\0")) {
    throw new Error("Invalid empty or NUL path");
  }
  const replaced = raw.replace(/\\/g, "/");
  if (replaced.startsWith("/") || replaced.startsWith("//")) {
    throw new Error(`Absolute path rejected: ${raw}`);
  }
  if (/^[A-Za-z]:/.test(replaced)) {
    throw new Error(`Drive-letter path rejected: ${raw}`);
  }
  const trimmed = replaced.replace(/^\/+|\/+$/g, "");
  if (!trimmed) {
    throw new Error("Empty relative path");
  }
  const parts = trimmed.split("/").filter(Boolean);
  for (const seg of parts) {
    if (seg === "." || seg === "..") {
      throw new Error(`Dot segment rejected: ${raw}`);
    }
    if (seg.endsWith(".") || seg.endsWith(" ")) {
      throw new Error(`Trailing dot or space rejected: ${seg}`);
    }
    if (FORBIDDEN_WINDOWS_CHARS_RE.test(seg)) {
      throw new Error(`Forbidden character in path segment: ${seg}`);
    }
    if (RESERVED_WINDOWS_RE.test(seg)) {
      throw new Error(`Reserved Windows filename: ${seg}`);
    }
  }
  return parts.join("/");
}

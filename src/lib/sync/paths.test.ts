import { describe, expect, it } from "bun:test";
import {
  cleanRel,
  joinVaultPath,
  normalizeFsPath,
  pathsEqual,
  stripVaultPrefix,
  validateRelPath,
} from "./paths";

describe("sync/paths parity with sync/src/paths.rs", () => {
  it("normalizes backslashes before trimming slashes", () => {
    expect(cleanRel("\\foo\\bar\\")).toBe("foo/bar");
    expect(cleanRel("///foo\\bar\\\\\\")).toBe("foo/bar");
    expect(cleanRel("note.md")).toBe("note.md");
  });

  it("strips Windows verbatim prefixes", () => {
    expect(normalizeFsPath("\\\\?\\C:\\Users\\dev\\Vault")).toBe("C:/Users/dev/Vault");
    expect(normalizeFsPath("\\\\?\\UNC\\srv\\share\\Vault")).toBe("//srv/share/Vault");
  });

  it("joins vault paths cleanly on Windows and POSIX", () => {
    expect(joinVaultPath("C:\\Vault\\", "\\sub/note.md")).toBe("C:/Vault/sub/note.md");
    expect(joinVaultPath("/home/u/vault/", "/a/b.md")).toBe("/home/u/vault/a/b.md");
  });

  it("compares and strips Windows prefixes case-insensitively", () => {
    expect(pathsEqual("C:\\Vault", "c:/vault/")).toBe(true);
    expect(stripVaultPrefix("c:\\vault\\Notes\\hi.md", "C:/Vault")).toBe("Notes/hi.md");
    expect(stripVaultPrefix("/other/hi.md", "/vault")).toBeNull();
  });

  it("rejects traversal, drive letters, and Windows reserved filenames", () => {
    expect(() => validateRelPath("../secret.md")).toThrow();
    expect(() => validateRelPath("C:/Windows/win.ini")).toThrow();
    expect(() => validateRelPath("/abs/path")).toThrow();
    expect(() => validateRelPath("CON")).toThrow();
    expect(() => validateRelPath("dir/nul.txt")).toThrow();
    expect(() => validateRelPath("dir/COM1.md")).toThrow();
    expect(() => validateRelPath("dir/trailing.")).toThrow();
    expect(() => validateRelPath("dir/bad:name.md")).toThrow();
    expect(validateRelPath("Notes\\Daily\\2026-12-25.md")).toBe("Notes/Daily/2026-12-25.md");
  });
});

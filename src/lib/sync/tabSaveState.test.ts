import { describe, expect, it } from "bun:test";
import { TabSaveState } from "../workspace/tabSaveState";

describe("TabSaveState cross-platform and retry safety", () => {
  it("matches Windows paths case-insensitively in isSelfOnlyFsChange", () => {
    const state = new TabSaveState();
    state.markPending("Notes/Test.md");
    const ok = state.isSelfOnlyFsChange(
      ["c:\\users\\dev\\vault\\Notes\\Test.md"],
      "C:/Users/dev/Vault",
      new Set(["Notes/Test.md"])
    );
    expect(ok).toBe(false); // pending alone is not yet inFlight or recently written

    // Trigger an in-flight write via saveTab that resolves only after check.
    let resolveWrite: (() => void) | null = null;
    const savePromise = state.saveTab("Notes/Test.md", {
      getVaultPath: () => "C:/Users/dev/Vault",
      getTab: () => ({ relPath: "Notes/Test.md", dirty: true, content: "hi", savedContent: "" }),
      writeFile: () =>
        new Promise<void>((res) => {
          resolveWrite = res;
        }),
    });
    expect(
      state.isSelfOnlyFsChange(
        ["c:\\users\\dev\\vault\\Notes\\Test.md"],
        "C:/Users/dev/Vault",
        new Set(["Notes/Test.md"])
      )
    ).toBe(true);
    state.clearPending("Notes/Test.md");
    if (resolveWrite) (resolveWrite as () => void)();
    return savePromise;
  });

  it("does not recurse infinitely when writeFile fails", async () => {
    const state = new TabSaveState();
    let calls = 0;
    await state.saveTab("locked.md", {
      getVaultPath: () => "C:/Vault",
      getTab: () => ({ relPath: "locked.md", dirty: true, content: "hello", savedContent: "" }),
      writeFile: async () => {
        calls += 1;
        throw new Error("EBUSY: file locked");
      },
    });
    expect(calls).toBe(1);
    state.clearAllTimers();
  });
});

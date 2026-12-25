import { describe, expect, it } from "bun:test";
import { FlushCoordinator } from "./flushCoordinator";

describe("FlushCoordinator", () => {
  it("flushes all registered handlers even if one throws", async () => {
    const fc = new FlushCoordinator();
    const calls: string[] = [];
    fc.register(async (r) => {
      calls.push(`a:${r}`);
    });
    fc.register(async () => {
      throw new Error("boom");
    });
    const unreg = fc.register(async (r) => {
      calls.push(`c:${r}`);
    });
    await fc.flushAll("visibilitychange:hidden");
    expect(calls).toEqual(["a:visibilitychange:hidden", "c:visibilitychange:hidden"]);
    unreg();
    expect(fc.size).toBe(2);
  });

  it("coalesces concurrent flushes into one follow-up pass", async () => {
    const fc = new FlushCoordinator();
    let runs = 0;
    fc.register(async () => {
      runs += 1;
      await Promise.resolve();
    });
    await Promise.all([fc.flushAll("first"), fc.flushAll("second")]);
    expect(runs).toBe(2);
  });
});

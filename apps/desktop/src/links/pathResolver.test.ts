import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { PathResolution } from "../lib/ipc";
import { resolved } from "../test/fakePreview";
import { MAX_BATCH, PathResolver } from "./pathResolver";

/** A Rust side where the files of `existing` exist. */
function backend(existing: string[]) {
  const calls: { sessionId: string; candidates: string[] }[] = [];
  const resolvePaths = vi.fn((request: { sessionId: string; candidates: string[] }) => {
    calls.push(request);
    return Promise.resolve(
      request.candidates.map((candidate): PathResolution => ({
        candidate,
        resolved: existing.includes(candidate) ? resolved(candidate) : null,
      })),
    );
  });
  return { calls, resolvePaths };
}

describe("checking paths", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("asks once for what is asked close together, each path once", async () => {
    const { calls, resolvePaths } = backend(["a.ts"]);
    const resolver = new PathResolver(resolvePaths, { batchDelayMs: 30 });

    const first = resolver.resolve("s1", ["a.ts", "b.ts"]);
    const second = resolver.resolve("s1", ["b.ts", "c.ts", "a.ts"]);
    expect(calls).toHaveLength(0);
    await vi.advanceTimersByTimeAsync(30);

    expect(calls).toEqual([{ sessionId: "s1", candidates: ["a.ts", "b.ts", "c.ts"] }]);
    expect((await first).get("a.ts")?.token).toBe("t:a.ts");
    expect((await second).get("c.ts")).toBeNull();
  });

  it("asks each session on its own", async () => {
    const { calls, resolvePaths } = backend([]);
    const resolver = new PathResolver(resolvePaths);

    void resolver.resolve("s1", ["a.ts"]);
    void resolver.resolve("s2", ["a.ts"]);
    await vi.runAllTimersAsync();

    expect(calls.map((call) => call.sessionId).sort()).toEqual(["s1", "s2"]);
  });

  it("keeps answers for a short time, and those of missing paths for less", async () => {
    let now = 0;
    const { calls, resolvePaths } = backend(["a.ts"]);
    const resolver = new PathResolver(resolvePaths, {
      ttlMs: 10_000,
      missingTtlMs: 5_000,
      now: () => now,
    });

    void resolver.resolve("s1", ["a.ts", "gone.ts"]);
    await vi.runAllTimersAsync();
    expect(calls).toHaveLength(1);

    now = 4_000;
    await resolver.resolve("s1", ["a.ts", "gone.ts"]);
    expect(calls).toHaveLength(1);

    now = 6_000;
    void resolver.resolve("s1", ["a.ts", "gone.ts"]);
    await vi.runAllTimersAsync();
    expect(calls.at(-1)?.candidates).toEqual(["gone.ts"]);

    now = 11_000;
    void resolver.resolve("s1", ["a.ts"]);
    await vi.runAllTimersAsync();
    expect(calls.at(-1)?.candidates).toEqual(["a.ts"]);
  });

  it("sends at most 64 candidates per call, as the Rust side reads no more", async () => {
    const { calls, resolvePaths } = backend([]);
    const resolver = new PathResolver(resolvePaths);

    void resolver.resolve(
      "s1",
      Array.from({ length: 150 }, (_, index) => `f${String(index)}.ts`),
    );
    await vi.runAllTimersAsync();

    expect(MAX_BATCH).toBe(64);
    expect(calls.map((call) => call.candidates.length)).toEqual([64, 64, 22]);
  });

  it("splits a large batch", async () => {
    const { calls, resolvePaths } = backend([]);
    const resolver = new PathResolver(resolvePaths, { maxBatch: 10 });

    void resolver.resolve(
      "s1",
      Array.from({ length: 25 }, (_, index) => `f${String(index)}.ts`),
    );
    await vi.runAllTimersAsync();

    expect(calls.map((call) => call.candidates.length)).toEqual([10, 10, 5]);
  });

  it("stops asking for a while when the command itself fails", async () => {
    let now = 0;
    const resolvePaths = vi.fn(() => Promise.reject(new Error("unknown command resolve_paths")));
    const resolver = new PathResolver(resolvePaths, { backoffMs: 60_000, now: () => now });

    const answer = resolver.resolve("s1", ["a.ts"]);
    await vi.runAllTimersAsync();
    expect((await answer).get("a.ts")).toBeNull();

    await resolver.resolve("s1", ["b.ts"]);
    await vi.runAllTimersAsync();
    expect(resolvePaths).toHaveBeenCalledTimes(1);

    now = 61_000;
    void resolver.resolve("s1", ["b.ts"]);
    await vi.runAllTimersAsync();
    expect(resolvePaths).toHaveBeenCalledTimes(2);
  });

  it("keeps asking after a failure of the command (a CommandError)", async () => {
    const resolvePaths = vi.fn(() =>
      // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors
      Promise.reject({ command: "resolve_paths", kind: "notFound", message: "no session" }),
    );
    const resolver = new PathResolver(resolvePaths);

    void resolver.resolve("s1", ["a.ts"]);
    await vi.runAllTimersAsync();
    void resolver.resolve("s1", ["b.ts"]);
    await vi.runAllTimersAsync();

    expect(resolvePaths).toHaveBeenCalledTimes(2);
  });

  it("finds the first of several spellings that exists, and forgets on request", async () => {
    const { calls, resolvePaths } = backend(["src/a.ts"]);
    const resolver = new PathResolver(resolvePaths);

    const found = resolver.first("s1", ["b/src/a.ts", "src/a.ts"]);
    await vi.runAllTimersAsync();
    expect((await found)?.displayPath).toBe("src/a.ts");

    resolver.invalidate("s1");
    void resolver.resolve("s1", ["src/a.ts"]);
    await vi.runAllTimersAsync();
    expect(calls).toHaveLength(2);
  });
});

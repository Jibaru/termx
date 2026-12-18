import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { SkillSetupRequested } from "../lib/ipc";
import { fakeClaude } from "../test/fakeClaude";
import { SendRequestStore, SkillSetupStore } from "./sendRequests";

function setup(overrides: Partial<SkillSetupRequested> = {}): SkillSetupRequested {
  return {
    id: 1,
    agent: "claude",
    action: "setup",
    callerId: "s-1",
    callerTitle: "Login work",
    callerKind: "claude",
    changes: [],
    timeoutMs: 10_000,
    ...overrides,
  };
}

describe("SkillSetupStore", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it("keeps each setup until it ends, once, with when it stops waiting", () => {
    const claude = fakeClaude();
    const store = new SkillSetupStore(claude.backend, () => 1_000);
    store.start();
    const listener = vi.fn();
    store.subscribe(listener);

    claude.requestSkillSetup(setup());
    claude.requestSkillSetup(setup());
    expect(store.getView()).toEqual([{ request: setup(), expiresAt: 11_000 }]);
    expect(listener).toHaveBeenCalledTimes(1);

    claude.endSkillSetup(1);
    expect(store.getView()).toEqual([]);
    claude.endSkillSetup(1);
    expect(listener).toHaveBeenCalledTimes(2);
  });

  it("answers through the setup command only", async () => {
    const claude = fakeClaude();
    const store = new SkillSetupStore(claude.backend);
    store.start();
    claude.requestSkillSetup(setup({ id: 3 }));

    await expect(store.answer(3, false)).resolves.toBe(true);
    expect(store.getView()).toEqual([]);
    expect(claude.callsOf("answerSkillSetup")).toEqual([[3, false]]);
    expect(claude.callsOf("answerSessionSend")).toEqual([]);
  });

  it("drops a setup a moment after its time runs out", () => {
    const claude = fakeClaude();
    const store = new SkillSetupStore(claude.backend);
    store.start();
    claude.requestSkillSetup(setup());

    vi.advanceTimersByTime(10_000);
    expect(store.getView()).toHaveLength(1);
    vi.advanceTimersByTime(1_000);
    expect(store.getView()).toEqual([]);
  });

  it("is a no when the answer fails", async () => {
    const claude = fakeClaude(undefined, {
      answerSkillSetup: () => {
        throw new Error("gone");
      },
    });
    const store = new SkillSetupStore(claude.backend);
    store.start();
    claude.requestSkillSetup(setup());
    await expect(store.answer(1, true)).resolves.toBe(false);
  });

  it("is apart from the sends", () => {
    const claude = fakeClaude();
    const sends = new SendRequestStore(claude.backend);
    const skills = new SkillSetupStore(claude.backend);
    sends.start();
    skills.start();
    claude.requestSkillSetup(setup());
    expect(sends.getView()).toEqual([]);
    expect(skills.getView()).toHaveLength(1);
  });
});

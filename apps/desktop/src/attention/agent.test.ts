import { describe, expect, it } from "vitest";

import type { AgentState, Session } from "../lib/ipc";
import { agentState, session, workspace } from "../test/workspaceFixtures";
import {
  agentShown,
  agentTooltip,
  attentionQueue,
  isUnseenFinish,
  shownAgent,
  formatDuration,
  isWaiting,
  toMillis,
  viewAgent,
  waitKey,
} from "./agent";

const NOW = Date.parse("2026-11-27T12:00:00Z");
const minutesAgo = (minutes: number) => NOW - minutes * 60_000;

const running = (id: string, agent: AgentState | null, overrides: Partial<Session> = {}) =>
  session(id, { state: { status: "running" }, agent, title: id, ...overrides });

describe("timestamps", () => {
  it("are milliseconds, or nothing", () => {
    expect(toMillis(NOW)).toBe(NOW);
    expect(toMillis(null)).toBeNull();
    expect(toMillis(undefined)).toBeNull();
    expect(toMillis(Number.NaN)).toBeNull();
  });
});

describe("what an agent state shows", () => {
  it("names each state, loud only while it waits", () => {
    const view = (status: string) =>
      viewAgent({ status, waitingSince: null, since: minutesAgo(1), stale: false } as AgentState);
    expect(view("working")).toMatchObject({ icon: "working", tone: "busy", waiting: false });
    expect(view("waitingForPermission")).toMatchObject({
      icon: "waitingForPermission",
      label: "Needs permission",
      longLabel: "Waiting for permission",
      tone: "attention",
      waiting: true,
    });
    expect(view("waitingForInput")).toMatchObject({ tone: "attention", waiting: true });
    expect(view("done")).toMatchObject({ icon: "done", tone: "ok", waiting: false });
    // Anything this version does not know, the contract's "unknown" included.
    // Names of properties every object has are statuses like any other.
    for (const status of ["unknown", "brandNew", "constructor", "toString", "__proto__"]) {
      expect(view(status)).toMatchObject({ icon: "unknown", tone: "neutral", waiting: false });
    }
    expect(viewAgent(null)).toBeNull();
  });

  it("names the states programs report themselves", () => {
    const view = (status: AgentState["status"], extra: Partial<AgentState> = {}) =>
      viewAgent(agentState({ status, source: "programStatus", since: minutesAgo(1), ...extra }));
    expect(view("waitingForAuth", { waitingSince: minutesAgo(1) })).toMatchObject({
      icon: "waitingForAuth",
      label: "Needs sign-in",
      tone: "attention",
      waiting: true,
    });
    expect(view("error")).toMatchObject({ icon: "error", tone: "error", waiting: false });
    expect(view("idle")).toMatchObject({ icon: "idle", tone: "neutral", waiting: false });
    expect(view("working", { progress: 40 })).toMatchObject({ label: "Working 40%", progress: 40 });
    // Out of range or not a number: clamped, or nothing.
    expect(view("working", { progress: 250 })?.progress).toBe(100);
    expect(view("working", { progress: Number.NaN })?.progress).toBeNull();
  });

  it("dims a done or an error the user has seen, and only those", () => {
    const view = (status: AgentState["status"]) =>
      viewAgent(agentState({ status, seen: true, source: "programStatus" }));
    expect(view("done")).toMatchObject({ seen: true, tone: "ok" });
    expect(view("error")).toMatchObject({ seen: true });
    expect(view("working")?.seen).toBe(false);
    const done = running("d", agentState({ status: "done", seen: true }));
    expect(isUnseenFinish(done)).toBe(false);
    expect(isUnseenFinish(running("e", agentState({ status: "error" })))).toBe(true);
  });

  it("says what the program says in its tooltip, as plain text", () => {
    const view = viewAgent(
      agentState({
        status: "working",
        source: "programStatus",
        progress: 40,
        message: "Pushing image",
        app: "deploy",
        since: minutesAgo(2),
      }),
    );
    expect(view && agentTooltip(view, NOW)).toBe("deploy: Working · 40% · Pushing image · 2 min");
  });

  it("shows a program's report without the plugin, and the hooks' only with it", () => {
    const hooks = agentState({ status: "working" });
    const program = agentState({ status: "working", source: "programStatus" });
    expect(agentShown(hooks, false)).toBe(false);
    expect(agentShown(hooks, true)).toBe(true);
    expect(agentShown(program, false)).toBe(true);
    expect(shownAgent(hooks, false)).toBeNull();
    expect(shownAgent(null, true)).toBeNull();
    const snapshot = workspace([
      running("hook", agentState({ status: "waitingForInput", waitingSince: minutesAgo(2) })),
      running(
        "osc",
        agentState({
          status: "waitingForAuth",
          waitingSince: minutesAgo(1),
          source: "programStatus",
        }),
      ),
    ]);
    expect(attentionQueue(snapshot, false).map((each) => each.id)).toEqual(["osc"]);
    expect(attentionQueue(snapshot, true).map((each) => each.id)).toEqual(["hook", "osc"]);
  });

  it("keeps a stale report quiet, whatever it says", () => {
    const stale = viewAgent(
      agentState({
        status: "waitingForPermission",
        waitingSince: minutesAgo(5),
        since: minutesAgo(5),
        stale: true,
      }),
    );
    expect(stale).toMatchObject({ icon: "waitingForPermission", tone: "neutral", waiting: false });
    expect(stale && agentTooltip(stale, NOW)).toBe("Waiting for permission · last seen 5 min ago");
  });

  it("says how long in its tooltip", () => {
    const waiting = viewAgent(
      agentState({
        status: "waitingForPermission",
        waitingSince: minutesAgo(3),
        since: minutesAgo(3),
        stale: false,
      }),
    );
    expect(waiting && agentTooltip(waiting, NOW)).toBe("Waiting for permission · 3 min");
    const working = viewAgent(
      agentState({
        status: "working",
        waitingSince: null,
        since: minutesAgo(0.2),
        stale: false,
      }),
    );
    expect(working && agentTooltip(working, NOW)).toBe("Working · under 1 min");
    const old = viewAgent(
      agentState({
        status: "waitingForInput",
        waitingSince: NOW - 120 * 60_000,
        since: NOW - 120 * 60_000,
        stale: false,
      }),
    );
    expect(old && agentTooltip(old, NOW)).toBe("Waiting for input · 2 h");
  });

  it("writes durations for people", () => {
    expect(formatDuration(5_000)).toBe("under 1 min");
    expect(formatDuration(59 * 60_000)).toBe("59 min");
    expect(formatDuration(3 * 3_600_000)).toBe("3 h");
    expect(formatDuration(50 * 3_600_000)).toBe("2 d");
  });
});

describe("the sessions that need the user", () => {
  const waiting = (id: string, minutes: number, overrides: Partial<Session> = {}) =>
    running(
      id,
      agentState({
        status: "waitingForInput",
        waitingSince: minutesAgo(minutes),
        since: minutesAgo(minutes),
        stale: false,
      }),
      overrides,
    );

  it("are the fresh waits of running sessions", () => {
    expect(isWaiting(waiting("a", 1))).toBe(true);
    expect(
      isWaiting(
        running(
          "b",
          agentState({ status: "working", waitingSince: null, since: NOW, stale: false }),
        ),
      ),
    ).toBe(false);
    expect(
      isWaiting(
        running(
          "c",
          agentState({
            status: "waitingForInput",
            waitingSince: minutesAgo(1),
            since: minutesAgo(1),
            stale: true,
          }),
        ),
      ),
    ).toBe(false);
    expect(isWaiting(waiting("d", 1, { state: { status: "dormant" } }))).toBe(false);
  });

  it("come the longest waiting first, then in the order of the sidebar", () => {
    const snapshot = workspace([
      waiting("recent", 1),
      running(
        "busy",
        agentState({ status: "working", waitingSince: null, since: NOW, stale: false }),
      ),
      waiting("oldest", 30),
      waiting("tie-first", 10),
      waiting("tie-second", 10),
    ]);
    expect(attentionQueue(snapshot).map((each) => each.id)).toEqual([
      "oldest",
      "tie-first",
      "tie-second",
      "recent",
    ]);
  });

  it("tell one wait from the next", () => {
    expect(waitKey(waiting("a", 5))).not.toBe(waitKey(waiting("a", 1)));
    expect(waitKey(waiting("a", 5))).toBe(waitKey(waiting("a", 5)));
  });
});

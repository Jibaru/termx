import { describe, expect, it } from "vitest";

import type { AgentState, Session } from "../lib/ipc";
import { agentState, session } from "../test/workspaceFixtures";
import { DEFAULT_ALERTS } from "./alertPrefs";
import { badgeCount } from "./badge";

function running(id: string, agent: Partial<AgentState> & Pick<AgentState, "status">): Session {
  return session(id, {
    kind: "claude",
    state: { status: "running" },
    agent: agentState(agent),
  });
}

describe("the badge", () => {
  const sessions = [
    running("wait", { status: "waitingForPermission", waitingSince: 1 }),
    running("done", { status: "done" }),
    running("done-seen", { status: "done", seen: true }),
    running("error", { status: "error" }),
    running("error-seen", { status: "error", seen: true }),
    running("work", { status: "working" }),
    running("stale", { status: "waitingForInput", stale: true }),
  ];

  it("counts waits, and failures and finishes not seen, as each status says", () => {
    expect(badgeCount(sessions, true, DEFAULT_ALERTS)).toBe(3);
    const only = (kind: "waiting" | "done" | "error") => ({
      ...DEFAULT_ALERTS,
      waiting: { ...DEFAULT_ALERTS.waiting, badge: kind === "waiting" },
      done: { ...DEFAULT_ALERTS.done, badge: kind === "done" },
      error: { ...DEFAULT_ALERTS.error, badge: kind === "error" },
    });
    expect(badgeCount(sessions, true, only("waiting"))).toBe(1);
    expect(badgeCount(sessions, true, only("done"))).toBe(1);
    expect(badgeCount(sessions, true, only("error"))).toBe(1);
    // Without the plugin, the hooks count for nothing.
    expect(badgeCount(sessions, false, DEFAULT_ALERTS)).toBe(0);
  });

  it("goes down as sessions are seen", () => {
    const seen = sessions.map((each) =>
      each.agent ? { ...each, agent: { ...each.agent, seen: true } } : each,
    );
    expect(badgeCount(seen, true, DEFAULT_ALERTS)).toBe(1);
  });
});

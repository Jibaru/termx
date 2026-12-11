import { describe, expect, it } from "vitest";

import type { AgentState, Session } from "../lib/ipc";
import { agentState, session, workspace } from "../test/workspaceFixtures";
import { buildSidebar } from "../workspace/grouping";
import {
  ACTIVITY_FILTERS,
  filterCount,
  filterSidebar,
  groupInbox,
  inboxEntries,
  keepSelection,
  matchesFilter,
  moveSelection,
  nextFilter,
  searchInbox,
} from "./activity";

const OTHER = { key: "/work/api", name: "api", root: "/work/api", kind: "git" as const };

function running(
  id: string,
  agent: (Partial<AgentState> & Pick<AgentState, "status">) | null,
  overrides: Partial<Session> = {},
): Session {
  return session(id, {
    kind: "claude",
    title: `Task ${id}`,
    state: { status: "running" },
    agent: agent ? agentState(agent) : null,
    ...overrides,
  });
}

describe("the filter of the sidebar", () => {
  it("cycles all, waiting, working, done or failed, and back", () => {
    expect(ACTIVITY_FILTERS.map(nextFilter)).toEqual(["waiting", "working", "finished", "all"]);
    let filter = nextFilter("all");
    for (let n = 0; n < 3; n += 1) filter = nextFilter(filter);
    expect(filter).toBe("all");
  });

  it("matches each state to its filter", () => {
    const cases: [Partial<AgentState> & Pick<AgentState, "status">, string[]][] = [
      [{ status: "waitingForPermission", waitingSince: 1 }, ["all", "waiting"]],
      [{ status: "waitingForAuth", waitingSince: 1 }, ["all", "waiting"]],
      [{ status: "waitingForInput", waitingSince: 1 }, ["all", "waiting"]],
      [{ status: "working" }, ["all", "working"]],
      [{ status: "done" }, ["all", "finished"]],
      [{ status: "done", seen: true }, ["all", "finished"]],
      [{ status: "error" }, ["all", "finished"]],
      [{ status: "idle" }, ["all"]],
      [{ status: "unknown" }, ["all"]],
      // Stale: not vouched for.
      [{ status: "working", stale: true }, ["all"]],
      [{ status: "waitingForPermission", stale: true }, ["all"]],
    ];
    for (const [agent, filters] of cases) {
      const shown = ACTIVITY_FILTERS.filter((filter) =>
        matchesFilter(running("s", agent), filter, true),
      );
      expect(shown, agent.status).toEqual(filters);
    }
    // A wait in a session that no longer runs is not a wait.
    expect(
      matchesFilter(
        running("s", { status: "waitingForInput" }, { state: { status: "dormant" } }),
        "waiting",
        true,
      ),
    ).toBe(false);
  });

  it("trusts the hooks only while the plugin reports, and programs always", () => {
    const hooks = running("s-1", { status: "working" });
    const program = running("s-2", { status: "working", source: "programStatus" });
    expect(matchesFilter(hooks, "working", false)).toBe(false);
    expect(matchesFilter(program, "working", false)).toBe(true);
  });

  it("only hides rows: groups keep their order and their rows", () => {
    const sessions = [
      running("a1", { status: "working" }),
      running("b1", { status: "done", seen: true }, { project: OTHER }),
      running("a2", { status: "done", seen: true }),
      running("a3", { status: "error" }),
      running("b2", { status: "working" }, { project: OTHER }),
      running("c1", { status: "done" }, { kind: "background" }),
    ];
    const model = buildSidebar(workspace(sessions));

    const working = filterSidebar(model, "working", true);
    expect(working.groups.map((group) => group.project.key)).toEqual(["/work/app", "/work/api"]);
    expect(working.order).toEqual(["a1", "b2"]);
    expect(working.background).toEqual([]);

    // Not seen first within each group, the order of the sidebar otherwise.
    const finished = filterSidebar(model, "finished", true);
    expect(finished.order).toEqual(["a3", "a2", "b1", "c1"]);

    // Nothing waits: no group at all.
    expect(filterSidebar(model, "waiting", true).groups).toEqual([]);
    expect(filterSidebar(model, "all", true)).toBe(model);
    expect(filterCount(workspace(sessions), "finished", true)).toBe(4);
  });
});

describe("the activity inbox", () => {
  const sessions = [
    running("working", { status: "working", progress: 40, since: 10 }),
    running("busy", { status: "working", since: 10 }),
    running("input-old", { status: "waitingForInput", waitingSince: 100 }),
    running("done-new", { status: "done", since: 900 }),
    running("permission-new", { status: "waitingForPermission", waitingSince: 500 }),
    running("error-old", { status: "error", since: 200 }),
    running("done-seen", { status: "done", seen: true, since: 950 }),
    running("auth-old", { status: "waitingForAuth", waitingSince: 300 }),
    running("error-new", { status: "error", since: 800 }),
    running("idle", { status: "idle" }),
    running("done-old", { status: "done", since: 50 }),
  ];

  it("lists loud waits, other waits, errors, unseen done, then progress", () => {
    const entries = inboxEntries(workspace(sessions), true);
    expect(entries.map((entry) => entry.session.id)).toEqual([
      // Loud first, the one waiting longest first.
      "auth-old",
      "permission-new",
      "input-old",
      // The latest first.
      "error-new",
      "error-old",
      "done-new",
      "done-old",
      // Only what says how far along it is.
      "working",
    ]);
    expect(entries.map((entry) => entry.reason)).toEqual([
      "waiting",
      "waiting",
      "waiting",
      "error",
      "error",
      "done",
      "done",
      "working",
    ]);
    expect(entries[0]?.since).toBe(300);
  });

  it("leaves out what the hooks say while the plugin does not report", () => {
    const program = running("p", { status: "error", source: "programStatus" });
    const entries = inboxEntries(workspace([...sessions, program]), false);
    expect(entries.map((entry) => entry.session.id)).toEqual(["p"]);
  });

  it("moves with the keys, wrapping around", () => {
    const ids = ["a", "b", "c"];
    expect(moveSelection(ids, "a", 1)).toBe("b");
    expect(moveSelection(ids, "c", 1)).toBe("a");
    expect(moveSelection(ids, "a", -1)).toBe("c");
    expect(moveSelection(ids, null, 1)).toBe("a");
    expect(moveSelection(ids, null, -1)).toBe("c");
    expect(moveSelection(ids, "gone", 1)).toBe("a");
    expect(moveSelection([], "a", 1)).toBeNull();
  });

  it("keeps the selection on its session while the list changes", () => {
    expect(keepSelection(["c", "a", "b"], "a", ["a", "b", "c"])).toBe("a");
    // Gone: the one now where it was.
    expect(keepSelection(["a", "c"], "b", ["a", "b", "c"])).toBe("c");
    expect(keepSelection(["a"], "c", ["a", "b", "c"])).toBe("a");
    expect(keepSelection([], "a", ["a"])).toBeNull();
    expect(keepSelection(["x"], null, [])).toBe("x");
  });
});

describe("searching and grouping the inbox", () => {
  const entries = inboxEntries(
    workspace([
      running("a", { status: "waitingForInput", waitingSince: 10, message: "Which schema first?" }),
      running("b", { status: "waitingForPermission", waitingSince: 20 }, { project: OTHER }),
      running("c", { status: "error", since: 5 }, { title: "Résumé du build" }),
      running("d", { status: "done", since: 3 }),
    ]),
    true,
  );
  const message = (entry: (typeof entries)[number]) => entry.session.agent?.message ?? "";
  const ids = (found: typeof entries) => found.map((entry) => entry.session.id);

  it("finds every word of the query in the title, the project or the message", () => {
    expect(ids(searchInbox(entries, "", message))).toEqual(ids(entries));
    expect(ids(searchInbox(entries, "api", message))).toEqual(["b"]);
    expect(ids(searchInbox(entries, "SCHEMA which", message))).toEqual(["a"]);
    // Accents aside.
    expect(ids(searchInbox(entries, "resume", message))).toEqual(["c"]);
    expect(ids(searchInbox(entries, "schema api", message))).toEqual([]);
  });

  it("groups runs of one reason, in order", () => {
    expect(
      groupInbox(entries).map((group) => [group.reason, group.entries.map((e) => e.session.id)]),
    ).toEqual([
      ["waiting", ["b", "a"]],
      ["error", ["c"]],
      ["done", ["d"]],
    ]);
  });
});

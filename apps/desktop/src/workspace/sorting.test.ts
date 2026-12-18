import { describe, expect, it } from "vitest";

import type { Project } from "../lib/ipc";
import { defaultView } from "../test/fakeConfig";
import { session, workspace } from "../test/workspaceFixtures";
import { buildSidebar } from "./grouping";
import cases from "./sorting.cases.json";
import { arrange, recentRanking, sortModeOf } from "./sorting";

const app: Project = { key: "/work/app", name: "app", root: "/work/app", kind: "git" };
const api: Project = { key: "/work/api", name: "api", root: "/work/api", kind: "git" };

function shown(snapshot: ReturnType<typeof workspace>): string[] {
  return buildSidebar(arrange(snapshot, recentRanking(snapshot))).order;
}

describe("sorting by recent use", () => {
  it("sorts within each project, then the projects by their latest session", () => {
    const snapshot = workspace([
      session("s-1", { project: app, lastUsedAt: 1 }),
      session("s-2", { project: app, lastUsedAt: 5 }),
      session("s-x", { project: api, lastUsedAt: 9 }),
      session("s-y", { project: api, lastUsedAt: 2 }),
    ]);

    expect(shown(snapshot)).toEqual(["s-x", "s-y", "s-2", "s-1"]);
  });

  it("keeps the background commands last, sorted among themselves", () => {
    const snapshot = workspace([
      session("s-bg1", { kind: "background", project: api, lastUsedAt: 50 }),
      session("s-1", { project: app, lastUsedAt: 1 }),
      session("s-bg2", { kind: "background", project: app, lastUsedAt: 90 }),
      session("s-x", { project: api, lastUsedAt: 2 }),
    ]);

    // A background command of app, used last, does not bring app up.
    expect(shown(snapshot)).toEqual(["s-x", "s-1", "s-bg2", "s-bg1"]);
  });

  it("keeps the order of the user for sessions used at the same time", () => {
    const snapshot = workspace([
      session("s-c", { lastUsedAt: 7 }),
      session("s-a", { lastUsedAt: 7 }),
      session("s-b", { lastUsedAt: 7 }),
    ]);

    expect(shown(snapshot)).toEqual(["s-c", "s-a", "s-b"]);
    expect(arrange(snapshot, recentRanking(snapshot))).toBe(snapshot);
  });

  it("puts what a held ranking does not know first: it was just made or used", () => {
    const before = workspace([
      session("s-1", { project: app, lastUsedAt: 2 }),
      session("s-2", { project: app, lastUsedAt: 1 }),
    ]);
    const held = recentRanking(before);
    const after = workspace([
      ...before.sessions,
      session("s-new", { project: api, lastUsedAt: 0 }),
      session("s-3", { project: app, lastUsedAt: 0 }),
    ]);
    after.projects = [app, api];

    expect(buildSidebar(arrange(after, held)).order).toEqual(["s-new", "s-3", "s-1", "s-2"]);
  });

  it("reads the mode from the configuration, manual unless it says recent", () => {
    const config = defaultView().effective.config;
    expect(sortModeOf(config)).toBe("manual");
    expect(sortModeOf({ ...config, sidebar: { ...config.sidebar, sort: "recent" } })).toBe(
      "recent",
    );
    expect(sortModeOf(null)).toBe("manual");
    // From a Rust side that does not know the key yet.
    expect(sortModeOf({ ...config, sidebar: { width: 280, visible: true } } as never)).toBe(
      "manual",
    );
  });
});

describe("the cases shared with the Rust side (sorting.cases.json)", () => {
  for (const each of cases.cases) {
    it(each.name, () => {
      const project = (key: string): Project => ({
        key,
        name: key.split("/").at(-1) ?? key,
        root: key,
        kind: "git",
      });
      const snapshot = workspace(
        each.sessions.map((spec) =>
          session(spec.id, {
            kind: spec.kind as "shell" | "claude" | "background",
            project: project(spec.project),
            lastUsedAt: spec.lastUsedAt,
          }),
        ),
      );
      snapshot.projects = each.projects.map(project);

      expect(buildSidebar(snapshot).order).toEqual(each.manual);
      expect(shown(snapshot)).toEqual(each.recent);
    });
  }
});

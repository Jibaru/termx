import { act, fireEvent, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import type { AgentState, Project, Session } from "./lib/ipc";
import { flush, renderApp } from "./test/fakeWorkspace";
import { agentState, session, workspace } from "./test/workspaceFixtures";

/**
 * The filter of the sidebar (Ctrl+Shift+. on Linux) and the activity inbox
 * (Ctrl+Shift+L), with the workspace replaced.
 */

const app: Project = { key: "/work/app", name: "app", root: "/work/app", kind: "git" };
const api: Project = { key: "/work/api", name: "api", root: "/work/api", kind: "git" };

const ago = (seconds: number) => Date.now() - seconds * 1000;

const claude = (
  id: string,
  agent: (Partial<AgentState> & Pick<AgentState, "status">) | null,
  overrides: Partial<Session> = {},
) =>
  session(id, {
    kind: "claude",
    title: `Task ${id}`,
    state: { status: "running" },
    terminalId: 1,
    project: app,
    agent: agent ? agentState({ since: ago(60), ...agent }) : null,
    ...overrides,
  });

function press(init: KeyboardEventInit, target: EventTarget = document.body) {
  act(() => {
    target.dispatchEvent(
      new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }),
    );
  });
}

const cycleFilter = () => {
  press({ code: "Period", key: ">", ctrlKey: true, shiftKey: true });
};
const openInbox = () => {
  press({ code: "KeyL", key: "L", ctrlKey: true, shiftKey: true });
};

const rowIds = () =>
  screen.queryAllByTestId("session-row").map((row) => row.dataset.sessionId ?? "");

const SESSIONS = [
  claude("s-work", { status: "working", progress: 40 }),
  claude("s-perm", { status: "waitingForPermission", waitingSince: ago(30) }, { project: api }),
  claude("s-done", { status: "done", since: ago(10) }),
  claude("s-input", { status: "waitingForInput", waitingSince: ago(120) }),
  claude("s-error", { status: "error", since: ago(20) }, { project: api }),
  claude("s-seen", { status: "done", seen: true }),
  claude("s-quiet", null),
];

afterEach(() => {
  window.localStorage.clear();
});

describe("the filter of the sidebar", () => {
  it("cycles with its shortcut, shows a chip with the count, and clears on click", async () => {
    await renderApp(workspace(SESSIONS));
    expect(screen.queryByTestId("activity-filter-chip")).toBeNull();
    expect(rowIds()).toHaveLength(7);

    cycleFilter();
    const chip = screen.getByTestId("activity-filter-chip");
    expect(chip).toHaveAttribute("data-filter", "waiting");
    expect(chip).toHaveTextContent("Waiting2");
    // The groups keep their order: app, then api.
    expect(rowIds()).toEqual(["s-input", "s-perm"]);

    cycleFilter();
    expect(screen.getByTestId("activity-filter-chip")).toHaveAttribute("data-filter", "working");
    expect(rowIds()).toEqual(["s-work"]);

    cycleFilter();
    expect(screen.getByTestId("activity-filter-chip")).toHaveTextContent("Done or failed3");
    // Not seen first, in each group.
    expect(rowIds()).toEqual(["s-done", "s-seen", "s-error"]);

    cycleFilter();
    expect(screen.queryByTestId("activity-filter-chip")).toBeNull();
    expect(rowIds()).toHaveLength(7);

    cycleFilter();
    fireEvent.click(screen.getByTestId("activity-filter-chip"));
    expect(screen.queryByTestId("activity-filter-chip")).toBeNull();
    expect(rowIds()).toHaveLength(7);
  });

  it("says so when nothing matches", async () => {
    await renderApp(workspace([claude("s-1", { status: "idle" })]));
    cycleFilter();
    expect(screen.getByTestId("activity-filter-empty")).toHaveTextContent(
      "No session needs you right now.",
    );
  });
});

describe("the activity inbox", () => {
  it("lists waits (loud first), errors, unseen done, then progress", async () => {
    await renderApp(workspace(SESSIONS));
    openInbox();

    const inbox = screen.getByTestId("activity-inbox");
    expect(inbox).toHaveAccessibleName("Activity");
    const items = within(inbox).getAllByTestId("activity-item");
    expect(items.map((item) => item.dataset.sessionId)).toEqual([
      "s-perm",
      "s-input",
      "s-error",
      "s-done",
      "s-work",
    ]);
    const first = items[0];
    if (!first) throw new Error("no item");
    expect(first).toHaveTextContent("api");
    expect(first).toHaveTextContent("Task s-perm");
    expect(first).toHaveTextContent("Needs permission");
    expect(first).toHaveTextContent("30s");
    expect(first.querySelector("svg")?.dataset.shape).toBe("status-waitingForPermission");
    // The list has the keyboard, on the first one.
    const list = within(inbox).getByTestId("activity-list");
    expect(document.activeElement).toBe(list);
    expect(first).toHaveAttribute("aria-selected", "true");
  });

  it("moves with the arrows and Tab, opens with Enter and marks it seen", async () => {
    const view = await renderApp(workspace(SESSIONS));
    openInbox();
    const list = screen.getByTestId("activity-list");
    const selected = () =>
      screen
        .getAllByTestId("activity-item")
        .find((item) => item.getAttribute("aria-selected") === "true")?.dataset.sessionId;

    press({ key: "ArrowDown" }, list);
    expect(selected()).toBe("s-input");
    press({ key: "Tab" }, list);
    expect(selected()).toBe("s-error");
    press({ key: "Tab", shiftKey: true }, list);
    press({ key: "ArrowUp" }, list);
    expect(selected()).toBe("s-perm");
    // Wraps around.
    press({ key: "ArrowUp" }, list);
    expect(selected()).toBe("s-work");
    press({ key: "Home" }, list);
    press({ key: "ArrowDown" }, list);
    press({ key: "ArrowDown" }, list);
    expect(selected()).toBe("s-error");

    press({ key: "Enter" }, list);
    await flush();
    expect(screen.queryByTestId("activity-inbox")).toBeNull();
    expect(view.callsOf("showSession")).toEqual([[1, "s-error"]]);
  });

  it("marks seen a session already in the focused pane", async () => {
    // s-done is in the only pane.
    const view = await renderApp(
      workspace([claude("s-done", { status: "done" }), claude("s-2", null)]),
    );
    openInbox();
    press({ key: "Enter" }, screen.getByTestId("activity-list"));
    await flush();
    expect(view.callsOf("focusPane")).toEqual([[1]]);
  });

  it("updates live, keeps the selection on its session, and closes with Escape", async () => {
    const view = await renderApp(workspace(SESSIONS));
    openInbox();
    const list = screen.getByTestId("activity-list");
    press({ key: "ArrowDown" }, list);

    // A new wait, louder and older, comes first.
    view.update(claude("s-quiet", { status: "waitingForAuth", waitingSince: ago(600) }));
    const ids = screen.getAllByTestId("activity-item").map((item) => item.dataset.sessionId);
    expect(ids[0]).toBe("s-quiet");
    const selected = screen
      .getAllByTestId("activity-item")
      .find((item) => item.getAttribute("aria-selected") === "true");
    expect(selected?.dataset.sessionId).toBe("s-input");

    press({ key: "Escape" }, list);
    expect(screen.queryByTestId("activity-inbox")).toBeNull();
  });

  it("keeps the keyboard when empty, and closes with Escape or its shortcut", async () => {
    await renderApp(workspace([claude("s-1", { status: "idle" })]));
    openInbox();
    const list = screen.getByTestId("activity-list");
    expect(screen.getByTestId("activity-empty")).toBeVisible();
    // A hidden element cannot have the focus in a browser: the list stays shown.
    expect(list).not.toHaveAttribute("hidden");
    expect(list).toBeVisible();
    expect(document.activeElement).toBe(list);
    press({ key: "Escape" }, list);
    expect(screen.queryByTestId("activity-inbox")).toBeNull();

    // Pressed again, the shortcut closes it.
    openInbox();
    press(
      { code: "KeyL", key: "L", ctrlKey: true, shiftKey: true },
      screen.getByTestId("activity-list"),
    );
    expect(screen.queryByTestId("activity-inbox")).toBeNull();
  });

  it("keeps the keyboard when its last entry goes", async () => {
    const view = await renderApp(
      workspace([claude("s-1", { status: "waitingForInput", waitingSince: ago(5) })]),
    );
    openInbox();
    view.update(claude("s-1", { status: "working" }));
    const list = screen.getByTestId("activity-list");
    expect(screen.getByTestId("activity-empty")).toBeVisible();
    expect(list).toBeVisible();
    expect(document.activeElement).toBe(list);
    press({ key: "Escape" }, list);
    expect(screen.queryByTestId("activity-inbox")).toBeNull();
  });

  it("moves the selection to the row that took the place of one that left", async () => {
    const wait = (id: string, seconds: number) =>
      claude(id, { status: "waitingForInput", waitingSince: ago(seconds) });
    const view = await renderApp(workspace([wait("a", 30), wait("b", 20), wait("c", 10)]));
    openInbox();
    const list = screen.getByTestId("activity-list");
    const selected = () =>
      screen
        .getAllByTestId("activity-item")
        .find((item) => item.getAttribute("aria-selected") === "true")?.dataset.sessionId;
    press({ key: "ArrowDown" }, list);
    expect(selected()).toBe("b");

    view.update(claude("b", { status: "working" }));
    expect(selected()).toBe("c");
    // b waits again: the selection stays where it went.
    view.update(wait("b", 1));
    expect(selected()).toBe("c");
  });
});

import { act, fireEvent, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { Session } from "./lib/ipc";
import { UNDO_TOAST_MS } from "./components/UndoToast";
import { flush, renderApp } from "./test/fakeWorkspace";
import { session, singlePane, workspace } from "./test/workspaceFixtures";

/**
 * Undoing the close of a session (Ctrl+Shift+Z on Linux, or the toast),
 * and going back and forward through the sessions focused (Alt+Shift+Left
 * and Alt+Shift+Right).
 */

const dormant = (id: string, overrides: Partial<Session> = {}) =>
  session(id, { state: { status: "dormant" }, title: `Session ${id}`, ...overrides });

function press(init: KeyboardEventInit) {
  act(() => {
    document.body.dispatchEvent(
      new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }),
    );
  });
}

const closeShortcut = () => {
  press({ code: "KeyW", key: "W", ctrlKey: true, shiftKey: true });
};
const undoShortcut = () => {
  press({ code: "KeyZ", key: "Z", ctrlKey: true, shiftKey: true });
};
const back = () => {
  press({ code: "ArrowLeft", key: "ArrowLeft", altKey: true, shiftKey: true });
};
const forward = () => {
  press({ code: "ArrowRight", key: "ArrowRight", altKey: true, shiftKey: true });
};

afterEach(() => {
  vi.useRealTimers();
  window.localStorage.clear();
});

describe("undoing the close of a session", () => {
  it("offers a toast that reopens the session and resumes it", async () => {
    const closed = dormant("s-1", { kind: "claude", title: "Fix the login" });
    const view = await renderApp(workspace([closed, dormant("s-2")]), {
      responders: { reopenClosedSession: () => closed },
    });
    closeShortcut();
    await flush();
    expect(view.callsOf("closeSession")).toEqual([["s-1"]]);
    view.push({ removed: ["s-1"], sessionOrder: ["s-2"], layout: singlePane(null) });

    const toast = screen.getByTestId("undo-toast");
    expect(toast).toHaveTextContent("Session closed — Fix the login");
    expect(screen.getByTestId("undo-close")).toHaveAccessibleName(
      "Undo: reopen Fix the login (Ctrl+Shift+Z)",
    );
    // It takes nothing from the keyboard.
    expect(toast).not.toContainElement(document.activeElement as HTMLElement);

    fireEvent.click(screen.getByTestId("undo-close"));
    await flush();
    expect(view.callsOf("reopenClosedSession")).toEqual([["s-1"]]);
    expect(screen.queryByTestId("undo-toast")).toBeNull();
    // Resumed once the Rust side sends it back, shown in the focused pane,
    // in a new terminal: the one it had was let go of with it.
    const terminals = () => view.controllers.filter((each) => each.sessionId === "s-1");
    expect(terminals()).toHaveLength(1);
    view.push({ sessions: [closed], sessionOrder: ["s-1", "s-2"], layout: singlePane("s-1") });
    await flush();
    expect(terminals()).toHaveLength(2);
    expect(terminals()[0]?.dispose).toHaveBeenCalled();
    expect(terminals()[1]?.startDetached).toHaveBeenCalledWith("resume");
  });

  it("reopens the session closed last with its shortcut", async () => {
    const closed = dormant("s-1");
    const view = await renderApp(workspace([dormant("s-2")]), {
      responders: { reopenClosedSession: () => closed },
    });
    view.push({ sessions: [], sessionOrder: ["s-2"] });

    undoShortcut();
    await flush();
    expect(view.callsOf("reopenClosedSession")).toEqual([[null]]);
    view.push({ sessions: [closed], sessionOrder: ["s-1", "s-2"], layout: singlePane("s-1") });
    await flush();
    expect(view.of("s-1")?.startDetached).toHaveBeenCalledWith("resume");
  });

  it("brings a background command back waiting for Enter, as after a restart", async () => {
    const command = dormant("s-1", { kind: "background", command: "pnpm dev", title: "pnpm dev" });
    const view = await renderApp(workspace([command, dormant("s-2")]), {
      responders: { reopenClosedSession: () => command },
    });
    await act(async () => {
      await view.workbench.close("s-1");
    });
    view.push({ removed: ["s-1"], sessionOrder: ["s-2"], layout: singlePane(null) });
    fireEvent.click(screen.getByTestId("undo-close"));
    await flush();
    view.push({ sessions: [command], sessionOrder: ["s-1", "s-2"], layout: singlePane("s-1") });
    await flush();
    const terminal = view.controllers.filter((each) => each.sessionId === "s-1").at(-1);
    expect(terminal?.autoStart).toBe("dormant");
    expect(terminal?.startDetached).not.toHaveBeenCalled();
  });

  it("starts a reopened shell at once, without saying it waits", async () => {
    const shell = dormant("s-1");
    const view = await renderApp(workspace([shell, dormant("s-2")]), {
      responders: { reopenClosedSession: () => shell },
    });
    await act(async () => {
      await view.workbench.close("s-1");
    });
    view.push({ removed: ["s-1"], sessionOrder: ["s-2"], layout: singlePane(null) });
    undoShortcut();
    await flush();
    view.push({ sessions: [shell], sessionOrder: ["s-1", "s-2"], layout: singlePane("s-1") });
    await flush();
    const terminal = view.controllers.filter((each) => each.sessionId === "s-1").at(-1);
    // Made to resume, or resumed right after: never left waiting.
    expect(
      terminal?.autoStart === "resume" || terminal?.startDetached.mock.calls.length === 1,
    ).toBe(true);
  });

  it("never resumes a session termx does not resume", async () => {
    const elevated = dormant("s-1", {
      kind: "background",
      command: "sudo ./deploy.sh",
      resumeBlock: { kind: "elevated", message: "it runs through sudo" },
    });
    const view = await renderApp(workspace([dormant("s-2")]), {
      responders: { reopenClosedSession: () => elevated },
    });
    undoShortcut();
    await flush();
    view.push({ sessions: [elevated], sessionOrder: ["s-1", "s-2"], layout: singlePane("s-1") });
    await flush();
    expect(view.of("s-1")?.startDetached).not.toHaveBeenCalled();
  });

  it("says so when there is nothing to reopen", async () => {
    const view = await renderApp(workspace([dormant("s-2")]));
    undoShortcut();
    await flush();
    expect(view.callsOf("reopenClosedSession")).toEqual([[null]]);
    expect(screen.getByTestId("hint")).toHaveTextContent(
      "No session was closed in the last minute.",
    );
  });

  it("goes away on its own, or when dismissed", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const view = await renderApp(workspace([dormant("s-1"), dormant("s-2")]));
    await act(async () => {
      await view.workbench.close("s-1");
    });
    expect(screen.getByTestId("undo-toast")).toBeInTheDocument();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(UNDO_TOAST_MS + 10);
    });
    expect(screen.queryByTestId("undo-toast")).toBeNull();

    await act(async () => {
      await view.workbench.close("s-2");
    });
    fireEvent.click(
      within(screen.getByTestId("undo-toast")).getByRole("button", { name: "Dismiss" }),
    );
    expect(screen.queryByTestId("undo-toast")).toBeNull();
  });

  it("is not shown when closing failed", async () => {
    await renderApp(workspace([dormant("s-1")]), {
      responders: {
        closeSession: () => {
          // eslint-disable-next-line @typescript-eslint/only-throw-error -- Tauri rejects with the serialised error.
          throw { command: "session_close", kind: "internal", message: "no" };
        },
      },
    });
    closeShortcut();
    await flush();
    expect(screen.queryByTestId("undo-toast")).toBeNull();
  });
});

describe("going back and forward through the sessions focused", () => {
  const SESSIONS = [dormant("s-1"), dormant("s-2"), dormant("s-3")];

  it("follows the focus, skips closed sessions and says when there is nowhere to go", async () => {
    const view = await renderApp(workspace(SESSIONS));
    const focus = (id: string) => {
      view.push({ layout: singlePane(id) });
    };
    focus("s-2");
    focus("s-3");
    expect(view.workbench.history.list()).toEqual(["s-1", "s-2", "s-3"]);

    back();
    await flush();
    expect(view.callsOf("showSession").at(-1)).toEqual([1, "s-2"]);
    focus("s-2");
    back();
    await flush();
    expect(view.callsOf("showSession").at(-1)).toEqual([1, "s-1"]);
    focus("s-1");
    // The focus that follows a move adds nothing.
    expect(view.workbench.history.list()).toEqual(["s-1", "s-2", "s-3"]);

    // "s-2" was closed: forward goes to "s-3".
    view.push({ removed: ["s-2"], sessionOrder: ["s-1", "s-3"] });
    forward();
    await flush();
    expect(view.callsOf("showSession").at(-1)).toEqual([1, "s-3"]);
    focus("s-3");

    forward();
    await flush();
    expect(screen.getByTestId("hint")).toHaveTextContent("No later session to go to.");
  });
});

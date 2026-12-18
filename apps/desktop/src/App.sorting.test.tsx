import { act, fireEvent, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Project, Session, SessionId, WorkspaceSnapshot } from "./lib/ipc";
import { defaultView, fakeConfig } from "./test/fakeConfig";
import { flush, renderApp } from "./test/fakeWorkspace";
import { openFooterMenu } from "./test/footer";
import { UNDO_TOAST_MS } from "./components/UndoToast";
import { agentState, session, workspace } from "./test/workspaceFixtures";

/**
 * Sorting the sidebar by recent use (`sidebar.sort = "recent"`): the menu
 * and the palette that switch it, rows that wait for the user to leave the
 * sidebar before they move, and move with a spring, Cmd+1 to Cmd+9 counting
 * the rows shown, and a drag that goes back to the order of the user.
 */

const app: Project = { key: "/work/app", name: "app", root: "/work/app", kind: "git" };
const api: Project = { key: "/work/api", name: "api", root: "/work/api", kind: "git" };

const running = (id: string, overrides: Partial<Session> = {}) =>
  session(id, { state: { status: "running" }, terminalId: 1, title: id, ...overrides });

/**
 * In the order of the user: app (s-1, s-2, s-3), api (s-x), then a
 * background command. Used most recently: s-bg, s-2, s-3, s-1, s-x.
 */
function sessions(): Session[] {
  return [
    running("s-1", { project: app, lastUsedAt: 1_000 }),
    running("s-2", { project: app, lastUsedAt: 3_000 }),
    running("s-3", { project: app, lastUsedAt: 2_000 }),
    running("s-x", { project: api, cwd: "/work/api", lastUsedAt: 500 }),
    running("s-bg", { kind: "background", project: api, command: "pnpm dev", lastUsedAt: 9_000 }),
  ];
}

const MANUAL = ["s-1", "s-2", "s-3", "s-x", "s-bg"];
const RECENT = ["s-2", "s-3", "s-1", "s-x", "s-bg"];

function snapshot(): WorkspaceSnapshot {
  return workspace(sessions());
}

/** `config.toml` with `sidebar.sort` set. */
function sortedBy(sort: "manual" | "recent") {
  const view = defaultView("linux");
  view.effective.config.sidebar.sort = sort;
  return fakeConfig(view);
}

function rows(): HTMLElement[] {
  return screen.queryAllByTestId("session-row");
}

function order(): (string | undefined)[] {
  return rows().map((row) => row.dataset.sessionId);
}

function row(id: SessionId): HTMLElement {
  const found = rows().find((each) => each.dataset.sessionId === id);
  if (!found) throw new Error(`no row for ${id}`);
  return found;
}

function used(id: SessionId, at: number): Session {
  const found = sessions().find((each) => each.id === id);
  if (!found) throw new Error(`no session ${id}`);
  return { ...found, lastUsedAt: at };
}

function key(type: "keydown" | "keyup", init: KeyboardEventInit) {
  act(() => {
    window.dispatchEvent(new KeyboardEvent(type, { bubbles: true, cancelable: true, ...init }));
  });
}

function sidebar(): HTMLElement {
  return screen.getByTestId("sidebar");
}

afterEach(() => {
  vi.restoreAllMocks();
  window.localStorage.clear();
});

describe("the sort of the sidebar", () => {
  it("is manual by default, and the menu of the sidebar switches it", async () => {
    const config = sortedBy("manual");
    await renderApp(snapshot(), { config });
    expect(order()).toEqual(MANUAL);

    const menu = await openFooterMenu();
    expect(within(menu).getByRole("menuitemradio", { name: "Sort: Manual" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    fireEvent.click(within(menu).getByRole("menuitemradio", { name: "Sort: Recently Used" }));
    await flush();

    expect(config.callsOf("setConfig")).toEqual([
      [[{ op: "set", key: "sidebar.sort", value: "recent" }]],
    ]);
    expect(order()).toEqual(RECENT);
    const reopened = await openFooterMenu();
    expect(
      within(reopened).getByRole("menuitemradio", { name: "Sort: Recently Used" }),
    ).toHaveAttribute("aria-checked", "true");
  });

  it("is in the command palette", async () => {
    const config = sortedBy("recent");
    await renderApp(snapshot(), { config });
    expect(order()).toEqual(RECENT);

    act(() => {
      document.body.dispatchEvent(
        new KeyboardEvent("keydown", {
          bubbles: true,
          cancelable: true,
          code: "KeyP",
          key: "P",
          ctrlKey: true,
          shiftKey: true,
        }),
      );
    });
    fireEvent.change(screen.getByTestId("palette-input"), {
      target: { value: "sort the sidebar" },
    });
    const item = within(screen.getByTestId("palette-list"))
      .getAllByTestId("palette-item")
      .find((each) => each.dataset.key === "command:toggleSidebarSort");
    if (!item) throw new Error("the command is not in the palette");
    fireEvent.click(item);
    await flush();

    expect(config.callsOf("setConfig")).toEqual([
      [[{ op: "set", key: "sidebar.sort", value: "manual" }]],
    ]);
    expect(order()).toEqual(MANUAL);
  });

  it("follows the file when it is edited", async () => {
    const view = await renderApp(snapshot(), { config: sortedBy("manual") });
    view.editConfig((current) => {
      current.effective.config.sidebar.sort = "recent";
      return current;
    });
    expect(order()).toEqual(RECENT);
  });

  it("sorts the groups by their most recent session and keeps background commands last", async () => {
    const view = await renderApp(snapshot(), { config: sortedBy("recent") });

    view.update(used("s-x", 10_000));

    expect(order()).toEqual(["s-x", "s-2", "s-3", "s-1", "s-bg"]);
    const groups = screen.getAllByTestId("project-group");
    expect(groups.map((group) => group.dataset.projectKey)).toEqual(["/work/api", "/work/app"]);
    expect(groups.map((group) => group.getAttribute("aria-posinset"))).toEqual(["1", "2"]);
    expect(screen.getByTestId("background-group")).toHaveAttribute("aria-posinset", "3");
  });

  it("keeps the positions of the rows right for screen readers, and announces nothing", async () => {
    const view = await renderApp(snapshot(), { config: sortedBy("recent") });
    const live = () => document.querySelector('[aria-live="polite"]')?.textContent ?? "";
    const before = live();

    view.update(used("s-1", 10_000));

    expect(order()).toEqual(["s-1", "s-2", "s-3", "s-x", "s-bg"]);
    expect(
      ["s-1", "s-2", "s-3"].map((id) => [
        row(id).getAttribute("aria-posinset"),
        row(id).getAttribute("aria-setsize"),
      ]),
    ).toEqual([
      ["1", "3"],
      ["2", "3"],
      ["3", "3"],
    ]);
    expect(live()).toBe(before);
  });
});

describe("rows sorted by recent use", () => {
  it("wait for the pointer to leave the sidebar before they move", async () => {
    const view = await renderApp(snapshot(), { config: sortedBy("recent") });

    fireEvent.pointerEnter(sidebar());
    // The user clicks s-1: it is now the one used last, but stays put.
    view.update(used("s-1", 10_000));
    expect(order()).toEqual(RECENT);

    fireEvent.pointerLeave(sidebar());
    expect(order()).toEqual(["s-1", "s-2", "s-3", "s-x", "s-bg"]);
  });

  it("wait for the keyboard to leave the list of sessions", async () => {
    const view = await renderApp(snapshot(), { config: sortedBy("recent") });

    act(() => {
      row("s-3").focus();
    });
    fireEvent.keyDown(row("s-3"), { key: "ArrowUp" });
    view.update(used("s-1", 10_000));
    expect(order()).toEqual(RECENT);

    act(() => {
      screen.getByTestId("new-session-button").focus();
    });
    await flush();
    expect(order()).toEqual(["s-1", "s-2", "s-3", "s-x", "s-bg"]);
  });

  it("let go when the focused row goes away, though no blur says so", async () => {
    const view = await renderApp(snapshot(), { config: sortedBy("recent") });
    act(() => {
      row("s-3").focus();
    });
    fireEvent.keyDown(row("s-3"), { key: "Home" });
    act(() => {
      row("s-3").focus();
    });
    view.update(used("s-1", 10_000));
    expect(order()).toEqual(RECENT);

    // s-3 is closed elsewhere (a program, the menu): the focus is gone.
    view.push({ removed: ["s-3"], sessionOrder: ["s-1", "s-2", "s-x", "s-bg"] });
    await flush();
    expect(order()).toEqual(["s-1", "s-2", "s-x", "s-bg"]);
  });

  it("are not held by a click that leaves the focus on a row", async () => {
    const view = await renderApp(snapshot(), { config: sortedBy("recent") });
    // A dormant session clicked: its terminal takes no focus, the row keeps it.
    fireEvent.pointerDown(row("s-3"));
    act(() => {
      row("s-3").focus();
    });
    fireEvent.click(row("s-3"));
    view.update(used("s-3", 10_000));
    expect(order()).toEqual(["s-3", "s-2", "s-1", "s-x", "s-bg"]);
  });

  it("let go when the window loses the focus", async () => {
    const view = await renderApp(snapshot(), { config: sortedBy("recent") });
    fireEvent.pointerEnter(sidebar());
    view.update(used("s-1", 10_000));
    expect(order()).toEqual(RECENT);

    act(() => {
      window.dispatchEvent(new Event("blur"));
    });
    expect(order()).toEqual(["s-1", "s-2", "s-3", "s-x", "s-bg"]);
  });

  it("stay while the modifier of the jump shortcuts is held, which count the rows shown", async () => {
    const view = await renderApp(snapshot(), { config: sortedBy("recent") });

    key("keydown", { key: "Control", code: "ControlLeft", ctrlKey: true });
    view.update(used("s-1", 10_000));
    expect(order()).toEqual(RECENT);
    // The first row shown is s-2, whatever was used since.
    key("keydown", { code: "Digit1", key: "!", ctrlKey: true, shiftKey: true });
    await flush();
    expect(view.callsOf("showSession")).toEqual([[1, "s-2"]]);

    key("keyup", { key: "Control", code: "ControlLeft" });
    expect(order()).toEqual(["s-1", "s-2", "s-3", "s-x", "s-bg"]);
  });
});

describe("moving a session by hand while sorted by recent use", () => {
  /** Plays the Rust side: the order asked for arrives as a delta. */
  async function render() {
    const config = sortedBy("recent");
    let push: ((sessions: SessionId[], projects: string[]) => void) | null = null;
    const view = await renderApp(snapshot(), {
      config,
      responders: {
        setSessionOrder: (ids, keys) => {
          push?.(ids, keys);
        },
      },
    });
    push = (ids, keys) => {
      view.push({
        sessionOrder: ids,
        projects: keys.map((each) => (each === app.key ? app : api)),
      });
    };
    return { view, config };
  }

  it("keeps the order shown as the order of the user, switches to manual and says so", async () => {
    const { view, config } = await render();
    const dataTransfer = { setData: vi.fn(), effectAllowed: "", dropEffect: "" };

    // s-1 is shown last of its group; dropped after s-2, the first.
    fireEvent.dragStart(row("s-1"), { dataTransfer });
    fireEvent.dragOver(row("s-2"), { dataTransfer });
    fireEvent.drop(row("s-2"), { dataTransfer });
    await flush();

    expect(view.callsOf("setSessionOrder")).toEqual([[RECENT, ["/work/app", "/work/api"]]]);
    expect(config.callsOf("setConfig")).toEqual([
      [[{ op: "set", key: "sidebar.sort", value: "manual" }]],
    ]);
    expect(view.callsOf("reorderSession")).toEqual([["s-1", "s-3"]]);
    expect(order()).toEqual(RECENT);
    const toast = screen.getByTestId("sort-switched-toast");
    expect(toast).toHaveTextContent("Sorting switched to Manual");
    expect(toast).toHaveAttribute("role", "status");

    // Undo: sorted by recent use again, the order of the user as it was.
    fireEvent.click(within(toast).getByTestId("undo-sort-switch"));
    await flush();
    expect(config.callsOf("setConfig")[1]).toEqual([
      [{ op: "set", key: "sidebar.sort", value: "recent" }],
    ]);
    expect(view.callsOf("setSessionOrder")[1]).toEqual([MANUAL, ["/work/app", "/work/api"]]);
    expect(screen.queryByTestId("sort-switched-toast")).toBeNull();
  });

  it("puts the order of the user back when the sort cannot switch to manual", async () => {
    const { view, config } = await render();
    config.refuse({
      kind: "invalidValue",
      severity: "error",
      key: "sidebar.sort",
      message: "The file cannot be written.",
    } as never);
    const dataTransfer = { setData: vi.fn(), effectAllowed: "", dropEffect: "" };

    fireEvent.dragStart(row("s-1"), { dataTransfer });
    fireEvent.dragOver(row("s-2"), { dataTransfer });
    fireEvent.drop(row("s-2"), { dataTransfer });
    await flush();

    expect(view.callsOf("setSessionOrder")).toEqual([
      [RECENT, ["/work/app", "/work/api"]],
      [MANUAL, ["/work/app", "/work/api"]],
    ]);
    expect(view.callsOf("reorderSession")).toEqual([]);
    expect(screen.queryByTestId("sort-switched-toast")).toBeNull();
    expect(order()).toEqual(RECENT);
    expect(document.body).toHaveTextContent("The sort could not switch to Manual.");
  });

  it("waits behind the toast of a closed session before its time runs", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { view } = await render();
    const dataTransfer = { setData: vi.fn(), effectAllowed: "", dropEffect: "" };
    fireEvent.dragStart(row("s-1"), { dataTransfer });
    fireEvent.dragOver(row("s-2"), { dataTransfer });
    fireEvent.drop(row("s-2"), { dataTransfer });
    await flush();
    expect(screen.getByTestId("sort-switched-toast")).toBeInTheDocument();

    // A session is closed: its toast shows instead, for its whole time.
    await act(async () => {
      await view.workbench.close("s-x");
    });
    expect(screen.queryByTestId("sort-switched-toast")).toBeNull();
    act(() => {
      vi.advanceTimersByTime(UNDO_TOAST_MS + 100);
    });
    // The toast of the close is gone; this one shows, for its own time.
    expect(screen.getByTestId("sort-switched-toast")).toBeInTheDocument();
    act(() => {
      vi.advanceTimersByTime(UNDO_TOAST_MS + 100);
    });
    expect(screen.queryByTestId("sort-switched-toast")).toBeNull();
    vi.useRealTimers();
  });

  it("does the same for Move up and Alt+arrows", async () => {
    const { view, config } = await render();
    act(() => {
      row("s-3").focus();
    });
    fireEvent.keyDown(row("s-3"), { key: "ArrowUp", altKey: true });
    await flush();

    expect(view.callsOf("setSessionOrder")).toEqual([[RECENT, ["/work/app", "/work/api"]]]);
    expect(config.callsOf("setConfig")).toHaveLength(1);
    // s-3 is second as shown: it goes before s-2.
    expect(view.callsOf("reorderSession")).toEqual([["s-3", "s-2"]]);
  });

  it("only asks for the order of the user in manual", async () => {
    const view = await renderApp(snapshot(), { config: sortedBy("manual") });
    const dataTransfer = { setData: vi.fn(), effectAllowed: "", dropEffect: "" };
    fireEvent.dragStart(row("s-3"), { dataTransfer });
    fireEvent.dragOver(row("s-1"), { dataTransfer });
    fireEvent.drop(row("s-1"), { dataTransfer });
    await flush();

    expect(view.callsOf("setSessionOrder")).toEqual([]);
    expect(view.callsOf("reorderSession")).toEqual([["s-3", "s-2"]]);
    expect(screen.queryByTestId("sort-switched-toast")).toBeNull();
  });
});

describe("the move of the rows", () => {
  const ROW = 28;
  let animate: ReturnType<typeof vi.fn>;
  const original = Object.getOwnPropertyDescriptor(Element.prototype, "animate");

  afterEach(() => {
    if (original) Object.defineProperty(Element.prototype, "animate", original);
    else Reflect.deleteProperty(Element.prototype, "animate");
  });

  /** Each marked element is a row of 28 pixels, in the order of the document. */
  beforeEach(() => {
    vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (
      this: Element,
    ) {
      const all = [...document.querySelectorAll("[data-flip-key]")];
      const top = all.indexOf(this) * ROW;
      return { top, bottom: top + ROW, left: 0, right: 200, width: 200, height: ROW, x: 0, y: top };
    } as () => DOMRect);
    animate = vi.fn(() => ({ id: "", cancel: vi.fn() }));
    Object.defineProperty(Element.prototype, "animate", {
      value: animate,
      configurable: true,
      writable: true,
    });
  });

  /** The moves played, by element: the offset each starts from. */
  function moves(): Map<string, string> {
    const found = new Map<string, string>();
    for (const [index, call] of animate.mock.calls.entries()) {
      const keyframes = call[0] as Keyframe[];
      const first = keyframes[0]?.transform;
      if (typeof first !== "string" || !first.startsWith("translate(")) continue;
      const element = animate.mock.contexts[index] as Element;
      found.set(element.getAttribute("data-flip-key") ?? "?", first);
    }
    return found;
  }

  it("springs the rows to their new places, each from where it was", async () => {
    const view = await renderApp(snapshot(), { config: sortedBy("recent") });
    animate.mockClear();

    view.update(used("s-1", 10_000));

    // s-1 goes up two rows, s-2 and s-3 down one; nothing else moves.
    expect(moves()).toEqual(
      new Map([
        ["s:s-1", "translate(0.00px, 56.00px)"],
        ["s:s-2", "translate(0.00px, -28.00px)"],
        ["s:s-3", "translate(0.00px, -28.00px)"],
      ]),
    );
    const [keyframes, timing] = animate.mock.calls[0] as [Keyframe[], KeyframeAnimationOptions];
    expect(keyframes.at(-1)?.transform).toBe("translate(0.00px, 0.00px)");
    // About 300 ms, without bouncing past the place.
    expect(timing.duration).toBeGreaterThan(250);
    expect(timing.duration).toBeLessThan(350);
    const offsets = keyframes.map((frame) =>
      Number(/, (-?[\d.]+)px\)/.exec(String(frame.transform))?.[1]),
    );
    expect(Math.min(...offsets)).toBeGreaterThan(-1);
  });

  it("starts a move that interrupts another from where the row is drawn", async () => {
    const view = await renderApp(snapshot(), { config: sortedBy("recent") });
    view.update(used("s-1", 10_000));
    // s-1 is on its way up to row 1, still drawn 14 px below it.
    const s1 = row("s-1");
    const cancel = vi.fn();
    const halfway = { id: "termx-flip", cancel } as unknown as Animation;
    Object.defineProperty(s1, "getAnimations", {
      value: () => (cancel.mock.calls.length > 0 ? [] : [halfway]),
      configurable: true,
    });
    const all = () => [...document.querySelectorAll("[data-flip-key]")];
    Object.defineProperty(s1, "getBoundingClientRect", {
      configurable: true,
      value: () => {
        const top = all().indexOf(s1) * ROW + (cancel.mock.calls.length > 0 ? 0 : 14);
        return {
          top,
          bottom: top + ROW,
          left: 0,
          right: 200,
          width: 200,
          height: ROW,
          x: 0,
          y: top,
        };
      },
    });
    animate.mockClear();

    // s-3 is used now: s-1 goes back down one row, from where it is drawn.
    view.update(used("s-3", 20_000));

    expect(cancel).toHaveBeenCalled();
    // Drawn at 28 + 14 px, its new place is row 2 (56 px): it starts 14 px
    // above it, not 28 px from row 1 where it was going.
    expect(moves().get("s:s-1")).toBe("translate(0.00px, -14.00px)");
  });

  it("springs a group that moves, carrying its rows", async () => {
    const view = await renderApp(snapshot(), { config: sortedBy("recent") });
    animate.mockClear();

    view.update(used("s-x", 10_000));

    // api (one row) goes above app (three): the groups move, their rows
    // stay where they are within them.
    expect(moves()).toEqual(
      new Map([
        ["g:/work/api", `translate(0.00px, ${(4 * ROW).toFixed(2)}px)`],
        ["g:/work/app", `translate(0.00px, ${(-2 * ROW).toFixed(2)}px)`],
      ]),
    );
  });

  it("moves nothing with reduced motion: the rows are simply there", async () => {
    vi.spyOn(window, "matchMedia").mockImplementation((query: string) => {
      const list: Pick<
        MediaQueryList,
        "matches" | "media" | "onchange" | "addEventListener" | "removeEventListener"
      > = {
        matches: query.includes("reduce"),
        media: query,
        onchange: null,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      };
      return list as MediaQueryList;
    });
    const view = await renderApp(snapshot(), { config: sortedBy("recent") });
    animate.mockClear();

    view.update(used("s-1", 10_000));

    expect(order()).toEqual(["s-1", "s-2", "s-3", "s-x", "s-bg"]);
    expect(moves()).toEqual(new Map());
  });

  it("is not played when a filter hides rows", async () => {
    // s-1 waits for the user: the filter of waiting sessions shows it alone.
    const waiting = workspace(
      sessions().map((each) =>
        each.id === "s-1"
          ? { ...each, agent: agentState({ status: "waitingForInput", waitingSince: 1_000 }) }
          : each,
      ),
    );
    const view = await renderApp(waiting, { config: sortedBy("recent") });
    animate.mockClear();

    act(() => {
      view.workbench.cycleActivityFilter();
    });

    expect(order()).toEqual(["s-1"]);
    expect(moves()).toEqual(new Map());
  });

  it("is not played for an order changed by hand", async () => {
    const view = await renderApp(snapshot(), { config: sortedBy("manual") });
    animate.mockClear();

    view.push({ sessionOrder: ["s-3", "s-1", "s-2", "s-x", "s-bg"] });

    expect(order()).toEqual(["s-3", "s-1", "s-2", "s-x", "s-bg"]);
    expect(moves()).toEqual(new Map());
  });
});

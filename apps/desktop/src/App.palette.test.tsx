import { act, fireEvent, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import type { Project, Session } from "./lib/ipc";
import { flush, renderApp } from "./test/fakeWorkspace";
import { session, workspace } from "./test/workspaceFixtures";

/**
 * The command palette (Ctrl+Shift+K on Linux): finding and running
 * commands, going to a session, and changing a shortcut.
 */

const api: Project = { key: "/work/api", name: "api", root: "/work/api", kind: "git" };

const running = (id: string, overrides: Partial<Session> = {}) =>
  session(id, { state: { status: "running" }, terminalId: 1, ...overrides });

const SESSIONS = [
  running("s-1", { title: "Fix the login" }),
  running("s-2", { title: "dev server", project: api, kind: "background" }),
];

function press(
  init: KeyboardEventInit,
  target: EventTarget = document.activeElement ?? document.body,
) {
  act(() => {
    target.dispatchEvent(
      new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }),
    );
  });
}

const openPalette = () => {
  press({ code: "KeyP", key: "P", ctrlKey: true, shiftKey: true }, document.body);
};

function input(): HTMLInputElement {
  return screen.getByTestId<HTMLInputElement>("palette-input");
}

function type(text: string) {
  fireEvent.change(input(), { target: { value: text } });
}

function selected(): HTMLElement {
  const option = within(screen.getByTestId("palette-list"))
    .getAllByTestId("palette-item")
    .find((item) => item.getAttribute("aria-selected") === "true");
  if (!option) throw new Error("nothing is selected");
  return option;
}

afterEach(() => {
  window.localStorage.clear();
});

describe("the command palette", () => {
  it("opens with its shortcut, focused, listing commands with their shortcuts", async () => {
    await renderApp(workspace(SESSIONS));
    openPalette();

    const palette = screen.getByTestId("command-palette");
    expect(palette).toHaveAccessibleName("Command palette");
    expect(input()).toHaveFocus();
    const split = within(palette)
      .getAllByTestId("palette-item")
      .find((item) => item.dataset.key === "command:splitRight");
    expect(split).toHaveTextContent("Split right");
    expect(split).toHaveTextContent("Ctrl+Shift+D");
    // Its own shortcut closes it again.
    press({ code: "KeyP", key: "P", ctrlKey: true, shiftKey: true }, input());
    expect(screen.queryByTestId("command-palette")).toBeNull();
  });

  it("finds a command by a few letters, and runs it with Enter", async () => {
    const view = await renderApp(workspace(SESSIONS));
    openPalette();
    type("splt rgt");

    expect(selected().dataset.key).toBe("command:splitRight");
    expect(selected().querySelectorAll("mark").length).toBeGreaterThan(0);
    press({ key: "Enter", code: "Enter" });
    await flush();

    expect(screen.queryByTestId("command-palette")).toBeNull();
    expect(view.callsOf("splitPane")).toEqual([[1, "row"]]);
  });

  it("is a combobox with plain options", async () => {
    await renderApp(workspace(SESSIONS));
    openPalette();
    expect(input()).toHaveAttribute("aria-expanded", "true");
    // No control inside an option.
    for (const option of screen.getAllByRole("option")) {
      expect(option.querySelector("button, input, a")).toBeNull();
    }
    type("zzzzqq");
    expect(input()).toHaveAttribute("aria-expanded", "false");
  });

  it("moves with the arrows, wrapping around", async () => {
    await renderApp(workspace(SESSIONS));
    openPalette();
    type("split");
    expect(selected().dataset.key).toBe("command:splitRight");
    press({ key: "ArrowDown", code: "ArrowDown" });
    expect(selected().dataset.key).toBe("command:splitDown");
    press({ key: "ArrowDown", code: "ArrowDown" });
    expect(selected().dataset.key).toBe("command:splitRight");
    press({ key: "ArrowUp", code: "ArrowUp" });
    expect(selected().dataset.key).toBe("command:splitDown");
    expect(input()).toHaveAttribute("aria-activedescendant", selected().id);
  });

  it("goes to a session found by its title or its project", async () => {
    const view = await renderApp(workspace(SESSIONS));
    openPalette();
    type("dev serv");
    expect(selected().dataset.key).toBe("session:s-2");
    expect(selected()).toHaveTextContent("Go to session");
    expect(selected()).toHaveTextContent("api");
    press({ key: "Enter", code: "Enter" });
    await flush();

    expect(view.callsOf("showSession")).toEqual([[1, "s-2"]]);
  });

  it("says when nothing matches", async () => {
    await renderApp(workspace(SESSIONS));
    openPalette();
    type("zzzzqq");
    expect(screen.getByTestId("palette-empty")).toHaveTextContent("No command or session matches.");
    press({ key: "Enter", code: "Enter" });
    expect(screen.getByTestId("command-palette")).toBeInTheDocument();
  });

  it("closes with Escape and gives the keyboard back where it was", async () => {
    await renderApp(workspace(SESSIONS));
    const before = screen.getByTestId("new-session-button");
    act(() => {
      before.focus();
    });
    openPalette();
    expect(input()).toHaveFocus();
    press({ key: "Escape", code: "Escape" });

    expect(screen.queryByTestId("command-palette")).toBeNull();
    expect(before).toHaveFocus();
  });
});

describe("the look of the palette", () => {
  it("is a panel without a heading, with the results in groups", async () => {
    await renderApp(workspace(SESSIONS));
    openPalette();
    const palette = screen.getByTestId("command-palette");
    expect(within(palette).queryByRole("heading")).toBeNull();
    const groups = within(palette).getAllByTestId("palette-group");
    expect(groups.map((group) => group.getAttribute("aria-labelledby"))).toEqual([
      "palette-group-command",
      "palette-group-session",
    ]);
    expect(groups[1]).toHaveAccessibleName("Sessions");
    // A session found by its title leads the list, in its group.
    type("dev serv");
    expect(within(palette).getAllByTestId("palette-group")[0]).toHaveAccessibleName("Sessions");
  });

  it("moves across the groups in the order they are shown", async () => {
    await renderApp(workspace(SESSIONS));
    openPalette();
    const shown = within(screen.getByTestId("palette-list"))
      .getAllByTestId("palette-item")
      .map((item) => item.dataset.key);
    const last = shown.at(-1);
    // Up from the first goes to the last row shown: the last session.
    press({ key: "ArrowUp", code: "ArrowUp" });
    expect(selected().dataset.key).toBe(last);
    expect(last).toBe("session:s-2");
  });

  it("shows the go-to-session key at the end of a session", async () => {
    await renderApp(workspace(SESSIONS));
    openPalette();
    type("fix the login");
    expect(selected().dataset.key).toBe("session:s-1");
    expect(selected().querySelector(".panel-row-shortcut")?.textContent).toMatch(
      /^Ctrl\+Shift\+\d$/,
    );
  });

  it("has a bar of actions with their keys", async () => {
    const view = await renderApp(workspace(SESSIONS));
    openPalette();
    const bar = screen.getByTestId("palette-actions");
    expect(bar).toHaveTextContent("Enter");
    expect(bar).toHaveTextContent("Ctrl+Enter");
    expect(bar).toHaveTextContent("Change Shortcut");
    expect(bar).toHaveTextContent("Esc");
    type("split right");
    expect(screen.getByTestId("palette-run")).toHaveTextContent("Run");
    expect(screen.getByTestId("palette-change")).toBeEnabled();
    // A session is opened, and has no shortcut to change.
    type("dev serv");
    expect(screen.getByTestId("palette-run")).toHaveTextContent("Open");
    expect(screen.getByTestId("palette-change")).toBeDisabled();
    fireEvent.click(screen.getByTestId("palette-run"));
    await flush();
    expect(view.callsOf("showSession")).toEqual([[1, "s-2"]]);

    openPalette();
    fireEvent.click(screen.getByTestId("palette-close"));
    expect(screen.queryByTestId("command-palette")).toBeNull();
  });
});

describe("changing a shortcut from the palette", () => {
  const record = async () => {
    const view = await renderApp(workspace(SESSIONS));
    openPalette();
    type("split right");
    press({ key: "Enter", code: "Enter", ctrlKey: true });
    return view;
  };

  it("records the next chord and writes it as the settings do", async () => {
    const view = await record();
    // The field keeps the keyboard, and takes no text meanwhile.
    expect(input()).toHaveFocus();
    expect(input()).not.toBeDisabled();
    expect(input()).toHaveAttribute("readonly");
    expect(screen.getByTestId("palette-recording")).toHaveTextContent(
      "Press the new shortcut for “Split right”",
    );
    expect(selected()).toHaveAttribute("data-recording", "true");
    // A modifier alone waits for the rest of the chord.
    press({ key: "Control", code: "ControlLeft", ctrlKey: true });
    expect(screen.getByTestId("palette-recording")).toBeInTheDocument();
    press({ key: "M", code: "KeyM", ctrlKey: true, shiftKey: true });
    await flush();

    expect(view.config.callsOf("setConfig")).toEqual([
      [[{ op: "set", key: "keybindings.split_right", value: "shift+mod+m" }]],
    ]);
    expect(screen.getByTestId("palette-message")).toHaveTextContent(
      "Shortcut of “Split right” changed.",
    );
    expect(screen.queryByTestId("palette-recording")).toBeNull();
    expect(input()).toHaveFocus();
    // Still open, to change another or run one.
    expect(screen.getByTestId("command-palette")).toBeInTheDocument();
  });

  it("is also started from the button of the selected command", async () => {
    await renderApp(workspace(SESSIONS));
    openPalette();
    type("split right");
    fireEvent.click(screen.getByTestId("palette-change"));
    expect(screen.getByTestId("palette-recording")).toBeInTheDocument();
  });

  it("cancels with Escape, without closing the palette", async () => {
    const view = await record();
    press({ key: "Escape", code: "Escape" }, document.body);
    expect(screen.queryByTestId("palette-recording")).toBeNull();
    expect(screen.getByTestId("command-palette")).toBeInTheDocument();
    expect(view.config.callsOf("setConfig")).toEqual([]);
  });

  it("warns that the chord is taken, and swaps the two on Swap", async () => {
    const view = await record();
    // Ctrl+Shift+E is "Split down".
    press({ key: "E", code: "KeyE", ctrlKey: true, shiftKey: true }, document.body);
    const conflict = screen.getByTestId("palette-conflict");
    expect(conflict).toHaveTextContent("Ctrl+Shift+E is the shortcut of “Split down”.");
    expect(conflict).toHaveTextContent("“Split down” gets Ctrl+Shift+D");
    expect(screen.getByTestId("palette-swap")).toHaveFocus();
    expect(view.config.callsOf("setConfig")).toEqual([]);

    fireEvent.click(screen.getByTestId("palette-swap"));
    await flush();
    // On this platform only, where they conflict.
    expect(view.config.callsOf("setConfig")).toEqual([
      [
        [
          { op: "set", key: "keybindings.split_right", value: { linux: "ctrl+shift+e" } },
          { op: "set", key: "keybindings.split_down", value: { linux: "ctrl+shift+d" } },
        ],
      ],
    ]);
    expect(screen.queryByTestId("palette-conflict")).toBeNull();
  });

  it("changes nothing on Cancel or Escape in the warning", async () => {
    const view = await record();
    press({ key: "E", code: "KeyE", ctrlKey: true, shiftKey: true }, document.body);
    fireEvent.click(screen.getByTestId("palette-cancel"));
    expect(screen.queryByTestId("palette-conflict")).toBeNull();
    expect(input()).toHaveFocus();

    press({ key: "Enter", code: "Enter", ctrlKey: true });
    press({ key: "E", code: "KeyE", ctrlKey: true, shiftKey: true }, document.body);
    press({ key: "Escape", code: "Escape" }, screen.getByTestId("palette-swap"));
    expect(screen.queryByTestId("palette-conflict")).toBeNull();
    // The palette stays open.
    expect(screen.getByTestId("command-palette")).toBeInTheDocument();
    expect(view.config.callsOf("setConfig")).toEqual([]);
  });

  it("tries the chord for this platform alone, and shows why when it is refused", async () => {
    const view = await record();
    view.config.refuse({
      severity: "error",
      kind: "keybinding",
      file: "config.toml",
      key: "keybindings.split_right",
      line: null,
      column: null,
      message: '"mod+shift+m" is kept for the program in the terminal',
    });
    press({ key: "M", code: "KeyM", ctrlKey: true, shiftKey: true }, document.body);
    await flush();

    expect(view.config.callsOf("setConfig")).toEqual([
      [[{ op: "set", key: "keybindings.split_right", value: "shift+mod+m" }]],
      [[{ op: "set", key: "keybindings.split_right", value: { linux: "ctrl+shift+m" } }]],
    ]);
    expect(screen.getByTestId("palette-message")).toHaveTextContent("kept for the program");
    expect(screen.getByTestId("palette-message")).toHaveAttribute("role", "alert");
  });
});

describe("clearing the scrollback", () => {
  it("clears the terminal of the focused pane with its shortcut", async () => {
    const view = await renderApp(workspace(SESSIONS));
    press({ code: "KeyK", key: "K", ctrlKey: true, shiftKey: true }, document.body);
    expect(view.of("s-1")?.clearScrollback).toHaveBeenCalledTimes(1);
    expect(view.of("s-2")?.clearScrollback ?? { mock: { calls: [] } }).toMatchObject({
      mock: { calls: [] },
    });
  });
});

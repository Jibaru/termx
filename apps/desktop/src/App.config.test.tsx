import { act, fireEvent, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import type { Session } from "./lib/ipc";
import { flush, renderApp } from "./test/fakeWorkspace";
import { defaultView, fakeConfig } from "./test/fakeConfig";
import { session, singlePane, workspace } from "./test/workspaceFixtures";

const running = (id: string, overrides: Partial<Session> = {}) =>
  session(id, { state: { status: "running" }, terminalId: 7, ...overrides });

function key(target: EventTarget, init: KeyboardEventInit) {
  const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  act(() => {
    target.dispatchEvent(event);
  });
  return event;
}

function cssVariable(name: string): string {
  return document.documentElement.style.getPropertyValue(name);
}

const shown = () => workspace([running("s-1")], { layout: singlePane("s-1") });

describe("config.toml in the window", () => {
  it("applies a change of the file at once: colours, terminals, keys, sidebar", async () => {
    const view = await renderApp(shown());
    expect(cssVariable("--color-bg")).toBe("#18181b");

    view.editConfig((config) => {
      const light = config.effective.themes.dark;
      light.ui.bg = "#ffffff";
      light.terminal.background = "#fefefe";
      config.effective.config.font.size = 20;
      config.effective.config.sidebar.width = 333;
      config.effective.keybindings.newSession = { code: "KeyY", ctrl: true, shift: true };
      return config;
    });

    expect(cssVariable("--color-bg")).toBe("#ffffff");
    const terminals = view.store.getConfig();
    expect(terminals.fontSize).toBe(20);
    expect(terminals.theme.background).toBe("#fefefe");
    // Terminals that exist take it as they run.
    const controller = view.controllers[0];
    expect(controller?.setConfig).toHaveBeenLastCalledWith(terminals);
    expect(controller?.dispose).not.toHaveBeenCalled();
    expect(
      document.querySelector<HTMLElement>(".app-shell")?.style.getPropertyValue("--sidebar-width"),
    ).toBe("333px");

    key(window, { code: "KeyT", ctrlKey: true, shiftKey: true });
    expect(screen.queryByTestId("new-session-dialog")).toBeNull();
    key(window, { code: "KeyY", ctrlKey: true, shiftKey: true });
    expect(screen.getByTestId("new-session-dialog")).toBeInTheDocument();
  });

  it("paints the pane around the terminal in the theme, and again when it changes", async () => {
    const terminalHost = () => screen.getByTestId("terminal-host");
    const paneBackground = () => terminalHost().style.getPropertyValue("--terminal-background");

    // A light theme from the start: no dark frame around the terminal.
    const initial = defaultView();
    initial.effective.themes.dark.terminal.background = "#ffffff";
    const view = await renderApp(shown(), { config: fakeConfig(initial) });
    expect(paneBackground()).toBe("#ffffff");
    expect(view.store.getConfig().theme.background).toBe("#ffffff");

    // A change of theme, or of the file, reaches the pane as it is shown.
    view.editConfig((config) => {
      config.effective.themes.dark.terminal.background = "#fdf6e3";
      return config;
    });
    expect(paneBackground()).toBe("#fdf6e3");
    expect(terminalHost().style.getPropertyValue("--terminal-padding-x")).toBe("6px");
    expect(terminalHost().style.getPropertyValue("--terminal-padding-y")).toBe("4px");
  });

  it("starts with the sidebar the file hides, and keeps the width it is dragged to", async () => {
    const initial = defaultView();
    initial.effective.config.sidebar.visible = false;
    const view = await renderApp(shown(), { config: fakeConfig(initial) });
    expect(screen.getByTestId("show-sidebar")).toBeInTheDocument();

    fireEvent.click(screen.getByTestId("show-sidebar"));
    view.workbench.saveSidebarWidth(301.4);
    await flush();
    expect(view.config.callsOf("setConfig")).toEqual([
      [[{ op: "set", key: "sidebar.width", value: 301 }]],
    ]);
  });

  it("keeps the previous settings and says where the error is", async () => {
    const view = await renderApp(shown());
    view.editConfig((config) => ({
      ...config,
      errors: [
        {
          severity: "error",
          kind: "invalid",
          file: "config.toml",
          key: "font.size",
          line: 3,
          column: 8,
          message: 'expected a number from 6 to 72, found the string "big"',
        },
      ],
    }));

    const banner = screen.getByTestId("config-banner");
    expect(banner).toHaveAttribute("data-tone", "error");
    expect(banner).toHaveTextContent("termx keeps the previous settings");
    expect(banner).toHaveTextContent(
      'config.toml:3:8: font.size: expected a number from 6 to 72, found the string "big"',
    );
    expect(view.store.getConfig().fontSize).toBe(14);

    fireEvent.click(within(banner).getByTestId("config-banner-open"));
    expect(view.config.callsOf("openConfigFile")).toHaveLength(1);
    fireEvent.click(within(banner).getByRole("button", { name: "Dismiss" }));
    expect(screen.queryByTestId("config-banner")).toBeNull();

    // Fixed: nothing to say.
    view.editConfig((config) => ({ ...config, errors: [] }));
    expect(screen.queryByTestId("config-banner")).toBeNull();
  });

  it("says when a key is ignored, with the one that was meant", async () => {
    const view = await renderApp(shown());
    view.editConfig((config) => ({
      ...config,
      warnings: [
        {
          severity: "warning",
          kind: "unknownKey",
          file: "config.toml",
          key: "font.szie",
          line: 2,
          column: 1,
          message: 'termx has no option "font.szie": it is ignored. Did you mean "font.size"?',
        },
      ],
    }));
    const banner = screen.getByTestId("config-banner");
    expect(banner).toHaveAttribute("data-tone", "warn");
    expect(banner).toHaveTextContent('Did you mean "font.size"?');
  });
});

describe("the settings", () => {
  it("open with Ctrl+, and from the menu", async () => {
    const view = await renderApp(shown());
    act(() => {
      view.events.menu?.("openSettings");
    });
    expect(screen.getByTestId("settings")).toBeInTheDocument();
    fireEvent.keyDown(screen.getByTestId("settings"), { key: "Escape" });
    expect(screen.queryByTestId("settings")).toBeNull();

    key(window, { code: "Comma", ctrlKey: true });
    expect(screen.getByTestId("settings")).toBeInTheDocument();
  });

  it("write the key they change, and reset it to the default", async () => {
    const view = await renderApp(shown());
    act(() => {
      view.workbench.openSettings();
    });
    fireEvent.click(screen.getByTestId("settings-section-font"));
    const size = screen.getByLabelText("Font size");
    fireEvent.change(size, { target: { value: "16" } });
    fireEvent.blur(size);
    await flush();
    expect(view.config.callsOf("setConfig")).toEqual([
      [[{ op: "set", key: "font.size", value: 16 }]],
    ]);
    expect(view.store.getConfig().fontSize).toBe(16);

    fireEvent.click(screen.getByTestId("setting-font-size-reset"));
    await flush();
    expect(view.config.callsOf("setConfig").at(-1)).toEqual([[{ op: "unset", key: "font.size" }]]);

    // Out of range: said here, and not sent.
    fireEvent.change(size, { target: { value: "200" } });
    fireEvent.blur(size);
    await flush();
    expect(screen.getByTestId("setting-font-size-problem")).toHaveTextContent("From 6 to 72.");
    expect(view.config.callsOf("setConfig")).toHaveLength(2);
  });

  it("choose from the lists the schema gives, and the themes", async () => {
    const view = await renderApp(shown());
    act(() => {
      view.workbench.openSettings();
    });
    await flush();
    fireEvent.click(within(screen.getByTestId("theme-termx-light")).getByRole("radio"));
    await flush();
    fireEvent.click(screen.getByTestId("settings-section-terminal"));
    // Three short choices: a segmented control.
    const renderer = screen.getByRole("radiogroup", { name: "Renderer" });
    fireEvent.click(within(renderer).getByRole("radio", { name: "dom" }));
    // A switch.
    expect(screen.getByRole("switch", { name: "Copy on select" })).not.toBeChecked();
    fireEvent.click(screen.getByLabelText("Copy on select"));
    await flush();
    expect(view.config.callsOf("setConfig")).toEqual([
      [[{ op: "set", key: "theme", value: "termx-light" }]],
      [[{ op: "set", key: "terminal.renderer", value: "dom" }]],
      [[{ op: "set", key: "terminal.copy_on_select", value: true }]],
    ]);
    // A theme that cannot be read cannot be chosen.
    expect(within(screen.getByTestId("settings")).queryByTestId("theme-broken")).toBeNull();
  });

  it("capture a key chord, and say why one is refused", async () => {
    const view = await renderApp(shown());
    act(() => {
      view.workbench.openSettings();
    });
    fireEvent.click(screen.getByTestId("settings-section-keybindings"));
    const row = screen.getByTestId("binding-split_right");
    expect(row).toHaveTextContent("Ctrl+Shift+D");

    fireEvent.click(screen.getByTestId("binding-split_right-change"));
    key(window, { key: "Control", code: "ControlLeft", ctrlKey: true });
    // An input method composing: not a chord, and left to it.
    const composing = new KeyboardEvent("keydown", {
      key: "Process",
      code: "KeyK",
      isComposing: true,
      bubbles: true,
      cancelable: true,
    });
    act(() => {
      window.dispatchEvent(composing);
    });
    expect(composing.defaultPrevented).toBe(false);
    key(window, { key: "J", code: "KeyJ", ctrlKey: true, shiftKey: true });
    await flush();
    expect(view.config.callsOf("setConfig")).toEqual([
      [[{ op: "set", key: "keybindings.split_right", value: "shift+mod+j" }]],
    ]);
    // The dialog is still open: the keys went to the capture only.
    expect(screen.getByTestId("settings")).toBeInTheDocument();

    view.config.refuse({
      severity: "error",
      kind: "keybinding",
      file: "config.toml",
      key: "keybindings.split_right",
      line: null,
      column: null,
      message: '"ctrl+r" is kept for the program in the terminal',
    });
    fireEvent.click(screen.getByTestId("binding-split_right-change"));
    key(window, { key: "r", code: "KeyR", ctrlKey: true });
    await flush();
    expect(screen.getByTestId("binding-split_right")).toHaveTextContent(
      "kept for the program in the terminal",
    );

    // Escape cancels, and leaves the dialog open.
    fireEvent.click(screen.getByTestId("binding-split_right-change"));
    key(window, { key: "Escape", code: "Escape" });
    expect(screen.getByTestId("settings")).toBeInTheDocument();
    expect(screen.getByTestId("binding-split_right-change")).toHaveTextContent("Change");
  });

  it("draw each kind of option with its control: a pop-up button, a stepper", async () => {
    const view = await renderApp(shown());
    act(() => {
      view.workbench.openSettings();
    });
    // Six choices: a pop-up button.
    fireEvent.click(screen.getByTestId("settings-section-log"));
    const level = screen.getByLabelText("Log level");
    expect(level.tagName).toBe("SELECT");
    fireEvent.change(level, { target: { value: "debug" } });
    await flush();

    // A number: a field and a stepper, a step at a time, within the range.
    fireEvent.click(screen.getByTestId("settings-section-font"));
    const before = view.store.getConfig().fontSize;
    fireEvent.click(screen.getByRole("button", { name: "Increase Font size" }));
    await flush();
    expect(view.config.callsOf("setConfig")).toEqual([
      [[{ op: "set", key: "log.level", value: "debug" }]],
      [[{ op: "set", key: "font.size", value: before + 1 }]],
    ]);
  });

  it("move the choice of a segmented control with the arrows", async () => {
    const view = await renderApp(shown());
    act(() => {
      view.workbench.openSettings();
    });
    fireEvent.click(screen.getByTestId("settings-section-terminal"));
    const style = screen.getByRole("radiogroup", { name: "Cursor style" });
    const checked = within(style).getByRole("radio", { checked: true });
    // One tab stop: the choice made.
    expect(
      within(style)
        .getAllByRole("radio")
        .filter((radio) => radio.tabIndex === 0),
    ).toEqual([checked]);
    fireEvent.keyDown(checked, { key: "ArrowRight" });
    await flush();
    const sent = view.config.callsOf("setConfig");
    expect(sent).toEqual([
      [[expect.objectContaining({ op: "set", key: "terminal.cursor_style" })]],
    ]);
  });

  it("find options by a search, and go to their section", async () => {
    const view = await renderApp(shown());
    act(() => {
      view.workbench.openSettings();
    });
    const search = screen.getByTestId("settings-search");
    fireEvent.change(search, { target: { value: "scrollback" } });
    // Only the section with it, showing only it.
    expect(
      screen
        .getAllByRole("button", { name: /./ })
        .some((b) => b.dataset.testid === "settings-section-font"),
    ).toBe(false);
    expect(screen.getByTestId("settings-section-terminal")).toHaveAttribute("aria-current", "page");
    expect(screen.getByTestId("setting-terminal-scrollback")).toBeInTheDocument();
    expect(screen.queryByTestId("setting-terminal-renderer")).toBeNull();

    fireEvent.change(search, { target: { value: "zzzzqq" } });
    expect(screen.getByTestId("settings-search-empty")).toHaveTextContent("No Results");
    fireEvent.change(search, { target: { value: "" } });
    expect(screen.getByTestId("settings-section-font")).toBeInTheDocument();
  });

  it("step from a value typed and not yet written, in one write", async () => {
    const view = await renderApp(shown());
    act(() => {
      view.workbench.openSettings();
    });
    fireEvent.click(screen.getByTestId("settings-section-font"));
    const size = screen.getByLabelText("Font size");
    act(() => {
      size.focus();
    });
    fireEvent.change(size, { target: { value: "20" } });
    const up = screen.getByRole("button", { name: "Increase Font size" });
    // A press on the stepper leaves the focus in the field: no blur.
    expect(fireEvent.mouseDown(up)).toBe(false);
    fireEvent.click(up);
    await flush();
    // The field loses the focus later: nothing more is written.
    fireEvent.blur(size);
    await flush();
    expect(view.config.callsOf("setConfig")).toEqual([
      [[{ op: "set", key: "font.size", value: 21 }]],
    ]);
  });

  it("step with Up and Down in the field as the stepper does, and write at once", async () => {
    const view = await renderApp(shown());
    act(() => {
      view.workbench.openSettings();
    });
    fireEvent.click(screen.getByTestId("settings-section-preview"));
    const delay = screen.getByRole("spinbutton", { name: /delay/i });
    const before = Number((delay as HTMLInputElement).value);
    fireEvent.keyDown(delay, { key: "ArrowUp" });
    await flush();
    // 100 to 3000 ms: a step of 10, as the stepper.
    expect(view.config.callsOf("setConfig")).toEqual([
      [[{ op: "set", key: "preview.hover_delay_ms", value: before + 10 }]],
    ]);
  });

  it("keep an option with a problem in sight whatever the search", async () => {
    const view = await renderApp(shown());
    act(() => {
      view.workbench.openSettings();
    });
    fireEvent.click(screen.getByTestId("settings-section-font"));
    const size = screen.getByLabelText("Font size");
    fireEvent.change(size, { target: { value: "200" } });
    fireEvent.blur(size);
    await flush();
    fireEvent.change(screen.getByTestId("settings-search"), { target: { value: "family" } });
    expect(screen.getByTestId("setting-font-family")).toBeInTheDocument();
    // Not found by the search, but it has a problem: still shown, with it.
    expect(screen.getByTestId("setting-font-size-problem")).toHaveTextContent("From 6 to 72.");
    expect(screen.queryByTestId("setting-font-line_height")).toBeNull();
  });

  it("go to the ends of a segmented control with Home and End", async () => {
    const view = await renderApp(shown());
    act(() => {
      view.workbench.openSettings();
    });
    fireEvent.click(screen.getByTestId("settings-section-terminal"));
    const style = screen.getByRole("radiogroup", { name: "Cursor style" });
    expect(style).toHaveAttribute("aria-describedby", "setting-terminal-cursor_style-help");
    fireEvent.keyDown(within(style).getByRole("radio", { checked: true }), { key: "End" });
    await flush();
    expect(view.config.callsOf("setConfig")).toEqual([
      [[{ op: "set", key: "terminal.cursor_style", value: "bar" }]],
    ]);
  });
});

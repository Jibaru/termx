import { act, fireEvent, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";

import { fakeClaude, INSTALLED } from "../test/fakeClaude";
import { flush, renderApp } from "../test/fakeWorkspace";
import { fakeUpdates } from "../test/fakeUpdates";
import { chooseInFooterMenu, openFooterMenu, openNotifications } from "../test/footer";
import { recordIPC } from "../test/ipcRecorder";
import { session, workspace } from "../test/workspaceFixtures";

const shell = () => workspace([session("s-1", { state: { status: "running" }, terminalId: 1 })]);

afterEach(() => {
  window.localStorage.clear();
});

function footer(): HTMLElement {
  const element = document.querySelector<HTMLElement>(".sidebar-footer");
  if (!element) throw new Error("no sidebar footer");
  return element;
}

describe("the sidebar footer, collapsed", () => {
  it("is two lines: the name and version with its buttons, and the integration", async () => {
    await renderApp(shell());

    const bar = footer().querySelector<HTMLElement>(".footer-bar");
    if (!bar) throw new Error("no footer bar");
    expect(within(bar).getByRole("heading", { level: 1, name: "termx" })).toBeInTheDocument();
    expect(bar).toHaveTextContent("core v0.0.0");
    expect(within(bar).getByRole("button", { name: "Check for updates" })).toBeInTheDocument();
    expect(within(bar).getByRole("button", { name: "Notifications: on" })).toBeInTheDocument();
    expect(within(bar).getByRole("button", { name: "More actions" })).toBeInTheDocument();
    expect(screen.getByTestId("claude-status")).toHaveTextContent("Claude Code");
    expect(screen.getByTestId("claude-configure")).toHaveAccessibleName(
      "Configure termx with Claude",
    );

    // Nothing else until it is asked for.
    expect(screen.queryByTestId("notify-waiting")).toBeNull();
    expect(screen.queryByRole("menuitem")).toBeNull();
    expect(screen.queryByTestId("notify-denied")).toBeNull();
    expect(screen.queryByTestId("diagnostics-status")).toBeNull();
    expect(screen.queryByText("Open log folder")).toBeNull();
  });

  it("marks the update button while a new version waits", async () => {
    const updates = fakeUpdates({ state: "available", version: "0.2.0", url: "https://x" });
    await renderApp(shell(), { updates: updates.backend });

    const button = screen.getByTestId("check-for-updates");
    expect(button).toHaveAccessibleName("Check for updates (termx 0.2.0 is available)");
    expect(button).toHaveAttribute("data-badge", "update");
    fireEvent.click(button);
    await flush();
    expect(updates.callsOf("checkForUpdates")).toHaveLength(1);
  });

  it("says, outside the popover, that the system blocks notifications", async () => {
    await renderApp(shell(), { claude: fakeClaude(INSTALLED, {}, { permission: "denied" }) });

    const bell = screen.getByTestId("notifications-button");
    expect(bell).toHaveAccessibleName("Notifications: on, blocked in System Settings");
    expect(bell).toHaveAttribute("data-badge", "warn");
    expect(screen.getByTestId("notify-denied")).toBeVisible();
  });
});

describe("the notifications popover", () => {
  it("opens from the bell with the first toggle focused, and closes with Escape", async () => {
    await renderApp(shell());
    const bell = screen.getByTestId("notifications-button");
    expect(bell).toHaveAttribute("aria-haspopup", "dialog");
    expect(bell).toHaveAttribute("aria-expanded", "false");

    bell.focus();
    const popover = await openNotifications();
    expect(popover).toHaveAccessibleName("Notifications");
    expect(bell).toHaveAttribute("aria-expanded", "true");
    expect(bell).toHaveAttribute("aria-controls", popover.id);
    expect(document.activeElement).toBe(within(popover).getByTestId("notify-waiting"));
    expect(within(popover).getByLabelText("When a session needs me")).toBeChecked();
    expect(within(popover).getByLabelText("When it’s done")).not.toBeChecked();
    expect(within(popover).getByLabelText("When it fails")).toBeChecked();
    expect(
      within(popover).getByRole("button", { name: "Send test notification" }),
    ).toBeInTheDocument();

    fireEvent.keyDown(popover, { key: "Escape" });
    await flush();
    expect(screen.queryByTestId("notifications-popover")).toBeNull();
    expect(bell).toHaveAttribute("aria-expanded", "false");
    expect(document.activeElement).toBe(bell);
  });

  it("closes on a press elsewhere, and toggles with the bell", async () => {
    await renderApp(shell());

    await openNotifications();
    fireEvent.pointerDown(screen.getByTestId("claude-status"));
    await flush();
    expect(screen.queryByTestId("notifications-popover")).toBeNull();

    await openNotifications();
    // A press on the bell is left to the bell, which closes it.
    fireEvent.pointerDown(screen.getByTestId("notifications-button"));
    fireEvent.click(screen.getByTestId("notifications-button"));
    await flush();
    expect(screen.queryByTestId("notifications-popover")).toBeNull();
  });

  it("keeps the focus on the test button once sent, so Escape still closes it", async () => {
    const fake = fakeClaude(INSTALLED, {}, { permission: "granted" });
    await renderApp(shell(), { claude: fake });

    const popover = await openNotifications();
    const test = within(popover).getByTestId("notify-test");
    test.focus();
    fireEvent.click(test);
    await flush();

    expect(fake.callsOf("notify")).toHaveLength(1);
    expect(test).toHaveAttribute("aria-disabled", "true");
    expect(test).toBeEnabled();
    expect(document.activeElement).toBe(test);
    // A second press while it waits sends nothing.
    fireEvent.click(test);
    await flush();
    expect(fake.callsOf("notify")).toHaveLength(1);

    fireEvent.keyDown(test, { key: "Escape" });
    await flush();
    expect(screen.queryByTestId("notifications-popover")).toBeNull();
    expect(document.activeElement).toBe(screen.getByTestId("notifications-button"));
  });

  it("closes when the focus leaves it", async () => {
    await renderApp(shell());

    const popover = await openNotifications();
    const elsewhere = screen.getByTestId("footer-more");
    fireEvent.blur(within(popover).getByTestId("notify-waiting"), { relatedTarget: elsewhere });
    await flush();
    expect(screen.queryByTestId("notifications-popover")).toBeNull();
  });

  it("shows on the bell whether notifications are on", async () => {
    await renderApp(shell());

    const popover = await openNotifications();
    fireEvent.click(within(popover).getByTestId("notify-waiting"));
    fireEvent.click(within(popover).getByTestId("notify-error"));
    await flush();

    const bell = screen.getByTestId("notifications-button");
    expect(bell).toHaveAccessibleName("Notifications: off");
    expect(bell).toHaveAttribute("data-state", "off");
    expect(bell.querySelector("svg")).toHaveAttribute("data-shape", "bell-off");

    fireEvent.click(within(popover).getByTestId("notify-done"));
    await flush();
    expect(bell).toHaveAccessibleName("Notifications: on");
    expect(bell.querySelector("svg")).toHaveAttribute("data-shape", "bell");
  });
});

describe("the More actions menu", () => {
  it("opens with its first item focused, moves with the arrows, and closes with Escape", async () => {
    await renderApp(shell());
    const more = screen.getByTestId("footer-more");
    expect(more).toHaveAttribute("aria-haspopup", "menu");

    const menu = await openFooterMenu();
    expect(more).toHaveAttribute("aria-expanded", "true");
    expect(menu).toHaveAccessibleName("More actions");
    // How the sidebar sorts, a choice of two, then the commands.
    const sorts = within(menu).getAllByRole("menuitemradio");
    expect(sorts.map((item) => [item.textContent, item.getAttribute("aria-checked")])).toEqual([
      ["✓Sort: Manual", "true"],
      ["Sort: Recently Used", "false"],
    ]);
    expect(sorts[0]).toHaveAccessibleName("Sort: Manual");
    const commands = within(menu).getAllByRole("menuitem");
    expect(commands.map((item) => item.textContent)).toEqual([
      "Open log folder",
      "Export diagnostics",
      "Remove Claude Code integration…",
    ]);
    const items = [...sorts, ...commands];
    expect(document.activeElement).toBe(items[0]);
    fireEvent.keyDown(menu, { key: "ArrowDown" });
    expect(document.activeElement).toBe(items[1]);
    fireEvent.keyDown(menu, { key: "ArrowUp" });
    fireEvent.keyDown(menu, { key: "ArrowUp" });
    expect(document.activeElement).toBe(items[4]);

    fireEvent.keyDown(menu, { key: "Escape" });
    await flush();
    expect(screen.queryByTestId("footer-menu")).toBeNull();
    expect(more).toHaveAttribute("aria-expanded", "false");
    expect(document.activeElement).toBe(more);
  });

  it("leaves the focus alone when closed by a press elsewhere", async () => {
    await renderApp(shell());
    const more = screen.getByTestId("footer-more");

    await openFooterMenu();
    fireEvent.pointerDown(screen.getByTestId("claude-status"));
    await flush();

    expect(screen.queryByTestId("footer-menu")).toBeNull();
    expect(document.activeElement).not.toBe(more);
  });

  it("gives the focus back to its button after Tab", async () => {
    await renderApp(shell());

    const menu = await openFooterMenu();
    fireEvent.keyDown(menu, { key: "Tab" });
    await flush();

    expect(screen.queryByTestId("footer-menu")).toBeNull();
    expect(document.activeElement).toBe(screen.getByTestId("footer-more"));
  });

  it("opens above its button, where the footer has room", async () => {
    await renderApp(shell());

    const menu = await openFooterMenu();
    expect(menu.style.bottom).not.toBe("");
    expect(menu.style.top).toBe("");
  });

  it("opens the log folder", async () => {
    await renderApp(shell());
    const ipc = recordIPC();

    await chooseInFooterMenu("Open log folder");

    expect(ipc.calls.map((call) => call.command)).toEqual(["open_log_folder"]);
    expect(screen.queryByTestId("diagnostics-status")).toBeNull();
    expect(document.activeElement).toBe(screen.getByTestId("footer-more"));
  });

  it("exports the diagnostics, and says where in the footer", async () => {
    await renderApp(shell());
    const ipc = recordIPC(() => ({ path: "/downloads/termx-diagnostics-1.zip" }));

    await chooseInFooterMenu("Export diagnostics");

    expect(ipc.calls.map((call) => call.command)).toEqual(["export_diagnostics"]);
    expect(screen.getByTestId("diagnostics-status")).toHaveTextContent(
      "Saved /downloads/termx-diagnostics-1.zip",
    );
  });

  it("says when the export failed", async () => {
    await renderApp(shell());
    recordIPC(() => {
      // eslint-disable-next-line @typescript-eslint/only-throw-error -- Tauri rejects with the serialised error.
      throw { command: "export_diagnostics", kind: "internal", message: "logging is not running" };
    });

    await chooseInFooterMenu("Export diagnostics");

    expect(screen.getByRole("alert")).toHaveTextContent("logging is not running");
  });

  it("asks before removing the integration, and Cancel keeps it", async () => {
    const fake = fakeClaude();
    await renderApp(shell(), { claude: fake });

    await chooseInFooterMenu("Remove Claude Code integration…");
    const dialog = screen.getByTestId("claude-remove-dialog");
    expect(dialog).toHaveAttribute("role", "alertdialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    await flush();

    expect(fake.callsOf("uninstallClaudeIntegration")).toEqual([]);
    expect(screen.getByTestId("claude-status")).toHaveAttribute("data-state", "installed");
    expect(document.activeElement).toBe(screen.getByTestId("footer-more"));
  });

  it("has no Remove while there is nothing to remove", async () => {
    await renderApp(shell(), {
      claude: fakeClaude({ claudeInstalled: true, plugin: "notInstalled", consent: "declined" }),
    });

    const menu = await openFooterMenu();
    expect(within(menu).getAllByRole("menuitem")).toHaveLength(2);
    // Nor a bell: the plugin is what sends notifications.
    expect(screen.queryByTestId("notifications-button")).toBeNull();
    act(() => {
      fireEvent.keyDown(menu, { key: "Escape" });
    });
  });
});

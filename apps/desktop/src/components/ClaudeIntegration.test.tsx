import { act, fireEvent, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { NO_CLAUDE } from "../claude/backend";
import type { ClaudeIntegration, CommandError } from "../lib/ipc";
import { TEST_NOTIFICATION } from "../attention/notificationPermission";
import { manualFocusSource } from "../lib/windowFocus";
import { fakeClaude, INSTALLED, PREVIEW } from "../test/fakeClaude";
import { flush, renderApp } from "../test/fakeWorkspace";
import { openFooterMenu, openNotifications } from "../test/footer";
import { session, workspace } from "../test/workspaceFixtures";

/** Claude Code is there, and the user was never asked. */
const FIRST_LAUNCH: ClaudeIntegration = {
  claudeInstalled: true,
  plugin: "notInstalled",
  consent: "unasked",
};

const shell = () => workspace([session("s-1", { state: { status: "running" }, terminalId: 1 })]);

function failure(kind: string, message: string): CommandError {
  return { command: "install_claude_integration", kind, message } as CommandError;
}

afterEach(() => {
  window.localStorage.clear();
});

async function openSetupFromBanner() {
  fireEvent.click(screen.getByTestId("claude-consent-open"));
  await flush();
  return screen.getByTestId("claude-setup-dialog");
}

describe("the first launch with Claude Code", () => {
  it("asks with a banner, and explains exactly what installing changes", async () => {
    const fake = fakeClaude(FIRST_LAUNCH);
    await renderApp(shell(), { claude: fake });

    expect(screen.getByTestId("claude-consent-banner")).toHaveTextContent(
      "See which Claude session needs you",
    );
    // Not modal: nothing else is in the way.
    expect(screen.queryByRole("dialog")).toBeNull();

    const dialog = await openSetupFromBanner();
    expect(dialog).toHaveAccessibleName("Show Claude Code status in termx");
    expect(dialog).toHaveTextContent(
      "termx shows when each Claude session is working or needs you",
    );
    const changes = within(dialog).getByTestId("claude-changes");
    for (const change of PREVIEW.changes) {
      expect(changes).toHaveTextContent(change.path);
      expect(changes).toHaveTextContent(change.description);
    }
    expect(within(dialog).getByTestId("claude-note")).toHaveTextContent(
      "Existing hooks are kept; termx only adds the entries listed above. You can remove them at any time",
    );
    expect(dialog).toHaveTextContent("You can enable it later from the sidebar.");
    expect(within(dialog).getByTestId("claude-not-now")).toHaveAccessibleDescription(
      "Not now? You can enable it later from the sidebar.",
    );
    // The safe answer has the focus; Install is a deliberate choice.
    expect(document.activeElement).toBe(within(dialog).getByTestId("claude-not-now"));
    expect(within(dialog).getByTestId("claude-install")).toBeEnabled();
    expect(screen.queryByTestId("claude-consent-banner")).toBeNull();
  });

  it("records the consent, then installs, and says it is installed", async () => {
    const fake = fakeClaude(FIRST_LAUNCH);
    await renderApp(shell(), { claude: fake });

    const dialog = await openSetupFromBanner();
    fireEvent.click(within(dialog).getByTestId("claude-install"));
    await flush();

    const order = fake.calls
      .map((call) => call.command)
      .filter(
        (command) => command === "setClaudeConsent" || command === "installClaudeIntegration",
      );
    expect(order).toEqual(["setClaudeConsent", "installClaudeIntegration"]);
    expect(fake.callsOf("setClaudeConsent")).toEqual([["accepted"]]);
    expect(screen.queryByTestId("claude-setup-dialog")).toBeNull();
    const status = screen.getByTestId("claude-status");
    expect(status).toHaveAttribute("data-state", "installed");
    expect(status).toHaveTextContent("Claude Code");
    expect(within(status).getByRole("img", { name: "installed" })).toBeInTheDocument();
    expect(status).toHaveTextContent("v1.1.0");
    expect(screen.getByTestId("hint")).toHaveTextContent("Claude Code integration installed");
    expect(screen.queryByTestId("claude-consent-banner")).toBeNull();
  });

  it("asks the system for notifications once the user said yes", async () => {
    const fake = fakeClaude(FIRST_LAUNCH, {}, { permission: "prompt", answer: "granted" });
    await renderApp(shell(), { claude: fake });
    expect(fake.callsOf("requestNotificationPermission")).toEqual([]);

    const dialog = await openSetupFromBanner();
    fireEvent.click(within(dialog).getByTestId("claude-install"));
    await flush();

    const order = fake.calls.map((call) => call.command);
    expect(order.indexOf("requestNotificationPermission")).toBeGreaterThan(
      order.indexOf("installClaudeIntegration"),
    );
    expect(screen.queryByTestId("notify-denied")).toBeNull();
  });

  it("says where to turn notifications on when the user said no to the system", async () => {
    const fake = fakeClaude(FIRST_LAUNCH, {}, { permission: "prompt", answer: "denied" });
    await renderApp(shell(), { claude: fake });

    const dialog = await openSetupFromBanner();
    fireEvent.click(within(dialog).getByTestId("claude-install"));
    await flush();

    expect(screen.getByTestId("notify-denied")).toHaveTextContent(
      "Notifications are off in System Settings — Open settings",
    );
  });

  it("shows progress while it installs", async () => {
    let finish: () => void = () => undefined;
    const fake = fakeClaude(FIRST_LAUNCH, {
      installClaudeIntegration: () =>
        new Promise<void>((resolve) => {
          finish = resolve;
        }),
    });
    await renderApp(shell(), { claude: fake });

    const dialog = await openSetupFromBanner();
    fireEvent.click(within(dialog).getByTestId("claude-install"));
    await flush();

    expect(within(dialog).getByTestId("claude-installing")).toHaveTextContent("Installing…");
    expect(within(dialog).getByTestId("claude-install")).toBeDisabled();
    expect(within(dialog).getByTestId("claude-not-now")).toBeDisabled();
    finish();
    await flush();
    expect(screen.queryByTestId("claude-setup-dialog")).toBeNull();
  });

  it.each([
    [
      "permissionDenied",
      "~/.claude/settings.json is read-only",
      "Install failed. termx is not allowed to write your Claude Code settings (the file is read-only): ~/.claude/settings.json is read-only",
    ],
    [
      "invalidSettings",
      "",
      "Install failed. Your Claude Code settings file is not valid JSON, so termx left it alone.",
    ],
    [
      "conflict",
      "",
      "Install failed. Another “termx” plugin entry exists in your Claude Code settings; termx won’t touch it.",
    ],
    ["senderMissing", "", "Install failed. This build of termx lacks the program the hooks run."],
    ["storageFull", "", "Install failed. The disk is full."],
    [
      "notFound",
      "",
      "Install failed. Your Claude Code settings file is a link to a file that does not exist.",
    ],
    ["internal", "boom", "Install failed. Something went wrong: boom"],
    ["somethingNew", "The plugin folder is a file", "Install failed. The plugin folder is a file"],
  ])("says why an install failed (%s), and can try again", async (kind, message, expected) => {
    let attempts = 0;
    const fake = fakeClaude(FIRST_LAUNCH, {
      installClaudeIntegration: () => {
        attempts += 1;
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- Tauri rejects with the serialised error.
        if (attempts === 1) throw failure(kind, message);
      },
    });
    await renderApp(shell(), { claude: fake });

    const dialog = await openSetupFromBanner();
    fireEvent.click(within(dialog).getByTestId("claude-install"));
    await flush();

    expect(within(dialog).getByRole("alert")).toHaveTextContent(expected);
    const retry = within(dialog).getByTestId("claude-install");
    expect(retry).toHaveTextContent("Try again");
    fireEvent.click(retry);
    await flush();
    expect(screen.queryByTestId("claude-setup-dialog")).toBeNull();
    expect(fake.callsOf("installClaudeIntegration")).toHaveLength(2);
  });

  it("says what the Rust side says about existing settings, when it says something", async () => {
    const fake = fakeClaude(FIRST_LAUNCH, {
      previewClaudeIntegration: () => ({
        ...PREVIEW,
        note: "Your 2 hooks in settings.json stay as they are.",
      }),
    });
    await renderApp(shell(), { claude: fake });

    const dialog = await openSetupFromBanner();

    expect(within(dialog).getByTestId("claude-note")).toHaveTextContent(
      "Your 2 hooks in settings.json stay as they are.",
    );
  });

  it("lists two changes to the same file under one path, without a duplicate key", async () => {
    const errors = vi.spyOn(console, "error").mockImplementation(() => undefined);
    try {
      const fake = fakeClaude(FIRST_LAUNCH, {
        previewClaudeIntegration: () => ({
          changes: [
            { path: "~/.claude/plugins/termx", description: "The plugin of termx." },
            { path: "~/.claude/settings.json", description: "Adds the marketplace of termx." },
            { path: "~/.claude/settings.json", description: "Enables the plugin." },
          ],
        }),
      });
      await renderApp(shell(), { claude: fake });

      const dialog = await openSetupFromBanner();

      const changes = within(dialog).getByTestId("claude-changes");
      const files = changes.querySelectorAll(":scope > li");
      expect([...files].map((file) => file.querySelector("code")?.textContent)).toEqual([
        "~/.claude/plugins/termx",
        "~/.claude/settings.json",
      ]);
      const settings = within(files[1] as HTMLElement).getAllByRole("listitem");
      expect(settings.map((item) => item.textContent)).toEqual([
        "Adds the marketplace of termx.",
        "Enables the plugin.",
      ]);
      const duplicateKey = errors.mock.calls.filter((call) =>
        call.some((arg) => typeof arg === "string" && arg.includes("same key")),
      );
      expect(duplicateKey).toEqual([]);
    } finally {
      errors.mockRestore();
    }
  });

  it("does not install before it showed what changes", async () => {
    let show: () => void = () => undefined;
    const fake = fakeClaude(FIRST_LAUNCH, {
      previewClaudeIntegration: () =>
        new Promise((resolve) => {
          show = () => {
            resolve(PREVIEW);
          };
        }),
    });
    await renderApp(shell(), { claude: fake });

    const dialog = await openSetupFromBanner();
    expect(within(dialog).getByRole("status")).toHaveTextContent("Checking what would change…");
    expect(within(dialog).getByTestId("claude-install")).toBeDisabled();
    expect(within(dialog).queryByTestId("claude-note")).toBeNull();

    show();
    await flush();
    expect(within(dialog).getByTestId("claude-install")).toBeEnabled();
  });

  it("says when it cannot tell what would change, keeps Install off, and retries", async () => {
    let attempts = 0;
    const fake = fakeClaude(FIRST_LAUNCH, {
      previewClaudeIntegration: () => {
        attempts += 1;
        // eslint-disable-next-line @typescript-eslint/only-throw-error -- Tauri rejects with the serialised error.
        if (attempts === 1) throw failure("internal", "settings.json is not valid JSON");
        return PREVIEW;
      },
    });
    await renderApp(shell(), { claude: fake });

    const dialog = await openSetupFromBanner();

    expect(within(dialog).getByRole("alert")).toHaveTextContent(
      "termx could not tell what would change: settings.json is not valid JSON",
    );
    const install = within(dialog).getByTestId("claude-install");
    expect(install).toBeDisabled();
    fireEvent.click(install);
    await flush();
    expect(fake.callsOf("installClaudeIntegration")).toEqual([]);

    fireEvent.click(within(dialog).getByRole("button", { name: "Retry" }));
    await flush();
    expect(within(dialog).getByTestId("claude-changes")).toBeInTheDocument();
    expect(within(dialog).getByTestId("claude-install")).toBeEnabled();
  });
});

describe("not now", () => {
  it("from the banner, stops asking and leaves a way back in the sidebar", async () => {
    const fake = fakeClaude(FIRST_LAUNCH);
    await renderApp(shell(), { claude: fake });

    fireEvent.click(screen.getByTestId("claude-consent-not-now"));
    await flush();

    expect(fake.callsOf("setClaudeConsent")).toEqual([["declined"]]);
    expect(fake.callsOf("installClaudeIntegration")).toEqual([]);
    expect(screen.queryByTestId("claude-consent-banner")).toBeNull();
    const enable = screen.getByTestId("claude-enable");
    expect(enable).toHaveAccessibleName("Enable Claude Code status…");

    enable.focus();
    fireEvent.click(enable);
    await flush();
    const dialog = screen.getByTestId("claude-setup-dialog");
    // Escape closes it, and the focus goes back to where it was.
    fireEvent.keyDown(dialog, { key: "Escape" });
    await flush();
    expect(screen.queryByTestId("claude-setup-dialog")).toBeNull();
    expect(document.activeElement).toBe(screen.getByTestId("claude-enable"));
  });

  it("from the dialog, records the answer and closes it", async () => {
    const fake = fakeClaude(FIRST_LAUNCH);
    await renderApp(shell(), { claude: fake });

    const dialog = await openSetupFromBanner();
    fireEvent.click(within(dialog).getByTestId("claude-not-now"));
    await flush();

    expect(screen.queryByTestId("claude-setup-dialog")).toBeNull();
    expect(fake.callsOf("setClaudeConsent")).toEqual([["declined"]]);
    expect(screen.getByTestId("claude-enable")).toBeInTheDocument();
  });

  it("is remembered: a declined integration does not ask again", async () => {
    await renderApp(shell(), { claude: fakeClaude({ ...FIRST_LAUNCH, consent: "declined" }) });

    expect(screen.queryByTestId("claude-consent-banner")).toBeNull();
    expect(screen.getByTestId("claude-enable")).toBeInTheDocument();
  });
});

describe("the integration in the sidebar footer", () => {
  it("offers an update when the plugin is outdated", async () => {
    const fake = fakeClaude({ ...INSTALLED, plugin: "outdated", version: "0.9.0" });
    await renderApp(shell(), { claude: fake });

    const status = screen.getByTestId("claude-status");
    expect(status).toHaveTextContent("Claude Code");
    expect(status).toHaveTextContent("update available");
    // Said once to screen readers: by the icon, not again by the words.
    expect(within(status).getByRole("img", { name: "update available" })).toBeInTheDocument();
    expect(status.querySelector(".claude-status-detail")).toHaveAttribute("aria-hidden", "true");
    expect(within(status).getByTitle(/installed v0\.9\.0/)).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("claude-update"));
    await flush();
    const dialog = screen.getByTestId("claude-setup-dialog");
    expect(dialog).toHaveAccessibleName("Update the Claude Code integration");
    fireEvent.click(within(dialog).getByTestId("claude-install"));
    await flush();

    expect(fake.callsOf("installClaudeIntegration")).toHaveLength(1);
    // Consent was given already.
    expect(fake.callsOf("setClaudeConsent")).toEqual([]);
    expect(screen.getByTestId("claude-status")).toHaveAttribute("data-state", "installed");
    expect(screen.getByTestId("claude-status")).toHaveTextContent("v1.1.0");
  });

  it("removes the integration after asking", async () => {
    const fake = fakeClaude();
    await renderApp(shell(), { claude: fake });

    const menu = await openFooterMenu();
    const remove = within(menu).getByTestId("claude-remove");
    expect(remove).toHaveAccessibleName("Remove Claude Code integration…");
    expect(remove).toHaveAttribute("data-danger");
    fireEvent.click(remove);
    await flush();
    const dialog = screen.getByTestId("claude-remove-dialog");
    // The menu is gone, and the focus goes back to its button on Cancel.
    expect(screen.queryByTestId("footer-menu")).toBeNull();
    expect(document.activeElement).toBe(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(dialog).toHaveTextContent("Your own hooks and settings are not touched.");
    fireEvent.click(within(dialog).getByTestId("claude-remove-confirm"));
    await flush();

    expect(fake.callsOf("uninstallClaudeIntegration")).toHaveLength(1);
    expect(fake.callsOf("setClaudeConsent")).toEqual([["declined"]]);
    expect(screen.queryByTestId("claude-remove-dialog")).toBeNull();
    expect(screen.getByTestId("claude-enable")).toBeInTheDocument();
  });

  it("opens a Claude Code session to configure termx, once installed", async () => {
    const fake = fakeClaude();
    await renderApp(shell(), { claude: fake });

    fireEvent.click(screen.getByTestId("claude-configure"));
    await flush();

    expect(fake.callsOf("configureWithClaude")).toEqual([[]]);
  });

  it("offers to configure termx with Claude only once the plugin is installed", async () => {
    await renderApp(shell(), { claude: fakeClaude(FIRST_LAUNCH) });

    expect(screen.queryByTestId("claude-configure")).toBeNull();
  });

  it("offers a repair when the plugin is broken", async () => {
    await renderApp(shell(), {
      claude: fakeClaude({
        ...INSTALLED,
        plugin: "error",
        error: { kind: "io", message: "settings.json: input/output error" },
      }),
    });

    const status = screen.getByTestId("claude-status");
    expect(status).toHaveTextContent("Claude Code");
    expect(status).toHaveTextContent("has a problem");
    // The problem itself is shown, not hidden in a tooltip.
    expect(screen.getByTestId("claude-status-problem")).toHaveTextContent(
      "termx could not read or write your Claude Code settings: settings.json: input/output error",
    );
    expect(screen.getByTestId("claude-repair")).toBeInTheDocument();
    // Still removable, from the menu.
    const menu = await openFooterMenu();
    expect(within(menu).getByTestId("claude-remove")).toBeInTheDocument();
  });

  it("says honestly when another termx entry is in the way, and never offers Install", async () => {
    await renderApp(shell(), {
      claude: fakeClaude({ claudeInstalled: true, plugin: "conflict", consent: "unasked" }),
    });

    expect(screen.queryByTestId("claude-consent-banner")).toBeNull();
    expect(screen.getByTestId("claude-status")).toHaveTextContent("Claude Code");
    expect(screen.getByTestId("claude-status")).toHaveTextContent("status is off");
    expect(screen.getByTestId("claude-status-problem")).toHaveTextContent(
      "Another “termx” plugin entry exists in your Claude Code settings; termx won’t touch it.",
    );
    expect(screen.queryByTestId("claude-enable")).toBeNull();
    const menu = await openFooterMenu();
    expect(within(menu).queryByTestId("claude-remove")).toBeNull();
  });

  it("says when hooks are blocked by policy, and offers no Install there either", async () => {
    const fake = fakeClaude({ ...INSTALLED, plugin: "blocked" });
    const view = await renderApp(shell(), { claude: fake });

    expect(screen.getByTestId("claude-status-problem")).toHaveTextContent(
      "Installed, but not running. Your organisation’s managed settings disable hooks",
    );
    // No bell: the plugin sends nothing.
    expect(screen.queryByTestId("notifications-button")).toBeNull();
    // The dialog, if it opens anyway, explains and has no Install.
    act(() => {
      view.workbench.openClaudeSetup();
    });
    await flush();
    const dialog = screen.getByTestId("claude-setup-dialog");
    expect(within(dialog).getByTestId("claude-refusal")).toHaveTextContent(
      "Your organisation’s managed settings disable hooks",
    );
    expect(within(dialog).queryByTestId("claude-install")).toBeNull();
  });

  it("does not ask without Claude Code, and explains why it is off", async () => {
    const fake = fakeClaude({ claudeInstalled: false, plugin: "notInstalled", consent: "unasked" });
    await renderApp(shell(), { claude: fake });

    expect(screen.queryByTestId("claude-consent-banner")).toBeNull();
    expect(screen.queryByRole("dialog")).toBeNull();
    const status = screen.getByTestId("claude-status");
    expect(status).toHaveAttribute("data-state", "claude-missing");
    expect(status).toHaveTextContent("not found");
    expect(
      within(status).getByTitle(/Claude Code was not found on this computer/),
    ).toBeInTheDocument();

    fake.setState({ claudeInstalled: true });
    fireEvent.click(screen.getByRole("button", { name: "Check again" }));
    await flush();
    expect(screen.getByTestId("claude-consent-banner")).toBeInTheDocument();
  });

  it("shows nothing when this build has no integration", async () => {
    await renderApp(shell(), {
      claude: { ...fakeClaude(), backend: NO_CLAUDE },
    });

    expect(screen.queryByTestId("claude-status")).toBeNull();
    expect(screen.queryByTestId("claude-consent-banner")).toBeNull();
  });
});

describe("notifications in the sidebar footer", () => {
  it("says they are off in the system, and opens its settings", async () => {
    const fake = fakeClaude(INSTALLED, {}, { permission: "denied" });
    await renderApp(shell(), { claude: fake });

    expect(screen.getByTestId("notify-denied")).toHaveTextContent(
      "Notifications are off in System Settings — Open settings",
    );
    fireEvent.click(screen.getByTestId("notify-open-settings"));
    await flush();
    expect(fake.callsOf("openNotificationSettings")).toHaveLength(1);
  });

  it("reads the settings again when the user comes back to the window", async () => {
    const fake = fakeClaude(INSTALLED, {}, { permission: "denied" });
    const focus = manualFocusSource();
    await renderApp(shell(), { claude: fake, focus });
    expect(screen.getByTestId("notify-denied")).toBeInTheDocument();

    // Turned on in System Settings meanwhile.
    act(() => {
      focus.set(false);
    });
    fake.setPermission("granted");
    act(() => {
      focus.set(true);
    });
    await flush();

    expect(screen.queryByTestId("notify-denied")).toBeNull();
  });

  it("says when a development build cannot show them as termx", async () => {
    await renderApp(shell(), { claude: fakeClaude(INSTALLED, {}, { permission: "unbundled" }) });

    const popover = await openNotifications();
    expect(within(popover).getByTestId("notify-unbundled")).toHaveTextContent(
      "Development build: macOS shows its notifications on behalf of Terminal",
    );
    expect(screen.queryByTestId("notify-denied")).toBeNull();
  });

  it("sends a test notification, asking the system first", async () => {
    const fake = fakeClaude(INSTALLED, {}, { permission: "prompt", answer: "granted" });
    await renderApp(shell(), { claude: fake });

    await openNotifications();
    fireEvent.click(screen.getByTestId("notify-test"));
    await flush();

    expect(fake.callsOf("requestNotificationPermission")).toHaveLength(1);
    expect(fake.callsOf("notify")).toEqual([[TEST_NOTIFICATION]]);
    expect(screen.getByTestId("notify-test-status")).toHaveTextContent(
      "Test notification requested — if nothing appears, check System Settings.",
    );
    // Not again at once.
    expect(screen.getByTestId("notify-test")).toHaveAttribute("aria-disabled", "true");
  });

  it("sends no test notification while they are off, and points to the settings", async () => {
    const fake = fakeClaude(INSTALLED, {}, { permission: "denied" });
    await renderApp(shell(), { claude: fake });

    await openNotifications();
    fireEvent.click(screen.getByTestId("notify-test"));
    await flush();

    expect(fake.callsOf("notify")).toEqual([]);
    expect(screen.getByTestId("notify-denied")).toBeInTheDocument();
    expect(screen.getByTestId("notify-test-status")).toHaveTextContent("");
  });

  it("does nothing on a click on the test notification", async () => {
    const fake = fakeClaude(INSTALLED);
    await renderApp(shell(), { claude: fake });

    act(() => {
      fake.click(TEST_NOTIFICATION.sessionId);
    });
    await flush();

    expect(screen.queryByTestId("hint")).toBeNull();
  });
});

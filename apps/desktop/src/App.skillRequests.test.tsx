import { act, fireEvent, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { ALLOW_DELAY_MS } from "./components/SendRequests";
import { fakeClaude } from "./test/fakeClaude";
import { flush, renderApp } from "./test/fakeWorkspace";
import { workspace } from "./test/workspaceFixtures";
import type { SessionSendRequested, SkillSetupRequested } from "./lib/ipc";

/**
 * What a program asks to install or remove the plugin of termx in Claude
 * Code, as the window asks the user: who asks, every change file by file,
 * Allow and Deny.
 */

function request(overrides: Partial<SkillSetupRequested> = {}): SkillSetupRequested {
  return {
    id: 4,
    agent: "claude",
    action: "setup",
    callerId: "s-1",
    callerTitle: "Login work",
    callerKind: "claude",
    changes: [
      { path: "~/.claude/plugins/termx", description: "The plugin of termx." },
      { path: "~/.claude/settings.json", description: "Adds the marketplace of termx." },
      {
        path: "~/.claude/settings.json",
        description: 'Set "termx@termx" to true in "enabledPlugins".',
      },
    ],
    timeoutMs: 60_000,
    ...overrides,
  };
}

function send(): SessionSendRequested {
  return {
    id: 4,
    sessionId: "s-2",
    sessionTitle: "Dev server",
    sessionProject: "app",
    sessionKind: "shell",
    callerId: "s-1",
    callerTitle: "Fix login bug",
    text: "npm test",
    keys: [],
    timeoutMs: 60_000,
  };
}

/** Lets the time Allow does nothing pass. */
async function armed(): Promise<void> {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, ALLOW_DELAY_MS + 100));
  });
}

function allow(): HTMLButtonElement {
  return screen.getByTestId<HTMLButtonElement>("skill-request-allow");
}

describe("installs and removals of the plugin", () => {
  it("shows who asks and every change by file, and allows on a click", async () => {
    const claude = fakeClaude();
    await renderApp(workspace(), { claude });
    expect(screen.queryByTestId("skill-request")).toBeNull();

    act(() => {
      claude.requestSkillSetup(request());
    });

    const prompt = screen.getByTestId("skill-request");
    expect(prompt.getAttribute("role")).toBe("alertdialog");
    expect(screen.getByTestId("skill-request-title").textContent).toBe(
      "Login work wants to install the termx plugin for Claude Code",
    );
    // Who asks, by identifier and kind: the title is the program's to set.
    expect(screen.getByTestId("skill-request-caller").textContent).toBe("s-1 · Claude Code");
    // One entry per file, its changes under it.
    const files = Array.from(
      screen.getByTestId("skill-request-changes").querySelectorAll(":scope > li"),
    );
    expect(files.map((file) => file.querySelector("code")?.textContent)).toEqual([
      "~/.claude/plugins/termx",
      "~/.claude/settings.json",
    ]);
    expect(files[1]?.textContent).toContain("Adds the marketplace of termx.");
    expect(files[1]?.textContent).toContain('Set "termx@termx" to true in "enabledPlugins".');
    // The paths are those of the changes: none is assumed in the note.
    expect(screen.getByTestId("skill-request-note").textContent).toContain(
      "unless you choose Allow",
    );
    expect(screen.getByTestId("skill-request-note").textContent).not.toContain("~/");
    // Nothing takes the focus: a key typed in a terminal never answers it.
    expect(prompt.contains(document.activeElement)).toBe(false);

    // Allow does nothing at first.
    expect(allow().disabled).toBe(true);
    fireEvent.click(allow());
    await flush();
    expect(claude.callsOf("answerSkillSetup")).toEqual([]);

    await armed();
    expect(allow().disabled).toBe(false);
    fireEvent.click(allow());
    await flush();
    expect(claude.callsOf("answerSkillSetup")).toEqual([[4, true]]);
    expect(claude.callsOf("answerSessionSend")).toEqual([]);
    expect(screen.queryByTestId("skill-request")).toBeNull();
  });

  it("asks about removals, and says when termx could not tell who asks", async () => {
    const claude = fakeClaude();
    await renderApp(workspace(), { claude });
    act(() => {
      claude.requestSkillSetup(request({ action: "remove", callerId: null, callerTitle: null }));
    });
    expect(screen.getByTestId("skill-request-from").textContent).toBe("Unverified program");
    expect(screen.getByTestId("skill-request-title").textContent).toBe(
      "Unverified program wants to remove the termx plugin from Claude Code",
    );
  });

  it("denies on a click", async () => {
    const claude = fakeClaude();
    await renderApp(workspace(), { claude });
    act(() => {
      claude.requestSkillSetup(request({ id: 7 }));
    });
    fireEvent.click(screen.getByTestId("skill-request-deny"));
    await flush();
    expect(claude.callsOf("answerSkillSetup")).toEqual([[7, false]]);
    expect(screen.queryByTestId("skill-request")).toBeNull();
  });

  it("stops asking when the Rust side stops waiting", async () => {
    const claude = fakeClaude();
    await renderApp(workspace(), { claude });
    act(() => {
      claude.requestSkillSetup(request({ id: 4 }));
      // A send with the same id is another request.
      claude.requestSend(send());
    });
    expect(screen.getByTestId("skill-request")).toBeTruthy();

    act(() => {
      claude.endSkillSetup(4);
    });
    expect(screen.queryByTestId("skill-request")).toBeNull();
    expect(screen.getByTestId("send-request")).toBeTruthy();
    expect(claude.callsOf("answerSkillSetup")).toEqual([]);
  });

  it("makes Allow of a send wait again when a setup appears", async () => {
    const claude = fakeClaude();
    await renderApp(workspace(), { claude });
    act(() => {
      claude.requestSend(send());
    });
    await armed();
    expect(screen.getByTestId<HTMLButtonElement>("send-request-allow").disabled).toBe(false);

    act(() => {
      claude.requestSkillSetup(request());
    });
    expect(screen.getByTestId<HTMLButtonElement>("send-request-allow").disabled).toBe(true);
    expect(allow().disabled).toBe(true);
  });

  it("stops asking when the time runs out", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      const claude = fakeClaude();
      await renderApp(workspace(), { claude });
      act(() => {
        claude.requestSkillSetup(request({ timeoutMs: 5_000 }));
      });
      expect(screen.getByTestId("skill-request")).toBeTruthy();

      act(() => {
        vi.advanceTimersByTime(6_100);
      });
      expect(screen.queryByTestId("skill-request")).toBeNull();
      expect(claude.callsOf("answerSkillSetup")).toEqual([]);
    } finally {
      vi.useRealTimers();
    }
  });
});

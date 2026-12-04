import { act, fireEvent, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { ALLOW_DELAY_MS } from "./components/SendRequests";
import { fakeClaude } from "./test/fakeClaude";
import { defaultView, fakeConfig } from "./test/fakeConfig";
import { flush, renderApp } from "./test/fakeWorkspace";
import { workspace } from "./test/workspaceFixtures";
import type { SessionSendRequested } from "./lib/ipc";

/**
 * What a program asks to type into a session (`send_to_session`), as the
 * window asks the user: who asks, the session, the whole text, Allow and
 * Deny; and the confirmation of `mcp.*` set outside Settings.
 */

function request(overrides: Partial<SessionSendRequested> = {}): SessionSendRequested {
  return {
    id: 1,
    sessionId: "s-2",
    sessionTitle: "Dev server",
    sessionProject: "app",
    sessionKind: "shell",
    callerId: "s-1",
    callerTitle: "Fix login bug",
    text: "npm test",
    keys: ["enter"],
    timeoutMs: 60_000,
    ...overrides,
  };
}

/** Lets the time Allow does nothing pass. */
async function armed(): Promise<void> {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, ALLOW_DELAY_MS + 100));
  });
}

function allow(): HTMLButtonElement {
  return screen.getByTestId<HTMLButtonElement>("send-request-allow");
}

describe("sends to a session", () => {
  it("shows who asks, the session and the whole text, and allows on a click", async () => {
    const claude = fakeClaude();
    await renderApp(workspace(), { claude });
    expect(screen.queryByTestId("send-request")).toBeNull();
    const text = `<b>rm</b> ${"x".repeat(250)} -rf ~/x`;

    act(() => {
      claude.requestSend(request({ text }));
    });

    const prompt = screen.getByTestId("send-request");
    expect(prompt.textContent).toContain("Fix login bug wants to type into Dev server");
    expect(screen.getByTestId("send-request-target").textContent).toBe("s-2 · shell in app");
    // All of it, as text, never as markup, with its length.
    expect(screen.getByTestId("send-request-text").textContent).toBe(text);
    expect(prompt.querySelector("b")).toBeNull();
    expect(screen.getByTestId("send-request-count").textContent).toBe(
      `${String(Array.from(text).length)} characters, 1 line`,
    );
    expect(screen.getByTestId("send-request-keys").textContent).toBe("then presses Enter");
    // Nothing takes the focus: a key typed in a terminal never answers it.
    expect(prompt.contains(document.activeElement)).toBe(false);

    // Allow does nothing at first.
    expect(allow().disabled).toBe(true);
    fireEvent.click(allow());
    await flush();
    expect(claude.callsOf("answerSessionSend")).toEqual([]);

    await armed();
    expect(allow().disabled).toBe(false);
    fireEvent.click(allow());
    await flush();
    expect(claude.callsOf("answerSessionSend")).toEqual([[1, true]]);
    expect(screen.queryByTestId("send-request")).toBeNull();
  });

  it("says when termx could not tell who asks", async () => {
    const claude = fakeClaude();
    await renderApp(workspace(), { claude });
    act(() => {
      claude.requestSend(request({ callerId: null, callerTitle: null, keys: ["ctrl+c", "enter"] }));
    });
    expect(screen.getByTestId("send-request-from").textContent).toBe("Unverified program");
    expect(screen.getByTestId("send-request-keys").textContent).toBe(
      "then presses Ctrl+C, then Enter",
    );
  });

  it("makes Allow wait again when the prompts move", async () => {
    const claude = fakeClaude();
    await renderApp(workspace(), { claude });
    act(() => {
      claude.requestSend(request({ id: 1 }));
    });
    await armed();
    expect(allow().disabled).toBe(false);

    act(() => {
      claude.requestSend(request({ id: 2, sessionTitle: "Tests" }));
    });
    for (const button of screen.getAllByTestId("send-request-allow")) {
      expect((button as HTMLButtonElement).disabled).toBe(true);
    }
  });

  it("denies on a click, and stops asking when the time runs out", async () => {
    const claude = fakeClaude();
    await renderApp(workspace(), { claude });
    act(() => {
      claude.requestSend(request({ id: 1 }));
      claude.requestSend(request({ id: 2, sessionTitle: "Tests", text: "", keys: ["ctrl+c"] }));
    });
    expect(screen.getAllByTestId("send-request")).toHaveLength(2);
    expect(screen.getAllByTestId("send-request-keys")[1]?.textContent).toBe("presses Ctrl+C");

    const [deny] = screen.getAllByTestId("send-request-deny");
    if (!deny) throw new Error("no Deny");
    fireEvent.click(deny);
    await flush();
    expect(claude.callsOf("answerSessionSend")).toEqual([[1, false]]);
    expect(screen.getAllByTestId("send-request")).toHaveLength(1);

    act(() => {
      claude.endSend(2);
    });
    expect(screen.queryByTestId("send-request")).toBeNull();
    expect(claude.callsOf("answerSessionSend")).toHaveLength(1);
  });
});

describe("mcp settings changed outside Settings", () => {
  function turnedOn() {
    const view = defaultView();
    view.effective.config.mcp = { allow_send: true, read_scope: "all" };
    return fakeConfig(view);
  }

  it("asks the user to confirm them, and confirms on Allow", async () => {
    const claude = fakeClaude();
    await renderApp(workspace(), { claude, config: turnedOn() });
    await flush();

    const banner = screen.getByTestId("mcp-confirm-banner");
    expect(banner.textContent).toContain("type into other sessions");
    expect(banner.textContent).toContain("read every session");

    // Allow does nothing at first.
    const allowButton = screen.getByTestId<HTMLButtonElement>("mcp-confirm-allow");
    expect(allowButton.disabled).toBe(true);
    fireEvent.click(allowButton);
    await flush();
    expect(claude.callsOf("mcpConfirm")).toHaveLength(0);

    await armed();
    fireEvent.click(screen.getByTestId("mcp-confirm-allow"));
    await flush();
    // What it showed, and nothing else.
    expect(claude.callsOf("mcpConfirm")).toEqual([[{ allowSend: true, readAll: true }]]);
    expect(screen.queryByTestId("mcp-confirm-banner")).toBeNull();
  });

  it("asks again when the file changes while it is shown", async () => {
    const claude = fakeClaude();
    const view = defaultView();
    view.effective.config.mcp = { allow_send: true, read_scope: "project" };
    const config = fakeConfig(view);
    const app = await renderApp(workspace(), { claude, config });
    await flush();
    await armed();
    expect(screen.getByTestId<HTMLButtonElement>("mcp-confirm-allow").disabled).toBe(false);

    app.editConfig((next) => {
      next.effective.config.mcp = { allow_send: true, read_scope: "all" };
      return next;
    });
    await flush();
    expect(screen.getByTestId("mcp-confirm-banner").textContent).toContain("read every session");
    expect(screen.getByTestId<HTMLButtonElement>("mcp-confirm-allow").disabled).toBe(true);
  });

  it("turns them back off on Keep off", async () => {
    const claude = fakeClaude();
    const config = turnedOn();
    await renderApp(workspace(), { claude, config });
    await flush();

    fireEvent.click(screen.getByTestId("mcp-confirm-keep-off"));
    await flush();
    expect(config.callsOf("setConfig")).toEqual([
      [
        [
          { op: "unset", key: "mcp.allow_send" },
          { op: "unset", key: "mcp.read_scope" },
        ],
      ],
    ]);
    expect(screen.queryByTestId("mcp-confirm-banner")).toBeNull();
    expect(claude.callsOf("mcpConfirm")).toHaveLength(0);
  });

  it("says nothing with the defaults", async () => {
    await renderApp(workspace(), { claude: fakeClaude() });
    await flush();
    expect(screen.queryByTestId("mcp-confirm-banner")).toBeNull();
  });
});

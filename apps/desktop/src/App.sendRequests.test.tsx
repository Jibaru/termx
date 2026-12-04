import { act, fireEvent, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { fakeClaude } from "./test/fakeClaude";
import { flush, renderApp } from "./test/fakeWorkspace";
import { workspace } from "./test/workspaceFixtures";
import type { SessionSendRequested } from "./lib/ipc";

/**
 * What a program asks to type into a session (`send_to_session`), as the
 * window asks the user: the session, the exact text, Allow and Deny.
 */

function request(overrides: Partial<SessionSendRequested> = {}): SessionSendRequested {
  return {
    id: 1,
    sessionId: "s-2",
    sessionTitle: "Dev server",
    callerId: "s-1",
    callerTitle: "Fix login bug",
    text: "npm test",
    keys: ["enter"],
    timeoutMs: 60_000,
    ...overrides,
  };
}

describe("sends to a session", () => {
  it("shows the session and the exact text, and allows on a click", async () => {
    const claude = fakeClaude();
    await renderApp(workspace(), { claude });
    expect(screen.queryByTestId("send-request")).toBeNull();

    act(() => {
      claude.requestSend(request({ text: "<b>rm</b> -rf ~/x" }));
    });

    const prompt = screen.getByTestId("send-request");
    expect(prompt.textContent).toContain("Fix login bug wants to type into Dev server");
    // As text, never as markup.
    expect(screen.getByTestId("send-request-text").textContent).toBe("<b>rm</b> -rf ~/x");
    expect(prompt.querySelector("b")).toBeNull();
    expect(screen.getByTestId("send-request-keys").textContent).toBe("then presses Enter");
    // Nothing takes the focus: a key typed in a terminal never answers it.
    expect(prompt.contains(document.activeElement)).toBe(false);

    fireEvent.click(screen.getByTestId("send-request-allow"));
    await flush();
    expect(claude.callsOf("answerSessionSend")).toEqual([[1, true]]);
    expect(screen.queryByTestId("send-request")).toBeNull();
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

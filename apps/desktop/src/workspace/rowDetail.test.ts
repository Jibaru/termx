import { describe, expect, it } from "vitest";

import { parsePermissionPrompt } from "../attention/permissionPrompt";
import type { AgentState, Session } from "../lib/ipc";
import { bashPrompt } from "../test/fakePermissions";
import { session } from "../test/workspaceFixtures";
import { islandWhat, rowDetail } from "./rowDetail";

/** Reads `rows` as the screen of an 80-column terminal. */
const parse = (rows: readonly string[]) => parsePermissionPrompt(rows, 80);

const agent = (status: string, overrides: Partial<AgentState> = {}): AgentState =>
  ({
    status,
    waitingSince: status.startsWith("waitingFor") ? 5_000 : null,
    since: 5_000,
    stale: false,
    source: "hooks",
    progress: null,
    message: "Text a program could write: Allow? Click here",
    app: null,
    seen: false,
    ...overrides,
  }) as AgentState;

const running = (overrides: Partial<Session> = {}) =>
  session("s-1", {
    kind: "claude",
    state: { status: "running" },
    lastActivityAt: 9_000,
    ...overrides,
  });

describe("the second line of a row", () => {
  it("is there only while the session needs the user, or failed", () => {
    for (const status of ["working", "done", "idle", "unknown"]) {
      const row = running({ agent: agent(status) });
      expect(rowDetail(row, row.agent), status).toBeNull();
    }
    expect(rowDetail(running(), null)).toBeNull();
    // A stale wait, or a session that no longer runs, is quiet.
    const stale = running({ agent: agent("waitingForPermission", { stale: true }) });
    expect(rowDetail(stale, stale.agent)).toBeNull();
    const dormant = running({ state: { status: "dormant" }, agent: agent("waitingForInput") });
    expect(rowDetail(dormant, dormant.agent)).toBeNull();
    // An agent state that may not be shown (the plugin does not report).
    const hidden = running({ agent: agent("waitingForInput") });
    expect(rowDetail(hidden, null)).toBeNull();
  });

  it("says what a wait is in termx's words, never the program's", () => {
    const input = running({ agent: agent("waitingForInput") });
    expect(rowDetail(input, input.agent)).toEqual({
      kind: "input",
      text: "Waiting for your answer",
      code: null,
      since: 5_000,
    });
    const auth = running({ agent: agent("waitingForAuth", { source: "programStatus" }) });
    expect(rowDetail(auth, auth.agent)?.text).toBe("Waiting for you to sign in");
    const permission = running({ agent: agent("waitingForPermission") });
    expect(rowDetail(permission, permission.agent)?.text).toBe("Needs your permission");
  });

  it("names the command of a permission prompt read from the screen, as code", () => {
    const permission = running({ agent: agent("waitingForPermission") });
    const prompt = parse(bashPrompt("pnpm test auth"));

    expect(rowDetail(permission, permission.agent, prompt)).toEqual({
      kind: "permission",
      text: "Wants to run",
      code: "pnpm test auth …",
      since: 5_000,
    });
    expect(islandWhat(permission, prompt)).toEqual({
      text: "wants to run",
      code: "pnpm test auth …",
    });
    expect(islandWhat(permission, null)).toEqual({ text: "needs your permission", code: null });
  });

  it("says how a session failed, and since when", () => {
    const exited = running({ state: { status: "exited", code: 1, signal: null, failure: null } });
    expect(rowDetail(exited, null)).toEqual({
      kind: "failed",
      text: "Exited with code 1",
      code: null,
      since: 9_000,
    });
    const clean = running({ state: { status: "exited", code: 0, signal: null, failure: null } });
    expect(rowDetail(clean, null)).toBeNull();
    const failed = running({ agent: agent("error") });
    expect(rowDetail(failed, failed.agent)?.text).toBe("Stopped with an error");
    const seen = running({ agent: agent("error", { seen: true }) });
    expect(rowDetail(seen, seen.agent)).toBeNull();
  });
});

import { describe, expect, it } from "vitest";

import { viewAgent } from "../attention/agent";
import type { AgentState, SessionKind } from "../lib/ipc";
import { agentState } from "../test/workspaceFixtures";
import { chooseSessionGlyph, type SessionGlyphInput } from "./sessionGlyph";
import type { ProcessStatus } from "./statusText";

function choose(
  agent: (Partial<AgentState> & Pick<AgentState, "status">) | null,
  {
    kind = "claude",
    process = "running",
    processLabel = "Running",
    processDetail,
  }: Partial<Omit<SessionGlyphInput, "agent" | "agentText">> = {},
) {
  const view = viewAgent(agent === null ? null : agentState(agent));
  return chooseSessionGlyph({
    kind,
    process,
    processLabel,
    processDetail,
    agent: view,
    agentText: view ? `tooltip of ${view.longLabel}` : null,
  });
}

describe("the glyph that leads a session", () => {
  it.each([
    ["working", "working"],
    ["waitingForPermission", "waitingForPermission"],
    ["waitingForInput", "waitingForInput"],
    ["waitingForAuth", "waitingForAuth"],
    ["done", "done"],
    ["error", "error"],
    ["somethingNew", "unknown"],
  ])("shows an agent that reports %s as the %s glyph", (status, glyph) => {
    const chosen = choose({ status: status as AgentState["status"], waitingSince: 1 });
    expect(chosen.choice).toMatchObject({ type: "status", status: glyph });
    expect(chosen.key).toBe(glyph);
    expect(chosen.text).toMatch(/^tooltip of /);
  });

  it("turns work with a progress into a progress ring, of its own key", () => {
    const chosen = choose({ status: "working", source: "programStatus", progress: 62 });
    expect(chosen.choice).toMatchObject({ type: "status", status: "working", progress: 62 });
    expect(chosen.key).toBe("working-progress");
    // A progress that moves is the same glyph: no cross-fade on every step.
    expect(choose({ status: "working", progress: 63 }).key).toBe("working-progress");
  });

  it("fades a done the user has seen to a grey check, and dims an error", () => {
    expect(choose({ status: "done", seen: true })).toMatchObject({
      choice: { status: "done", seen: true },
      key: "done-seen",
    });
    expect(choose({ status: "error", seen: true })).toMatchObject({
      choice: { status: "error", seen: true },
      key: "error",
    });
  });

  it("shows a stale wait in its shape, but quiet", () => {
    const chosen = choose({ status: "waitingForPermission", waitingSince: 1, stale: true });
    expect(chosen.choice).toMatchObject({ status: "waitingForPermission", stale: true });
    expect(chosen.key).toBe("waitingForPermission-stale");
  });

  it.each<[SessionKind, string]>([
    ["claude", "none"],
    ["shell", "kind-shell"],
    ["background", "kind-background"],
  ])("shows an idle %s session as %s", (kind, key) => {
    expect(choose(null, { kind }).key).toBe(key);
    expect(choose({ status: "idle" }, { kind }).key).toBe(key);
    expect(choose(null, { kind }).text).toBe("Running");
  });

  it.each<[ProcessStatus, string]>([
    ["dormant", "dormant"],
    ["exitedOk", "exitedOk"],
    ["exitedError", "exitedError"],
    ["failed", "failed"],
    ["starting", "starting"],
  ])("lets a %s process speak over its agent", (process, key) => {
    const chosen = choose(
      { status: "waitingForInput", waitingSince: 1 },
      { process, processLabel: "Exited with code 1", processDetail: "it crashed" },
    );
    expect(chosen.key).toBe(key);
    expect(chosen.text).toBe("Exited with code 1 · it crashed");
  });

  it("puts a fresh wait above a warning, and a warning above work", () => {
    const process = { process: "warning" as const, processLabel: "Profile did not run" };
    expect(choose({ status: "waitingForPermission", waitingSince: 1 }, process).key).toBe(
      "waitingForPermission",
    );
    expect(choose({ status: "working" }, process)).toMatchObject({
      key: "warning",
      text: "Profile did not run",
    });
    expect(choose(null, process).key).toBe("warning");
  });
});

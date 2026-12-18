import { describe, expect, it } from "vitest";

import { AGENT_IDS } from "../lib/ipc";
import { AGENT_NAMES, MARKS, agentLabel, agentName } from "./identity";

describe("the name of an agent", () => {
  it("is known for every id the Rust side sends", () => {
    expect(Object.keys(AGENT_NAMES).sort()).toEqual([...AGENT_IDS].sort());
    expect(agentName("claude-code")).toBe("Claude Code");
    expect(agentName("codex")).toBe("Codex");
    expect(agentName("gemini-cli")).toBe("Gemini CLI");
    expect(agentName("opencode")).toBe("OpenCode");
  });

  it("is nothing for no id, and for an id this version does not know", () => {
    expect(agentName(null)).toBeNull();
    expect(agentName(undefined)).toBeNull();
    for (const id of ["", "Codex", "brew", "toString", "__proto__", "constructor"]) {
      expect(agentName(id)).toBeNull();
    }
  });

  it("never carries a trademark sign", () => {
    for (const name of Object.values(AGENT_NAMES)) expect(name).not.toMatch(/[™®©]/);
  });
});

describe("what a session shows of its agent", () => {
  const shell = { kind: "shell" as const, agentId: "codex" as const };

  it("is its name, by default", () => {
    expect(agentLabel(shell, "name")).toEqual({ name: "Codex", mark: null });
  });

  it("is nothing when the setting is off", () => {
    expect(agentLabel(shell, "off")).toBeNull();
  });

  it("falls back to the name for a logo while no mark is approved", () => {
    expect(MARKS).toEqual({});
    expect(agentLabel(shell, "logo")).toEqual({ name: "Codex", mark: null });
  });

  it("is nothing for a shell without an agent, or a background command", () => {
    expect(agentLabel({ kind: "shell", agentId: null }, "name")).toBeNull();
    expect(agentLabel({ kind: "background", agentId: "codex" }, "name")).toBeNull();
  });
});

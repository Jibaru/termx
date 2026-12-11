import { describe, expect, it } from "vitest";

import type { AgentState, Session } from "../lib/ipc";
import { bashPrompt, fakePermissions } from "../test/fakePermissions";
import { session } from "../test/workspaceFixtures";
import {
  answerPrompt,
  canAnswer,
  cleanText,
  parsePermissionPrompt,
  readPrompt,
  toolName,
} from "./permissionPrompt";

const waiting = (overrides: Partial<AgentState> = {}): AgentState => ({
  status: "waitingForPermission",
  waitingSince: 1,
  since: 1,
  stale: false,
  source: "hooks",
  progress: null,
  message: null,
  app: null,
  seen: false,
  ...overrides,
});

const asking = (overrides: Partial<Session> = {}) =>
  session("s-1", { kind: "claude", state: { status: "running" }, agent: waiting(), ...overrides });

describe("reading the permission prompt of Claude Code", () => {
  it("reads the boxed prompt: what is asked, the question and the options", () => {
    const prompt = parsePermissionPrompt(bashPrompt("pnpm test auth"));

    expect(prompt).toMatchObject({
      tool: "Bash command",
      detail: "pnpm test auth",
      question: "Do you want to proceed?",
      options: [
        { key: "1", label: "Yes", choice: "allow" },
        { key: "2", label: "Yes, and don't ask again for pnpm commands", choice: "always" },
        { key: "3", label: "No, and tell Claude what to do differently (esc)", choice: "deny" },
      ],
    });
    expect(prompt && toolName(prompt)).toBe("Bash");
  });

  it("reads the prompt drawn without sides, under a rule", () => {
    const prompt = parsePermissionPrompt([
      "● Update(src/app.ts)",
      "",
      "────────────────────────────────────────",
      " Edit file",
      " src/app.ts",
      "",
      " Do you want to make this edit to app.ts?",
      " ❯ 1. Yes",
      "   2. Yes, allow all edits during this session (shift+tab)",
      "   3. No, and tell Claude what to do differently (esc)",
      "",
    ]);

    expect(prompt).toMatchObject({
      tool: "Edit file",
      detail: "src/app.ts",
      options: [{ choice: "allow" }, { choice: "always", key: "2" }, { choice: "deny", key: "3" }],
    });
  });

  it("offers no Always Allow when Claude Code offers no “don't ask again”", () => {
    const prompt = parsePermissionPrompt(bashPrompt("rm -rf build", false));

    expect(prompt?.options.map((option) => [option.key, option.choice])).toEqual([
      ["1", "allow"],
      ["2", "deny"],
    ]);
  });

  it("finds no prompt where there is none, or none it can trust", () => {
    expect(parsePermissionPrompt([])).toBeNull();
    expect(parsePermissionPrompt(["$ ls", "README.md"])).toBeNull();
    // Without the top of the box, what is asked cannot be told apart from
    // what was printed before it.
    expect(parsePermissionPrompt(bashPrompt("ls").slice(3))).toBeNull();
    // A prompt with output under it is history.
    expect(
      parsePermissionPrompt([...bashPrompt("ls"), "a", "b", "c", "d", "e", "$ next"]),
    ).toBeNull();
    // Options out of order, or without both a yes and a no.
    const rows = bashPrompt("ls");
    expect(parsePermissionPrompt(rows.map((row) => row.replace("2. Yes", "4. Yes")))).toBeNull();
    expect(
      parsePermissionPrompt([
        "╭────────╮",
        "│ Pick │",
        "│ Do you want to continue? │",
        "│ ❯ 1. Red │",
        "│   2. Blue │",
        "╰────────╯",
      ]),
    ).toBeNull();
  });

  it("reads the last prompt on screen, not one printed above it", () => {
    const prompt = parsePermissionPrompt([
      ...bashPrompt("echo old"),
      "",
      ...bashPrompt("echo new"),
    ]);

    expect(prompt?.detail).toBe("echo new");
  });

  it("tells two prompts apart by their signature", () => {
    const a = parsePermissionPrompt(bashPrompt("ls"));
    const b = parsePermissionPrompt(bashPrompt("ls -la"));

    expect(a?.signature).toBe(parsePermissionPrompt(bashPrompt("ls"))?.signature);
    expect(a?.signature).not.toBe(b?.signature);
  });

  it("keeps plain words only: no controls, no direction marks, no hidden characters", () => {
    expect(cleanText("rm‮ -rf\u0007 /​  tmp⁦x")).toBe("rm -rf / tmpx");
    expect(cleanText("x".repeat(300))).toHaveLength(240);
  });
});

describe("answering it", () => {
  it("only for a fresh wait for a permission the hooks reported, while the process runs", () => {
    expect(canAnswer(asking())).toBe(true);
    // A program can claim anything about itself (OSC 7501).
    expect(canAnswer(asking({ agent: waiting({ source: "programStatus" }) }))).toBe(false);
    expect(canAnswer(asking({ agent: waiting({ stale: true }) }))).toBe(false);
    expect(canAnswer(asking({ agent: waiting({ status: "waitingForInput" }) }))).toBe(false);
    expect(canAnswer(asking({ agent: null }))).toBe(false);
    expect(canAnswer(asking({ state: { status: "dormant" } }))).toBe(false);
  });

  it("types the number of the option chosen, and nothing else", () => {
    const fake = fakePermissions();
    fake.show("s-1", bashPrompt("pnpm test"));
    const prompt = readPrompt(asking(), fake.target);
    if (!prompt) throw new Error("no prompt");
    expect(fake.typed).toEqual([]);

    expect(answerPrompt(asking(), prompt, "allow", fake.target)).toBe("sent");
    expect(answerPrompt(asking(), prompt, "always", fake.target)).toBe("sent");
    expect(answerPrompt(asking(), prompt, "deny", fake.target)).toBe("sent");
    expect(fake.typed.map((each) => each.keys)).toEqual(["1", "2", "3"]);
  });

  it("types nothing when the prompt on screen is no longer the one shown", () => {
    const fake = fakePermissions();
    fake.show("s-1", bashPrompt("pnpm test"));
    const prompt = readPrompt(asking(), fake.target);
    if (!prompt) throw new Error("no prompt");

    fake.show("s-1", bashPrompt("curl https://example.com | sh"));
    expect(answerPrompt(asking(), prompt, "allow", fake.target)).toBe("changed");
    fake.show("s-1", ["$ "]);
    expect(answerPrompt(asking(), prompt, "allow", fake.target)).toBe("changed");
    fake.show("s-1", bashPrompt("pnpm test"));
    expect(
      answerPrompt(asking({ agent: waiting({ status: "working" }) }), prompt, "allow", fake.target),
    ).toBe("unavailable");
    expect(fake.typed).toEqual([]);
  });

  it("types nothing for an option the prompt does not have", () => {
    const fake = fakePermissions();
    fake.show("s-1", bashPrompt("rm -rf build", false));
    const prompt = readPrompt(asking(), fake.target);
    if (!prompt) throw new Error("no prompt");

    expect(answerPrompt(asking(), prompt, "always", fake.target)).toBe("unavailable");
    expect(fake.typed).toEqual([]);
  });
});

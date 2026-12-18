import { act, fireEvent, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import readme from "../../../README.md?raw";
import { TRADEMARK_NOTICE } from "./agents/identity";
import type { AgentId, AgentState, Session } from "./lib/ipc";
import styles from "./styles.css?raw";
import { flush, renderApp } from "./test/fakeWorkspace";
import { agentState, session, singlePane, workspace } from "./test/workspaceFixtures";

/**
 * Which coding agent runs in a session (`Session.agentId`), as text: at the
 * end of the title line of its row, in the subtitle of the toolbar, on the
 * second line of the activity inbox and the meta line of the island's
 * popover; never in the island's pill. `sidebar.agent` turns it off.
 */

const running = (id: string, agentId: AgentId | null, overrides: Partial<Session> = {}) =>
  session(id, {
    title: `Task ${id}`,
    state: { status: "running" },
    terminalId: 1,
    agentId,
    ...overrides,
  });

const waiting = (): AgentState =>
  agentState({
    status: "waitingForPermission",
    source: "programStatus",
    since: Date.now() - 60_000,
    waitingSince: Date.now() - 60_000,
  });

function row(id: string): HTMLElement {
  const element = screen
    .queryAllByTestId("session-row")
    .find((each) => each.dataset.sessionId === id);
  if (!element) throw new Error(`no row for ${id}`);
  return element;
}

const agentOf = (id: string) => within(row(id)).queryByTestId("row-agent");

const mixed = () =>
  workspace(
    [
      running("s-claude", "claude-code", { kind: "claude" }),
      running("s-codex", "codex"),
      running("s-gemini", "gemini-cli"),
      running("s-shell", null),
      running("s-bg", "codex", { kind: "background", command: "codex exec" }),
    ],
    { layout: singlePane("s-codex") },
  );

/** The rules of `styles.css` whose selector list includes `selector`. */
function rulesFor(selector: string): string[] {
  const css = styles.replace(/\/\*[\s\S]*?\*\//g, "");
  const rules = [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)];
  return rules
    .filter(([, selectors]) =>
      (selectors ?? "")
        .split(",")
        .map((each) => each.trim())
        .includes(selector),
    )
    .map(([, , body]) => body ?? "");
}

describe("the row of a session", () => {
  it("names the agent at the end of the title line, and nothing for a shell or a command", async () => {
    await renderApp(mixed());
    expect(agentOf("s-claude")).toHaveTextContent("Claude Code");
    expect(agentOf("s-codex")).toHaveTextContent("Codex");
    expect(agentOf("s-gemini")).toHaveTextContent("Gemini CLI");
    expect(agentOf("s-shell")).toBeNull();
    expect(agentOf("s-bg")).toBeNull();

    // The glyph stays the only thing before the title; the name shares the
    // end of the row with the time and the key hint.
    const codex = row("s-codex");
    expect(codex.firstElementChild).toHaveClass("session-glyph");
    const accessory = codex.querySelector(".row-accessory");
    expect(accessory).toContainElement(agentOf("s-codex"));
    expect(accessory?.querySelector(".row-time")).not.toBeNull();
    expect(within(codex).getByTestId("row-key-equivalent")).toBeInTheDocument();
    // Said in its accessible name and its tooltip.
    expect(codex).toHaveAccessibleName(/^Task s-codex, Codex,/);
    expect(codex).toHaveAttribute("title", expect.stringContaining("Task s-codex · Codex"));
  });

  it("gives the place of the name to the time on hover and to the key hints", () => {
    for (const selector of [
      ".session-row:hover .row-agent",
      ".session-tree[data-hints] .row-agent",
      '.session-row[data-dormant][aria-selected="true"] .row-agent',
    ]) {
      expect(rulesFor(selector).join(";"), selector).toMatch(/opacity:\s*0\b/);
    }
    const agent = rulesFor(".row-agent").join(";");
    expect(agent).toMatch(/font-size:\s*var\(--text-xs\)/);
    expect(agent).toMatch(/color:\s*var\(--label-3\)/);
    expect(styles).toMatch(/--text-xs:\s*11px/);
  });

  it("follows sidebar.agent: off hides it, logo shows the name without a mark", async () => {
    const view = await renderApp(mixed());
    view.editConfig((config) => {
      config.effective.config.sidebar.agent = "off";
      return config;
    });
    expect(screen.queryAllByTestId("row-agent")).toHaveLength(0);
    expect(screen.queryByTestId("toolbar-agent")).toBeNull();

    view.editConfig((config) => {
      config.effective.config.sidebar.agent = "logo";
      return config;
    });
    expect(agentOf("s-codex")).toHaveTextContent("Codex");
    expect(agentOf("s-codex")?.querySelector("img")).toBeNull();
  });

  it("shows nothing for an id this version does not know", async () => {
    await renderApp(
      workspace([running("s-new", "future-agent" as AgentId)], { layout: singlePane("s-new") }),
    );
    expect(agentOf("s-new")).toBeNull();
    expect(screen.queryByTestId("toolbar-agent")).toBeNull();
  });
});

describe("the header of the pane", () => {
  it("puts the agent first in its subtitle", async () => {
    await renderApp(mixed());
    const subtitle = screen.getByTestId("toolbar-agent").parentElement;
    expect(subtitle).toHaveClass("toolbar-subtitle");
    expect(subtitle?.textContent).toMatch(/^Codex·app·main/);
  });

  it("names nothing for a plain shell", async () => {
    await renderApp(workspace([running("s-shell", null)], { layout: singlePane("s-shell") }));
    expect(screen.queryByTestId("toolbar-agent")).toBeNull();
  });
});

describe("waits", () => {
  const blocked = () =>
    workspace(
      [
        running("s-codex", "codex", { agent: waiting() }),
        running("s-shell", null, { agent: waiting() }),
      ],
      { layout: singlePane(null) },
    );

  it("name the agent on the second line of the inbox", async () => {
    await renderApp(blocked());
    fireEvent.keyDown(document.body, { code: "KeyL", key: "L", ctrlKey: true, shiftKey: true });
    const items = screen.getAllByTestId("activity-item");
    const codex = items.find((item) => item.dataset.sessionId === "s-codex");
    const shell = items.find((item) => item.dataset.sessionId === "s-shell");
    expect(codex?.querySelector(".panel-row-subtitle")?.textContent).toMatch(
      /^app·Codex·Needs permission·/,
    );
    expect(shell && within(shell).queryByTestId("activity-item-agent")).toBeNull();
  });

  it("keep the island's pill to the title, and name the agent in its popover", async () => {
    await renderApp(blocked());
    const pill = screen.getByTestId("attention-island-button");
    expect(pill).toHaveTextContent("Task s-codex");
    expect(pill).not.toHaveTextContent("Codex");
    expect(pill.getAttribute("aria-label")).not.toContain("Codex");

    fireEvent.click(pill);
    const popover = screen.getByRole("dialog", { name: "Waiting for You" });
    const item = within(popover)
      .getAllByTestId("waiting-item")
      .find((each) => each.dataset.sessionId === "s-codex");
    expect(item?.querySelector(".waiting-item-meta")).toHaveTextContent(/^app · Codex · main/);
  });
});

describe("the settings", () => {
  it("offer the three ways to show the agent, and write the one chosen", async () => {
    const view = await renderApp(mixed());
    act(() => {
      view.workbench.openSettings();
    });
    fireEvent.click(screen.getByTestId("settings-section-sidebar"));
    const choice = screen.getByRole("radiogroup", { name: "Coding agent" });
    expect(
      within(choice)
        .getAllByRole("radio")
        .map((radio) => radio.textContent),
    ).toEqual(["off", "name", "logo"]);
    expect(within(choice).getByRole("radio", { name: "name" })).toBeChecked();
    fireEvent.click(within(choice).getByRole("radio", { name: "off" }));
    await flush();
    expect(view.config.callsOf("setConfig")).toEqual([
      [[{ op: "set", key: "sidebar.agent", value: "off" }]],
    ]);
    expect(screen.queryAllByTestId("row-agent")).toHaveLength(0);
  });

  it("say in About that termx is independent of the makers of the agents", async () => {
    const view = await renderApp(mixed());
    act(() => {
      view.workbench.openSettings();
    });
    fireEvent.click(screen.getByTestId("settings-section-about"));
    await flush();
    expect(screen.getByTestId("settings-about-version")).toHaveTextContent("0.0.0");
    expect(screen.getByTestId("settings-about-notice")).toHaveTextContent(TRADEMARK_NOTICE);
    expect(TRADEMARK_NOTICE).not.toMatch(/[™®]/);
    // The same words in the README.
    expect(readme.replace(/\s+/g, " ")).toContain(TRADEMARK_NOTICE);
  });
});

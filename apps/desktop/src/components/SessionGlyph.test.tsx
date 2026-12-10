import { act, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import styles from "../styles/glyphs.css?raw";
import type { AgentState, Session } from "../lib/ipc";
import { agentState, session } from "../test/workspaceFixtures";
import { AgentMessage } from "./AgentMessage";
import { DURATION } from "../theme/motion";
import { SessionGlyph } from "./SessionGlyph";

const running = (overrides: Partial<Session> = {}) =>
  session("s-1", { kind: "claude", state: { status: "running" }, ...overrides });

function glyph(agent: AgentState | null, overrides: Partial<Session> = {}) {
  return <SessionGlyph session={running(overrides)} agent={agent} />;
}

const slot = () => screen.getByTestId("agent-slot");
const shape = () =>
  slot().querySelector(".glyph-layer:not([data-leaving]) svg")?.getAttribute("data-shape");

describe("the glyph of a session", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("shows the progress a program reports as a determinate ring, and says it in words", () => {
    render(glyph(agentState({ status: "working", source: "programStatus", progress: 40 })));

    expect(slot()).toHaveAttribute("data-status", "working");
    expect(slot()).toHaveAttribute("data-progress", "40");
    expect(slot()).toHaveAttribute("data-glyph", "working-progress");
    expect(shape()).toBe("status-working-progress");
    expect(slot().querySelector(".icon-progress")).toHaveAttribute("stroke-dasharray", "40 100");
    // No chip of words next to it: the words are its name and its tooltip.
    expect(slot()).toHaveTextContent("");
    expect(screen.getByRole("img", { name: /^Working · 40%/ })).toBe(slot());
    expect(slot().getAttribute("title")).toMatch(/^Working · 40%/);
  });

  it.each([
    ["working", "status-working", /^Working/],
    ["waitingForPermission", "status-waitingForPermission", /^Waiting for permission/],
    ["waitingForInput", "status-waitingForInput", /^Waiting for input/],
    ["waitingForAuth", "status-waitingForAuth", /^Waiting for you to sign in/],
    ["done", "status-done", /^Done/],
    ["error", "status-error", /^Error/],
  ])("draws %s as its own shape, named in words", (status, drawn, name) => {
    render(glyph(agentState({ status: status as AgentState["status"], waitingSince: 1 })));

    expect(shape()).toBe(drawn);
    expect(screen.getByRole("img", { name })).toBe(slot());
    // The glyph inside is decorative: the slot carries the name, once.
    expect(screen.getAllByRole("img")).toHaveLength(1);
  });

  it("shows a sign-in like a permission, and an error in red, dimmed once seen", () => {
    const { rerender } = render(
      glyph(agentState({ status: "waitingForAuth", source: "programStatus", waitingSince: 1 })),
    );
    expect(slot()).toHaveAttribute("data-tone", "attention");
    expect(slot().querySelector("svg")).toHaveAttribute("data-tone", "attention");
    rerender(glyph(agentState({ status: "error", source: "programStatus" })));
    expect(slot()).toHaveAttribute("data-tone", "error");
    expect(slot()).not.toHaveAttribute("data-seen");
    rerender(glyph(agentState({ status: "error", source: "programStatus", seen: true })));
    expect(slot()).toHaveAttribute("data-seen", "true");
    expect(shape()).toBe("status-error");
  });

  it("fades a done the user has seen to a grey check", () => {
    const { rerender } = render(glyph(agentState({ status: "done" })));
    expect(shape()).toBe("status-done");
    expect(slot().querySelector("svg")).toHaveAttribute("data-tone", "accent");

    rerender(glyph(agentState({ status: "done", seen: true })));
    expect(shape()).toBe("status-done-seen");
    expect(slot().querySelector(".glyph-layer:not([data-leaving]) svg")).toHaveAttribute(
      "data-tone",
      "muted",
    );
  });

  it("is empty for an idle Claude Code session, and the kind glyph for a shell", () => {
    const { rerender } = render(glyph(null));
    expect(slot()).toHaveAttribute("data-status", "none");
    expect(slot()).toBeEmptyDOMElement();
    expect(slot()).not.toHaveAttribute("role");

    rerender(glyph(null, { kind: "shell" }));
    expect(shape()).toBe("kind-shell");
    expect(screen.getByRole("img", { name: "Running" })).toBe(slot());

    rerender(glyph(null, { kind: "background" }));
    expect(shape()).toBe("kind-background");
  });

  it("says how the process ended, over what the agent said last", () => {
    render(
      glyph(agentState({ status: "working" }), {
        state: { status: "exited", code: 1, signal: null, failure: null },
      }),
    );
    expect(shape()).toBe("status-exitedError");
    expect(screen.getByRole("img", { name: "Exited with code 1" })).toBe(slot());
  });

  it("never dims or greys a process glyph with the marks of the agent", () => {
    const crashed = { state: { status: "exited", code: 1, signal: null, failure: null } } as const;
    const { rerender } = render(glyph(agentState({ status: "working", stale: true }), crashed));
    expect(shape()).toBe("status-exitedError");
    expect(slot()).toHaveAttribute("data-status", "working");
    for (const mark of ["data-stale", "data-seen", "data-tone", "data-progress"]) {
      expect(slot()).not.toHaveAttribute(mark);
    }

    rerender(glyph(agentState({ status: "error", seen: true }), crashed));
    expect(shape()).toBe("status-exitedError");
    expect(slot()).not.toHaveAttribute("data-seen");
  });

  it("keeps the marks of the agent while its glyph is the one drawn", () => {
    const { rerender } = render(glyph(agentState({ status: "waitingForInput", stale: true })));
    expect(slot()).toHaveAttribute("data-stale", "true");
    expect(slot()).toHaveAttribute("data-tone", "neutral");
    rerender(glyph(agentState({ status: "done", seen: true })));
    expect(slot()).toHaveAttribute("data-seen", "true");
  });

  it("shows a done the user has not seen after the process exited cleanly", () => {
    render(
      glyph(agentState({ status: "done", source: "programStatus" }), {
        state: { status: "exited", code: 0, signal: null, failure: null },
      }),
    );
    expect(shape()).toBe("status-done");
    expect(slot().getAttribute("aria-label")).toMatch(/^Done · .* · Exited$/);
  });

  it("shows a resume-blocked exit as failed, in the tone of its words", () => {
    render(
      glyph(null, {
        state: { status: "exited", code: 0, signal: null, failure: null },
        resumeBlock: { kind: "resumeFailed", message: "Claude Code exited with code 1" },
      }),
    );
    expect(shape()).toBe("status-failed");
  });

  it("cross-fades the old glyph into the new one, then drops it", () => {
    vi.useFakeTimers();
    const { rerender } = render(glyph(agentState({ status: "working" })));
    expect(slot().querySelector("[data-leaving]")).toBeNull();
    // The first glyph is not animated in: only a change is.
    expect(slot().querySelector("[data-entering]")).toBeNull();

    rerender(glyph(agentState({ status: "waitingForPermission", waitingSince: 1 })));
    const leaving = slot().querySelector("[data-leaving]");
    expect(leaving?.querySelector("svg")).toHaveAttribute("data-shape", "status-working");
    expect(leaving).toHaveAttribute("aria-hidden", "true");
    expect(slot().querySelector("[data-entering] svg")).toHaveAttribute(
      "data-shape",
      "status-waitingForPermission",
    );

    act(() => {
      vi.advanceTimersByTime(DURATION.morph + 50);
    });
    expect(slot().querySelector("[data-leaving]")).toBeNull();
    expect(slot().querySelectorAll("svg")).toHaveLength(1);
  });

  it("does not cross-fade while only the progress moves", () => {
    const { rerender } = render(glyph(agentState({ status: "working", progress: 10 })));
    rerender(glyph(agentState({ status: "working", progress: 20 })));

    expect(slot().querySelector("[data-leaving]")).toBeNull();
    expect(slot().querySelector(".icon-progress")).toHaveAttribute("stroke-dasharray", "20 100");
  });

  it("turns at 1.2 s a turn, morphs in 200 ms with the motion tokens, and keeps still for reduced motion", () => {
    expect(styles).toMatch(/\.glyph-spin \{[^}]*animation: glyph-spin 1\.2s linear infinite/);
    expect(styles).toMatch(/glyph-in var\(--duration-morph\) var\(--ease\) both/);
    expect(styles).toMatch(/glyph-out var\(--duration-morph\) var\(--ease\) both/);
    expect(DURATION.morph).toBe(200);
    const reduced = /@media \(prefers-reduced-motion: reduce\) \{([\s\S]*?)\n\}/.exec(styles)?.[1];
    expect(reduced).toMatch(/\.glyph-spin,\s*\.glyph-layer\[data-entering\] \{\s*animation: none;/);
    expect(reduced).toMatch(/\.glyph-layer\[data-leaving\] \{\s*display: none;/);
    expect(reduced).toMatch(/\.icon-progress \{\s*transition: none;/);
  });
});

describe("the message of a program", () => {
  it("is text, never markup", () => {
    const message = '<img src=x onerror="alert(1)"> <b>bold</b>';
    const { container } = render(
      <AgentMessage
        agent={agentState({ status: "working", source: "programStatus", message, app: "evil" })}
      />,
    );
    const shown = screen.getByTestId("agent-message");
    expect(shown.textContent).toBe(`evil: ${message}`);
    expect(container.querySelector("img")).toBeNull();
    expect(container.querySelector("b")).toBeNull();
    expect(shown).toHaveAttribute("dir", "auto");
  });

  it("is nothing without a message", () => {
    const { container } = render(<AgentMessage agent={agentState({ status: "working" })} />);
    expect(container).toBeEmptyDOMElement();
  });
});

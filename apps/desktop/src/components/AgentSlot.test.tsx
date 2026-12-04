import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { agentState } from "../test/workspaceFixtures";
import { AgentMessage, AgentSlot } from "./AgentSlot";

describe("the agent slot", () => {
  it("shows the progress a program reports, as a ring and in words", () => {
    render(
      <AgentSlot
        agent={agentState({ status: "working", source: "programStatus", progress: 40 })}
      />,
    );
    const slot = screen.getByTestId("agent-slot");
    expect(slot).toHaveAttribute("data-status", "working");
    expect(slot).toHaveAttribute("data-progress", "40");
    expect(slot).toHaveTextContent("Working 40%");
    expect(slot.querySelector("[data-shape='status-working-progress']")).not.toBeNull();
  });

  it("shows a sign-in like a permission, and an error in red", () => {
    const { rerender } = render(
      <AgentSlot
        agent={agentState({ status: "waitingForAuth", source: "programStatus", waitingSince: 1 })}
      />,
    );
    expect(screen.getByTestId("agent-slot")).toHaveAttribute("data-tone", "attention");
    rerender(<AgentSlot agent={agentState({ status: "error", source: "programStatus" })} />);
    expect(screen.getByTestId("agent-slot")).toHaveAttribute("data-tone", "error");
    expect(screen.getByTestId("agent-slot")).not.toHaveAttribute("data-seen");
    rerender(
      <AgentSlot agent={agentState({ status: "error", source: "programStatus", seen: true })} />,
    );
    expect(screen.getByTestId("agent-slot")).toHaveAttribute("data-seen", "true");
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

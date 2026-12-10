import { viewAgent } from "../attention/agent";
import type { AgentState } from "../lib/ipc";

/**
 * The one line a program says about what it does (`OSC 7501` `msg`), with
 * the name of the program when it gave one. It is untrusted output: React
 * renders it as text, never as markup, and the Rust side already removed
 * control characters and characters that reorder text, and cut it short.
 * Nothing when there is no message. Hidden from screen readers: the glyph
 * of the session already says it in its label.
 */
export function AgentMessage({
  agent,
  testId = "agent-message",
}: {
  agent: AgentState | null;
  testId?: string;
}) {
  const view = viewAgent(agent);
  if (view?.message == null || view.stale) return null;
  const text = view.app === null ? view.message : `${view.app}: ${view.message}`;
  return (
    <span
      className="agent-message"
      data-testid={testId}
      data-seen={view.seen || undefined}
      dir="auto"
      title={text}
      aria-hidden="true"
    >
      {text}
    </span>
  );
}

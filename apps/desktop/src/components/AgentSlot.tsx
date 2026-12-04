import { agentTooltip, viewAgent } from "../attention/agent";
import type { AgentState } from "../lib/ipc";
import { useNow } from "../workspace/clock";
import { StatusIcon } from "../icons/StatusIcon";
import { relativeTime } from "../workspace/describe";

/**
 * What the agent of a session does: working (with its progress when the
 * program reports one), waiting for the user, done, failed. Empty while
 * the session reports nothing (`agent` is `null`). A status this version
 * does not know shows as unknown, and a stale report dimmed: both neutral,
 * never loud. A `done` or an `error` the user has seen is dimmed too.
 */
export function AgentSlot({
  agent,
  testId = "agent-slot",
}: {
  agent: AgentState | null;
  testId?: string;
}) {
  const now = useNow();
  const view = viewAgent(agent);
  if (!view) {
    return <span className="agent-slot" data-testid={testId} data-status="none" />;
  }
  const since = view.waiting ? (view.waitingSince ?? view.since) : null;
  const tooltip = agentTooltip(view, now);
  return (
    <span
      className="agent-slot"
      data-testid={testId}
      data-status={view.icon}
      data-tone={view.tone}
      data-stale={view.stale || undefined}
      data-seen={view.seen || undefined}
      data-progress={view.progress ?? undefined}
      title={tooltip}
      aria-label={tooltip}
      role="img"
    >
      <StatusIcon status={view.icon} progress={view.progress} size={12} decorative />
      <span aria-hidden="true">
        {view.label}
        {since !== null && ` · ${relativeTime(now, since)}`}
      </span>
    </span>
  );
}

/**
 * The one line a program says about what it does (`OSC 7501` `msg`), with
 * the name of the program when it gave one. It is untrusted output: React
 * renders it as text, never as markup, and the Rust side already removed
 * control characters and characters that reorder text, and cut it short.
 * Nothing when there is no message. Hidden from screen readers: the agent
 * slot next to it already says it in its label.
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

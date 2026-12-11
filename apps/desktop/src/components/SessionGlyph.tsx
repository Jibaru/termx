import { type ReactNode, useEffect, useState } from "react";

import { agentTooltip, viewAgent } from "../attention/agent";
import type { IconSize } from "../icons/Glyph";
import { KindIcon } from "../icons/KindIcon";
import { chooseSessionGlyph, type GlyphChoice } from "../icons/sessionGlyph";
import { StatusIcon } from "../icons/StatusIcon";
import type { AgentState, Session } from "../lib/ipc";
import { useNow } from "../workspace/clock";
import { DURATION } from "../theme/motion";
import { describeState, statusOf } from "../workspace/describe";

/**
 * How long the old glyph takes to fade out when the state changes: the
 * `--duration-morph` of the motion tokens, plus a frame of slack so that
 * the layer is gone only once its animation ended.
 */
const LEAVE_MS = DURATION.morph + 20;

/**
 * The one glyph that leads a session and carries its whole state (see
 * `chooseSessionGlyph`). Its words are its accessible name and its
 * tooltip: the shape and the colour say it again, never the colour alone.
 * When the state changes, the old glyph cross-fades into the new one.
 *
 * The data attributes, for the tests and the end-to-end specs:
 *
 * - `data-status` is what the agent reports, whatever is drawn (`none`
 *   while no report may be shown): a crashed session whose agent said it
 *   was working still has `working` here.
 * - `data-glyph` is what is drawn (`chooseSessionGlyph`'s key).
 * - `data-tone`, `data-stale`, `data-seen` and `data-progress` describe the
 *   agent's glyph, and are there only while it is the one drawn: a process
 *   glyph that won over it is never dimmed or greyed by them.
 */
export function SessionGlyph({
  session,
  agent,
  testId = "agent-slot",
  size = 16,
}: {
  session: Session;
  /** The agent state, when it may be shown (`shownAgent`). */
  agent: AgentState | null;
  testId?: string;
  size?: IconSize;
}) {
  const now = useNow();
  const view = viewAgent(agent);
  const state = describeState(session);
  const glyph = chooseSessionGlyph({
    kind: session.kind,
    process: statusOf(session),
    processLabel: state.label,
    processTone: state.tone,
    processDetail: state.detail,
    agent: view,
    agentText: view ? agentTooltip(view, now) : null,
  });
  const drawn = drawChoice(glyph.choice, size);
  const leaving = useLeaving(glyph.key, drawn);
  const shown = glyph.choice.type !== "none";
  const ofAgent =
    glyph.choice.type === "status" && glyph.choice.source === "agent" ? glyph.choice : null;

  return (
    <span
      className="session-glyph"
      data-testid={testId}
      data-status={view?.icon ?? "none"}
      data-glyph={glyph.key}
      data-tone={ofAgent ? view?.tone : undefined}
      data-stale={ofAgent?.stale === true || undefined}
      data-seen={ofAgent?.seen === true || undefined}
      data-progress={ofAgent?.progress ?? undefined}
      title={glyph.text}
      {...(shown ? { role: "img", "aria-label": glyph.text } : {})}
    >
      {shown && (
        <span key={glyph.key} className="glyph-layer" data-entering={leaving ? true : undefined}>
          {drawn}
        </span>
      )}
      {leaving && (
        <span
          key={`leaving-${leaving.key}`}
          className="glyph-layer"
          data-leaving
          aria-hidden="true"
        >
          {leaving.node}
        </span>
      )}
    </span>
  );
}

function drawChoice(choice: GlyphChoice, size: IconSize): ReactNode {
  switch (choice.type) {
    case "none":
      return null;
    case "kind":
      return <KindIcon kind={choice.kind} size={size} />;
    case "status":
      return (
        <StatusIcon
          status={choice.status}
          progress={choice.progress}
          seen={choice.seen}
          size={size}
          decorative
        />
      );
  }
}

interface Layer {
  key: string;
  node: ReactNode;
}

/**
 * The glyph that was shown before `key` changed, for as long as it takes
 * to fade out; `null` otherwise.
 */
function useLeaving(key: string, node: ReactNode): Layer | null {
  const [current, setCurrent] = useState<Layer>({ key, node });
  const [leaving, setLeaving] = useState<Layer | null>(null);
  // Adjusting state to a new key while rendering, as React recommends over
  // an effect: the old glyph and the new one are drawn in the same frame.
  if (current.key !== key) {
    setCurrent({ key, node });
    setLeaving(current.node === null ? null : current);
  }
  useEffect(() => {
    if (leaving === null) return;
    const timer = setTimeout(() => {
      setLeaving(null);
    }, LEAVE_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [leaving]);
  return leaving;
}

import type { AgentIconStatus } from "../icons/statusText";
import type { AgentState, Session, WorkspaceSnapshot } from "../lib/ipc";
import { isLive } from "../workspace/describe";
import { buildSidebar } from "../workspace/grouping";

/**
 * What the agent of a session does, as the window shows it, and which
 * sessions need the user.
 *
 * A session needs the user when its agent waits for them (a permission, a
 * sign-in or an answer), its report is fresh (not `stale`), and its process
 * runs. Nothing else is ever loud: a stale report is shown quietly, an
 * unknown status neutrally, and a `done` or an `error` the user has seen
 * dimmed.
 *
 * An agent state comes from the hooks of the Claude Code plugin, or from
 * the program itself (`OSC 7501`). The first is only trusted while the
 * plugin reports (`reporting`); the second needs no plugin at all.
 */

/**
 * Whether `agent` may be shown: a report of the program always, a report of
 * the hooks while the plugin reports.
 */
export function agentShown(agent: AgentState | null | undefined, reporting: boolean): boolean {
  if (!agent) return false;
  return reporting || agent.source === "programStatus";
}

/** `agent` when it may be shown (see `agentShown`), otherwise `null`. */
export function shownAgent(
  agent: AgentState | null | undefined,
  reporting: boolean,
): AgentState | null {
  return agent && agentShown(agent, reporting) ? agent : null;
}

/** A time of the workspace (milliseconds since 1970), or `null` if it is not one. */
export function toMillis(value: number | null | undefined): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

export interface AgentView {
  icon: AgentIconStatus;
  /** Short, for the row: "Needs permission". */
  label: string;
  /** Longer, for tooltips and screen readers: "Waiting for permission". */
  longLabel: string;
  /** How it is coloured. `attention` only while it waits and is fresh. */
  tone: "busy" | "attention" | "ok" | "error" | "neutral";
  /** It waits for the user, and the report is fresh. */
  waiting: boolean;
  stale: boolean;
  /** A `done` or an `error` the user has seen: shown dimmed. */
  seen: boolean;
  /** How far along the work is, 0 to 100, when the program said so. */
  progress: number | null;
  /** What the program says it does: plain text, never markup. */
  message: string | null;
  /** The program that reported it, when it said so. */
  app: string | null;
  /** Since when it waits, in milliseconds since 1970. */
  waitingSince: number | null;
  /** Since when it has its status, in milliseconds since 1970. */
  since: number | null;
}

const KNOWN: Record<
  Exclude<AgentIconStatus, "unknown">,
  { label: string; longLabel: string; tone: AgentView["tone"] }
> = {
  working: { label: "Working", longLabel: "Working", tone: "busy" },
  waitingForPermission: {
    label: "Needs permission",
    longLabel: "Waiting for permission",
    tone: "attention",
  },
  waitingForAuth: {
    label: "Needs sign-in",
    longLabel: "Waiting for you to sign in",
    tone: "attention",
  },
  waitingForInput: {
    label: "Waiting for input",
    longLabel: "Waiting for input",
    tone: "attention",
  },
  done: { label: "Done", longLabel: "Done", tone: "ok" },
  error: { label: "Error", longLabel: "Error", tone: "error" },
  idle: { label: "Idle", longLabel: "Idle", tone: "neutral" },
};

/** A percentage the program reported, or `null`. */
function toProgress(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value)
    ? Math.round(Math.min(100, Math.max(0, value)))
    : null;
}

/** A line of text the program reported, or `null`. */
function toText(value: unknown): string | null {
  return typeof value === "string" && value.trim() !== "" ? value : null;
}

/** What to show for `agent`, or `null` when there is nothing to show. */
export function viewAgent(agent: AgentState | null | undefined): AgentView | null {
  if (!agent) return null;
  const status = agent.status as string;
  // Own keys only: a status such as "constructor" is unknown, not a method.
  const known = Object.hasOwn(KNOWN, status) ? KNOWN[status as keyof typeof KNOWN] : null;
  const stale = agent.stale;
  const waitingSince = toMillis(agent.waitingSince);
  const since = toMillis(agent.since) ?? waitingSince;
  const extra = {
    progress: toProgress(agent.progress),
    message: toText(agent.message),
    app: toText(agent.app),
  };
  if (!known) {
    return {
      icon: "unknown",
      label: "Unknown",
      longLabel: "Unknown state",
      tone: "neutral",
      waiting: false,
      stale,
      seen: false,
      waitingSince: null,
      since,
      ...extra,
    };
  }
  // Only a finished state can be seen; anything else is news.
  const seen = agent.seen && (status === "done" || status === "error");
  const waiting = known.tone === "attention" && !stale;
  const progress = extra.progress;
  return {
    icon: status as AgentIconStatus,
    label:
      progress !== null && status === "working"
        ? `${known.label} ${String(progress)}%`
        : known.label,
    longLabel: known.longLabel,
    // A stale report is quiet, whatever it says.
    tone: stale ? "neutral" : known.tone,
    waiting,
    stale,
    seen,
    waitingSince,
    since,
    ...extra,
  };
}

/** "under 1 min", "3 min", "2 h", "4 d": how long `ms` is, for tooltips. */
export function formatDuration(ms: number): string {
  const minutes = Math.floor(Math.max(0, ms) / 60_000);
  if (minutes < 1) return "under 1 min";
  if (minutes < 60) return `${String(minutes)} min`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${String(hours)} h`;
  return `${String(Math.floor(hours / 24))} d`;
}

/**
 * The tooltip of an agent state: "Waiting for permission · 3 min", or for
 * a stale one "Waiting for permission · last seen 5 min ago".
 */
export function agentTooltip(view: AgentView, now: number): string {
  if (view.stale) {
    return view.since === null
      ? `${view.longLabel} · no longer reporting`
      : `${view.longLabel} · last seen ${formatDuration(now - view.since)} ago`;
  }
  const parts = [view.app === null ? view.longLabel : `${view.app}: ${view.longLabel}`];
  if (view.progress !== null) parts.push(`${String(view.progress)}%`);
  if (view.message !== null) parts.push(view.message);
  const from = view.waiting ? (view.waitingSince ?? view.since) : view.since;
  if (from !== null) parts.push(formatDuration(now - from));
  if (view.seen) parts.push("seen");
  return parts.join(" · ");
}

/** Whether `session` needs the user now. */
export function isWaiting(session: Session): boolean {
  return isLive(session) && viewAgent(session.agent)?.waiting === true;
}

/**
 * Whether `session` just finished or failed and the user has not seen it:
 * worth a "done" notification, when the user asked for them.
 */
export function isUnseenFinish(session: Session): boolean {
  const view = viewAgent(session.agent);
  return (
    view !== null && (view.icon === "done" || view.icon === "error") && !view.stale && !view.seen
  );
}

/**
 * Whether `session` needs the user and may say so: it waits (fresh, and its
 * process runs), and its state may be shown (`agentShown`). What the island
 * lists, and what a collapsed project counts.
 */
export function needsUser(session: Session, reporting: boolean): boolean {
  return isWaiting(session) && agentShown(session.agent, reporting);
}

/** When `session` started to wait, for ordering: the oldest first. */
function waitingKey(session: Session): number {
  const view = viewAgent(session.agent);
  return view?.waitingSince ?? view?.since ?? session.lastActivityAt;
}

/**
 * The sessions that need the user, the one that has waited longest first.
 * Sessions that started to wait at the same time keep the order of the
 * sidebar. Without `reporting` (the plugin of Claude Code does not report),
 * only the waits the programs reported themselves count.
 */
export function attentionQueue(workspace: WorkspaceSnapshot, reporting = true): Session[] {
  const order = buildSidebar(workspace).order;
  const rank = new Map(order.map((id, index) => [id, index]));
  return workspace.sessions
    .filter((session) => needsUser(session, reporting))
    .sort(
      (a, b) =>
        waitingKey(a) - waitingKey(b) ||
        (rank.get(a.id) ?? Infinity) - (rank.get(b.id) ?? Infinity),
    );
}

/**
 * Identifies one wait of a session, so that a notification is sent once
 * per wait: a new wait has a new `waitingSince`.
 */
export function waitKey(session: Session): string {
  const view = viewAgent(session.agent);
  return `${session.id}\u0000${String(view?.waitingSince ?? view?.icon ?? "")}`;
}

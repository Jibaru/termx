import type { Session, SessionId, WorkspaceSnapshot } from "../lib/ipc";
import { buildSidebar, type SidebarModel } from "../workspace/grouping";
import { agentShown, isUnseenFinish, isWaiting, viewAgent } from "./agent";

/**
 * What the sessions are doing, across the window: the filter of the
 * sidebar and the activity inbox.
 *
 * Like the rest of the attention code, a state of the hooks only counts
 * while the plugin of Claude Code reports (`reporting`); a state the
 * program reported itself (`OSC 7501`) always does.
 */

// --- The filter of the sidebar -------------------------------------------------

/**
 * What the sidebar shows: every session, those that wait for the user,
 * those that work, or those that are done or failed (the ones not seen
 * first).
 */
export type ActivityFilter = "all" | "waiting" | "working" | "finished";

export const ACTIVITY_FILTERS: readonly ActivityFilter[] = [
  "all",
  "waiting",
  "working",
  "finished",
];

/** The filter after `filter`: all → waiting → working → done or failed → all. */
export function nextFilter(filter: ActivityFilter): ActivityFilter {
  const index = ACTIVITY_FILTERS.indexOf(filter);
  return ACTIVITY_FILTERS[(index + 1) % ACTIVITY_FILTERS.length] ?? "all";
}

/** What the chip of a filter says. */
export const FILTER_LABELS: Record<ActivityFilter, string> = {
  all: "All",
  waiting: "Waiting",
  working: "Working",
  finished: "Done or failed",
};

/** Whether `session` is shown under `filter`. */
export function matchesFilter(
  session: Session,
  filter: ActivityFilter,
  reporting: boolean,
): boolean {
  if (filter === "all") return true;
  if (!agentShown(session.agent, reporting)) return false;
  const view = viewAgent(session.agent);
  if (!view) return false;
  switch (filter) {
    case "waiting":
      return isWaiting(session);
    case "working":
      return view.icon === "working" && !view.stale;
    case "finished":
      return (view.icon === "done" || view.icon === "error") && !view.stale;
  }
}

/**
 * The sidebar under `filter`: only the rows it shows, in groups that keep
 * their order; a group with nothing to show is left out. Under "done or
 * failed", the sessions not seen yet come first in each group.
 */
export function filterSidebar(
  model: SidebarModel,
  filter: ActivityFilter,
  reporting: boolean,
): SidebarModel {
  if (filter === "all") return model;
  const keep = (sessions: readonly Session[]): Session[] => {
    const shown = sessions.filter((session) => matchesFilter(session, filter, reporting));
    if (filter !== "finished") return shown;
    const unseen = (session: Session) => (viewAgent(session.agent)?.seen ? 1 : 0);
    // A stable sort: the order of the sidebar among equals.
    return shown
      .map((session, index) => ({ session, index }))
      .sort((a, b) => unseen(a.session) - unseen(b.session) || a.index - b.index)
      .map(({ session }) => session);
  };
  const groups = model.groups
    .map((group) => ({ project: group.project, sessions: keep(group.sessions) }))
    .filter((group) => group.sessions.length > 0);
  const background = keep(model.background);
  return {
    groups,
    background,
    order: [
      ...groups.flatMap((group) => group.sessions.map((session) => session.id)),
      ...background.map((session) => session.id),
    ],
  };
}

/** How many sessions `filter` shows. */
export function filterCount(
  workspace: Pick<WorkspaceSnapshot, "sessions">,
  filter: ActivityFilter,
  reporting: boolean,
): number {
  return workspace.sessions.filter((session) => matchesFilter(session, filter, reporting)).length;
}

// --- The activity inbox -----------------------------------------------------

/** Why a session is in the inbox, in the order the inbox lists them. */
export type InboxReason = "waiting" | "error" | "done" | "working";

export interface InboxEntry {
  session: Session;
  reason: InboxReason;
  /** When what it is listed for began, in milliseconds since 1970. */
  since: number;
}

const REASON_RANK: Record<InboxReason, number> = { waiting: 0, error: 1, done: 2, working: 3 };

/** Waits that block a session outright (a permission, a sign-in) come first. */
function loudness(session: Session): number {
  const icon = viewAgent(session.agent)?.icon;
  return icon === "waitingForPermission" || icon === "waitingForAuth" ? 0 : 1;
}

/**
 * The sessions of the activity inbox: those that wait for the user (the
 * loud waits first, then the one waiting longest), those that failed and
 * those done that the user has not seen (the latest first), then those
 * that work and said how far along they are (in the order of the
 * sidebar).
 */
export function inboxEntries(workspace: WorkspaceSnapshot, reporting: boolean): InboxEntry[] {
  const order = buildSidebar(workspace).order;
  const rank = new Map(order.map((id, index) => [id, index]));
  const entries: InboxEntry[] = [];
  for (const session of workspace.sessions) {
    if (!agentShown(session.agent, reporting)) continue;
    const view = viewAgent(session.agent);
    if (!view) continue;
    const since = view.since ?? session.lastActivityAt;
    if (isWaiting(session)) {
      entries.push({ session, reason: "waiting", since: view.waitingSince ?? since });
    } else if (isUnseenFinish(session)) {
      entries.push({ session, reason: view.icon === "error" ? "error" : "done", since });
    } else if (view.icon === "working" && !view.stale && view.progress !== null) {
      entries.push({ session, reason: "working", since });
    }
  }
  const sidebar = (entry: InboxEntry) => rank.get(entry.session.id) ?? Infinity;
  return entries.sort((a, b) => {
    const byReason = REASON_RANK[a.reason] - REASON_RANK[b.reason];
    if (byReason !== 0) return byReason;
    switch (a.reason) {
      case "waiting":
        return (
          loudness(a.session) - loudness(b.session) || a.since - b.since || sidebar(a) - sidebar(b)
        );
      case "working":
        return sidebar(a) - sidebar(b);
      default:
        return b.since - a.since || sidebar(a) - sidebar(b);
    }
  });
}

/**
 * The session selected after a move of `step` (1 down, -1 up) from
 * `current` in `ids`, wrapping around. With no selection (or one that is
 * gone), the first or the last.
 */
export function moveSelection(
  ids: readonly SessionId[],
  current: SessionId | null,
  step: 1 | -1,
): SessionId | null {
  if (ids.length === 0) return null;
  const index = current === null ? -1 : ids.indexOf(current);
  if (index === -1) return (step === 1 ? ids[0] : ids.at(-1)) ?? null;
  return ids[(index + step + ids.length) % ids.length] ?? null;
}

/**
 * The selection once the list changed: the same session while it is listed,
 * else the one now where it was, else nothing.
 */
export function keepSelection(
  ids: readonly SessionId[],
  current: SessionId | null,
  previous: readonly SessionId[],
): SessionId | null {
  if (current !== null && ids.includes(current)) return current;
  if (ids.length === 0) return null;
  const was = current === null ? -1 : previous.indexOf(current);
  return ids[Math.min(Math.max(was, 0), ids.length - 1)] ?? null;
}

/**
 * The entries whose session title, project or message has every word of
 * `query` (case and accents aside), in the order of `entries`. Without a
 * query, all of them.
 */
export function searchInbox(
  entries: readonly InboxEntry[],
  query: string,
  message: (entry: InboxEntry) => string,
): InboxEntry[] {
  const words = fold(query)
    .split(/\s+/u)
    .filter((word) => word !== "");
  if (words.length === 0) return [...entries];
  return entries.filter((entry) => {
    const text = fold(`${entry.session.title} ${entry.session.project.name} ${message(entry)}`);
    return words.every((word) => text.includes(word));
  });
}

function fold(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
}

/** The entries in runs of one reason, as the inbox shows them under headers. */
export function groupInbox(
  entries: readonly InboxEntry[],
): { reason: InboxReason; entries: InboxEntry[] }[] {
  const groups: { reason: InboxReason; entries: InboxEntry[] }[] = [];
  for (const entry of entries) {
    const last = groups.at(-1);
    if (last?.reason === entry.reason) last.entries.push(entry);
    else groups.push({ reason: entry.reason, entries: [entry] });
  }
  return groups;
}

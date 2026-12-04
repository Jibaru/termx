import type { ClaudeIntegrationStore } from "../claude/integration";
import type { AttentionNotification, Session, SessionId, WorkspaceSnapshot } from "../lib/ipc";
import type { FocusSource } from "../lib/windowFocus";
import { buildSidebar } from "../workspace/grouping";
import { visibleSessions } from "../workspace/layoutTree";
import type { WorkspaceStore } from "../workspace/workspaceStore";
import { badgeCount } from "./badge";
import { agentShown, attentionQueue, isUnseenFinish, isWaiting, viewAgent, waitKey } from "./agent";
import type { AlertKind, AlertPrefs } from "./alertPrefs";
import { playSound, type SoundPlayer } from "./sound";

/**
 * Tells the user when a session starts to need them, without crying wolf
 * and without losing a wait.
 *
 * Each wait of a session (identified by its `waitingSince`) is followed
 * until it ends:
 *
 * - **It settles first.** A wait is signalled only once it lasted
 *   `SETTLE_MS`: a permission granted at once by a rule never shows. Every
 *   wait of a burst gets that time, not only the first.
 * - **Bursts are one notification.** Waits that start within `SETTLE_MS` of
 *   the first of a burst go out together, once the last of them settled:
 *   "3 sessions need you".
 * - **Not while the user looks at it.** No OS notification for a session
 *   shown in any pane of the focused, visible window: moving the focus to
 *   another pane of the same window changes nothing. The wait is kept: if
 *   the window loses the focus or is hidden, or the session leaves every
 *   pane, while it still waits, it is notified then.
 * - **No repeat within `COOLDOWN_MS`.** After an OS notification about a
 *   session, a new wait of the same session is held, not dropped, and
 *   notified when the cooldown ends, if it still waits. The cooldown only
 *   starts when a notification was actually sent.
 * - **Once per wait.** A wait is notified at most once; with notifications
 *   turned off when it settles, it is not notified later.
 * - "Done" and "error" follow the same rules, and never for one the user
 *   has already seen.
 *
 * What a wait, a "done" or an "error" sets off is the user's choice, per
 * status (`[alerts]`): an OS notification, a short sound, or both. A sound
 * follows the rules of a notification (settled, not while looking, once,
 * the cooldown of its session) and, on top, plays at most once every
 * `SOUND_GAP_MS` for all sessions: a burst is one sound, the loudest.
 *
 * Every wait that settles is also announced to screen readers (`announce`),
 * and the badge of the app holds the number of sessions that wait, failed
 * or are done and not seen, as far as each status counts there
 * (`badgeCount`).
 *
 * Waits reported by the hooks count once the plugin reports
 * (`reporting`); those the programs report themselves (`OSC 7501`) always
 * do, under the same limits: a program cannot notify more often than once
 * per wait and per `COOLDOWN_MS`, and never puts its own words in a
 * notification. The waits found at start-up are the baseline: a reload
 * notifies nothing. Whether
 * the system shows a notification is decided on the Rust side when it is
 * sent, never here: a stale answer must not silence it.
 */

/** How long a wait must last before it is signalled; also the window of a burst. */
export const SETTLE_MS = 2_000;
/** How long after a notification about a session no other one is sent about it. */
export const COOLDOWN_MS = 30_000;
/** The least time between two sounds, whatever the sessions. */
export const SOUND_GAP_MS = 10_000;

type SignalKind = AlertKind;

/** One wait (or one "done") of a session, followed until it ends. */
interface Signal {
  id: SessionId;
  kind: SignalKind;
  /** Identifies the wait: a new one has a new key. */
  key: string;
  /** When termx saw it start. */
  seen: number;
  announced: boolean;
  /** Notified, or never to be: it settled while notifications were off. */
  settledNotification: boolean;
  /** Its sound played, or never will: off, or held back by `SOUND_GAP_MS`. */
  settledSound: boolean;
}

export interface MonitorDeps {
  workspace: WorkspaceStore;
  claude: ClaudeIntegrationStore;
  prefs: AlertPrefs;
  /** Whether the user can be looking at the window. */
  focus: FocusSource;
  /** Says something to screen readers, politely. */
  announce: (text: string) => void;
  /** Plays the sound of an alert; the window's own when omitted. */
  sound?: SoundPlayer;
  now?: () => number;
}

export class AttentionMonitor {
  private readonly now: () => number;
  private baseline = false;
  /** The signal being followed for each session, if any. */
  private signals = new Map<SessionId, Signal>();
  /** The status of the agent of each session that reports one. */
  private statuses = new Map<SessionId, string>();
  /** When the last OS notification about each session was sent. */
  private readonly notifiedAt = new Map<SessionId, number>();
  private timer: ReturnType<typeof setTimeout> | null = null;
  private timerAt: number | null = null;
  private badge: number | null = null;
  /** When the last sound played. */
  private soundAt: number | null = null;
  private stops: (() => void)[] = [];

  constructor(private readonly deps: MonitorDeps) {
    this.now = deps.now ?? Date.now;
  }

  /** Starts watching. Returns how to stop. */
  start(): () => void {
    if (this.stops.length === 0) {
      this.stops = [
        this.deps.workspace.subscribe(this.evaluate),
        this.deps.claude.subscribe(this.evaluate),
        // The badge counts what the settings say.
        this.deps.prefs.subscribe(this.evaluate),
        // Looking away from a session that waits can make it due.
        this.deps.focus.subscribe(this.review),
      ];
      this.evaluate();
    }
    return this.stop;
  }

  stop = (): void => {
    for (const stop of this.stops) stop();
    this.stops = [];
    this.clearTimer();
  };

  /** Follows what the workspace says now: waits that start and end. */
  private evaluate = (): void => {
    const workspace = this.deps.workspace.workspace;
    const claude = this.deps.claude;
    if (!workspace || claude.getSnapshot().state.status === "loading") return;

    const sessions = workspace.sessions.filter((session) =>
      agentShown(session.agent, claude.reporting),
    );
    const statuses = new Map<SessionId, string>();
    const signals = new Map<SessionId, Signal>();
    const now = this.now();
    for (const session of sessions) {
      const view = viewAgent(session.agent);
      if (view && !view.stale) statuses.set(session.id, view.icon);
      const previous = this.signals.get(session.id);
      let key: string | null = null;
      let kind: SignalKind = "waiting";
      if (isWaiting(session)) {
        key = waitKey(session);
      } else if (view && isUnseenFinish(session)) {
        const before = this.statuses.get(session.id);
        kind = view.icon === "error" ? "error" : "done";
        // A session that just finished, or one followed since it did.
        if (previous?.kind === kind) key = previous.key;
        else if (before !== undefined && before !== view.icon)
          key = `${session.id}\u0000${view.icon}:${String(now)}`;
      }
      if (key === null) continue;
      if (previous?.key === key) {
        signals.set(session.id, previous);
      } else {
        signals.set(session.id, {
          id: session.id,
          kind,
          key,
          seen: now,
          // The waits found at start-up are never signalled.
          announced: !this.baseline,
          settledNotification: !this.baseline,
          settledSound: !this.baseline,
        });
      }
    }
    this.baseline = true;
    this.signals = signals;
    this.statuses = statuses;
    this.syncBadge(badgeCount(sessions, claude.reporting, this.deps.prefs.get()));
    this.review();
  };

  /** Sends what is due, and sets a timer for what will be. */
  private review = (): void => {
    const workspace = this.deps.workspace.workspace;
    if (!workspace) return;
    const now = this.now();
    let next: number | null = null;
    const later = (at: number) => {
      next = next === null ? at : Math.min(next, at);
    };

    // Screen readers hear every wait once it settled.
    const toAnnounce = this.due(
      [...this.signals.values()].filter((signal) => !signal.announced),
      now,
      later,
    );
    if (toAnnounce.length > 0) {
      for (const signal of toAnnounce) signal.announced = true;
      const [waiting, done] = this.sessionsOf(workspace, toAnnounce);
      this.deps.announce(announcement(waiting, done, namerFor(workspace)));
    }

    // OS notifications and sounds.
    const settings = this.deps.prefs.get();
    const looking = this.deps.focus.focused() ? visibleSessions(workspace.layout) : new Set();
    const candidates: Signal[] = [];
    for (const signal of this.signals.values()) {
      if (signal.settledNotification && signal.settledSound) continue;
      const settled = now >= signal.seen + SETTLE_MS;
      const rule = settings[signal.kind];
      const wantsNotify = !signal.settledNotification && rule.notify;
      const wantsSound = !signal.settledSound && rule.sound && settings.soundVolume > 0;
      if (!wantsNotify && !wantsSound) {
        // Off when it settles: never alerted.
        if (settled) {
          signal.settledNotification = true;
          signal.settledSound = true;
        } else later(signal.seen + SETTLE_MS);
        continue;
      }
      // Kept for when the user looks away.
      if (looking.has(signal.id)) {
        if (!settled) later(signal.seen + SETTLE_MS);
        continue;
      }
      const last = this.notifiedAt.get(signal.id);
      if (last !== undefined && now < last + COOLDOWN_MS) {
        later(last + COOLDOWN_MS);
        continue;
      }
      candidates.push(signal);
    }
    const due = this.due(candidates, now, later);
    if (due.length > 0) this.alert(workspace, due, now);
    this.schedule(next);
  };

  /**
   * Sends what `due` asks for: one OS notification for those whose status
   * notifies, and one sound, the loudest, for those whose status sounds.
   * A status turned off settles the signal for good.
   */
  private alert(workspace: WorkspaceSnapshot, due: Signal[], now: number): void {
    const settings = this.deps.prefs.get();
    const notifying = due.filter(
      (signal) => !signal.settledNotification && settings[signal.kind].notify,
    );
    const sounding = due.filter(
      (signal) => !signal.settledSound && settings[signal.kind].sound && settings.soundVolume > 0,
    );
    const alerted = new Set<SessionId>();
    for (const signal of due) {
      if (!settings[signal.kind].notify) signal.settledNotification = true;
      if (!settings[signal.kind].sound || settings.soundVolume <= 0) signal.settledSound = true;
    }
    if (notifying.length > 0) {
      const [waiting, done] = this.sessionsOf(workspace, notifying);
      const notification = describeNotification(waiting, done, namerFor(workspace));
      if (notification && this.deps.claude.available) {
        for (const signal of notifying) {
          signal.settledNotification = true;
          alerted.add(signal.id);
        }
        this.deps.claude.backend.notify(notification).catch(ignoreFailure);
      }
    }
    if (sounding.length > 0) {
      // Held back by the gap: dropped, never played late.
      for (const signal of sounding) signal.settledSound = true;
      if (this.soundAt === null || now >= this.soundAt + SOUND_GAP_MS) {
        this.soundAt = now;
        for (const signal of sounding) alerted.add(signal.id);
        (this.deps.sound ?? playSound)(loudest(sounding), settings.soundVolume);
      }
    }
    for (const id of alerted) this.notifiedAt.set(id, now);
  }

  /**
   * The signals of `candidates` that are due now: the burst of the oldest
   * one (those seen within `SETTLE_MS` of it), once the last of the burst
   * settled. Tells `later` when the rest will be due.
   */
  private due(candidates: Signal[], now: number, later: (at: number) => void): Signal[] {
    const result: Signal[] = [];
    let rest = [...candidates].sort((a, b) => a.seen - b.seen);
    while (rest.length > 0) {
      const first = rest[0];
      if (!first) break;
      const burst = rest.filter((signal) => signal.seen <= first.seen + SETTLE_MS);
      const dueAt = Math.max(...burst.map((signal) => signal.seen)) + SETTLE_MS;
      if (now < dueAt) {
        later(dueAt);
        break;
      }
      result.push(...burst);
      rest = rest.filter((signal) => !burst.includes(signal));
    }
    return result;
  }

  private sessionsOf(workspace: WorkspaceSnapshot, signals: Signal[]): [Session[], Session[]] {
    const byId = new Map(workspace.sessions.map((session) => [session.id, session]));
    const order = new Map(
      attentionQueue(workspace, this.deps.claude.reporting).map((session, index) => [
        session.id,
        index,
      ]),
    );
    const waiting: Session[] = [];
    const done: Session[] = [];
    for (const signal of signals) {
      const session = byId.get(signal.id);
      if (!session) continue;
      // "done" holds the sessions that failed too.
      (signal.kind === "waiting" ? waiting : done).push(session);
    }
    // The oldest wait first, as in the queue.
    waiting.sort((a, b) => (order.get(a.id) ?? 0) - (order.get(b.id) ?? 0));
    return [waiting, done];
  }

  private schedule(at: number | null): void {
    if (at === this.timerAt) return;
    this.clearTimer();
    if (at === null) return;
    this.timerAt = at;
    this.timer = setTimeout(
      () => {
        this.timer = null;
        this.timerAt = null;
        this.review();
      },
      Math.max(0, at - this.now()),
    );
  }

  private clearTimer(): void {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
    this.timerAt = null;
  }

  private syncBadge(count: number): void {
    if (!this.deps.claude.available || count === this.badge) return;
    this.badge = count;
    this.deps.claude.backend.setAttentionBadge(count).catch(ignoreFailure);
  }
}

/**
 * What a notification or an announcement calls a session. `session.title`
 * can be set by the program in it (OSC 0 and 2), so a session whose state
 * the program reported itself is never named by it: it is called by the
 * name the user gave it, or by its number in the sidebar.
 */
export type SessionNamer = (session: Session) => string;

/** Names sessions by their title, whatever reported their state. */
export const byTitle: SessionNamer = (session) => session.title;

/**
 * Names the sessions of `workspace`: by title when the hooks report their
 * state, and by the user's name or "Session N" when the program does.
 */
export function namerFor(workspace: WorkspaceSnapshot): SessionNamer {
  const order = buildSidebar(workspace).order;
  return (session) => {
    if (session.agent?.source !== "programStatus") return session.title;
    if (session.name !== null && session.name.trim() !== "") return session.name;
    const index = order.indexOf(session.id);
    return index === -1 ? "A session" : `Session ${String(index + 1)}`;
  };
}

/** A list of names for a sentence: "a, b and 2 more". */
function titles(sessions: readonly Session[], nameOf: SessionNamer): string {
  const names = sessions.map(nameOf);
  if (names.length <= 3) {
    return names.length <= 1
      ? (names[0] ?? "")
      : `${names.slice(0, -1).join(", ")} and ${names.at(-1) ?? ""}`;
  }
  return `${names.slice(0, 3).join(", ")} and ${String(names.length - 3)} more`;
}

function waitLabel(session: Session): string {
  return viewAgent(session.agent)?.longLabel ?? "Needs you";
}

/** Whether every session of `sessions` failed, none did, or some did. */
function finishKind(sessions: readonly Session[]): "done" | "error" | "mixed" {
  const errors = sessions.filter((session) => viewAgent(session.agent)?.icon === "error").length;
  if (errors === 0) return "done";
  return errors === sessions.length ? "error" : "mixed";
}

/** "2 sessions done", "2 sessions failed", "2 sessions done or failed". */
function finishedCount(sessions: readonly Session[]): string {
  const count = sessions.length === 1 ? "1 session" : `${String(sessions.length)} sessions`;
  const what = { done: "done", error: "failed", mixed: "done or failed" }[finishKind(sessions)];
  return `${count} ${what}`;
}

/** The OS notification for these sessions, or `null` for none. */
export function describeNotification(
  waiting: readonly Session[],
  done: readonly Session[],
  nameOf: SessionNamer = byTitle,
): AttentionNotification | null {
  const first = waiting[0] ?? done[0];
  if (!first) return null;
  const doneNote = done.length === 0 ? "" : ` · ${finishedCount(done)}`;
  // A program names nothing: termx's words, the project, the user's name
  // for the session or its number.
  const reported = first.agent?.source === "programStatus";
  if (waiting.length === 1) {
    return reported
      ? {
          title: `${waitLabel(first)} · ${first.project.name}`,
          body: `${nameOf(first)}${doneNote}`,
          sessionId: first.id,
        }
      : {
          title: nameOf(first),
          body: `${waitLabel(first)} · ${first.project.name}${doneNote}`,
          sessionId: first.id,
        };
  }
  if (waiting.length > 1) {
    return {
      title: `${String(waiting.length)} sessions need you`,
      body: `${titles(waiting, nameOf)}${doneNote}`,
      sessionId: first.id,
    };
  }
  if (done.length === 1) {
    return reported
      ? {
          title: `${waitLabel(first)} · ${first.project.name}`,
          body: nameOf(first),
          sessionId: first.id,
        }
      : {
          title: nameOf(first),
          body: `${waitLabel(first)} · ${first.project.name}`,
          sessionId: first.id,
        };
  }
  const titleOf = {
    done: "sessions are done",
    error: "sessions failed",
    mixed: "sessions are done or failed",
  }[finishKind(done)];
  return {
    title: `${String(done.length)} ${titleOf}`,
    body: titles(done, nameOf),
    sessionId: first.id,
  };
}

/** What screen readers hear about these sessions. */
export function announcement(
  waiting: readonly Session[],
  done: readonly Session[],
  nameOf: SessionNamer = byTitle,
): string {
  const parts: string[] = [];
  const [one] = waiting;
  if (waiting.length === 1 && one) {
    parts.push(`${nameOf(one)} needs you: ${waitLabel(one).toLowerCase()}.`);
  } else if (waiting.length > 1) {
    parts.push(`${String(waiting.length)} sessions need you: ${titles(waiting, nameOf)}.`);
  }
  const [finished] = done;
  if (done.length === 1 && finished) {
    parts.push(
      viewAgent(finished.agent)?.icon === "error"
        ? `${nameOf(finished)} reported an error.`
        : `${nameOf(finished)} is done.`,
    );
  } else if (done.length > 1) {
    const what = {
      done: "are done",
      error: "failed",
      mixed: "are done or failed",
    }[finishKind(done)];
    parts.push(`${String(done.length)} sessions ${what}: ${titles(done, nameOf)}.`);
  }
  return parts.join(" ");
}

/** The sound for a burst: a wait over an error over a "done". */
function loudest(signals: readonly Signal[]): AlertKind {
  if (signals.some((signal) => signal.kind === "waiting")) return "waiting";
  if (signals.some((signal) => signal.kind === "error")) return "error";
  return "done";
}

/** A failed call was logged where it failed; nothing else to do. */
function ignoreFailure(): void {
  // Nothing to undo.
}

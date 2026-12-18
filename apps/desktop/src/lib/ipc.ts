import { Channel, invoke, type InvokeArgs } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import { openUrl } from "@tauri-apps/plugin-opener";

import { LogLimiter, type LogLimits } from "./logLimiter";
import { describeIpcFailure } from "./logSafe";

/**
 * Typed wrappers around the Tauri commands exposed by the Rust side
 * (apps/desktop/src-tauri/src/commands). Components call these instead of
 * using `invoke` directly, so command names live in a single place.
 *
 * Wrappers go through `call`, which records failed calls in the log.
 */

/** Returns the version of the `termx-core` library the app was built with. */
export function getCoreVersion(): Promise<string> {
  return call<string>("core_version");
}

/** Severity of a record sent to the log by the frontend. */
export type FrontendLogLevel = "error" | "warn" | "info";

/** A record for the log file. Mirrors `FrontendEvent` on the Rust side. */
export interface FrontendEvent {
  level: FrontendLogLevel;
  /** Where it was caught, such as `window.onerror`, `react` or `ipc`. */
  source: string;
  message: string;
  stack?: string;
  /** React component stack, for errors caught by an error boundary. */
  componentStack?: string;
  /** Name of the Tauri command, for failed IPC calls. */
  command?: string;
}

/**
 * What kind of failure a command had, to act on without reading the
 * message. Mirrors `ErrorKind` in Rust. More may be added: treat a kind you
 * do not know as `internal`.
 *
 * - `claudeNotFound`, `folderMissing`, `invalidCommand`, `spawnFailed`,
 *   `launchUnconfirmed`: as the `LaunchFailure` of the same kind.
 * - `storageFull`: the disk is full.
 * - `notFound`: the session, project, pane or split does not exist.
 * - `invalidArgument`: an argument is not acceptable.
 * - `sessionRunning`: the session runs, and the operation needs it stopped.
 * - `resumeBlocked`: the session is not started again; its `resumeBlock`
 *   says why.
 * - `tokenExpired`: the link to a file expired, or its session was closed:
 *   resolve it again from the terminal.
 * - `notPermitted`: the link belongs to another session, or is no link.
 * - `tooLarge`: the file is too large for what was asked.
 * - `internal`: anything else, including a command that panicked.
 */
export type CommandErrorKind =
  | "claudeNotFound"
  | "folderMissing"
  | "invalidCommand"
  | "spawnFailed"
  | "launchUnconfirmed"
  | "storageFull"
  | "notFound"
  | "invalidArgument"
  | "sessionRunning"
  | "resumeBlocked"
  | "invalidSettings"
  | "conflict"
  | "permissionDenied"
  | "senderMissing"
  | "tokenExpired"
  | "notPermitted"
  | "tooLarge"
  | "internal";

export const COMMAND_ERROR_KINDS = [
  "claudeNotFound",
  "folderMissing",
  "invalidCommand",
  "spawnFailed",
  "launchUnconfirmed",
  "storageFull",
  "notFound",
  "invalidArgument",
  "sessionRunning",
  "resumeBlocked",
  "invalidSettings",
  "conflict",
  "permissionDenied",
  "senderMissing",
  "tokenExpired",
  "notPermitted",
  "tooLarge",
  "internal",
] as const satisfies readonly CommandErrorKind[];

/** What a failed command rejects with. Mirrors `CommandError` in Rust. */
export interface CommandError {
  /** The name of the command. */
  command: string;
  kind: CommandErrorKind;
  /** What happened, for the user. */
  message: string;
}

/** Where a diagnostics bundle was written. */
export interface ExportedBundle {
  /** Full path of the zip file. */
  path: string;
}

const LOG_COMMAND = "log_frontend_event";

let logLimiter = new LogLimiter();

/**
 * Writes a record to the log file. This is the only way the frontend logs.
 *
 * It never throws and never rejects, because a logging problem must not
 * cause another error. Records over the limit are dropped here, before they
 * reach the Rust side, which applies its own rate limit as well. Drops are
 * counted, and the count is logged before the next record that gets through.
 *
 * Privacy: never pass terminal output, typed input, environment variable
 * values or file contents. See docs/logging.md.
 */
export async function logFrontendEvent(event: FrontendEvent): Promise<void> {
  const dropped = logLimiter.admit(event.level, `${event.source}\n${event.message}`);
  if (dropped === null) return;

  try {
    const total = dropped.error + dropped.warn + dropped.info;
    if (total > 0) {
      await invoke(LOG_COMMAND, {
        event: {
          level: "warn",
          source: "frontend-limit",
          message:
            `${String(total)} records were dropped by the frontend rate limit ` +
            `(${String(dropped.error)} errors, ${String(dropped.warn)} warnings, ` +
            `${String(dropped.info)} others)`,
        } satisfies FrontendEvent,
      });
    }
    await invoke(LOG_COMMAND, { event });
  } catch {
    // Nowhere left to report to.
  }
}

/** Starts the rate limit over, optionally with other limits. For tests. */
export function resetFrontendLogLimit(limits?: LogLimits, now?: () => number): void {
  logLimiter = new LogLimiter(limits, now);
}

/** Opens the folder that holds the log files in the file manager. */
export function openLogFolder(): Promise<void> {
  return call("open_log_folder");
}

/**
 * Writes a diagnostics bundle (a zip with the log files and
 * `system-info.json`) to the Downloads folder, opens that folder and returns
 * where the bundle is. The Rust side chooses the location; it cannot be set
 * from here.
 */
export function exportDiagnostics(): Promise<ExportedBundle> {
  return call<ExportedBundle>("export_diagnostics");
}

// --- The workspace ---------------------------------------------------------
//
// The types below mirror what the Rust side sends
// (`termx_core::workspace`). `ipc.contract.json` holds one of each, written
// by a Rust test, and `ipc.contract.test.ts` checks the types against it:
// change both sides together.

/**
 * Identifies a session for its whole life, including across restarts of
 * its process and of termx. Not to be confused with the number of its
 * terminal, which changes every time the session is started.
 */
export type SessionId = string;

/** What a session runs. */
export type SessionKind = "claude" | "shell" | "background";

export const SESSION_KINDS = [
  "claude",
  "shell",
  "background",
] as const satisfies readonly SessionKind[];

/**
 * How a session is started: `fresh` from scratch (which is also how it is
 * restarted), `resume` to carry on. Resuming makes Claude Code continue its
 * conversation; a shell or a background command starts anew in the same
 * folder either way.
 */
export type LaunchMode = "fresh" | "resume";

/**
 * Why a session could not do its job. `message` is written for the user
 * and can be shown as it is.
 */
export interface LaunchFailure {
  /**
   * `launchUnconfirmed`: the user's shell did not get to the command, or
   * not in time, typically because a file it reads at start-up starts
   * another shell, stops with an error or waits for an answer. While the
   * session runs it is a `warning`, cleared if the command starts after
   * all; at the exit it is the `failure`.
   */
  kind: "claudeNotFound" | "folderMissing" | "invalidCommand" | "spawnFailed" | "launchUnconfirmed";
  message: string;
}

/**
 * Why a session will not be resumed. `message` is written for the user and
 * can be shown as it is. Mirrors `ResumeBlock` in Rust.
 *
 * - `folderMissing`: its folder is gone; cleared once it is back.
 * - `conversationNotFound`: Claude Code no longer has its conversation.
 *   Offer to start a new one in the folder.
 * - `resumeFailed`: resuming failed once, and is never tried again. Offer
 *   to start a new conversation in the folder.
 * - `elevated`: it runs an elevated command (`sudo` and the like), or
 *   termx ran as root or as an administrator. A background command is
 *   never started again; Claude Code can start a new conversation.
 *
 * More kinds may be added: show the message of one you do not know.
 */
export interface ResumeBlock {
  kind: "folderMissing" | "conversationNotFound" | "resumeFailed" | "elevated";
  message: string;
}

export const RESUME_BLOCK_KINDS = [
  "folderMissing",
  "conversationNotFound",
  "resumeFailed",
  "elevated",
] as const satisfies readonly ResumeBlock["kind"][];

export const LAUNCH_FAILURE_KINDS = [
  "claudeNotFound",
  "folderMissing",
  "invalidCommand",
  "spawnFailed",
  "launchUnconfirmed",
] as const satisfies readonly LaunchFailure["kind"][];

/**
 * Where the process of a session is in its life.
 *
 * - `dormant`: nothing runs: restored from the previous run, or stopped.
 *   Offer to resume it. A restored session is never started on its own.
 * - `starting`: created, or asked to start; no process yet.
 * - `running`: the process runs.
 * - `exited`: the process ended, or could not be started (`failure`).
 *
 * It is only about the process: what the agent does is `Session.agent`.
 * Treat a status you do not know as `running`.
 */
export type SessionState =
  | { status: "dormant" }
  | { status: "starting" }
  | { status: "running" }
  | {
      status: "exited";
      /** The exit code; `null` after a signal or when nothing ran. */
      code: number | null;
      /** Description of the signal that ended the process, if any. */
      signal: string | null;
      /** Set when termx knows why the session failed. */
      failure: LaunchFailure | null;
    };

export const SESSION_STATUSES = [
  "dormant",
  "starting",
  "running",
  "exited",
] as const satisfies readonly SessionState["status"][];

/**
 * What the agent of a session is doing, as the hooks of Claude Code or the
 * program itself (the Program Status Protocol, `OSC 7501`) report it
 * (`termx_core::workspace::agent` has the rules). `null` while nothing
 * reported anything, or the session was just restored. Never saved. Show
 * nothing about the agent while it is `null`. Show a status you do not
 * know as `unknown`: neutral, neither busy nor asking for attention.
 *
 * Times are milliseconds since 1970, like every other time of the
 * workspace.
 */
export interface AgentState {
  status: AgentStatus;
  /**
   * Since when it waits for the user, while its status is one where it
   * waits (`waitingForPermission`, `waitingForAuth`, `waitingForInput`,
   * `done`, `error`); kept while it goes from one of them to another,
   * `null` otherwise. The session that has waited longest has the smallest
   * value.
   */
  waitingSince: number | null;
  /** Since when it has this status. */
  since: number;
  /**
   * termx can no longer vouch for what the agent does: its Claude Code is
   * gone without saying so, or it was working and has been silent for too
   * long. The status is then `unknown`. Only a state from the hooks alone
   * goes stale.
   */
  stale: boolean;
  /** Where the state comes from. */
  source: AgentSource;
  /** How far along the work is, 0 to 100, when the program said so. */
  progress: number | null;
  /**
   * What the program says it does: one line, without control characters,
   * at most 200 characters. Untrusted output of a program: render it as
   * text, never as HTML.
   */
  message: string | null;
  /** The program that reported the state, when it said so. */
  app: string | null;
  /** The user has seen this `done` or `error`: show it dimmed, quietly. */
  seen: boolean;
}

/**
 * Where an agent state comes from: the hooks of the Claude Code plugin of
 * termx, or the program's own reports in its output (`OSC 7501`), which
 * need no plugin.
 */
export type AgentSource = "hooks" | "programStatus";

export const AGENT_SOURCES = ["hooks", "programStatus"] as const satisfies readonly AgentSource[];

/**
 * What the agent does:
 *
 * - `working`: on what it was asked.
 * - `waitingForPermission`: for the user to allow something (a command, an
 *   edit); it cannot go on without them.
 * - `waitingForAuth`: for the user to sign in or type a password. As loud
 *   as a permission.
 * - `waitingForInput`: it needs the user to go on: an answer to a
 *   question, a plan to approve, a turn that failed (a rate limit, an
 *   error of the API).
 * - `done`: its turn ended; it waits for the next message.
 * - `error`: it failed; shown until the user has seen it.
 * - `idle`: it runs and does nothing in particular. Neutral.
 * - `unknown`: Claude Code runs and termx does not know what it does:
 *   nothing was asked yet, or termx lost track (`stale`). Neutral.
 */
export type AgentStatus =
  | "working"
  | "waitingForPermission"
  | "waitingForAuth"
  | "waitingForInput"
  | "done"
  | "error"
  | "idle"
  | "unknown";

export const AGENT_STATUSES = [
  "working",
  "waitingForPermission",
  "waitingForAuth",
  "waitingForInput",
  "done",
  "error",
  "idle",
  "unknown",
] as const satisfies readonly AgentStatus[];

/**
 * Which coding agent runs in a session (`agent_identity` on the Rust side):
 * a short id, never a command line or a path. A newer Rust side may send an
 * id this list lacks: it is shown as nothing (`agents/identity.ts`).
 */
export type AgentId =
  | "claude-code"
  | "codex"
  | "gemini-cli"
  | "copilot"
  | "opencode"
  | "crush"
  | "pi"
  | "amp"
  | "aider"
  | "goose"
  | "cursor";

export const AGENT_IDS = [
  "claude-code",
  "codex",
  "gemini-cli",
  "copilot",
  "opencode",
  "crush",
  "pi",
  "amp",
  "aider",
  "goose",
  "cursor",
] as const satisfies readonly AgentId[];

/** What groups sessions in the sidebar. */
export interface Project {
  /** Sessions with the same key belong together. */
  key: string;
  /** The name to show: the name of the root folder. */
  name: string;
  /** The root of the Git repository, or the folder itself. */
  root: string;
  kind: "git" | "folder";
}

/** What Git says about the folder of a session. */
export interface GitInfo {
  /** The branch checked out; `null` when HEAD is detached or unreadable. */
  branch: string | null;
  /** The abbreviated commit, when HEAD is detached. */
  commit: string | null;
  /** The folder name of the linked worktree; `null` in the main one. */
  worktree: string | null;
}

/** One session: a row of the sidebar. Times are milliseconds since 1970. */
export interface Session {
  id: SessionId;
  kind: SessionKind;
  /** The folder it was created in, where it is started and restarted. */
  cwd: string;
  /** The folder the program last reported (OSC 7) while running, if any. */
  liveCwd: string | null;
  /** The command line of a background session; `null` otherwise. */
  command: string | null;
  /** What to show: `name`, else `taskTitle`, else `autoTitle`, else a default for the kind. */
  title: string;
  /** The name the user gave. It always wins over the other titles. */
  name: string | null;
  /** The title Claude Code gave the session for its task; never set while it has a `name`. */
  taskTitle: string | null;
  /** The title the program set for its terminal. */
  autoTitle: string | null;
  /** The project of `liveCwd` when known, else of `cwd`. */
  project: Project;
  /** `null` outside a Git repository. */
  git: GitInfo | null;
  state: SessionState;
  /** The number of its terminal while a process runs; `null` otherwise. */
  terminalId: number | null;
  createdAt: number;
  /** When it last printed something, or was last started. */
  lastActivityAt: number;
  /**
   * When the user last used it: showed it in the focused pane, focused its
   * pane or typed in it. What its program does never counts. `createdAt`
   * for a session never used. What `sidebar.sort = "recent"` sorts by.
   */
  lastUsedAt: number;
  /** What the agent of Claude Code in the session is doing: see `AgentState`. */
  agent: AgentState | null;
  /**
   * Which coding agent runs in it, when termx knows: from the hooks of
   * Claude Code, `OSC 7501`, the foreground process (macOS, Linux) or the
   * kind of the session. `null` when it does not know: it never guesses.
   */
  agentId: AgentId | null;
  /** The conversation Claude Code resumes, once known. */
  claudeSessionId: string | null;
  /**
   * The conversation the session followed before the user started a new one
   * in its place ("Start fresh in this folder"), kept to be found again.
   */
  previousClaudeSessionId: string | null;
  /**
   * Something to tell the user while the session runs, with a message for
   * them: for now only `launchUnconfirmed`. `null` otherwise.
   */
  warning: LaunchFailure | null;
  /**
   * The launch flags of Claude Code that are used again when it is resumed
   * or restarted: those of the user that are safe to replay. Empty for the
   * other kinds.
   */
  resumeArgs: string[];
  /** The names of the launch flags that are not replayed, never their values. */
  droppedFlags: string[];
  /** Why the session will not be resumed; `null` when nothing stops it. */
  resumeBlock: ResumeBlock | null;
}

/** How a split arranges its children: side by side, or stacked. */
export type SplitDirection = "row" | "column";

/** A node of the layout tree: a pane, or a split of two nodes. */
export type LayoutNode =
  | {
      type: "pane";
      id: number;
      /** The session shown, if any. */
      session: SessionId | null;
    }
  | {
      type: "split";
      id: number;
      direction: SplitDirection;
      /** The share of `first`, between 0.1 and 0.9. */
      ratio: number;
      /** The left or top child. */
      first: LayoutNode;
      /** The right or bottom child. */
      second: LayoutNode;
    };

/** The layout of the main area. There is always at least one pane. */
export interface Layout {
  root: LayoutNode;
  /** The pane that has the focus. It always exists. */
  focused: number;
  /** Internal: the next identifier the Rust side hands out. */
  nextId: number;
}

/**
 * Whether the workspace is saved between runs.
 *
 * - `primary`: yes.
 * - `failing`: it should be, but saving fails (a full disk, for example):
 *   the changes made since `since` are not saved. termx keeps trying and
 *   goes back to `primary` once a save works. Warn the user while it lasts.
 * - `secondary`: no, because another termx is running and owns the state.
 * - `disabled`: no, because the state file could not be used (`reason`).
 * - `memory`: no, because there is nowhere to save it.
 */
export type PersistenceMode =
  | { mode: "primary" }
  | {
      mode: "failing";
      /** The error of the last save, for the user. */
      reason: string;
      /** When saving started to fail, in milliseconds since 1970. */
      since: number;
    }
  | { mode: "secondary" }
  | { mode: "disabled"; reason: string }
  | { mode: "memory" };

/** Everything needed to draw the workspace. */
export interface WorkspaceSnapshot {
  /** Counts the changes of the workspace. */
  revision: number;
  /** The sessions, in the order the user gave them. */
  sessions: Session[];
  /** The projects of the sessions, in the order the user gave them. */
  projects: Project[];
  layout: Layout;
  /** Folders sessions were created in, most recent first. */
  recentFolders: string[];
  persistence: PersistenceMode;
}

/**
 * What changed in the workspace, with the current values. Parts that did
 * not change are `null`. Apply it with `applyWorkspaceDelta`.
 */
export interface WorkspaceDelta {
  revision: number;
  /** Sessions that were added or changed, as they are now. */
  sessions: Session[];
  /** Sessions that were removed. */
  removed: SessionId[];
  /** All the session ids in order, when sessions were added, removed or reordered. */
  sessionOrder: SessionId[] | null;
  projects: Project[] | null;
  layout: Layout | null;
  recentFolders: string[] | null;
  /** Whether the workspace is saved, when that changed. */
  persistence: PersistenceMode | null;
}

/**
 * The workspace after `delta`. Returns a new snapshot and leaves the one
 * given untouched; sessions that did not change keep their identity, so a
 * component that depends on one of them does not render again.
 *
 * Deltas can be applied as they arrive, in order, without looking at their
 * revisions: each carries current values, and applying one twice changes
 * nothing.
 */
export function applyWorkspaceDelta(
  snapshot: WorkspaceSnapshot,
  delta: WorkspaceDelta,
): WorkspaceSnapshot {
  const byId = new Map(snapshot.sessions.map((session) => [session.id, session]));
  for (const session of delta.sessions) byId.set(session.id, session);
  for (const id of delta.removed) byId.delete(id);

  // The order sent wins. Without one, sessions keep their place and new
  // ones go last, which is where the Rust side puts them.
  const order = delta.sessionOrder ?? [
    ...snapshot.sessions.map((session) => session.id),
    ...delta.sessions.map((session) => session.id),
  ];
  const sessions: Session[] = [];
  for (const id of order) {
    const session = byId.get(id);
    if (session) {
      sessions.push(session);
      byId.delete(id);
    }
  }

  return {
    revision: Math.max(snapshot.revision, delta.revision),
    sessions,
    projects: delta.projects ?? snapshot.projects,
    layout: delta.layout ?? snapshot.layout,
    recentFolders: delta.recentFolders ?? snapshot.recentFolders,
    persistence: delta.persistence ?? snapshot.persistence,
  };
}

/**
 * Subscribes this window to the workspace: resolves with its current
 * state, and calls `onDelta` for every change from then on. Changes that
 * come close together arrive as one delta. There is nothing to poll.
 *
 * `onDelta` can be called before the promise resolves; such a delta is
 * already part of the snapshot, and applying it again is harmless. Keep
 * the deltas that arrive early and apply them once the snapshot is there.
 *
 * A window has one subscription: subscribing again ends the previous one.
 */
export function subscribeWorkspace(
  onDelta: (delta: WorkspaceDelta) => void,
): Promise<WorkspaceSnapshot> {
  const onEvent = new Channel<WorkspaceDelta>();
  onEvent.onmessage = onDelta;
  return call<WorkspaceSnapshot>("workspace_subscribe", { onEvent });
}

/** The workspace as it is now, without subscribing. */
export function getWorkspaceSnapshot(): Promise<WorkspaceSnapshot> {
  return call<WorkspaceSnapshot>("workspace_snapshot");
}

/**
 * Asks for the Git branch of every session to be read again now, for
 * instance when the window gets the focus back. What changed arrives as a
 * delta. termx also does this on its own, every few seconds.
 */
export function refreshGit(): Promise<void> {
  return call("workspace_refresh_git");
}

/**
 * Shows the folder picker of the system. Resolves with the folder chosen,
 * or `null` when the dialog was dismissed.
 */
export function pickFolder(): Promise<string | null> {
  return call<string | null>("folder_pick");
}

/** Removes a folder from the recent folders. Resolves with whether it was one. */
export function forgetRecentFolder(folder: string): Promise<boolean> {
  return call<boolean>("recent_folder_forget", { folder });
}

/** What a new session is. Mirrors `CreateSessionRequest` in Rust. */
export interface NewSession {
  kind: SessionKind;
  /** The folder it runs in. The home directory when omitted. */
  cwd?: string;
  /** The command line; required for `background`, ignored otherwise. */
  command?: string;
  /** A name, as if the user had renamed the session. */
  name?: string;
  /** Whether to show it in the focused pane. Yes when omitted. */
  show?: boolean;
  /**
   * The launch flags of Claude Code, as typed (split like a shell does,
   * nothing expanded). All are used for the first start; only those that
   * are safe to replay afterwards.
   */
  args?: string;
}

/**
 * Creates a session and resolves with it, in the `starting` state. Nothing
 * runs yet: start it with `startSession` once its pane knows its size. Its
 * folder becomes the most recent of the recent folders.
 */
export function createSession(session: NewSession): Promise<Session> {
  return call<Session>("session_create", { request: session });
}

/**
 * "Try resuming anyway": takes away the reason the session `id` is not
 * resumed (a resume that failed, a conversation that seems gone) for the
 * next resume only. Resolves with whether there was one; an elevated
 * session cannot be overruled.
 */
export function retryResume(id: SessionId): Promise<boolean> {
  return call<boolean>("session_retry_resume", { id });
}

/**
 * Creates another Claude Code session in the folder of the session `id`,
 * without asking anything: "one more in the same project".
 */
export function createSiblingSession(id: SessionId): Promise<Session> {
  return call<Session>("session_create_sibling", { id });
}

/**
 * Gives a session a name, which wins over any automatic title from then
 * on. `null` or an empty name removes it: the automatic title shows again.
 */
export function renameSession(id: SessionId, name: string | null): Promise<void> {
  return call("session_rename", { id, name });
}

/**
 * Moves a session just before the session `before` in the order of the
 * sessions, or to the end when `before` is `null`.
 */
export function reorderSession(id: SessionId, before: SessionId | null): Promise<void> {
  return call("session_reorder", { id, before });
}

/**
 * Moves a project just before the project `before` in the order of the
 * projects, or to the end when `before` is `null`.
 */
export function reorderProject(key: string, before: string | null): Promise<void> {
  return call("project_reorder", { key, before });
}

/**
 * Gives the sessions and the projects a new order at once: those named, in
 * that order, then the others as they were. Keys that name nothing are
 * ignored. The sidebar keeps the order it shows this way when it stops
 * sorting by recent use.
 */
export function setSessionOrder(sessions: SessionId[], projects: string[]): Promise<void> {
  return call("sessions_set_order", { sessions, projects });
}

/**
 * Closes a session for good: its process is killed, and it leaves the
 * sidebar and its pane. Closing a session that is gone does nothing.
 */
export function closeSession(id: SessionId): Promise<void> {
  return call("session_close", { id });
}

/**
 * Reopens a session closed less than a minute ago: `id`, or the one closed
 * last when `null`. It comes back where it was in the sidebar, with its
 * name, folder and kind, shown and focused, and dormant: its process ended
 * when it was closed. Start it with `startSession` in `resume` mode, which
 * follows the rules of a session restored from the last run. Resolves with
 * the session, or `null` when there is none to reopen.
 */
export function reopenClosedSession(id: SessionId | null): Promise<Session | null> {
  return call("session_reopen_closed", { id });
}

/**
 * Stops a session without removing it: its process is killed and it
 * becomes `dormant`, keeping its place, name and conversation. Start it
 * again with `startSession` (`resume` to carry on). Stopping a session that
 * is not running does nothing.
 */
export function stopSession(id: SessionId): Promise<void> {
  return call("session_stop", { id });
}

/**
 * Removes a session that is not running from the sidebar and its pane.
 * Rejects for a running one (kind `sessionRunning`): stop it first, or use
 * `closeSession`.
 */
export function removeSession(id: SessionId): Promise<void> {
  return call("session_remove", { id });
}

/**
 * Tells the Rust side the title a program set for its terminal, as
 * xterm.js reports it (`onTitleChange`). It becomes the title of the
 * session unless the user named it.
 */
export function reportSessionTitle(id: SessionId, title: string): Promise<void> {
  return call("session_report_title", { id, title });
}

/**
 * Tells the Rust side the folder a program says it is in: the payload of
 * an OSC 7 sequence (a `file://` URL) or a path. The project and the
 * branch of the session follow it.
 */
export function reportSessionCwd(id: SessionId, cwd: string): Promise<void> {
  return call("session_report_cwd", { id, cwd });
}

/** How to start a session. Mirrors `StartSessionRequest` in Rust. */
export interface StartSessionOptions {
  /** From scratch when omitted. */
  mode?: LaunchMode;
  /** Width of the terminal, in columns. */
  cols: number;
  /** Height of the terminal, in rows. */
  rows: number;
}

/** The terminal a session was started in. Mirrors `StartedSession` in Rust. */
export interface StartedSession {
  /** The number of the terminal, for `writeSession`, `resizeSession` and `ackSession`. */
  terminal: number;
  /**
   * How many processed bytes to accumulate before acknowledging them with
   * `ackSession`.
   */
  ackBatchBytes: number;
  /** The build number of Windows, or `null` on other systems. */
  windowsBuildNumber: number | null;
}

/** How the process of a session ended. */
export interface SessionExit {
  /** The exit code, or `null` if a signal ended the process. */
  code: number | null;
  /** Description of the signal that ended the process, if any. */
  signal: string | null;
  /** Set when termx knows why the session failed, with a message to show. */
  failure?: LaunchFailure | null;
}

/** Receives what a session produces. */
export interface SessionHandlers {
  /**
   * A batch of output, exactly as the process wrote it. Pass it to the
   * terminal emulator and acknowledge its length with `ackSession` once it
   * was processed. Never log it.
   */
  onOutput: (bytes: Uint8Array) => void;
  /** The process has exited. Nothing follows. */
  onExit: (exit: SessionExit) => void;
}

/** A JSON message of the session channel. Mirrors `SessionEvent` in Rust. */
type SessionEvent = { event: "exit" } & SessionExit;

/**
 * What arrives on the channel of a session: output as raw bytes, events as
 * JSON. The bytes are an `ArrayBuffer`, except through the fallback
 * transport Tauri uses when the webview cannot fetch from the custom
 * protocol, which delivers an array of numbers.
 */
type SessionMessage = ArrayBuffer | number[] | SessionEvent;

function isSessionEvent(message: SessionMessage): message is SessionEvent {
  return !Array.isArray(message) && "event" in message;
}

/**
 * Starts the session `id` in a new terminal and resolves with that
 * terminal. A session that is running is restarted.
 *
 * Output can reach `handlers.onOutput`, and even the exit `handlers.onExit`,
 * before the promise resolves: a process may print, or end, at once. The
 * handlers are called in the order things happened.
 *
 * The state of the session follows on its own (`starting`, `running`,
 * `exited`) and arrives through `subscribeWorkspace`. If the session cannot
 * be started the promise rejects, and its state says why (`failure`).
 */
export function startSession(
  id: SessionId,
  options: StartSessionOptions,
  handlers: SessionHandlers,
): Promise<StartedSession> {
  return call<StartedSession>("session_start", {
    id,
    request: options,
    onEvent: sessionChannel(handlers),
  });
}

/**
 * Attaches to the terminal a session already runs in, as a page does after
 * it was reloaded: nothing is started or restarted. `handlers.onOutput`
 * first receives the recent output of the terminal (up to 256 KiB, with the
 * modes its program set), then what follows. The terminal is resized to
 * `size`, which makes a full-screen program redraw.
 *
 * Rejects with `notFound` when the session does not run.
 */
export function attachSession(
  id: SessionId,
  size: { cols: number; rows: number },
  handlers: SessionHandlers,
): Promise<StartedSession> {
  return call<StartedSession>("session_attach", {
    id,
    cols: size.cols,
    rows: size.rows,
    onEvent: sessionChannel(handlers),
  });
}

/** The channel a session streams to, decoded for `handlers`. */
function sessionChannel(handlers: SessionHandlers): Channel<SessionMessage> {
  const onEvent = new Channel<SessionMessage>();
  onEvent.onmessage = (message) => {
    if (isSessionEvent(message)) {
      handlers.onExit({
        code: message.code,
        signal: message.signal,
        failure: message.failure ?? null,
      });
    } else {
      handlers.onOutput(
        Array.isArray(message) ? Uint8Array.from(message) : new Uint8Array(message),
      );
    }
  };
  return onEvent;
}

/**
 * Sends input to the terminal of a session, as if it had been typed.
 *
 * `data` is text. With `binary`, each of its characters stands for one byte
 * instead, which is how xterm.js reports input that is not text (`onBinary`).
 *
 * Wait for the promise before sending the next input of the same terminal:
 * that is what keeps input in order.
 */
export function writeSession(terminal: number, data: string, binary = false): Promise<void> {
  return call("session_write", { id: terminal, data, binary });
}

/** Changes the size of the terminal of a session. */
export function resizeSession(terminal: number, cols: number, rows: number): Promise<void> {
  return call("session_resize", { id: terminal, cols, rows });
}

/**
 * Tells the terminal of a session that `bytes` of its output were
 * processed. A terminal whose output is not acknowledged is held back, so
 * that a program printing faster than the terminal can draw does not fill
 * the memory.
 */
export function ackSession(terminal: number, bytes: number): Promise<void> {
  return call("session_ack", { id: terminal, bytes });
}

// --- The layout ------------------------------------------------------------
//
// Every operation is validated by the Rust side: one that would break the
// layout rejects and changes nothing. The new layout arrives as a delta.

/** Where a new pane goes: before (left or above) or after (right or below). */
export type SplitPlacement = "before" | "after";

/** Where a moved pane lands on its target. `center` swaps what the two show. */
export type PaneEdge = "left" | "right" | "top" | "bottom" | "center";

/**
 * Splits a pane in two, side by side (`row`) or stacked (`column`), and
 * resolves with the id of the new pane, which takes the focus. The new pane
 * shows `session`, or nothing; it goes after the pane unless `placement`
 * says otherwise.
 */
export function splitPane(
  pane: number,
  direction: SplitDirection,
  options: { placement?: SplitPlacement; session?: SessionId | null } = {},
): Promise<number> {
  return call<number>("layout_split", {
    pane,
    direction,
    placement: options.placement ?? null,
    session: options.session ?? null,
  });
}

/**
 * Closes a pane: its neighbour takes its place. The last pane is emptied
 * instead. The session it showed keeps running.
 */
export function closePane(pane: number): Promise<void> {
  return call("layout_close_pane", { pane });
}

/** Moves a pane to an edge of another, or swaps what the two show. */
export function movePane(pane: number, target: number, edge: PaneEdge): Promise<void> {
  return call("layout_move_pane", { pane, target, edge });
}

/**
 * Sets the share of a split given to its first child. Resolves with the
 * ratio that was set: it is kept between 0.1 and 0.9.
 */
export function resizeSplit(split: number, ratio: number): Promise<number> {
  return call<number>("layout_resize_split", { split, ratio });
}

/** Gives the focus to a pane. */
export function focusPane(pane: number): Promise<void> {
  return call("layout_focus_pane", { pane });
}

/**
 * Shows a session in a pane, or empties the pane (`null`). A session that
 * was shown in another pane moves there. With `restore`, the window puts
 * back what it showed as it starts: the session does not count as used
 * (`Session.lastUsedAt`).
 */
export function showSession(
  pane: number,
  session: SessionId | null,
  options: { restore?: boolean } = {},
): Promise<void> {
  return call(
    "layout_show_session",
    options.restore ? { pane, session, restore: true } : { pane, session },
  );
}

/**
 * Quits termx, which ends every session; they come back, dormant, the next
 * time it starts. The answer to `onQuitRequested`.
 */
export function quitApp(): Promise<void> {
  return call("app_quit");
}

/**
 * The window shows the question about quitting: a repeated close or quit
 * shows it again instead of going through.
 */
export function quitShown(): Promise<void> {
  return call("app_quit_shown");
}

// --- Claude Code integration ----------------------------------------------
//
// The termx plugin of Claude Code reports what each session does
// (`Session.agent`). termx installs it only once the user said yes; see
// `termx_core::claude` for exactly what it changes.

/** Whether the plugin is installed. */
/**
 * Whether the plugin is installed. `conflict`: the settings declare another
 * marketplace named termx, or the user turned the plugin off; termx changes
 * nothing, the user decides. `blocked`: installed, but Claude Code does not
 * run its hooks (managed `allowManagedHooksOnly`, or `disableAllHooks`).
 */
export type ClaudePluginStatus =
  "notInstalled" | "installed" | "outdated" | "conflict" | "blocked" | "error";

export const CLAUDE_PLUGIN_STATUSES = [
  "notInstalled",
  "installed",
  "outdated",
  "conflict",
  "blocked",
  "error",
] as const satisfies readonly ClaudePluginStatus[];

/** The kinds of `ClaudeIntegrationError`. */
export type ClaudeIntegrationErrorKind =
  | "invalidSettings"
  | "conflict"
  | "blocked"
  | "senderMissing"
  | "permissionDenied"
  | "storageFull"
  | "notFound"
  | "io";

export const CLAUDE_INTEGRATION_ERROR_KINDS = [
  "invalidSettings",
  "conflict",
  "blocked",
  "senderMissing",
  "permissionDenied",
  "storageFull",
  "notFound",
  "io",
] as const satisfies readonly ClaudeIntegrationErrorKind[];

/** What the user answered when asked whether to install the plugin. */
export type ClaudeConsent = "unasked" | "accepted" | "declined";

export const CLAUDE_CONSENTS = [
  "unasked",
  "accepted",
  "declined",
] as const satisfies readonly ClaudeConsent[];

/** Why the integration failed, or cannot run, with a message for the user. */
export interface ClaudeIntegrationError {
  /**
   * `invalidSettings`: the settings of Claude Code are not valid JSON;
   * `conflict`: another marketplace named termx, or the plugin turned off
   * by the user; `blocked`: hooks are turned off by policy;
   * `senderMissing`: a build of termx without its hook sender;
   * `permissionDenied`: a read-only settings file; `storageFull`;
   * `notFound`: a settings file that is a link to nothing; `io`: another
   * failure to read or write.
   */
  kind: ClaudeIntegrationErrorKind;
  message: string;
}

/** Everything the window shows about the integration. */
export interface ClaudeIntegration {
  /** Whether Claude Code seems to be installed on this machine. */
  claudeInstalled: boolean;
  plugin: ClaudePluginStatus;
  /** The version of the plugin installed, when one is. */
  version?: string;
  consent: ClaudeConsent;
  /** Set when `plugin` is `error`. */
  error?: ClaudeIntegrationError;
}

/** One change installing makes, for the consent dialog. */
export interface ClaudeChange {
  /** The file or directory, with the home directory as `~`. */
  path: string;
  /** What changes in it. */
  description: string;
}

/** What installing would change. Empty when nothing would. */
export interface ClaudeIntegrationPreview {
  changes: ClaudeChange[];
  /**
   * One sentence on what installing does to the Claude Code configuration
   * already there, to show as it is. Absent when nothing would change.
   */
  note?: string;
}

/** A notification of the system about a session. */
export interface AttentionNotification {
  title: string;
  body: string;
  /** The session a click on the notification brings to the front. */
  sessionId: SessionId;
}

/**
 * Whether the system shows the notifications of termx:
 *
 * - `granted`: yes.
 * - `denied`: the user turned them off (System Settings on macOS).
 * - `prompt`: never asked; `requestNotificationPermission` asks.
 * - `unbundled`: macOS, not started from `termx.app` (`pnpm dev`): macOS
 *   cannot ask, and shows the notifications on behalf of Terminal, if at all.
 */
export type NotificationPermission = "granted" | "denied" | "prompt" | "unbundled";

/** The `sessionId` of a notification about no session, such as a test. */
export const NO_SESSION: SessionId = "";

/** The payload of the `notification-clicked` event. */
export interface NotificationClicked {
  sessionId: SessionId;
}

/**
 * The payload of `session-send-requested`: a program (Claude, through
 * `send_to_session`) asks to type into a session. The window asks the user,
 * without blocking anything, and answers with `answerSessionSend`; no
 * answer within `timeoutMs` is a no.
 */
export interface SessionSendRequested {
  id: number;
  /** The session typed into. */
  sessionId: SessionId;
  sessionTitle: string;
  /** The name of its project. */
  sessionProject: string;
  sessionKind: "claude" | "shell" | "background";
  /**
   * The session the program that asks runs in, as termx found it from its
   * process; `null` for a program termx could not place: show it as unverified.
   */
  callerId: SessionId | null;
  callerTitle: string | null;
  /** Exactly what would be typed. Show it as text, never as markup. */
  text: string;
  /** Keys pressed after it, by name: `enter`, `ctrl+c`... */
  keys: string[];
  timeoutMs: number;
}

/**
 * What the user confirmed of `mcp.*`. A value `config.toml` has that is not
 * confirmed (written outside the settings) does not count until the user
 * confirms it: `mcpConfirm`.
 */
export interface McpApproved {
  allowSend: boolean;
  readAll: boolean;
}

/** What the user confirmed of `mcp.*`. */
export function mcpApproval(): Promise<McpApproved> {
  return call("mcp_approval");
}

/**
 * The user confirms `shown`, the values of `mcp.*` they were shown. Recorded
 * only if `config.toml` still has them; resolves with whether it was.
 */
export function mcpConfirm(shown: McpApproved): Promise<boolean> {
  return call("mcp_confirm", { shown });
}

/** The payload of `session-send-ended`: a send no longer waits for an answer. */
export interface SessionSendEnded {
  id: number;
}

/**
 * Answers the send `id`: `allow` types it, else nothing is typed. Resolves
 * with whether it was still waiting.
 */
export function answerSessionSend(id: number, allow: boolean): Promise<boolean> {
  return call("session_send_answer", { id, allow });
}

/** Calls `handler` for every `session-send-requested`. Resolves with how to stop listening. */
export function onSessionSendRequested(
  handler: (request: SessionSendRequested) => void,
): Promise<() => void> {
  return listen<SessionSendRequested>("session-send-requested", (event) => {
    handler(event.payload);
  });
}

/** Calls `handler` for every `session-send-ended`. Resolves with how to stop listening. */
export function onSessionSendEnded(handler: (id: number) => void): Promise<() => void> {
  return listen<SessionSendEnded>("session-send-ended", (event) => {
    handler(event.payload.id);
  });
}

/**
 * The payload of `skill-setup-requested`: a program (the `termx` command
 * line) asks to install the plugin of termx into Claude Code (`setup`) or
 * to remove it (`remove`). The window asks the user, without blocking
 * anything, and answers with `answerSkillSetup`; no answer within
 * `timeoutMs` is a no, and nothing changes.
 */
export interface SkillSetupRequested {
  id: number;
  /** The agent the plugin is for. */
  agent: "claude";
  action: "setup" | "remove";
  /**
   * The session the program that asks runs in, as termx found it from its
   * process; `null` for a program termx could not place: show it as unverified.
   */
  callerId: SessionId | null;
  /** Its title, as the sidebar shows it: a program may have set it. */
  callerTitle: string | null;
  /** What it runs: `claude`, `shell` or `background`. */
  callerKind: string | null;
  /** Every change it makes, as the setup dialog lists them. */
  changes: ClaudeChange[];
  timeoutMs: number;
}

/** The payload of `skill-setup-ended`: a setup no longer waits for an answer. */
export interface SkillSetupEnded {
  id: number;
}

/**
 * Answers the setup `id`: `allow` makes the changes, else nothing changes.
 * Resolves with whether it was still waiting.
 */
export function answerSkillSetup(id: number, allow: boolean): Promise<boolean> {
  return call("skill_setup_answer", { id, allow });
}

/** Calls `handler` for every `skill-setup-requested`. Resolves with how to stop listening. */
export function onSkillSetupRequested(
  handler: (request: SkillSetupRequested) => void,
): Promise<() => void> {
  return listen<SkillSetupRequested>("skill-setup-requested", (event) => {
    handler(event.payload);
  });
}

/** Calls `handler` for every `skill-setup-ended`. Resolves with how to stop listening. */
export function onSkillSetupEnded(handler: (id: number) => void): Promise<() => void> {
  return listen<SkillSetupEnded>("skill-setup-ended", (event) => {
    handler(event.payload.id);
  });
}

/** Whether Claude Code and the plugin are installed, and what the user answered. */
export function getClaudeIntegration(): Promise<ClaudeIntegration> {
  return call("get_claude_integration");
}

/**
 * What installing the plugin would change. Rejects with `invalidSettings`,
 * `conflict`, `permissionDenied` or `senderMissing` when it cannot be installed.
 */
export function previewClaudeIntegration(): Promise<ClaudeIntegrationPreview> {
  return call("preview_claude_integration");
}

/** Installs the plugin (or brings it up to date) and records the consent. */
export function installClaudeIntegration(): Promise<void> {
  return call("install_claude_integration");
}

/** Removes the plugin and records that the user declined it. */
export function uninstallClaudeIntegration(): Promise<void> {
  return call("uninstall_claude_integration");
}

/**
 * Opens a Claude Code session in the folder of the configuration of termx,
 * named "Configure termx", and shows it; shows the one already open
 * instead of opening another. Resolves with that session.
 */
export function configureWithClaude(): Promise<Session> {
  return call<Session>("configure_with_claude");
}

/** Records what the user answered. Installs nothing. */
export function setClaudeConsent(consent: "accepted" | "declined"): Promise<void> {
  return call("set_claude_consent", { consent });
}

/**
 * Shows a notification of the system about a session. Clicking it brings
 * the window to the front and fires `notification-clicked`.
 */
export function notify(notification: AttentionNotification): Promise<void> {
  return call("notify", { ...notification });
}

/** Whether the system shows the notifications of termx. Never asks the user. */
export function notificationPermission(): Promise<NotificationPermission> {
  return call("notification_permission");
}

/**
 * Asks the user whether termx may show notifications (a prompt of the
 * system on macOS), if they were never asked. Resolves with the answer, or
 * with what the system says when there was nothing to ask.
 */
export function requestNotificationPermission(): Promise<NotificationPermission> {
  return call("request_notification_permission");
}

/**
 * Opens the page of the system settings where the notifications of termx
 * are turned on and off. Resolves with whether the platform has one.
 */
export function openNotificationSettings(): Promise<boolean> {
  return call("open_notification_settings");
}

/**
 * Shows the number of sessions waiting on the icon of the application (the
 * Dock on macOS, some launchers on Linux), or nothing for 0. Resolves with
 * whether the platform shows such a badge; never on Windows.
 */
export function setAttentionBadge(count: number): Promise<boolean> {
  return call("set_attention_badge", { count });
}

/**
 * Calls `handler` whenever the plugin is installed, upgraded or removed,
 * the answer of the user changes, or a check finds that something else
 * changed them (the settings edited by hand): read it again with
 * `getClaudeIntegration`. Resolves with how to stop listening.
 */
export function onClaudeIntegrationChanged(handler: () => void): Promise<() => void> {
  return listen("claude-integration-changed", () => {
    handler();
  });
}

/**
 * Calls `handler` when a notification from `notify` is clicked. Resolves
 * with how to stop listening.
 */
export function onNotificationClicked(
  handler: (sessionId: SessionId) => void,
): Promise<() => void> {
  return listen<NotificationClicked>("notification-clicked", (event) => {
    handler(event.payload.sessionId);
  });
}

/**
 * Gives the items of the menu bar (macOS) their shortcuts, from the key
 * bindings of the window. Does nothing without a menu bar.
 */
export function setMenuShortcuts(
  shortcuts: { command: string; accelerator: string | null }[],
): Promise<void> {
  return call("menu_set_shortcuts", { shortcuts });
}

/** The user said no to quitting: the next close or quit asks again. */
export function cancelQuit(): Promise<void> {
  return call("app_quit_cancel");
}

/**
 * Calls `handler` with the number of running sessions when the window is
 * closed, or termx is quit, while sessions run: the user is to confirm it
 * (`quitApp`) or not (nothing to do). Resolves with how to stop listening.
 */
export function onQuitRequested(handler: (running: number) => void): Promise<() => void> {
  return listen<number>("quit-requested", (event) => {
    handler(event.payload);
  });
}

/**
 * Calls `handler` with the id of the menu item chosen in the menu bar of
 * macOS, which is the id of a command of the key bindings. Resolves with
 * how to stop listening.
 */
export function onMenuCommand(handler: (command: string) => void): Promise<() => void> {
  return listen<string>("menu-command", (event) => {
    handler(event.payload);
  });
}

// --- Window appearance -------------------------------------------------------
//
// What the window is made of on each platform (see `src-tauri/src/appearance.rs`
// and docs/window-appearance.md).

/**
 * The title bar of the window: `native`, the system's own above the page, or
 * `overlay`, laid over the top of the page (macOS), which then provides the
 * region that drags the window.
 */
export type WindowTitleBar = "native" | "overlay";

/**
 * What the sidebar is painted with: `vibrant`, translucent over the material
 * of the system (macOS, Windows 11), or `opaque`, the colours of the theme.
 */
export type WindowMaterial = "vibrant" | "opaque";

/** What the window looks like. Mirrors `Appearance` on the Rust side. */
export interface WindowAppearance {
  platform: "macos" | "windows" | "linux";
  titleBar: WindowTitleBar;
  material: WindowMaterial;
  /** "Reduce transparency" is on (macOS). */
  reduceTransparency: boolean;
  /** "Increase contrast" is on (macOS). */
  increaseContrast: boolean;
  /** In the native full screen of macOS: no room is needed for the traffic lights. */
  fullscreen: boolean;
}

/** What the window looks like now. */
export function getWindowAppearance(): Promise<WindowAppearance> {
  return call("window_appearance");
}

/**
 * Calls `handler` when what the window looks like changes, as when the user
 * turns "Reduce transparency" on. Resolves with how to stop listening.
 */
export function onWindowAppearanceChanged(
  handler: (appearance: WindowAppearance) => void,
): Promise<() => void> {
  return listen<WindowAppearance>("window-appearance-changed", (event) => {
    handler(event.payload);
  });
}

/**
 * The title bar region of the page was double-clicked: the window zooms,
 * minimises or does nothing, as the settings of the system say.
 */
export function titleBarDoubleClick(): Promise<void> {
  return call("window_title_bar_double_click");
}

/**
 * The page has applied its appearance and its theme: the window,
 * created hidden, is shown. Later calls do nothing.
 */
export function windowReady(): Promise<void> {
  return call("window_ready");
}

/**
 * Tells the Rust side whether the page asks for opaque colours
 * (`forced-colors`, `prefers-contrast: more`, `prefers-reduced-transparency`),
 * so that the material of the system is turned off too.
 */
export function setWindowPageOpaque(opaque: boolean): Promise<void> {
  return call("window_set_page_opaque", { opaque });
}

/** A frame in CSS pixels (points) from the top left of the page. */
export interface GlassFrame {
  x: number;
  y: number;
  width: number;
  height: number;
}

/**
 * Where the floating sidebar is, or `null` when it is hidden: on macOS 26 and
 * later, Liquid Glass is put behind exactly that frame. Ignored elsewhere.
 */
export function setWindowGlassFrame(frame: GlassFrame | null): Promise<void> {
  return call("window_set_glass_frame", { frame });
}

// --- Updates ----------------------------------------------------------------
//
// termx looks for new releases itself (see `src-tauri/src/updates.rs`); the
// window shows what it found and passes on what the user chooses. It never
// names what to download, install or open.

/** What termx knows about updates: `UpdateStatus` of the Rust side. */
export type UpdateStatus =
  | { state: "idle" }
  | { state: "checking"; manual: boolean }
  | { state: "upToDate"; version: string }
  | { state: "downloading"; version: string; received: number; total: number | null }
  | { state: "ready"; version: string; installOnQuit: boolean }
  | { state: "available"; version: string; url: string }
  | { state: "failed"; message: string; manual: boolean }
  | { state: "unavailable"; reason: string };

export const UPDATE_STATES = [
  "idle",
  "checking",
  "upToDate",
  "downloading",
  "ready",
  "available",
  "failed",
  "unavailable",
] as const satisfies readonly UpdateStatus["state"][];

/** The answer to `restartToUpdate`. */
export type RestartAnswer =
  { outcome: "restarting" } | { outcome: "sessionsRunning"; running: number };

/** The status now; later changes come to `onUpdateStatus`. */
export function getUpdateStatus(): Promise<UpdateStatus> {
  return call("updates_status");
}

/** Looks for a new version now; the answer comes to `onUpdateStatus`. */
export function checkForUpdates(): Promise<void> {
  return call("updates_check");
}

/**
 * Installs the downloaded update and restarts termx. With sessions running
 * and without `force`, nothing happens and the answer says how many run.
 */
export function restartToUpdate(force: boolean): Promise<RestartAnswer> {
  return call("updates_restart", { force });
}

/** Whether to install the downloaded update when termx quits. */
export function installUpdateOnQuit(enabled: boolean): Promise<void> {
  return call("updates_install_on_quit", { enabled });
}

/** Opens the page of the release found in the browser. */
export function openUpdatePage(): Promise<void> {
  return call("updates_open_page");
}

/** Calls `handler` with every new status. Resolves with how to stop listening. */
export function onUpdateStatus(handler: (status: UpdateStatus) => void): Promise<() => void> {
  return listen<UpdateStatus>("updates-changed", (event) => {
    handler(event.payload);
  });
}

// --- Configuration ----------------------------------------------------------

/**
 * The options of `config.toml`, with the keys of the file: `font.size` is
 * `config.font.size`. Mirrors `termx_core::config::schema::Config`; the
 * settings screen draws itself from its JSON Schema (`getConfigSchema`).
 */
export interface Config {
  version: number;
  /** `"system"`, or the name of a theme. */
  theme: string;
  font: { family: string; size: number; line_height: number };
  terminal: {
    scrollback: number;
    renderer: "auto" | "webgl" | "dom";
    option_as_meta: "left" | "both" | "none";
    cursor_style: "block" | "underline" | "bar";
    cursor_blink: boolean;
    copy_on_select: boolean;
    osc52_write: boolean;
  };
  shell: { program: string; args: string[] };
  editor: { command: string[] };
  /** The card shown when the pointer rests on a path, and after how long. */
  preview: { hover: boolean; hover_delay_ms: number };
  /** How termx tells about sessions, per status (`[alerts]`). */
  alerts: AlertsConfig;
  /** `agent`: how the coding agent of a session is shown. */
  sidebar: {
    width: number;
    visible: boolean;
    sort: SidebarSort;
    agent: "off" | "name" | "logo";
  };
  /** Only what the file sets: action → chord, `"none"`, or a chord per platform. */
  keybindings: Record<string, string | { macos?: string; windows?: string; linux?: string }>;
  log: { level: "off" | "error" | "warn" | "info" | "debug" | "trace" };
  sessions: { kill_grace_ms: number };
  updates: { check: boolean };
  claude: { auto_title: boolean };
  mcp: { allow_send: boolean; read_scope: "project" | "all" };
}

/**
 * How the sidebar sorts the sessions within their project, and the
 * projects: as the user gave them, or the most recently used first.
 */
export type SidebarSort = "manual" | "recent";

/** `[alerts]` of `config.toml`: what each status of a session sets off. */
export interface AlertsConfig {
  waiting_notify: boolean;
  waiting_badge: boolean;
  waiting_sound: boolean;
  done_notify: boolean;
  done_badge: boolean;
  done_sound: boolean;
  error_notify: boolean;
  error_badge: boolean;
  error_sound: boolean;
  /** 0 to 100. */
  sound_volume: number;
}

export type ThemeAppearance = "dark" | "light";

/** A theme with every colour set. `ui` is a `Palette` (`theme/palette.ts`). */
export interface ResolvedTheme {
  id: string;
  name: string;
  appearance: ThemeAppearance;
  builtin: boolean;
  ui: Record<string, string>;
  /** The colours of the terminal, by role, in camelCase (`brightBlack`). */
  terminal: Record<string, string>;
}

export interface ConfigThemes {
  /** Follow the appearance of the system: `dark` while dark, `light` while light. */
  followSystem: boolean;
  dark: ResolvedTheme;
  light: ResolvedTheme;
}

/** A key chord, as `keybindings/keybindings.ts` matches it. */
export interface ConfigKeyChord {
  code: string;
  meta?: boolean;
  ctrl?: boolean;
  shift?: boolean;
  alt?: boolean;
}

export interface EffectiveConfig {
  config: Config;
  themes: ConfigThemes;
  /** The chord of every command on this platform, `null` for none. */
  keybindings: Record<string, ConfigKeyChord | null>;
}

export type DiagnosticSeverity = "error" | "warning";
export const DIAGNOSTIC_SEVERITIES = ["error", "warning"] as const;

export type DiagnosticKind =
  | "io"
  | "syntax"
  | "invalid"
  | "unknownKey"
  | "deprecated"
  | "keybinding"
  | "theme"
  | "contrast"
  | "version"
  | "requiresUser"
  | "more";
export const DIAGNOSTIC_KINDS = [
  "io",
  "syntax",
  "invalid",
  "unknownKey",
  "deprecated",
  "keybinding",
  "theme",
  "contrast",
  "version",
  "requiresUser",
  "more",
] as const;

/** A problem of the configuration file or of a theme file. */
export interface ConfigDiagnostic {
  severity: DiagnosticSeverity;
  kind: DiagnosticKind;
  /** `config.toml`, `themes/<name>.toml`. */
  file: string;
  /** The dotted key: `font.size`. */
  key: string | null;
  line: number | null;
  column: number | null;
  /** What is wrong and what was expected. */
  message: string;
}

/** The configuration as the window gets it. */
export interface ConfigView {
  /** What is in effect: the last good read of the files. */
  effective: EffectiveConfig;
  /** The errors of the latest read, which was not used then. */
  errors: ConfigDiagnostic[];
  warnings: ConfigDiagnostic[];
  /** The keys the file sets, dotted. */
  setKeys: string[];
  fileExists: boolean;
  /** Counts the changes. */
  generation: number;
  /** A preview is shown: changes that are not written (a theme tried out). */
  previewing: boolean;
  /** The file, to show (`~/.config/termx/config.toml`). */
  path: string;
  /** Whether there is a configuration folder at all. */
  available: boolean;
}

/** A change of one key of the file. */
export type ConfigChangeOp =
  { op: "set"; key: string; value: unknown } | { op: "unset"; key: string };

/** The answer to `setConfig`. */
export interface ConfigChange {
  /** Whether it was written. */
  applied: boolean;
  /** Why not: what the file would be wrong with. */
  problems: ConfigDiagnostic[];
  config: ConfigView;
}

export interface ThemeListing {
  id: string;
  theme: ResolvedTheme | null;
  error: string | null;
}

/** What the window kept in its storage before `config.toml` held it. */
export interface ImportedPrefs {
  sidebarWidth?: number | null;
  sidebarVisible?: boolean | null;
  notifyWhenWaiting?: boolean | null;
  notifyWhenDone?: boolean | null;
}

export function getConfig(): Promise<ConfigView> {
  return call<ConfigView>("config_get");
}

/** The JSON Schema of `config.toml` (`docs/config.schema.json`). */
export function getConfigSchema(): Promise<Record<string, unknown>> {
  return call<Record<string, unknown>>("config_schema");
}

/** Changes keys of `config.toml`, and nothing else in it. */
export function setConfig(changes: ConfigChangeOp[]): Promise<ConfigChange> {
  return call<ConfigChange>("config_set", { changes });
}

export function importConfigPrefs(prefs: ImportedPrefs): Promise<ConfigView> {
  return call<ConfigView>("config_import_prefs", { prefs });
}

/** Opens `config.toml` in the text editor, writing the documented default first. */
export function openConfigFile(): Promise<void> {
  return call("config_open_file");
}

export function revealThemesFolder(): Promise<void> {
  return call("config_reveal_themes");
}

export function listThemes(): Promise<ThemeListing[]> {
  return call<ThemeListing[]>("config_list_themes");
}

/** Calls `handler` with the configuration after each change of its files. */
export function onConfigChanged(handler: (config: ConfigView) => void): Promise<() => void> {
  return listen<ConfigView>("config-changed", (event) => {
    handler(event.payload);
  });
}

/**
 * Opens a link in the system browser. Only `http` and `https` links are
 * opened: the Rust side refuses everything else.
 */
export function openExternalUrl(url: string): Promise<void> {
  return openUrl(url);
}

/** The text on the system clipboard. */
export function readClipboardText(): Promise<string> {
  return readText();
}

/** Puts `text` on the system clipboard. */
export function writeClipboardText(text: string): Promise<void> {
  return writeText(text);
}

// --- Links to files and their preview ---------------------------------------
//
// The webview never names a file: `resolvePaths` turns text found in the
// output of a session into paths that exist, each with a token, and every
// other call names the token. A token belongs to its session, dies with it,
// and expires 15 minutes after its last use (never while it is watched).

/** Stands for one path found in the output of one session. */
export type PreviewToken = string;

/** What a resolved path is. */
export type FoundKind = "file" | "directory";

export const FOUND_KINDS = ["file", "directory"] as const satisfies readonly FoundKind[];

/** A path that exists, as found from a text of the terminal. */
export interface ResolvedPath {
  /** Absolute, symbolic links resolved. */
  path: string;
  /** Relative to the project (or the worktree), else with `~`, else absolute. */
  displayPath: string;
  kind: FoundKind;
  /**
   * Outside the folders of the session, its project and the home directory
   * (`/etc/hosts`, `C:\\Windows\\...`, or a symbolic link out of the
   * project). Preview it only on an explicit click, with a warning; never
   * on hover.
   */
  outside: boolean;
  /** The line the text pointed at (`path:42`), counted from 1. */
  line?: number;
  /** The column the text pointed at (`path:42:7`), counted from 1. */
  column?: number;
  token: PreviewToken;
}

/** The answer of `resolvePaths` for one text. */
export interface PathResolution {
  /** The text, as it was sent. */
  candidate: string;
  /** `null` when it names nothing that exists. */
  resolved: ResolvedPath | null;
}

/**
 * What a preview shows. `pdf`: a PDF document, drawn by the window from the
 * bytes of `readPdf`.
 */
export type PreviewKind = "markdown" | "code" | "image" | "text" | "binary" | "directory" | "pdf";

export const PREVIEW_KINDS = [
  "markdown",
  "code",
  "image",
  "text",
  "binary",
  "directory",
  "pdf",
] as const satisfies readonly PreviewKind[];

/** How the text of a preview was decoded. */
export type TextEncoding = "utf8" | "utf16le" | "utf16be";

export const TEXT_ENCODINGS = [
  "utf8",
  "utf16le",
  "utf16be",
] as const satisfies readonly TextEncoding[];

/** What an entry of a folder is. Symbolic links are not followed. */
export type DirEntryKind = "file" | "directory" | "symlink" | "other";

export const DIR_ENTRY_KINDS = [
  "file",
  "directory",
  "symlink",
  "other",
] as const satisfies readonly DirEntryKind[];

export interface DirEntry {
  name: string;
  kind: DirEntryKind;
}

/** The read-only preview of a file or folder. */
export interface FilePreview {
  path: string;
  displayPath: string;
  kind: PreviewKind;
  /**
   * For `code`, the language to highlight, with the names both Shiki and
   * highlight.js know (`rust`, `typescript`, `tsx`, `python`, `bash`...);
   * `markdown` for Markdown.
   */
  language?: string;
  /** The text, for `markdown`, `code` and `text`. */
  text?: string;
  encoding?: TextEncoding;
  /** Bytes that were not valid text were shown as U+FFFD. */
  lossy: boolean;
  /**
   * Only the first 2 MiB of the text, or 2000 entries of the folder, are
   * shown; for an image, it is larger than 20 MiB and has no `imageUrl`.
   */
  truncated: boolean;
  /** The size of the file, in bytes; 0 for a folder. */
  sizeBytes: number;
  /** For `image`: the address to load it from, in an `<img>`. */
  imageUrl?: string;
  /** For `directory`: folders first, then by name. */
  entries?: DirEntry[];
  /** When it last changed, in milliseconds since 1970. */
  modifiedAt: number;
  /**
   * What the file holds, when its first bytes say: `image/png`,
   * `application/pdf`, `video/mp4`, `audio/mpeg`, `application/zip`...
   * Never for text or folders.
   */
  mediaType?: string;
  /** The size of an image in pixels, from its header. Not for SVG and AVIF. */
  dimensions?: ImageDimensions;
}

export interface ImageDimensions {
  width: number;
  height: number;
}

export type DiffLineKind = "context" | "add" | "del";

export const DIFF_LINE_KINDS = ["context", "add", "del"] as const satisfies readonly DiffLineKind[];

export interface DiffLine {
  kind: DiffLineKind;
  /** For `context` and `del`. */
  oldLine?: number;
  /** For `context` and `add`. */
  newLine?: number;
  /** Without its line ending (`\r\n` included). */
  text: string;
}

export interface DiffHunk {
  /** `@@ -1,3 +1,4 @@ fn main` */
  header: string;
  lines: DiffLine[];
}

export type GitChangeStatus = "modified" | "added" | "deleted" | "renamed" | "untracked";

export const GIT_CHANGE_STATUSES = [
  "modified",
  "added",
  "deleted",
  "renamed",
  "untracked",
] as const satisfies readonly GitChangeStatus[];

/**
 * Why Git gave no answer. `unsafeRepository`: the repository names a place
 * on another machine (alternates, included configuration, its Git folder)
 * or more filters than termx can turn off, so termx does not run git there;
 * show `reason` ("termx won't run git in this repository because it points
 * outside to a network location.").
 */
export type GitUnavailable =
  "gitMissing" | "notARepository" | "directory" | "timedOut" | "failed" | "unsafeRepository";

export const GIT_UNAVAILABLE = [
  "gitMissing",
  "notARepository",
  "directory",
  "timedOut",
  "failed",
  "unsafeRepository",
] as const satisfies readonly GitUnavailable[];

/** What changed in a file since the last commit, staged and unstaged together. */
export interface GitFileDiff {
  available: boolean;
  /** Why not, to show as it is. */
  reason?: string;
  reasonKind?: GitUnavailable;
  /** Empty when nothing changed. */
  hunks: DiffHunk[];
  /** Longer than 20,000 lines or 2 MiB: cut there. */
  truncated: boolean;
  /** Git shows no lines for a binary file. */
  binary: boolean;
  /** How the file changed; absent when it did not. */
  status?: GitChangeStatus;
}

export interface GitChangedFile {
  /** Relative to `root`, with `/`. */
  path: string;
  status: GitChangeStatus;
  /** Where it was renamed from. */
  oldPath?: string;
  /** For `gitFileDiff` and `readPreview` (which fails with `notFound` for a deleted file). */
  token: PreviewToken;
}

/** The changed files of the working tree of a session. */
export interface GitRepoChanges {
  available: boolean;
  reason?: string;
  reasonKind?: GitUnavailable;
  /** The root of the working tree (the worktree or submodule, not the main repository). */
  root: string;
  files: GitChangedFile[];
  /** More than 5000 files changed. */
  truncated: boolean;
}

/**
 * How `openExternal` opened a path: in VS Code at the line, with the
 * application of the system, or shown in the file manager because opening
 * it would have run it (a program, a script, an installer).
 */
/** `editor`: the editor of `editor.command` in the configuration. */
export type ExternalOpener = "editor" | "vscode" | "default" | "revealed";

export const EXTERNAL_OPENERS = [
  "editor",
  "vscode",
  "default",
  "revealed",
] as const satisfies readonly ExternalOpener[];

export interface OpenedExternal {
  opened: ExternalOpener;
}

/**
 * The payload of the `preview-changed` event, sent (debounced, 150 ms) when
 * the file or folder of a watched preview changed: call `readPreview` (or
 * `gitFileDiff`) with `token` again. Nothing else is in it.
 */
export interface PreviewChanged {
  token: PreviewToken;
}

/**
 * Which of `candidates`, texts found in the output of the session, name a
 * file or folder that exists. One answer per text, in order. Cheap: at most
 * 64 texts are looked at, for at most 250 ms, without opening any file, and
 * answers are remembered for 3 seconds. Fails with `notFound` for an
 * unknown session.
 */
export function resolvePaths(request: {
  sessionId: SessionId;
  candidates: string[];
}): Promise<PathResolution[]> {
  return call("preview_resolve_paths", {
    sessionId: request.sessionId,
    candidates: request.candidates,
  });
}

/**
 * The preview of the path behind `token`. With `sessionId`, fails with
 * `notPermitted` for a token of another session. Fails with
 * `tokenExpired`, `notPermitted`, `notFound`, `permissionDenied`.
 */
export function readPreview(request: {
  token: PreviewToken;
  sessionId?: SessionId;
}): Promise<FilePreview> {
  return call("preview_read", { token: request.token, sessionId: request.sessionId });
}

/**
 * What the card shown on hover says about the path behind `token`: the
 * preview of `readPreview`, cut short (the first 32 KiB of text, the first
 * 50 entries of a folder), with an `imageUrl` only for an image of at most
 * 10 MiB and 40 megapixels (else `truncated`). Fails with `notPermitted`
 * for a path `outside` the folders of the session, which is read only on a
 * click.
 */
export function peekPreview(request: {
  token: PreviewToken;
  sessionId?: SessionId;
}): Promise<FilePreview> {
  return call("preview_peek", { token: request.token, sessionId: request.sessionId });
}

/**
 * The bytes of the PDF document behind `token`, to draw with pdf.js. Fails
 * with `notPermitted` for a file that is not a PDF (by its name and its
 * bytes), and for a path `outside` the session unless `allowOutside` (the
 * preview pane, after a click on it; never the card shown on hover);
 * `tooLarge` past 64 MiB.
 */
export function readPdf(request: {
  token: PreviewToken;
  sessionId?: SessionId;
  allowOutside?: boolean;
}): Promise<ArrayBuffer> {
  return call("preview_pdf", {
    token: request.token,
    sessionId: request.sessionId,
    allowOutside: request.allowOutside,
  });
}

/** What changed in the file behind `token` since the last commit. */
export function gitFileDiff(request: {
  token: PreviewToken;
  sessionId?: SessionId;
}): Promise<GitFileDiff> {
  return call("git_file_diff", { token: request.token, sessionId: request.sessionId });
}

/** The changed files of the working tree the session is in. */
export function gitRepoChanges(request: { sessionId: SessionId }): Promise<GitRepoChanges> {
  return call("git_repo_changes", { sessionId: request.sessionId });
}

/**
 * Opens the path behind `token` in VS Code at the line and column, else
 * with the application of the system.
 */
export function openExternal(request: {
  token: PreviewToken;
  line?: number;
  column?: number;
  sessionId?: SessionId;
}): Promise<OpenedExternal> {
  return call("preview_open_external", {
    token: request.token,
    line: request.line,
    column: request.column,
    sessionId: request.sessionId,
  });
}

/**
 * Sends `preview-changed` with `token` when its file changes (debounced,
 * 150 ms). Up to 32 previews are watched; one more stops watching the
 * oldest, which `preview-unwatched` tells.
 */
export function watchPreview(request: {
  token: PreviewToken;
  sessionId?: SessionId;
}): Promise<void> {
  return call("preview_watch", { token: request.token, sessionId: request.sessionId });
}

/** Stops watching `token`. Not an error when it was not watched. */
export function unwatchPreview(request: { token: PreviewToken }): Promise<void> {
  return call("preview_unwatch", { token: request.token });
}

/**
 * Calls `handler` with the token of a preview that is no longer watched
 * although it was not unwatched: a 33rd preview was watched (the oldest
 * stops), or its session closed. Its file is no longer followed: say so, or
 * `watchPreview` it again. The payload is a `PreviewChanged`. Resolves with
 * how to stop listening.
 */
export function onPreviewUnwatched(handler: (token: PreviewToken) => void): Promise<() => void> {
  return listen<PreviewChanged>("preview-unwatched", (event) => {
    handler(event.payload.token);
  });
}

/**
 * Calls `handler` with the token of a watched preview whose file changed:
 * read it again. Resolves with how to stop listening.
 */
export function onPreviewChanged(handler: (token: PreviewToken) => void): Promise<() => void> {
  return listen<PreviewChanged>("preview-changed", (event) => {
    handler(event.payload.token);
  });
}

/**
 * A program in a session asked to show a file (`termx open`, the MCP tool
 * `open_preview`): the preview backend resolved it as a link that session
 * printed and issued `token` for it. Show it next to `sessionId`; when
 * `outside` is true, only once the user confirms, as for a click on such a
 * link.
 */
export interface PreviewOpenRequested {
  sessionId: SessionId;
  token: PreviewToken;
  /** Absolute, symbolic links resolved, as `resolvePaths` gives it. */
  path: string;
  displayPath: string;
  kind: FoundKind;
  line?: number;
  column?: number;
  outside: boolean;
}

/** Calls `handler` for every `preview-open-requested`. Resolves with how to stop listening. */
export function onPreviewOpenRequested(
  handler: (request: PreviewOpenRequested) => void,
): Promise<() => void> {
  return listen<PreviewOpenRequested>("preview-open-requested", (event) => {
    handler(event.payload);
  });
}

/** Whether a rejected call carries the `CommandError` of a Rust command. */
export function isCommandError(error: unknown): error is CommandError {
  return (
    typeof error === "object" &&
    error !== null &&
    typeof (error as Partial<CommandError>).command === "string" &&
    typeof (error as Partial<CommandError>).kind === "string" &&
    typeof (error as Partial<CommandError>).message === "string"
  );
}

/**
 * A readable description of whatever a call rejected or a `throw` threw, to
 * show in the interface. It may contain the thrown value itself, so it must
 * not be logged: use `describeForLog` from `logSafe.ts` for that.
 */
export function describeError(error: unknown): string {
  if (isCommandError(error)) return error.message;
  if (error instanceof Error) return error.message || error.name;
  if (typeof error === "string") return error;
  // `JSON.stringify` gives no string for undefined, functions and symbols,
  // and throws on cycles.
  if (typeof error !== "object" || error === null) return String(error);
  try {
    return JSON.stringify(error);
  } catch {
    return "error object that cannot be serialised";
  }
}

/**
 * Invokes a Tauri command and records the failure if it rejects.
 *
 * A `CommandError` was already logged by the Rust side, so only failures of
 * the call itself (unknown command, bad arguments, no permission) are logged
 * here. The rejection is passed on to the caller either way.
 */
async function call<T = void>(command: string, args?: InvokeArgs): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    if (!isCommandError(error)) {
      void logFrontendEvent({
        level: "error",
        source: "ipc",
        command,
        ...describeIpcFailure(error),
      });
    }
    throw error;
  }
}

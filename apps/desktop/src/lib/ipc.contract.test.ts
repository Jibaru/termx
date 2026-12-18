import { describe, expect, it } from "vitest";

import { isLocalImageUrl } from "../filePreview/urls";
import { MAX_BATCH } from "../links/pathResolver";
import contract from "./ipc.contract.json";
import {
  AGENT_IDS,
  AGENT_SOURCES,
  AGENT_STATUSES,
  type AgentId,
  type AgentState,
  CLAUDE_CONSENTS,
  CLAUDE_INTEGRATION_ERROR_KINDS,
  CLAUDE_PLUGIN_STATUSES,
  type ClaudeChange,
  type ClaudeIntegrationPreview,
  type ClaudeConsent,
  type ClaudeIntegration,
  type ClaudeIntegrationError,
  type ClaudeIntegrationErrorKind,
  type ClaudePluginStatus,
  type NotificationClicked,
  type McpApproved,
  type SessionSendEnded,
  type SessionSendRequested,
  type SkillSetupEnded,
  type SkillSetupRequested,
  type NotificationPermission,
  type WindowAppearance,
  type RestartAnswer,
  UPDATE_STATES,
  type UpdateStatus,
  type AgentSource,
  type AgentStatus,
  applyWorkspaceDelta,
  COMMAND_ERROR_KINDS,
  type CommandError,
  type CommandErrorKind,
  type Config,
  type ConfigChange,
  type ConfigChangeOp,
  type ConfigDiagnostic,
  type ConfigThemes,
  type ConfigView,
  DIAGNOSTIC_KINDS,
  DIAGNOSTIC_SEVERITIES,
  type DiagnosticKind,
  type DiagnosticSeverity,
  type EffectiveConfig,
  type ImportedPrefs,
  type ResolvedTheme,
  type ThemeListing,
  type GitInfo,
  LAUNCH_FAILURE_KINDS,
  type LaunchFailure,
  RESUME_BLOCK_KINDS,
  type ResumeBlock,
  type LaunchMode,
  type Layout,
  type LayoutNode,
  type NewSession,
  type PaneEdge,
  type PersistenceMode,
  type Project,
  type Session,
  SESSION_KINDS,
  SESSION_STATUSES,
  type SessionExit,
  type SessionKind,
  type SessionState,
  type SplitDirection,
  type SplitPlacement,
  type StartedSession,
  type StartSessionOptions,
  type WorkspaceDelta,
  type WorkspaceSnapshot,
  DIFF_LINE_KINDS,
  DIR_ENTRY_KINDS,
  type DiffHunk,
  type DiffLine,
  type DiffLineKind,
  type DirEntry,
  type DirEntryKind,
  EXTERNAL_OPENERS,
  type ExternalOpener,
  FOUND_KINDS,
  type FilePreview,
  type FoundKind,
  GIT_CHANGE_STATUSES,
  GIT_UNAVAILABLE,
  type GitChangeStatus,
  type GitChangedFile,
  type GitFileDiff,
  type GitRepoChanges,
  type GitUnavailable,
  type OpenedExternal,
  type PathResolution,
  PREVIEW_KINDS,
  type PreviewChanged,
  type PreviewKind,
  type ResolvedPath,
  TEXT_ENCODINGS,
  type TextEncoding,
} from "./ipc";

/**
 * Guards the types of `ipc.ts` against the Rust side.
 *
 * `ipc.contract.json` holds one example of everything the two sides
 * exchange. A Rust test builds it from the real types and fails when the
 * file differs (src-tauri/src/contract.rs). This file checks the same
 * examples against the TypeScript types:
 *
 * - The compiler makes sure each list of keys below names exactly the
 *   fields of its type (`satisfies Record<keyof T, true>`), and each list
 *   of values exactly the members of its union (`Exhaustive`).
 * - The tests make sure the examples have exactly those keys and values.
 *
 * So a field or a value that is added, removed or renamed on one side only
 * fails here or there.
 */

/** `true` only if the tuple type `Listed` names every member of `Union`. */
type Exhaustive<Union, Listed extends readonly Union[]> = [Union] extends [Listed[number]]
  ? true
  : never;

const SESSION_KEYS = {
  id: true,
  kind: true,
  cwd: true,
  liveCwd: true,
  command: true,
  title: true,
  name: true,
  taskTitle: true,
  autoTitle: true,
  project: true,
  git: true,
  state: true,
  terminalId: true,
  createdAt: true,
  lastActivityAt: true,
  lastUsedAt: true,
  agent: true,
  agentId: true,
  claudeSessionId: true,
  previousClaudeSessionId: true,
  warning: true,
  resumeArgs: true,
  droppedFlags: true,
  resumeBlock: true,
} satisfies Record<keyof Session, true>;

const PROJECT_KEYS = {
  key: true,
  name: true,
  root: true,
  kind: true,
} satisfies Record<keyof Project, true>;

const GIT_KEYS = {
  branch: true,
  commit: true,
  worktree: true,
} satisfies Record<keyof GitInfo, true>;

const EXITED_KEYS = {
  status: true,
  code: true,
  signal: true,
  failure: true,
} satisfies Record<keyof Extract<SessionState, { status: "exited" }>, true>;

const FAILURE_KEYS = {
  kind: true,
  message: true,
} satisfies Record<keyof LaunchFailure, true>;

const LAYOUT_KEYS = {
  root: true,
  focused: true,
  nextId: true,
} satisfies Record<keyof Layout, true>;

const PANE_KEYS = {
  type: true,
  id: true,
  session: true,
} satisfies Record<keyof Extract<LayoutNode, { type: "pane" }>, true>;

const SPLIT_KEYS = {
  type: true,
  id: true,
  direction: true,
  ratio: true,
  first: true,
  second: true,
} satisfies Record<keyof Extract<LayoutNode, { type: "split" }>, true>;

const SNAPSHOT_KEYS = {
  revision: true,
  sessions: true,
  projects: true,
  layout: true,
  recentFolders: true,
  persistence: true,
} satisfies Record<keyof WorkspaceSnapshot, true>;

const DELTA_KEYS = {
  revision: true,
  sessions: true,
  removed: true,
  sessionOrder: true,
  projects: true,
  layout: true,
  recentFolders: true,
  persistence: true,
} satisfies Record<keyof WorkspaceDelta, true>;

const STARTED_KEYS = {
  terminal: true,
  ackBatchBytes: true,
  windowsBuildNumber: true,
} satisfies Record<keyof StartedSession, true>;

const EXIT_KEYS = {
  code: true,
  signal: true,
  failure: true,
} satisfies Record<keyof SessionExit, true>;

const AGENT_KEYS = {
  status: true,
  waitingSince: true,
  since: true,
  stale: true,
  source: true,
  progress: true,
  message: true,
  app: true,
  seen: true,
} satisfies Record<keyof AgentState, true>;

const COMMAND_ERROR_KEYS = {
  command: true,
  kind: true,
  message: true,
} satisfies Record<keyof CommandError, true>;

const RESOLUTION_KEYS = {
  candidate: true,
  resolved: true,
} satisfies Record<keyof PathResolution, true>;

const RESOLVED_KEYS = {
  path: true,
  displayPath: true,
  kind: true,
  outside: true,
  line: true,
  column: true,
  token: true,
} satisfies Record<keyof ResolvedPath, true>;

const PREVIEW_KEYS = {
  path: true,
  displayPath: true,
  kind: true,
  language: true,
  text: true,
  encoding: true,
  lossy: true,
  truncated: true,
  sizeBytes: true,
  imageUrl: true,
  entries: true,
  modifiedAt: true,
  mediaType: true,
  dimensions: true,
} satisfies Record<keyof FilePreview, true>;

const DIR_ENTRY_KEYS = { name: true, kind: true } satisfies Record<keyof DirEntry, true>;

const FILE_DIFF_KEYS = {
  available: true,
  reason: true,
  reasonKind: true,
  hunks: true,
  truncated: true,
  binary: true,
  status: true,
} satisfies Record<keyof GitFileDiff, true>;

const HUNK_KEYS = { header: true, lines: true } satisfies Record<keyof DiffHunk, true>;

const DIFF_LINE_KEYS = {
  kind: true,
  oldLine: true,
  newLine: true,
  text: true,
} satisfies Record<keyof DiffLine, true>;

const REPO_CHANGES_KEYS = {
  available: true,
  reason: true,
  reasonKind: true,
  root: true,
  files: true,
  truncated: true,
} satisfies Record<keyof GitRepoChanges, true>;

const CHANGED_FILE_KEYS = {
  path: true,
  status: true,
  oldPath: true,
  token: true,
} satisfies Record<keyof GitChangedFile, true>;

const OPENED_KEYS = { opened: true } satisfies Record<keyof OpenedExternal, true>;

const PREVIEW_CHANGED_KEYS = { token: true } satisfies Record<keyof PreviewChanged, true>;

const CLAUDE_INTEGRATION_KEYS = {
  claudeInstalled: true,
  plugin: true,
  version: true,
  consent: true,
  error: true,
} satisfies Record<keyof ClaudeIntegration, true>;

const CLAUDE_ERROR_KEYS = {
  kind: true,
  message: true,
} satisfies Record<keyof ClaudeIntegrationError, true>;

const CLAUDE_CHANGE_KEYS = {
  path: true,
  description: true,
} satisfies Record<keyof ClaudeChange, true>;

const CLAUDE_PREVIEW_KEYS = {
  changes: true,
  note: true,
} satisfies Record<keyof ClaudeIntegrationPreview, true>;

const NOTIFICATION_CLICKED_KEYS = {
  sessionId: true,
} satisfies Record<keyof NotificationClicked, true>;

const SEND_REQUESTED_KEYS = {
  id: true,
  sessionId: true,
  sessionTitle: true,
  sessionProject: true,
  sessionKind: true,
  callerId: true,
  callerTitle: true,
  text: true,
  keys: true,
  timeoutMs: true,
} satisfies Record<keyof SessionSendRequested, true>;

const SEND_ENDED_KEYS = {
  id: true,
} satisfies Record<keyof SessionSendEnded, true>;

const SKILL_REQUESTED_KEYS = {
  id: true,
  agent: true,
  action: true,
  callerId: true,
  callerTitle: true,
  callerKind: true,
  changes: true,
  timeoutMs: true,
} satisfies Record<keyof SkillSetupRequested, true>;

const SKILL_ENDED_KEYS = {
  id: true,
} satisfies Record<keyof SkillSetupEnded, true>;

const MCP_APPROVED_KEYS = {
  allowSend: true,
  readAll: true,
} satisfies Record<keyof McpApproved, true>;

const NOTIFICATION_PERMISSIONS = [
  "granted",
  "denied",
  "prompt",
  "unbundled",
] as const satisfies readonly NotificationPermission[];

const WINDOW_APPEARANCE_KEYS = {
  platform: true,
  titleBar: true,
  material: true,
  reduceTransparency: true,
  increaseContrast: true,
  fullscreen: true,
} satisfies Record<keyof WindowAppearance, true>;

const PROJECT_KINDS = ["git", "folder"] as const satisfies readonly Project["kind"][];
const LAUNCH_MODES = ["fresh", "resume"] as const satisfies readonly LaunchMode[];
const DIRECTIONS = ["row", "column"] as const satisfies readonly SplitDirection[];
const PLACEMENTS = ["before", "after"] as const satisfies readonly SplitPlacement[];
const EDGES = ["left", "right", "top", "bottom", "center"] as const satisfies readonly PaneEdge[];
const PERSISTENCE_MODES = [
  "primary",
  "secondary",
  "disabled",
  "memory",
  "failing",
] as const satisfies readonly PersistenceMode["mode"][];

// Each list names every member of its union, or this does not compile.
export const EXHAUSTIVE: [
  Exhaustive<SessionKind, typeof SESSION_KINDS>,
  Exhaustive<SessionState["status"], typeof SESSION_STATUSES>,
  Exhaustive<LaunchFailure["kind"], typeof LAUNCH_FAILURE_KINDS>,
  Exhaustive<ResumeBlock["kind"], typeof RESUME_BLOCK_KINDS>,
  Exhaustive<Project["kind"], typeof PROJECT_KINDS>,
  Exhaustive<LaunchMode, typeof LAUNCH_MODES>,
  Exhaustive<SplitDirection, typeof DIRECTIONS>,
  Exhaustive<SplitPlacement, typeof PLACEMENTS>,
  Exhaustive<PaneEdge, typeof EDGES>,
  Exhaustive<PersistenceMode["mode"], typeof PERSISTENCE_MODES>,
  Exhaustive<CommandErrorKind, typeof COMMAND_ERROR_KINDS>,
  Exhaustive<AgentStatus, typeof AGENT_STATUSES>,
  Exhaustive<AgentSource, typeof AGENT_SOURCES>,
  Exhaustive<AgentId, typeof AGENT_IDS>,
  Exhaustive<ClaudePluginStatus, typeof CLAUDE_PLUGIN_STATUSES>,
  Exhaustive<ClaudeConsent, typeof CLAUDE_CONSENTS>,
  Exhaustive<ClaudeIntegrationErrorKind, typeof CLAUDE_INTEGRATION_ERROR_KINDS>,
  Exhaustive<NotificationPermission, typeof NOTIFICATION_PERMISSIONS>,
  Exhaustive<FoundKind, typeof FOUND_KINDS>,
  Exhaustive<PreviewKind, typeof PREVIEW_KINDS>,
  Exhaustive<TextEncoding, typeof TEXT_ENCODINGS>,
  Exhaustive<DirEntryKind, typeof DIR_ENTRY_KINDS>,
  Exhaustive<DiffLineKind, typeof DIFF_LINE_KINDS>,
  Exhaustive<GitChangeStatus, typeof GIT_CHANGE_STATUSES>,
  Exhaustive<GitUnavailable, typeof GIT_UNAVAILABLE>,
  Exhaustive<ExternalOpener, typeof EXTERNAL_OPENERS>,
  Exhaustive<DiagnosticSeverity, typeof DIAGNOSTIC_SEVERITIES>,
  Exhaustive<DiagnosticKind, typeof DIAGNOSTIC_KINDS>,
] = [
  true,
  true,
  true,
  true,
  true,
  true,
  true,
  true,
  true,
  true,
  true,
  true,
  true,
  true,
  true,
  true,
  true,
  true,
  true,
  true,
  true,
  true,
  true,
  true,
  true,
  true,
  true,
  true,
];

const CONFIG_VIEW_KEYS = {
  effective: true,
  errors: true,
  warnings: true,
  setKeys: true,
  fileExists: true,
  generation: true,
  previewing: true,
  path: true,
  available: true,
} satisfies Record<keyof ConfigView, true>;

const EFFECTIVE_KEYS = {
  config: true,
  themes: true,
  keybindings: true,
} satisfies Record<keyof EffectiveConfig, true>;

const CONFIG_KEYS = {
  version: true,
  theme: true,
  font: true,
  terminal: true,
  shell: true,
  editor: true,
  preview: true,
  alerts: true,
  sidebar: true,
  keybindings: true,
  log: true,
  sessions: true,
  updates: true,
  claude: true,
  mcp: true,
} satisfies Record<keyof Config, true>;

const THEMES_KEYS = {
  followSystem: true,
  dark: true,
  light: true,
} satisfies Record<keyof ConfigThemes, true>;

const THEME_KEYS = {
  id: true,
  name: true,
  appearance: true,
  builtin: true,
  ui: true,
  terminal: true,
} satisfies Record<keyof ResolvedTheme, true>;

const DIAGNOSTIC_KEYS = {
  severity: true,
  kind: true,
  file: true,
  key: true,
  line: true,
  column: true,
  message: true,
} satisfies Record<keyof ConfigDiagnostic, true>;

const CONFIG_CHANGE_KEYS = {
  applied: true,
  problems: true,
  config: true,
} satisfies Record<keyof ConfigChange, true>;

const THEME_LISTING_KEYS = {
  id: true,
  theme: true,
  error: true,
} satisfies Record<keyof ThemeListing, true>;

type Json = Record<string, unknown>;

function keysOf(value: unknown): string[] {
  return Object.keys(value as Json).sort();
}

function expectKeys(value: unknown, keys: Record<string, true>): void {
  expect(keysOf(value)).toEqual(Object.keys(keys).sort());
}

/**
 * `value` has only keys of `keys`, and every one of them but `optional`:
 * optional fields are left out when there is nothing in them.
 */
function expectSomeKeys(value: unknown, keys: Record<string, true>, optional: string[]): void {
  for (const key of keysOf(value)) expect(Object.keys(keys)).toContain(key);
  for (const key of Object.keys(keys)) {
    if (!optional.includes(key)) expect(keysOf(value)).toContain(key);
  }
}

function expectSession(value: unknown): void {
  const session = value as Json;
  expectKeys(session, SESSION_KEYS);
  expectKeys(session.project, PROJECT_KEYS);
  if (session.git !== null) expectKeys(session.git, GIT_KEYS);
  const state = session.state as Json;
  expect(SESSION_STATUSES).toContain(state.status);
  if (state.status === "exited") {
    expectKeys(state, EXITED_KEYS);
    if (state.failure !== null) expectFailure(state.failure);
  } else {
    expect(keysOf(state)).toEqual(["status"]);
  }
  expect(SESSION_KINDS).toContain(session.kind);
  if (session.warning !== null) expectFailure(session.warning);
  if (session.agent !== null) {
    expectKeys(session.agent, AGENT_KEYS);
    expect(AGENT_STATUSES).toContain((session.agent as Json).status);
    expect(AGENT_SOURCES).toContain((session.agent as Json).source);
  }
  if (session.agentId !== null) expect(AGENT_IDS).toContain(session.agentId);
  for (const list of [session.resumeArgs, session.droppedFlags]) {
    expect(Array.isArray(list)).toBe(true);
    for (const each of list as unknown[]) expect(typeof each).toBe("string");
  }
  if (session.resumeBlock !== null) {
    expectKeys(session.resumeBlock, FAILURE_KEYS);
    expect(RESUME_BLOCK_KINDS).toContain((session.resumeBlock as Json).kind);
  }
}

function expectFailure(value: unknown): void {
  expectKeys(value, FAILURE_KEYS);
  expect(LAUNCH_FAILURE_KINDS).toContain((value as Json).kind);
}

function expectLayout(value: unknown): void {
  expectKeys(value, LAYOUT_KEYS);
  const visit = (node: Json): void => {
    if (node.type === "pane") {
      expectKeys(node, PANE_KEYS);
    } else {
      expect(node.type).toBe("split");
      expectKeys(node, SPLIT_KEYS);
      expect(DIRECTIONS).toContain(node.direction);
      visit(node.first as Json);
      visit(node.second as Json);
    }
  };

  visit((value as Json).root as Json);
}

describe("the contract with the Rust side", () => {
  it("has a snapshot with the fields of WorkspaceSnapshot", () => {
    const snapshot = contract.snapshot;

    expectKeys(snapshot, SNAPSHOT_KEYS);
    expect(snapshot.sessions.length).toBeGreaterThan(0);
    snapshot.sessions.forEach(expectSession);
    snapshot.projects.forEach((project) => {
      expectKeys(project, PROJECT_KEYS);
      expect(PROJECT_KINDS).toContain(project.kind);
    });
    expectLayout(snapshot.layout);
    // The examples cover every state, kind and nullable field.
    expect(new Set(snapshot.sessions.map((session) => session.state.status))).toEqual(
      new Set(SESSION_STATUSES),
    );
    expect(new Set(snapshot.sessions.map((session) => session.kind))).toEqual(
      new Set(SESSION_KINDS),
    );
    expect(snapshot.sessions.some((session) => session.git === null)).toBe(true);
    expect(snapshot.sessions.some((session) => session.git !== null)).toBe(true);
    expect(snapshot.sessions.some((session) => session.warning === null)).toBe(true);
    expect(snapshot.sessions.some((session) => session.warning !== null)).toBe(true);
    expect(snapshot.sessions.some((session) => session.agent === null)).toBe(true);
    expect(snapshot.sessions.some((session) => session.agent !== null)).toBe(true);
  });

  it("has deltas with the fields of WorkspaceDelta, set or null", () => {
    const [full, empty] = contract.deltas;

    for (const delta of contract.deltas) expectKeys(delta, DELTA_KEYS);
    full?.sessions.forEach(expectSession);
    expectLayout(full?.layout);
    full?.projects?.forEach((project) => {
      expectKeys(project, PROJECT_KEYS);
    });
    expect(empty).toMatchObject({
      sessions: [],
      removed: [],
      sessionOrder: null,
      projects: null,
      layout: null,
      recentFolders: null,
      persistence: null,
    });
  });

  it("can be applied as the types say", () => {
    // The cast is the claim under test: the checks above are what back it.
    const snapshot = contract.snapshot as unknown as WorkspaceSnapshot;
    const [full, empty] = contract.deltas as unknown as [WorkspaceDelta, WorkspaceDelta];

    const after = applyWorkspaceDelta(snapshot, full);

    expect(after.revision).toBe(full.revision);
    expect(after.sessions.map((session) => session.id)).toEqual(full.sessionOrder);
    expect(after.layout).toEqual(full.layout);
    expect(after.persistence).toEqual(full.persistence);
    expect(applyWorkspaceDelta(after, empty).sessions).toEqual(after.sessions);
  });

  it("lists the values of every enumeration", () => {
    expect(contract.enums).toEqual({
      sessionKind: SESSION_KINDS,
      sessionStatus: SESSION_STATUSES,
      projectKind: PROJECT_KINDS,
      launchMode: LAUNCH_MODES,
      direction: DIRECTIONS,
      placement: PLACEMENTS,
      edge: EDGES,
      agentStatus: AGENT_STATUSES,
      agentSource: AGENT_SOURCES,
      agentId: AGENT_IDS,
      resumeBlockKind: RESUME_BLOCK_KINDS,
      pluginStatus: CLAUDE_PLUGIN_STATUSES,
      consent: CLAUDE_CONSENTS,
      integrationErrorKind: CLAUDE_INTEGRATION_ERROR_KINDS,
      foundKind: FOUND_KINDS,
      previewKind: PREVIEW_KINDS,
      textEncoding: TEXT_ENCODINGS,
      entryKind: DIR_ENTRY_KINDS,
      diffLineKind: DIFF_LINE_KINDS,
      changeStatus: GIT_CHANGE_STATUSES,
      gitUnavailable: GIT_UNAVAILABLE,
      opened: EXTERNAL_OPENERS,
      severity: DIAGNOSTIC_SEVERITIES,
      diagnosticKind: DIAGNOSTIC_KINDS,
    });
    expect(contract.persistence.map((persistence) => persistence.mode)).toEqual(PERSISTENCE_MODES);
    expect(contract.persistence.map(keysOf)).toEqual([
      ["mode"],
      ["mode"],
      ["mode", "reason"],
      ["mode"],
      ["mode", "reason", "since"],
    ]);
    contract.launchFailures.forEach(expectFailure);
    expect(contract.launchFailures.map((failure) => failure.kind)).toEqual(LAUNCH_FAILURE_KINDS);
  });

  it("has an error of every kind", () => {
    for (const error of contract.commandErrors) {
      expectKeys(error, COMMAND_ERROR_KEYS);
    }
    expect(contract.commandErrors.map((error) => error.kind)).toEqual(COMMAND_ERROR_KINDS);
    // Every kind of launch failure is also a kind of command error.
    for (const kind of LAUNCH_FAILURE_KINDS) expect(COMMAND_ERROR_KINDS).toContain(kind);
  });

  it("describes the Claude Code integration in each of its states", () => {
    const statuses = contract.claudeIntegration as Json[];
    expect(statuses.map((status) => status.plugin)).toEqual(CLAUDE_PLUGIN_STATUSES);
    for (const status of statuses) {
      // `version` and `error` are left out when there is none.
      const optional = new Set(["version", "error"]);
      for (const key of keysOf(status)) expect(Object.keys(CLAUDE_INTEGRATION_KEYS)).toContain(key);
      for (const key of Object.keys(CLAUDE_INTEGRATION_KEYS)) {
        if (!optional.has(key)) expect(keysOf(status)).toContain(key);
      }
      expect(CLAUDE_CONSENTS).toContain(status.consent);
      if (status.error !== undefined) expectKeys(status.error, CLAUDE_ERROR_KEYS);
    }
    expect(statuses.some((status) => status.version !== undefined)).toBe(true);
    expect(statuses.some((status) => status.error !== undefined)).toBe(true);
    const preview = contract.claudePreview as { changes: unknown[]; note?: unknown };
    expectKeys(preview, CLAUDE_PREVIEW_KEYS);
    expect(typeof preview.note).toBe("string");
    for (const change of preview.changes) expectKeys(change, CLAUDE_CHANGE_KEYS);
    expectKeys(contract.notificationClicked, NOTIFICATION_CLICKED_KEYS);
    expectKeys(contract.sendRequested, SEND_REQUESTED_KEYS);
    expectKeys(contract.sendEnded, SEND_ENDED_KEYS);
    expectKeys(contract.skillRequested, SKILL_REQUESTED_KEYS);
    for (const change of contract.skillRequested.changes) expectKeys(change, CLAUDE_CHANGE_KEYS);
    expect(["setup", "remove"]).toContain(contract.skillRequested.action);
    expect(contract.skillRequested.agent).toBe("claude");
    expectKeys(contract.skillEnded, SKILL_ENDED_KEYS);
    expectKeys(contract.mcpApproved, MCP_APPROVED_KEYS);
    expect(contract.notificationPermission).toEqual(NOTIFICATION_PERMISSIONS);
  });

  it("describes the appearance of the window on every platform", () => {
    const appearances = contract.windowAppearances as WindowAppearance[];
    for (const appearance of appearances) expectKeys(appearance, WINDOW_APPEARANCE_KEYS);
    expect(appearances.map((appearance) => appearance.platform)).toEqual([
      "macos",
      "macos",
      "windows",
      "linux",
    ]);
    expect(new Set(appearances.map((appearance) => appearance.material))).toEqual(
      new Set(["vibrant", "opaque"]),
    );
    expect(new Set(appearances.map((appearance) => appearance.titleBar))).toEqual(
      new Set(["overlay", "native"]),
    );
  });

  it("describes every status of updates and the answers to a restart", () => {
    const statuses = contract.updateStatuses as UpdateStatus[];
    expect(statuses.map((status) => status.state)).toEqual([...UPDATE_STATES]);
    const keys: Record<UpdateStatus["state"], string[]> = {
      idle: [],
      checking: ["manual"],
      upToDate: ["version"],
      downloading: ["version", "received", "total"],
      ready: ["version", "installOnQuit"],
      available: ["version", "url"],
      failed: ["message", "manual"],
      unavailable: ["reason"],
    };
    for (const status of statuses) {
      expect(Object.keys(status).sort()).toEqual(["state", ...keys[status.state]].sort());
    }
    const answers = contract.restartAnswers as RestartAnswer[];
    expect(answers.map((answer) => answer.outcome)).toEqual(["restarting", "sessionsRunning"]);
  });

  it("describes links to files and their preview", () => {
    const resolutions = contract.previewResolutions as Json[];
    for (const resolution of resolutions) {
      expectKeys(resolution, RESOLUTION_KEYS);
      if (resolution.resolved !== null) {
        expectSomeKeys(resolution.resolved, RESOLVED_KEYS, ["line", "column"]);
        expect(FOUND_KINDS).toContain((resolution.resolved as Json).kind);
      }
    }
    expect(resolutions.some((resolution) => resolution.resolved === null)).toBe(true);

    const previews = contract.previews as Json[];
    expect(previews.map((preview) => preview.kind)).toEqual(PREVIEW_KINDS);
    for (const preview of previews) {
      expectSomeKeys(preview, PREVIEW_KEYS, [
        "language",
        "text",
        "encoding",
        "imageUrl",
        "entries",
        "mediaType",
        "dimensions",
      ]);
      if (preview.dimensions !== undefined) {
        expectKeys(preview.dimensions, { width: true, height: true });
      }
      if (preview.encoding !== undefined) expect(TEXT_ENCODINGS).toContain(preview.encoding);
      for (const entry of (preview.entries as Json[] | undefined) ?? []) {
        expectKeys(entry, DIR_ENTRY_KEYS);
        expect(DIR_ENTRY_KINDS).toContain(entry.kind);
      }
    }

    for (const diff of contract.fileDiffs as Json[]) {
      expectSomeKeys(diff, FILE_DIFF_KEYS, ["reason", "reasonKind", "status"]);
      for (const hunk of diff.hunks as Json[]) {
        expectKeys(hunk, HUNK_KEYS);
        for (const line of hunk.lines as Json[]) {
          expectSomeKeys(line, DIFF_LINE_KEYS, ["oldLine", "newLine"]);
          expect(DIFF_LINE_KINDS).toContain(line.kind);
        }
      }
    }
    for (const changes of contract.repoChanges as Json[]) {
      expectSomeKeys(changes, REPO_CHANGES_KEYS, ["reason", "reasonKind"]);
      for (const file of changes.files as Json[]) {
        expectSomeKeys(file, CHANGED_FILE_KEYS, ["oldPath"]);
        expect(GIT_CHANGE_STATUSES).toContain(file.status);
      }
    }
    for (const opened of contract.openedExternal) expectKeys(opened, OPENED_KEYS);
    expect(contract.openedExternal.map((opened) => opened.opened)).toEqual(EXTERNAL_OPENERS);
    expectKeys(contract.previewChanged, PREVIEW_CHANGED_KEYS);
    expectKeys(contract.previewUnwatched, PREVIEW_CHANGED_KEYS);
  });

  it("carries, for links and the preview, exactly what the window acts on", () => {
    const booleans = (value: Json, keys: string[]) => {
      for (const key of keys) expect(typeof value[key], key).toBe("boolean");
    };
    const resolutions = (contract.previewResolutions as Json[])
      .map((resolution) => resolution.resolved as Json | null)
      .filter((resolved): resolved is Json => resolved !== null);
    for (const resolved of resolutions) {
      booleans(resolved, ["outside"]);
      expect(typeof resolved.token).toBe("string");
    }
    // Both sides of `outside` are described: the warning has something to show.
    expect(new Set(resolutions.map((resolved) => resolved.outside))).toEqual(
      new Set([true, false]),
    );

    for (const preview of contract.previews as Json[]) {
      booleans(preview, ["lossy", "truncated"]);
      if (preview.imageUrl !== undefined) {
        // The only images the window loads.
        expect(typeof preview.imageUrl).toBe("string");
        expect(isLocalImageUrl(preview.imageUrl as string)).toBe(true);
      }
    }
    const kinds = (contract.previews as Json[]).flatMap((preview) =>
      ((preview.entries as Json[] | undefined) ?? []).map((entry) => entry.kind),
    );
    expect(new Set(kinds)).toEqual(new Set(DIR_ENTRY_KINDS));

    for (const diff of contract.fileDiffs as Json[]) {
      booleans(diff, ["available", "truncated", "binary"]);
      if (diff.reasonKind !== undefined) expect(GIT_UNAVAILABLE).toContain(diff.reasonKind);
      if (diff.status !== undefined) expect(GIT_CHANGE_STATUSES).toContain(diff.status);
      // A reason comes with its kind, and only when there is no answer.
      expect(diff.reason === undefined).toBe(diff.reasonKind === undefined);
      expect(diff.available).toBe(diff.reason === undefined);
    }
    for (const changes of contract.repoChanges as Json[]) {
      booleans(changes, ["available", "truncated"]);
      if (changes.reasonKind !== undefined) expect(GIT_UNAVAILABLE).toContain(changes.reasonKind);
      expect(changes.reason === undefined).toBe(changes.reasonKind === undefined);
    }
    expect(GIT_UNAVAILABLE).toContain("unsafeRepository");
    expect(EXTERNAL_OPENERS).toContain("revealed");
    for (const kind of ["tokenExpired", "notPermitted", "tooLarge"] as const) {
      expect(COMMAND_ERROR_KINDS).toContain(kind);
    }
    // The resolver never sends more than the Rust side reads.
    expect(MAX_BATCH).toBeLessThanOrEqual(64);
  });

  it("describes a started session and the exit of one", () => {
    expectKeys(contract.startedSession, STARTED_KEYS);

    const [plain, failed] = contract.exitEvents as Json[];
    // An ordinary exit leaves `failure` out; `startSession` turns that
    // into `null`.
    expect(keysOf(plain)).toEqual(["code", "event", "signal"]);
    expect(keysOf(failed)).toEqual(["event", ...Object.keys(EXIT_KEYS)].sort());
    expect(failed?.event).toBe("exit");
    expectFailure(failed?.failure);
  });

  it("sends requests the Rust side reads as intended", () => {
    // Typed here, and read by the Rust test: both sides agree on them.
    const createSession: NewSession[] = [
      { kind: "shell" },
      {
        kind: "background",
        cwd: "/work/app",
        command: "pnpm dev",
        name: "dev server",
        show: false,
      },
      { kind: "claude", cwd: "/work/app", args: "--model opus --add-dir '../shared lib'" },
    ];
    const startSession: StartSessionOptions[] = [
      { cols: 120, rows: 40 },
      { mode: "resume", cols: 80, rows: 24 },
    ];

    const configChanges: ConfigChangeOp[] = [
      { op: "set", key: "font.size", value: 15 },
      { op: "set", key: "keybindings.close_pane", value: { macos: "cmd+alt+w" } },
      { op: "unset", key: "terminal.renderer" },
    ];
    const importPrefs: ImportedPrefs[] = [
      { sidebarWidth: 320, sidebarVisible: false, notifyWhenWaiting: true, notifyWhenDone: true },
      {},
    ];

    expect(contract.requests).toEqual({ createSession, startSession, configChanges, importPrefs });
  });

  it("describes the configuration, its problems and its themes", () => {
    const expectView = (value: unknown) => {
      const view = value as Json;
      expectKeys(view, CONFIG_VIEW_KEYS);
      const effective = view.effective as Json;
      expectKeys(effective, EFFECTIVE_KEYS);
      expectKeys(effective.config, CONFIG_KEYS);
      const themes = effective.themes as Json;
      expectKeys(themes, THEMES_KEYS);
      expectKeys(themes.dark, THEME_KEYS);
      expectKeys(themes.light, THEME_KEYS);
      for (const problem of [...(view.errors as Json[]), ...(view.warnings as Json[])]) {
        expectKeys(problem, DIAGNOSTIC_KEYS);
      }
    };
    expectView(contract.config);
    expectKeys(contract.configChange, CONFIG_CHANGE_KEYS);
    expectView((contract.configChange as Json).config);
    for (const listing of contract.themeListings as Json[]) {
      expectKeys(listing, THEME_LISTING_KEYS);
      if (listing.theme !== null) expectKeys(listing.theme, THEME_KEYS);
    }
  });
});

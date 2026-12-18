// Runs the real termx frontend in a browser, on a made-up workspace.
//
// termx talks to its Rust side through Tauri's IPC. This page stands in for
// that side: it answers the commands the frontend sends with the demo
// fixture, and lets the capture script (`../generate.mjs`) change the
// workspace through `window.demo`. Nothing starts a process or reads a file.

import contract from "../../../apps/desktop/src/lib/ipc.contract.json";
import type {
  AgentStatus,
  ConfigView,
  LayoutNode,
  ResolvedTheme,
  Session,
  WorkspaceSnapshot,
} from "../../../apps/desktop/src/lib/ipc";
import * as fx from "./fixture";

type Handler = (message: unknown) => void;
interface ChannelLike {
  onmessage: Handler;
}
type Args = Record<string, unknown>;

// --- The workspace ---------------------------------------------------------

// `demo.html?layout=split` starts with two panes.
let snapshot: WorkspaceSnapshot = fx.initialSnapshot(
  new URLSearchParams(location.search).get("layout") ?? "single",
);
let workspaceChannel: ChannelLike | null = null;

function sendDelta(changed: Session[], layout = false): void {
  snapshot = { ...snapshot, revision: snapshot.revision + 1 };
  workspaceChannel?.onmessage({
    revision: snapshot.revision,
    sessions: changed,
    removed: [],
    sessionOrder: null,
    projects: null,
    layout: layout ? snapshot.layout : null,
    recentFolders: null,
    persistence: null,
  });
}

function updateSession(id: string, change: Partial<Session>): void {
  const sessions = snapshot.sessions.map((s) => (s.id === id ? { ...s, ...change } : s));
  snapshot = { ...snapshot, sessions };
  const changed = sessions.find((s) => s.id === id);
  if (changed) sendDelta([changed]);
}

/** The session the pane `pane` of `node` shows. */
function sessionInPane(node: LayoutNode, pane: number): string | null {
  if (node.type === "pane") return node.id === pane ? node.session : null;
  return sessionInPane(node.first, pane) ?? sessionInPane(node.second, pane);
}

function mapPanes(
  node: LayoutNode,
  f: (pane: LayoutNode & { type: "pane" }) => LayoutNode,
): LayoutNode {
  if (node.type === "pane") return f(node);
  return { ...node, first: mapPanes(node.first, f), second: mapPanes(node.second, f) };
}

// --- Terminals -------------------------------------------------------------

/** What each session's program shows, drawn again after every resize. */
const screens: Record<string, () => string> = {
  pty: fx.ptyScreen,
  conpty: fx.conptyScreen,
  ipc: fx.ipcScreen,
  dev: fx.devScreen,
  auth: fx.authScreenWorking,
  pg: fx.pgScreen,
  shell: fx.shellScreen,
  notes: fx.notesScreen,
  astro: fx.astroScreen,
};

const terminals = new Map<number, { session: string; channel: ChannelLike }>();
const encoder = new TextEncoder();

function channelOf(session: string): ChannelLike | undefined {
  for (const t of terminals.values()) if (t.session === session) return t.channel;
  return undefined;
}

function write(session: string, text: string): void {
  const bytes = encoder.encode(text);
  channelOf(session)?.onmessage(bytes.buffer.slice(0));
}

const columns = new Map<string, number>();

function redraw(session: string): void {
  const screen = screens[session];
  fx.setColumns(columns.get(session) ?? 100);
  if (screen) write(session, `\x1b[H\x1b[2J\x1b[3J${screen()}`);
}

function attach(args: Args): unknown {
  const id = args.id as string;
  // A terminal started again replaces the one the session had.
  for (const [number, t] of terminals) if (t.session === id) terminals.delete(number);
  const session = snapshot.sessions.find((s) => s.id === id);
  const terminal = session?.terminalId ?? 99;
  terminals.set(terminal, { session: id, channel: args.onEvent as ChannelLike });
  if (typeof args.cols === "number") columns.set(id, args.cols);
  setTimeout(() => {
    redraw(id);
  }, 30);
  return { terminal, ackBatchBytes: 1 << 20, windowsBuildNumber: null };
}

const resizeTimers = new Map<number, number>();
function resized(args: Args): void {
  const terminal = args.id as number;
  const t = terminals.get(terminal);
  if (t) columns.set(t.session, args.cols as number);
  clearTimeout(resizeTimers.get(terminal));
  resizeTimers.set(
    terminal,
    window.setTimeout(() => {
      const t = terminals.get(terminal);
      if (t) redraw(t.session);
    }, 60),
  );
}

/** Typing in the session that asks for permission answers it. */
function typed(args: Args): void {
  const t = terminals.get(args.id as number);
  if (t?.session !== "auth" || screens.auth !== fx.authScreenPermission) return;
  const data = args.data as string;
  if (data === "1" || data === "\r") demo.approveAuth();
}

// Spinners of the sessions that work.
const spinners: Record<string, { verb: string; seconds: number }> = {
  pty: { verb: "Batching", seconds: 41 },
  notes: { verb: "Polishing", seconds: 72 },
  auth: { verb: "Reproducing", seconds: 18 },
};
let frame = 0;
setInterval(() => {
  frame += 1;
  for (const [id, spinner] of Object.entries(spinners)) {
    const session = snapshot.sessions.find((s) => s.id === id);
    if (session?.agent?.status !== "working") continue;
    if (frame % 8 === 0) spinner.seconds += 1;
    write(id, fx.spinnerUpdate(spinner.verb, spinner.seconds, frame));
  }
}, 120);

// --- Configuration ---------------------------------------------------------

const themes = contract.config.effective.themes as { dark: ResolvedTheme; light: ResolvedTheme };
const DARK = themes.dark;
const LIGHT = contract.themeListings[0]?.theme as ResolvedTheme;

let config: ConfigView = {
  ...(contract.config as unknown as ConfigView),
  errors: [],
  warnings: [],
  generation: 1,
  path: "~/.config/termx/config.toml",
  setKeys: ["version", "font.family", "font.size"],
};
// The default font of macOS (SF Mono), a little smaller than the default size.
config.effective.config.font = { family: "", size: 13, line_height: 1.15 };
// WebGL draws at the wrong scale in headless Chromium with a device scale of 2.
config.effective.config.terminal.renderer = "dom";
// `demo.html?theme=termx-light` starts in the light theme.
config = withTheme(new URLSearchParams(location.search).get("theme") ?? "termx-dark");
// `demo.html?sort=recent`: the sidebar sorted by recent use.
if (new URLSearchParams(location.search).get("sort") === "recent") {
  config.effective.config.sidebar = { ...config.effective.config.sidebar, sort: "recent" };
}

function withTheme(id: string): ConfigView {
  const theme = id === "termx-light" ? LIGHT : DARK;
  fx.setLight(theme === LIGHT);
  for (const t of terminals.values()) redraw(t.session);
  return {
    ...config,
    generation: config.generation + 1,
    effective: {
      ...config.effective,
      config: { ...config.effective.config, theme: id },
      themes: { followSystem: false, dark: theme, light: theme },
    },
  };
}

/** A chord of `config.toml` (`shift+mod+y`) as the window matches it, on a Mac. */
function chordOf(text: string): Record<string, unknown> | null {
  const parts = text.toLowerCase().split("+");
  const key = parts.pop() ?? "";
  const code = /^[a-z]$/.test(key)
    ? `Key${key.toUpperCase()}`
    : /^[0-9]$/.test(key)
      ? `Digit${key}`
      : ({ left: "ArrowLeft", right: "ArrowRight", "[": "BracketLeft", "]": "BracketRight" }[key] ??
        null);
  if (code === null) return null;
  const chord: Record<string, unknown> = { code };
  for (const part of parts) {
    if (part === "mod" || part === "cmd") chord.meta = true;
    else chord[part] = true;
  }
  return chord;
}

function setConfig(args: Args): unknown {
  const changes = args.changes as { key: string; value?: unknown }[];
  for (const change of changes) {
    if (change.key === "theme" && typeof change.value === "string")
      config = withTheme(change.value);
    else if (change.key.startsWith("sidebar.")) {
      const sidebar = { ...config.effective.config.sidebar, [change.key.slice(8)]: change.value };
      config = {
        ...config,
        generation: config.generation + 1,
        effective: { ...config.effective, config: { ...config.effective.config, sidebar } },
      };
    }
    if (change.key.startsWith("keybindings.")) {
      const command = change.key
        .slice("keybindings.".length)
        .replace(/_([a-z0-9])/g, (_, next: string) => next.toUpperCase());
      const value =
        typeof change.value === "string"
          ? change.value
          : (change.value as Record<string, string> | undefined)?.macos;
      const keybindings = { ...config.effective.keybindings };
      keybindings[command] = value ? (chordOf(value) as never) : null;
      config = {
        ...config,
        generation: config.generation + 1,
        effective: { ...config.effective, keybindings },
        setKeys: [...config.setKeys, change.key],
      };
    }
  }
  emit("config-changed", config);
  return { applied: true, problems: [], config };
}

// --- Closing and reopening -------------------------------------------------

const closed: { session: Session; index: number }[] = [];

function sendOrder(removed: string[], changed: Session[]): void {
  snapshot = { ...snapshot, revision: snapshot.revision + 1 };
  workspaceChannel?.onmessage({
    revision: snapshot.revision,
    sessions: changed,
    removed,
    sessionOrder: snapshot.sessions.map((s) => s.id),
    projects: null,
    layout: snapshot.layout,
    recentFolders: null,
    persistence: null,
  });
}

function closeSession(id: string): void {
  const index = snapshot.sessions.findIndex((s) => s.id === id);
  const session = snapshot.sessions[index];
  if (!session) return;
  closed.push({ session, index });
  const root = mapPanes(snapshot.layout.root, (p) =>
    p.session === id ? { ...p, session: null } : p,
  );
  snapshot = {
    ...snapshot,
    sessions: snapshot.sessions.filter((s) => s.id !== id),
    layout: { ...snapshot.layout, root },
  };
  sendOrder([id], []);
}

function reopenClosed(id: string | null): Session | null {
  const at = id === null ? closed.length - 1 : closed.findIndex((c) => c.session.id === id);
  const entry = closed[at];
  if (!entry) return null;
  closed.splice(at, 1);
  const session: Session = { ...entry.session, state: { status: "dormant" }, terminalId: null };
  const sessions = [...snapshot.sessions];
  sessions.splice(Math.min(entry.index, sessions.length), 0, session);
  const focused = snapshot.layout.focused;
  const root = mapPanes(snapshot.layout.root, (p) =>
    p.id === focused ? { ...p, session: session.id } : p,
  );
  snapshot = { ...snapshot, sessions, layout: { ...snapshot.layout, root } };
  sendOrder([], [session]);
  return session;
}

// --- Preview ---------------------------------------------------------------

const FILES: Record<string, { path: string; diff: unknown }> = {
  "tok-reader": { path: fx.PTY_CHANGES.files[0]!.path, diff: fx.READER_DIFF },
  "tok-batch": { path: fx.PTY_CHANGES.files[1]!.path, diff: fx.BATCH_DIFF },
  "tok-mod": { path: fx.PTY_CHANGES.files[2]!.path, diff: fx.MOD_DIFF },
};

/**
 * The files of the card shown on hover (`demo.hoverScene`): what
 * `preview_peek` answers for each. The image is served by the capture
 * script at the address WebView2 gives the termx-preview protocol.
 */
const HOVER_FILES: Record<string, { path: string; peek: () => unknown }> = {
  "tok-design": {
    path: "docs/pty-batching.pdf",
    peek: () => ({
      ...fileAt("docs/pty-batching.pdf"),
      kind: "pdf",
      mediaType: "application/pdf",
      sizeBytes: fx.designPdf().byteLength,
    }),
  },
  "tok-arch": {
    path: "docs/architecture.png",
    peek: () => ({
      ...fileAt("docs/architecture.png"),
      kind: "image",
      mediaType: "image/png",
      dimensions: { width: 1600, height: 1000 },
      sizeBytes: 184_320,
      imageUrl: "http://termx-preview.localhost/tok-arch?v=1",
    }),
  },
  "tok-plan": {
    path: "docs/old-plan.md",
    peek: () => {
      // eslint-disable-next-line @typescript-eslint/only-throw-error -- a CommandError, as Tauri rejects with
      throw {
        command: "preview_peek",
        kind: "notFound",
        message: "The file is not there any more.",
      };
    },
  },
};

function fileAt(path: string) {
  return {
    path: `${fx.PTY_CHANGES.root}/${path}`,
    displayPath: path,
    lossy: false,
    truncated: false,
    modifiedAt: Date.now() - 90_000,
  };
}

function peekPreview(args: Args): unknown {
  const file = HOVER_FILES[args.token as string];
  return file ? file.peek() : readPreview(args);
}

function resolvePaths(args: Args): unknown {
  return (args.candidates as string[]).map((candidate) => {
    const bare = candidate.replace(/:\d+(:\d+)?$/, "");
    const entry = Object.entries({ ...FILES, ...HOVER_FILES }).find(
      ([, file]) => file.path === bare || file.path.endsWith(`/${bare}`),
    );
    if (!entry) return { candidate, resolved: null };
    const [token, file] = entry;
    return {
      candidate,
      resolved: {
        path: `${fx.PTY_CHANGES.root}/${file.path}`,
        displayPath: file.path,
        kind: "file",
        outside: false,
        token,
      },
    };
  });
}

function readPreview(args: Args): unknown {
  const file = FILES[args.token as string];
  return {
    path: `${fx.PTY_CHANGES.root}/${file?.path ?? ""}`,
    displayPath: file?.path ?? "",
    kind: "code",
    language: "rust",
    text: fx.READER_SOURCE,
    encoding: "utf8",
    lossy: false,
    truncated: false,
    sizeBytes: fx.READER_SOURCE.length,
    modifiedAt: Date.now(),
  };
}

// --- Events and IPC --------------------------------------------------------

const callbacks = new Map<number, Handler>();
const listeners = new Map<string, number[]>();
let nextCallback = 1;

function emit(event: string, payload: unknown): void {
  for (const id of listeners.get(event) ?? []) callbacks.get(id)?.({ event, id, payload });
}

const unhandled = new Set<string>();

function handle(command: string, args: Args): unknown {
  switch (command) {
    case "plugin:event|listen": {
      const event = args.event as string;
      listeners.set(event, [...(listeners.get(event) ?? []), args.handler as number]);
      return args.handler;
    }
    case "plugin:event|unlisten":
      return null;
    case "plugin:window|is_focused":
      return true;
    // The window of macOS 26, with its title bar over the page and Liquid
    // Glass behind the sidebar: frame.html draws the glass where the page
    // says the sidebar is.
    case "window_appearance":
      return {
        platform: "macos",
        titleBar: "overlay",
        material: "vibrant",
        reduceTransparency: false,
        increaseContrast: false,
        fullscreen: false,
      };
    case "window_set_glass_frame":
      window.parent.postMessage({ glassFrame: args.frame ?? null }, "*");
      return null;
    case "mcp_approval":
      return contract.mcpApproved;
    case "workspace_subscribe":
      workspaceChannel = args.onEvent as ChannelLike;
      return snapshot;
    case "workspace_snapshot":
      return snapshot;
    case "session_attach":
      return attach(args);
    case "session_start": {
      // As the Rust side does: the session runs, in its terminal.
      const started = attach(args) as { terminal: number };
      const id = args.id as string;
      const current = snapshot.sessions.find((s) => s.id === id);
      if (current && current.state.status !== "running") {
        (window as unknown as { __starts?: string[] }).__starts = [
          ...((window as unknown as { __starts?: string[] }).__starts ?? []),
          id,
        ];
        updateSession(id, { state: { status: "running" }, terminalId: started.terminal });
      }
      return started;
    }
    case "session_resize":
      resized(args);
      return null;
    case "session_write":
      typed(args);
      return null;
    case "layout_show_session":
    case "layout_focus_pane": {
      const pane = args.pane as number;
      const root =
        command === "layout_show_session"
          ? mapPanes(snapshot.layout.root, (p) =>
              p.id === pane ? { ...p, session: args.session as string } : p,
            )
          : snapshot.layout.root;
      snapshot = { ...snapshot, layout: { ...snapshot.layout, root, focused: pane } };
      // As the Rust side does: the session in the focused pane is used now.
      const shown = sessionInPane(root, pane);
      const now = Date.now();
      const sessions = snapshot.sessions.map((s) =>
        s.id === shown ? { ...s, lastUsedAt: now } : s,
      );
      snapshot = { ...snapshot, sessions };
      sendDelta(
        sessions.filter((s) => s.id === shown),
        true,
      );
      return null;
    }
    case "sessions_set_order": {
      const ids = args.sessions as string[];
      const rank = (id: string) => {
        const index = ids.indexOf(id);
        return index === -1 ? ids.length : index;
      };
      const sessions = [...snapshot.sessions].sort((a, b) => rank(a.id) - rank(b.id));
      snapshot = { ...snapshot, sessions };
      sendOrder([], []);
      return null;
    }
    case "session_close":
      closeSession(args.id as string);
      return null;
    case "session_reopen_closed":
      return reopenClosed((args.id as string | null | undefined) ?? null);
    case "config_get":
      return config;
    case "config_set":
      return setConfig(args);
    case "config_list_themes":
      return [
        { id: "termx-dark", theme: DARK, error: null },
        { id: "termx-light", theme: LIGHT, error: null },
      ];
    case "get_claude_integration":
      return contract.claudeIntegration[1];
    case "preview_claude_integration":
      return contract.claudePreview;
    case "notification_permission":
      return "granted";
    case "updates_status":
      return { state: "upToDate", version: "0.3.0" };
    case "core_version":
      return "0.3.0";
    case "preview_resolve_paths":
      return resolvePaths(args);
    case "preview_read":
      return readPreview(args);
    case "preview_peek":
      return peekPreview(args);
    case "preview_pdf":
      return fx.designPdf();
    case "git_repo_changes":
      return fx.PTY_CHANGES;
    case "git_file_diff":
      return FILES[args.token as string]?.diff ?? fx.READER_DIFF;
    case "session_ack":
    case "session_report_title":
    case "session_report_cwd":
    case "workspace_refresh_git":
    case "preview_watch":
    case "preview_unwatch":
    case "set_attention_badge":
    case "menu_set_shortcuts":
    case "log_frontend_event":
    case "notify":
    case "window_ready":
    case "window_set_page_opaque":
    case "plugin:window|set_theme":
      return null;
    default:
      if (!unhandled.has(command)) {
        unhandled.add(command);
        console.warn(`[demo] unhandled command ${command}`, args);
      }
      return null;
  }
}

declare global {
  interface Window {
    demo: typeof demo;
  }
}

// Tauri's own declarations type these globals; the stand-in fills what is used.
const globals = window as unknown as Record<string, unknown>;
globals.__TAURI_INTERNALS__ = {
  metadata: {
    currentWindow: { label: "main" },
    currentWebview: { windowLabel: "main", label: "main" },
  },
  invoke: (command: string, args: Args = {}) => {
    try {
      return Promise.resolve(handle(command, args));
    } catch (error) {
      return Promise.reject(error);
    }
  },
  transformCallback: (callback: Handler) => {
    const id = nextCallback++;
    callbacks.set(id, callback);
    return id;
  },
  unregisterCallback: (id: number) => callbacks.delete(id),
  runCallback: (id: number, data: unknown) => callbacks.get(id)?.(data),
  callbacks,
  convertFileSrc: (path: string) => path,
};
globals.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => undefined };

// --- What the capture script drives ----------------------------------------

const demo = {
  ready: false,
  unhandled,
  setAgent(id: string, status: AgentStatus): void {
    updateSession(id, { agent: fx.agentState(status), lastActivityAt: Date.now() });
  },
  /** How far along a working session says it is, 0 to 100 (its progress ring). */
  setProgress(id: string, progress: number): void {
    const session = snapshot.sessions.find((s) => s.id === id);
    if (session?.agent) updateSession(id, { agent: { ...session.agent, progress } });
  },
  /** The session that fixes the flaky test asks to run a command. */
  askPermission(): void {
    screens.auth = fx.authScreenPermission;
    redraw("auth");
    demo.setAgent("auth", "waitingForPermission");
  },
  approveAuth(): void {
    screens.auth = fx.authScreenApproved;
    spinners.auth = { verb: "Verifying", seconds: 4 };
    redraw("auth");
    demo.setAgent("auth", "working");
  },
  /** Claude Code lists what it wrote: paths for the card shown on hover. */
  hoverScene(): void {
    screens.pty = fx.hoverScreen;
    spinners.pty = { verb: "", seconds: 0 };
    redraw("pty");
    demo.setAgent("pty", "done");
  },
  /**
   * Adds sessions, or changes those there are, by id: for pictures of states
   * the demo does not reach on its own. A new session starts as a copy of
   * the first one, with its own terminal.
   */
  putSessions(changes: (Partial<Session> & { id: string })[]): void {
    const sessions = [...snapshot.sessions];
    const changed: Session[] = [];
    for (const change of changes) {
      const index = sessions.findIndex((s) => s.id === change.id);
      const base = index >= 0 ? sessions[index] : snapshot.sessions[0];
      if (!base) continue;
      const next: Session = {
        ...base,
        ...(index >= 0 ? {} : { terminalId: 100 + sessions.length }),
        ...change,
      };
      if (index >= 0) sessions[index] = next;
      else sessions.push(next);
      changed.push(next);
    }
    snapshot = { ...snapshot, sessions };
    sendOrder([], changed);
  },
  setTheme(id: string): void {
    config = withTheme(id);
    emit("config-changed", config);
  },
};
window.demo = demo;

await import("../../../apps/desktop/src/main.tsx");
demo.ready = true;

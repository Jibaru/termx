import { type ActivityFilter, nextFilter } from "../attention/activity";
import { attentionQueue } from "../attention/agent";
import { AttentionMonitor } from "../attention/monitor";
import {
  answerPrompt,
  type AnswerResult,
  type PermissionChoice,
  type PermissionPrompt,
  type PermissionTarget,
  type ReadPrompt,
  readPrompt,
} from "../attention/permissionPrompt";
import { NotificationPermissionStore } from "../attention/notificationPermission";
import { AlertPrefs } from "../attention/alertPrefs";
import { type ClaudeBackend, NO_CLAUDE } from "../claude/backend";
import { NO_UPDATES, type UpdatesBackend } from "../updates/backend";
import { UpdateStore } from "../updates/updateStore";
import { type ConfigBackend, NO_CONFIG } from "../config/backend";
import { ConfigStore } from "../config/configStore";
import { ClaudeIntegrationStore } from "../claude/integration";
import { SendRequestStore, SkillSetupStore } from "../claude/sendRequests";
import { NO_PREVIEW, type PreviewBackend } from "../filePreview/backend";
import { HoverStore } from "../filePreview/hoverStore";
import { PreviewStore } from "../filePreview/previewStore";
import { hoverSettingsOf } from "../config/apply";
import type { LinkAction, LinkHost } from "../links/fileLinkProvider";
import { PathResolver } from "../links/pathResolver";
import { reportError } from "../lib/errorReporting";
import { detectPlatform, type Platform } from "../lib/platform";
import { type FocusSource, windowFocusSource } from "../lib/windowFocus";
import {
  isCommandError,
  NO_SESSION,
  type NewSession,
  type PreviewOpenRequested,
  type ResolvedPath,
  type Session,
  type SessionId,
  type SidebarSort,
  type SplitDirection,
  type SplitPlacement,
  type WorkspaceSnapshot,
} from "../lib/ipc";
import { type SessionStore, sessionToRestore } from "../terminal/sessionStore";
import { blocksResume, describeCommandError, isLive } from "./describe";
import { FocusHistory } from "./focusHistory";
import { beforeFor, buildSidebar } from "./grouping";
import {
  type Direction,
  neighbourPane,
  paneOfSession,
  sessionOfPane,
  visibleSessions,
} from "./layoutTree";
import { SidebarOrder } from "./sidebarOrder";
import { sortModeOf } from "./sorting";
import type { WorkspaceStore } from "./workspaceStore";

/**
 * What the user can do, in one place: every button, menu entry and
 * shortcut calls one of these. Each goes to the workspace on the Rust side,
 * whose answer arrives as a delta; nothing here changes the workspace on
 * its own.
 *
 * A command that fails is shown to the user in the words of its kind
 * (`describeCommandError`). Command errors were logged by the Rust side
 * already; anything else that goes wrong is sent to `reportError`.
 */

/** How many running sessions off the screen are attached to at a time after a reload. */
export const REATTACH_BATCH = 4;
/** How long between two such batches. */
export const REATTACH_INTERVAL_MS = 250;

export interface Notice {
  id: number;
  text: string;
}

export type DialogState =
  | { kind: "none" }
  | { kind: "newSession" }
  | { kind: "confirmClose"; session: SessionId }
  | { kind: "confirmRestart"; session: SessionId }
  | {
      kind: "confirmQuit";
      running: number;
      /** Counts the requests, so that a repeat shows the question afresh. */
      asked: number;
    }
  /** What the Claude Code integration does and changes, to install it. */
  | { kind: "claudeSetup" }
  /** Asks before removing the Claude Code integration. */
  | { kind: "claudeRemove" }
  /** The settings: `config.toml`, as a form. */
  | { kind: "settings"; section?: string }
  /** The activity inbox: what needs the user, failed, finished or works. */
  | { kind: "activity" }
  /** The command palette: every command, every session, their shortcuts. */
  | { kind: "palette" };

/** Something said once: `id` tells two equal texts apart. */
export interface Message {
  id: number;
  text: string;
}

/** A session the user just closed, offered back by the undo toast. */
export interface ClosedToast {
  /** Tells two closes of the same session apart. */
  id: number;
  session: SessionId;
  title: string;
}

/**
 * The sidebar stopped sorting by recent use because the user moved a
 * session or a project by hand, keeping the order it showed: the toast
 * that says so offers to undo it.
 */
export interface SortSwitchedToast {
  id: number;
  /** The order of the user before, to put back. */
  previous: { sessions: SessionId[]; projects: string[] };
}

/** How long a change of order is waited for before going on without it. */
const ORDER_WAIT_MS = 1_000;

export interface UiState {
  dialog: DialogState;
  /** The session whose name is being edited in the sidebar. */
  renaming: SessionId | null;
  notices: readonly Notice[];
  /** The session being dragged from the sidebar, for the drop zones of the panes. */
  dragging: SessionId | null;
  /** The sessions restored from the last run, for the restore banner. */
  restored: readonly SessionId[];
  /** The restore banner was dismissed. */
  restoreDismissed: boolean;
  /** The last thing said to screen readers (a live region). */
  announcement: Message | null;
  /** A short hint on screen, such as "No session needs you right now". */
  hint: Message | null;
  /** Which sessions the sidebar shows, by what they do. */
  activityFilter: ActivityFilter;
  /** The session just closed, for the toast that offers to undo it. */
  closed: ClosedToast | null;
  /** The sort switched to manual by a drag, for the toast that offers to undo it. */
  sortSwitched: SortSwitchedToast | null;
}

const INITIAL_UI: UiState = {
  dialog: { kind: "none" },
  renaming: null,
  notices: [],
  dragging: null,
  restored: [],
  restoreDismissed: false,
  announcement: null,
  hint: null,
  activityFilter: "all",
  closed: null,
  sortSwitched: null,
};

export interface WorkbenchOptions {
  /** The commands of the Claude Code integration; none when omitted. */
  claude?: ClaudeBackend;
  /** Whether the user can be looking at the window; the window's own when omitted. */
  focus?: FocusSource;
  /** The commands of the configuration; none when omitted (the defaults stay). */
  config?: ConfigBackend;
  /** The commands of links and of the preview pane; none when omitted. */
  preview?: PreviewBackend;
  /** The platform, for what the window calls things; the webview's when omitted. */
  platform?: Platform;
  /** The commands about updates of termx; none when omitted. */
  updates?: UpdatesBackend;
  /**
   * Where permission prompts are read and answered; the screens and the
   * keyboards of the terminals when omitted.
   */
  permissions?: PermissionTarget;
}

export class Workbench {
  private ui: UiState = INITIAL_UI;
  private readonly listeners = new Set<() => void>();
  private nextNotice = 1;
  private nextMessage = 1;
  private bootstrapped: Promise<void> | null = null;
  /** The Claude Code integration: whether agents report, and its setup. */
  readonly claude: ClaudeIntegrationStore;
  /** What programs ask to type into sessions, waiting for the user. */
  readonly sends: SendRequestStore;
  /** What programs ask to install or remove the plugin, waiting for the user. */
  readonly skills: SkillSetupStore;
  /** `config.toml`, as the Rust side read it. */
  readonly config: ConfigStore;
  /** What each status sets off: notifications, the badge, sounds. */
  readonly alertPrefs: AlertPrefs;
  /** Whether the system shows them. */
  readonly notificationPermission: NotificationPermissionStore;
  /** Notifications, the badge and announcements about sessions that wait. */
  readonly attention: AttentionMonitor;
  /** Whether the user can be looking at the window. */
  readonly focus: FocusSource;
  /** What the preview pane shows. */
  readonly preview: PreviewStore;
  /** The card shown when the pointer rests on a path in a terminal. */
  readonly hover: HoverStore;
  private readonly previewBackend: PreviewBackend;
  /** What the file paths of the terminals open. */
  readonly links: LinkHost;
  /** New versions of termx, and what the user chose about them. */
  readonly updates: UpdateStore;
  /** The sessions the user focused, to go back and forward through them. */
  readonly history = new FocusHistory();
  /** The order the sidebar shows: see `SidebarOrder`. */
  readonly sidebarOrder: SidebarOrder;
  /** Where going back or forward is headed, until the session is in front. */
  private navigating: { id: SessionId; at: number } | null = null;
  /** The sessions closed here lately, the last one last: see `reopenClosed`. */
  private recentlyClosed: { id: SessionId; background: boolean }[] = [];
  /** Where permission prompts are read and answered. */
  private readonly permissions: PermissionTarget;

  constructor(
    readonly workspace: WorkspaceStore,
    readonly terminals: SessionStore,
    options: WorkbenchOptions = {},
  ) {
    this.claude = new ClaudeIntegrationStore(options.claude ?? NO_CLAUDE);
    this.sends = new SendRequestStore(this.claude.backend);
    this.skills = new SkillSetupStore(this.claude.backend);
    this.config = new ConfigStore(options.config ?? NO_CONFIG);
    this.alertPrefs = new AlertPrefs(this.config);
    this.focus = options.focus ?? windowFocusSource();
    this.notificationPermission = new NotificationPermissionStore(this.claude.backend);
    this.attention = new AttentionMonitor({
      workspace,
      claude: this.claude,
      prefs: this.alertPrefs,
      focus: this.focus,
      announce: this.announce,
    });
    const previewBackend = options.preview ?? NO_PREVIEW;
    this.previewBackend = previewBackend;
    const resolver = new PathResolver(previewBackend.resolvePaths);
    this.preview = new PreviewStore(previewBackend, resolver, {
      hint: this.hint,
      platform: options.platform ?? detectPlatform(),
    });
    this.hover = new HoverStore(previewBackend, resolver, {
      openInPane: (sessionId, target) => {
        this.preview.open(sessionId, target);
      },
    });
    const followHover = () => {
      const view = this.config.getView();
      if (view) this.hover.configure(hoverSettingsOf(view.effective.config));
    };
    this.config.subscribe(followHover);
    followHover();
    this.sidebarOrder = new SidebarOrder(() => this.current);
    const followSort = () => {
      this.sidebarOrder.setMode(sortModeOf(this.config.getView()?.effective.config));
    };
    this.config.subscribe(followSort);
    followSort();
    this.links = { resolver, openPath: this.openPath, hover: this.hover };
    this.updates = new UpdateStore(options.updates ?? NO_UPDATES);
    this.permissions = options.permissions ?? {
      screen: (session) => {
        const controller = terminals.get(session.id);
        return controller
          ? { rows: controller.screenLines(), cols: controller.terminal.cols }
          : null;
      },
      changedAt: (session) => terminals.get(session.id)?.outputAt() ?? null,
      type: (session, keys) => terminals.get(session.id)?.typeKeys(keys) ?? false,
    };
    terminals.setLinkHost(this.links);
    // Every session that gets the focus, whatever moved it there.
    workspace.subscribe(() => {
      const focused = this.focusedSession();
      if (!focused) return;
      // The focus that follows going back or forward is that move.
      if (this.navigating?.id === focused.id) {
        this.history.moveTo(this.navigating.at);
        this.navigating = null;
        return;
      }
      this.history.visit(focused.id);
    });
  }

  private get backend() {
    return this.workspace.backend;
  }

  // --- UI state --------------------------------------------------------------

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getUi = (): UiState => this.ui;

  private setUi(change: Partial<UiState>): void {
    this.ui = { ...this.ui, ...change };
    for (const listener of this.listeners) listener();
  }

  openNewSessionDialog = (): void => {
    this.setUi({ dialog: { kind: "newSession" } });
  };

  /** Opens the settings, at `section` (`alerts`) when given. */
  openSettings = (section?: string): void => {
    this.setUi({
      dialog: section === undefined ? { kind: "settings" } : { kind: "settings", section },
    });
  };

  /** Opens the activity inbox. */
  openActivity = (): void => {
    this.setUi({ dialog: { kind: "activity" } });
  };

  /** Opens the command palette. */
  openPalette = (): void => {
    this.setUi({ dialog: { kind: "palette" } });
  };

  /** The next filter of the sidebar: all, waiting, working, done or failed. */
  cycleActivityFilter = (): void => {
    this.setUi({ activityFilter: nextFilter(this.ui.activityFilter) });
  };

  /** Shows every session in the sidebar again. */
  clearActivityFilter = (): void => {
    if (this.ui.activityFilter !== "all") this.setUi({ activityFilter: "all" });
  };

  /** Keeps the width the sidebar was dragged to, in `config.toml`. */
  saveSidebarWidth = (width: number): void => {
    if (!this.config.getView()?.available) return;
    void this.run("sidebar-width", () =>
      this.config.set([{ op: "set", key: "sidebar.width", value: Math.round(width) }]),
    );
  };

  /** Opens `config.toml` in the text editor of the system. */
  openConfigFile = (): void => {
    void this.run("open-config", () => this.config.backend.openConfigFile());
  };

  /** Shows the folder of the themes in the file manager. */
  revealThemesFolder = (): void => {
    void this.run("reveal-themes", () => this.config.backend.revealThemesFolder());
  };

  closeDialog = (): void => {
    // No to quitting: the next close asks again.
    if (this.ui.dialog.kind === "confirmQuit") {
      void this.run("cancel-quit", () => this.backend.cancelQuit());
    }
    this.setUi({ dialog: { kind: "none" } });
    this.focusTerminal();
  };

  startRenaming = (id: SessionId): void => {
    this.setUi({ renaming: id });
  };

  stopRenaming = (): void => {
    this.setUi({ renaming: null });
  };

  setDragging = (id: SessionId | null): void => {
    if (this.ui.dragging !== id) this.setUi({ dragging: id });
  };

  dismissRestore = (): void => {
    this.setUi({ restoreDismissed: true });
  };

  notify = (text: string): void => {
    const notice = { id: this.nextNotice++, text };
    this.setUi({ notices: [...this.ui.notices, notice].slice(-3) });
  };

  dismissNotice = (id: number): void => {
    this.setUi({ notices: this.ui.notices.filter((notice) => notice.id !== id) });
  };

  /** Says `text` to screen readers, politely. */
  announce = (text: string): void => {
    if (text === "") return;
    this.setUi({ announcement: { id: this.nextMessage++, text } });
  };

  /** Shows a short hint, which is also announced. */
  hint = (text: string): void => {
    const message = { id: this.nextMessage++, text };
    this.setUi({ hint: message, announcement: message });
  };

  dismissHint = (id: number): void => {
    if (this.ui.hint?.id === id) this.setUi({ hint: null });
  };

  /** Runs a command, telling the user if it fails. Never rejects. */
  private async run<T>(source: string, action: () => Promise<T>): Promise<T | undefined> {
    try {
      return await action();
    } catch (error) {
      this.fail(source, error);
      return undefined;
    }
  }

  private fail(source: string, error: unknown): void {
    if (!isCommandError(error)) reportError(source, error);
    this.notify(describeCommandError(error));
  }

  // --- Reading the workspace ---------------------------------------------------

  private get current(): WorkspaceSnapshot | null {
    return this.workspace.workspace;
  }

  session(id: SessionId): Session | undefined {
    return this.current?.sessions.find((session) => session.id === id);
  }

  /** The session of the focused pane, if it shows one. */
  focusedSession(): Session | undefined {
    const workspace = this.current;
    if (!workspace) return undefined;
    const id = sessionOfPane(workspace.layout, workspace.layout.focused);
    return id === null ? undefined : this.session(id);
  }

  private focusTerminal(): void {
    const session = this.focusedSession();
    if (session) this.terminals.get(session.id)?.focus();
  }

  /** Gives the keyboard back to the terminal of the focused pane. */
  returnFocus = (): void => {
    this.focusTerminal();
  };

  // --- Start-up --------------------------------------------------------------

  /**
   * Subscribes to the workspace and makes sure there is something to look
   * at: a new shell in an empty workspace, or the session termx last had
   * on screen when no pane shows one. Restored sessions are dormant and stay
   * so: nothing is started on its own. Runs once.
   */
  bootstrap(): Promise<void> {
    this.bootstrapped ??= this.bootstrapOnce();
    return this.bootstrapped;
  }

  private async bootstrapOnce(): Promise<void> {
    void this.config.start();
    void this.updates.start();
    this.attention.start();
    this.notificationPermission.start(this.focus);
    this.claude.start(this.focus);
    this.sends.start();
    this.skills.start();
    void this.previewBackend.onPreviewOpenRequested(this.previewRequested);
    const workspace = await this.workspace.start();
    if (!workspace) {
      this.bootstrapped = null;
      return;
    }
    this.setUi({
      restored: workspace.sessions
        .filter((session) => session.state.status === "dormant")
        .map((session) => session.id),
    });
    // Sessions that run already: this page was reloaded. Each is attached
    // to again, so that none is held back or restarted: those on screen at
    // once, the others a few at a time (each repaint is up to 256 KiB and
    // a redraw of its program). In between they show as running, and one
    // shown before its turn is attached by its pane.
    const live = workspace.sessions.filter(
      (session) => isLive(session) && session.terminalId !== null,
    );
    const shown = visibleSessions(workspace.layout);
    for (const session of live) if (shown.has(session.id)) this.terminals.reattach(session);
    this.reattachLater(
      live.filter((session) => !shown.has(session.id)).map((session) => session.id),
    );
    if (workspace.sessions.length === 0) {
      await this.run("bootstrap", () => this.backend.createSession({ kind: "shell" }));
      return;
    }
    const restore = sessionToRestore(workspace);
    if (shown.size === 0 && restore) {
      await this.run("bootstrap", () =>
        // Put back, not used: the user did nothing yet.
        this.backend.showSession(workspace.layout.focused, restore.id, { restore: true }),
      );
    }
  }

  /** Attaches to running sessions off the screen, `REATTACH_BATCH` at a time. */
  private reattachLater(queue: SessionId[]): void {
    if (queue.length === 0) return;
    setTimeout(() => {
      for (const id of queue.slice(0, REATTACH_BATCH)) {
        const session = this.session(id);
        if (session && isLive(session)) this.terminals.reattach(session);
      }
      this.reattachLater(queue.slice(REATTACH_BATCH));
    }, REATTACH_INTERVAL_MS);
  }

  // --- Sessions --------------------------------------------------------------

  /**
   * Creates a session from the new-session dialog and shows it in the
   * focused pane. Rejects, for the dialog to say why.
   */
  async createSession(request: NewSession): Promise<Session> {
    const session = await this.backend.createSession({ ...request, show: true });
    this.setUi({ dialog: { kind: "none" } });
    return session;
  }

  /**
   * Another Claude Code session in the folder of the focused one, without
   * asking anything. With nothing focused, the new-session dialog opens.
   */
  createSibling = async (from?: SessionId): Promise<void> => {
    const source = from ?? this.focusedSession()?.id;
    if (source === undefined) {
      this.openNewSessionDialog();
      return;
    }
    // The Rust side shows it in the focused pane; the session it replaces
    // there keeps running, a click away in the sidebar.
    await this.run("create-sibling", () => this.backend.createSiblingSession(source));
  };

  /**
   * Puts a session in front of the user: the pane that shows it gets the
   * focus, or the focused pane shows it.
   */
  activate = async (id: SessionId): Promise<void> => {
    await this.bringToFront(id);
  };

  /** `activate`, saying whether the session is in front now. */
  private async bringToFront(id: SessionId): Promise<boolean> {
    const workspace = this.current;
    if (!workspace) return false;
    const pane = paneOfSession(workspace.layout, id);
    const done = async (action: () => Promise<void>) => {
      await action();
      return true;
    };
    let shown = true;
    if (pane === null) {
      shown =
        (await this.run("show-session", () =>
          done(() => this.backend.showSession(workspace.layout.focused, id)),
        )) ?? false;
    } else if (pane !== workspace.layout.focused) {
      shown =
        (await this.run("focus-pane", () => done(() => this.backend.focusPane(pane)))) ?? false;
    }
    if (shown) this.terminals.get(id)?.focus();
    return shown;
  }

  /** Shows a session in the focused pane, moving it if another pane has it. */
  showInFocusedPane = async (id: SessionId): Promise<void> => {
    const workspace = this.current;
    if (!workspace) return;
    await this.run("show-session", () => this.backend.showSession(workspace.layout.focused, id));
  };

  /** Shows a session in `pane`. */
  showInPane = async (pane: number, id: SessionId | null): Promise<void> => {
    await this.run("show-session", () => this.backend.showSession(pane, id));
  };

  rename = async (id: SessionId, name: string): Promise<void> => {
    this.setUi({ renaming: null });
    const trimmed = name.trim();
    // An empty name gives the automatic title back.
    await this.run("rename-session", () =>
      this.backend.renameSession(id, trimmed === "" ? null : trimmed),
    );
  };

  /**
   * Closes a session, after asking when something runs in it: its process
   * would be killed.
   */
  requestClose = async (id?: SessionId): Promise<void> => {
    const session = id === undefined ? this.focusedSession() : this.session(id);
    if (!session) return;
    if (isLive(session)) {
      this.setUi({ dialog: { kind: "confirmClose", session: session.id } });
      return;
    }
    await this.close(session.id);
  };

  /**
   * Closes a session: its process is killed. For a minute it can be
   * reopened (`reopenClosed`), which a toast offers.
   */
  close = async (id: SessionId): Promise<void> => {
    if (this.ui.dialog.kind === "confirmClose") this.setUi({ dialog: { kind: "none" } });
    const session = this.session(id);
    const closed = await this.run("close-session", async () => {
      await this.backend.closeSession(id);
      return true;
    });
    if (closed && session) {
      this.recentlyClosed = [
        ...this.recentlyClosed.filter((each) => each.id !== id),
        { id, background: session.kind === "background" },
      ].slice(-10);
      this.setUi({ closed: { id: this.nextMessage++, session: id, title: session.title } });
    }
  };

  /** Hides the undo toast `id`, if it is still the one shown. */
  dismissClosed = (id: number): void => {
    if (this.ui.closed?.id === id) this.setUi({ closed: null });
  };

  /**
   * Reopens a session closed less than a minute ago, `id` or the one closed
   * last, where it was. Claude Code and a shell start again at once:
   * Claude Code resumes its conversation, a shell starts in the same
   * folder, unless termx does not resume it (a conversation that is gone),
   * in which case its pane says why. A background command comes back
   * waiting for Enter, as after a restart: it is never run again without
   * the user asking.
   */
  reopenClosed = async (id?: SessionId): Promise<void> => {
    // The session closed last here is likely the one to come back: its
    // terminal, made when it is shown, resumes it at once.
    const likely =
      id === undefined
        ? this.recentlyClosed.at(-1)
        : this.recentlyClosed.find((each) => each.id === id);
    const expected = likely && !likely.background ? likely.id : (id ?? likely?.id);
    if (likely && !likely.background) this.terminals.expectResume(likely.id);
    const session = await this.run("reopen-session", () =>
      this.backend.reopenClosedSession(id ?? null),
    );
    const startNow = session ? session.kind !== "background" : false;
    if (expected !== undefined && (session?.id !== expected || !startNow)) {
      this.terminals.expectResume(expected, false);
    }
    if (session) {
      this.recentlyClosed = this.recentlyClosed.filter((each) => each.id !== session.id);
    }
    if (session === undefined) return;
    const toast = this.ui.closed;
    if (toast && (session === null || toast.session === session.id || toast.session === id)) {
      this.setUi({ closed: null });
    }
    if (session === null) {
      this.hint("No session was closed in the last minute.");
      return;
    }
    this.announce(`${session.title} reopened.`);
    const reopened = await this.whenKnown(session.id);
    if (!reopened) return;
    if (startNow) this.resume(reopened.id);
    this.terminals.get(reopened.id)?.focus();
  };

  /**
   * The session `id` once the delta that adds it has arrived, so that what
   * is made for it is not let go of by the window still drawing the
   * workspace without it. `undefined` if it does not come.
   */
  private whenKnown(id: SessionId, timeoutMs = 5_000): Promise<Session | undefined> {
    const known = this.session(id);
    if (known) return Promise.resolve(known);
    return new Promise((resolve) => {
      const stop = this.workspace.subscribe(() => {
        const session = this.session(id);
        if (!session) return;
        clearTimeout(timer);
        stop();
        resolve(session);
      });
      const timer = setTimeout(() => {
        stop();
        resolve(this.session(id));
      }, timeoutMs);
    });
  }

  stop = async (id: SessionId): Promise<void> => {
    await this.run("stop-session", () => this.backend.stopSession(id));
  };

  /**
   * Starts a session that does not run, carrying on where it was. One that
   * termx will not resume (see `Session.resumeBlock`) is left alone: its
   * pane offers what can be done instead.
   */
  resume = (id: SessionId): void => {
    const session = this.session(id);
    // One that runs is left alone: resuming it would restart it.
    if (session && !isLive(session) && !blocksResume(session)) this.terminals.resume(session);
  };

  /**
   * "Try resuming anyway": the reason the session is not resumed is
   * overruled once, and it is resumed. If it fails again, it says so again.
   */
  retryResume = async (id: SessionId): Promise<void> => {
    const overruled = await this.run("retry-resume", () => this.backend.retryResume(id));
    const session = this.session(id);
    if (overruled && session && !isLive(session)) this.terminals.resume(session);
  };

  /** Copies a text, such as the identifier of a conversation. */
  copyText = async (text: string): Promise<void> => {
    await this.run("copy-text", () => this.backend.writeClipboardText(text));
  };

  /**
   * Opens a shell in the folder of a session that termx will not start
   * again (an elevated command), for the user to run it themselves.
   */
  openShellIn = async (id: SessionId): Promise<void> => {
    const session = this.session(id);
    if (!session) return;
    await this.run("open-shell", () =>
      this.backend.createSession({ kind: "shell", cwd: session.cwd, show: true }),
    );
  };

  /**
   * Starts a session again from scratch, after asking when it runs: its
   * process, and whatever Claude Code is in the middle of, would be killed.
   */
  restart = (id: SessionId): void => {
    const session = this.session(id);
    if (!session) return;
    if (isLive(session)) {
      this.setUi({ dialog: { kind: "confirmRestart", session: id } });
      return;
    }
    this.terminals.restart(session);
  };

  /** Restarts a session the user confirmed restarting. */
  confirmRestart = (id: SessionId): void => {
    this.setUi({ dialog: { kind: "none" } });
    const session = this.session(id);
    if (session) this.terminals.restart(session);
  };

  /** The sessions restored from the last run that still wait to be resumed. */
  waitingRestored(): Session[] {
    const restored = new Set(this.ui.restored);
    return (this.current?.sessions ?? []).filter(
      (session) =>
        restored.has(session.id) && session.state.status === "dormant" && !blocksResume(session),
    );
  }

  /** Resumes every session restored from the last run that is still dormant. */
  resumeAll = (): void => {
    for (const session of this.waitingRestored()) this.terminals.resume(session);
    this.setUi({ restoreDismissed: true });
  };

  /** The next or previous session of the sidebar, shown in front. */
  cycle = async (step: 1 | -1): Promise<void> => {
    const workspace = this.current;
    if (!workspace) return;
    const { order } = buildSidebar(this.sidebarOrder.arrange(workspace));
    if (order.length === 0) return;
    const current = sessionOfPane(workspace.layout, workspace.layout.focused);
    const index = current === null ? -1 : order.indexOf(current);
    const next =
      index === -1
        ? step === 1
          ? order[0]
          : order.at(-1)
        : order[(index + step + order.length) % order.length];
    if (next !== undefined) await this.activate(next);
  };

  /** Back to the session focused before, skipping those closed since. */
  goBack = async (): Promise<void> => {
    await this.goThroughHistory(-1);
  };

  /** Forward to the session focused after, once gone back. */
  goForward = async (): Promise<void> => {
    await this.goThroughHistory(1);
  };

  private async goThroughHistory(step: 1 | -1): Promise<void> {
    const exists = (id: SessionId) => this.session(id) !== undefined;
    const found = step === -1 ? this.history.peekBack(exists) : this.history.peekForward(exists);
    if (found === null) {
      this.hint(step === -1 ? "No earlier session to go back to." : "No later session to go to.");
      return;
    }
    // The history moves only once the session is in front (when the
    // workspace says so, or the command returns): a failure leaves it
    // where it was.
    this.navigating = found;
    const shown = await this.bringToFront(found.id);
    if (this.navigating === found) {
      this.navigating = null;
      if (shown) this.history.moveTo(found.at);
    }
  }

  /** The `n`th session of the sidebar, counting from 1. */
  jumpTo = async (n: number): Promise<void> => {
    const workspace = this.current;
    if (!workspace) return;
    const id = buildSidebar(this.sidebarOrder.arrange(workspace)).order[n - 1];
    if (id !== undefined) await this.activate(id);
  };

  // --- Attention ---------------------------------------------------------------

  /**
   * The sessions that need the user, the one waiting longest first. While
   * the plugin of Claude Code does not report, only the waits the programs
   * reported themselves (`OSC 7501`).
   */
  waitingSessions(): Session[] {
    const workspace = this.current;
    if (!workspace) return [];
    return attentionQueue(workspace, this.claude.reporting);
  }

  /**
   * Shows the session that has waited longest for the user. From a session
   * that waits, goes on to the next one in that order: pressed again, the
   * shortcut goes through all of them.
   */
  jumpToWaiting = async (): Promise<void> => {
    const queue = this.waitingSessions();
    if (queue.length === 0) {
      this.hint("No session needs you right now.");
      return;
    }
    const current = this.focusedSession()?.id;
    const index = queue.findIndex((session) => session.id === current);
    const next = queue[(index + 1) % queue.length];
    if (next) await this.activate(next.id);
  };

  /** Shows the next session that needs the user, in the order of the sidebar. */
  nextWaiting = async (): Promise<void> => {
    const workspace = this.current;
    const waiting = new Set(this.waitingSessions().map((session) => session.id));
    if (!workspace || waiting.size === 0) {
      this.hint("No session needs you right now.");
      return;
    }
    const order = buildSidebar(this.sidebarOrder.arrange(workspace)).order;
    const current = this.focusedSession()?.id;
    const start = current === undefined ? -1 : order.indexOf(current);
    for (let step = 1; step <= order.length; step++) {
      const id = order[(start + step + order.length) % order.length];
      if (id !== undefined && waiting.has(id)) {
        await this.activate(id);
        return;
      }
    }
  };

  /**
   * The permission prompt `id` shows, when the window may answer it (see
   * `attention/permissionPrompt.ts`), or `null`.
   */
  permissionPrompt = (id: SessionId): ReadPrompt | null => {
    const session = this.session(id);
    return session ? readPrompt(session, this.permissions) : null;
  };

  /**
   * Answers the permission prompt of `id` with `choice`: only if the
   * prompt on screen is still `expected`, the one the user was shown.
   * Otherwise nothing is typed, the session is brought to the front and
   * the user is told why. Called from a click or Enter, never on its own.
   */
  answerPermission = async (
    id: SessionId,
    expected: PermissionPrompt,
    choice: PermissionChoice,
  ): Promise<AnswerResult> => {
    const session = this.session(id);
    const result: AnswerResult = session
      ? answerPrompt(session, expected, choice, this.permissions)
      : "unavailable";
    if (result === "sent") {
      const option = expected.options.find((each) => each.choice === choice);
      this.announce(`Answered “${option?.label ?? choice}” in ${session?.title ?? "the session"}.`);
      return result;
    }
    this.hint(
      result === "changed"
        ? "The prompt changed. Nothing was sent: answer it in the session."
        : "That session no longer waits for this permission. Nothing was sent.",
    );
    if (session) await this.activate(id);
    return result;
  };

  /**
   * Opens a session from the activity inbox: closes it, shows the session
   * and marks it seen, even when it is already in the focused pane (a
   * `done` or an `error` is then dimmed).
   */
  openFromActivity = async (id: SessionId): Promise<void> => {
    if (this.ui.dialog.kind === "activity") this.setUi({ dialog: { kind: "none" } });
    const workspace = this.current;
    if (!workspace || !this.session(id)) return;
    if (paneOfSession(workspace.layout, id) === workspace.layout.focused) {
      // Focusing the focused pane again is how the user says they saw it.
      await this.run("focus-pane", () => this.backend.focusPane(workspace.layout.focused));
    }
    await this.activate(id);
  };

  /** The user clicked a notification about `id`: show it, or say it is gone. */
  openFromNotification = (id: SessionId): void => {
    // The test notification: the window is in front, nothing to show.
    if (id === NO_SESSION) return;
    if (this.session(id)) void this.activate(id);
    else this.hint("That session was closed.");
  };

  // --- Links and the preview ---------------------------------------------------

  /** A path of a terminal was clicked: preview it, or open it in the editor. */
  openPath = (sessionId: SessionId, target: ResolvedPath, action: LinkAction): void => {
    this.hover.dismiss();
    if (action === "external") void this.preview.openExternally(target, sessionId);
    else this.preview.open(sessionId, target);
  };

  /**
   * A program in a session asked to show a file (`termx open`, the MCP
   * tool `open_preview`), which the preview backend resolved for that
   * session. Shown in the pane at its line, as a click on its link would;
   * a file outside the folders of the session is not: such a file opens
   * only on a click of the user, never because a program asked.
   */
  private previewRequested = (request: PreviewOpenRequested): void => {
    if (request.outside) {
      this.hint(
        `A program asked to show ${request.displayPath}, outside the project: termx shows such a file only when you click it.`,
      );
      return;
    }
    this.preview.open(request.sessionId, {
      path: request.path,
      displayPath: request.displayPath,
      kind: request.kind,
      outside: false,
      line: request.line,
      column: request.column,
      token: request.token,
    });
  };

  /** Clears the screen and the scrollback of the terminal of the focused pane. */
  clearScrollback = (): void => {
    const session = this.focusedSession();
    if (session) this.terminals.get(session.id)?.clearScrollback();
  };

  /** Shows or hides the preview pane. */
  togglePreview = (): void => {
    this.preview.toggle();
  };

  /** Shows what changed in the repository of a session, the focused one by default. */
  openChanges = (id?: SessionId): void => {
    const session = id === undefined ? this.focusedSession() : this.session(id);
    if (!session) {
      this.hint("Show a session in a pane to see what changed in its repository.");
      return;
    }
    this.preview.openChanges(session.id);
  };

  /** Previews the file path printed last in the focused session. */
  previewLastPath = async (): Promise<void> => {
    const session = this.focusedSession();
    const controller = session ? this.terminals.get(session.id) : undefined;
    if (!session || !controller) {
      this.hint("Show a session in a pane to preview the files it printed.");
      return;
    }
    const target = await controller.lastPrintedPath();
    if (target) this.preview.open(session.id, target);
    else this.hint("No file path was printed in this session.");
  };

  // --- The Claude Code integration ---------------------------------------------

  /** Opens the dialog that explains the integration and installs it. */
  openClaudeSetup = (): void => {
    this.claude.clearError();
    void this.claude.loadPreview();
    this.setUi({ dialog: { kind: "claudeSetup" } });
  };

  /** Installs (or updates, or repairs) the plugin, from the setup dialog. */
  installClaude = async (): Promise<void> => {
    const installed = await this.claude.install();
    if (!installed) return;
    if (this.ui.dialog.kind === "claudeSetup") this.closeDialog();
    this.hint("Claude Code integration installed: sessions now show what their agent does.");
    // The user just said yes to being called back: the moment the system
    // asks whether termx may show notifications.
    void this.notificationPermission.request();
  };

  /** Not now: closes the setup dialog, and termx stops asking. */
  declineClaude = async (): Promise<void> => {
    if (this.ui.dialog.kind === "claudeSetup") this.closeDialog();
    await this.claude.decline();
  };

  openClaudeRemove = (): void => {
    this.claude.clearError();
    this.setUi({ dialog: { kind: "claudeRemove" } });
  };

  removeClaude = async (): Promise<void> => {
    const removed = await this.claude.uninstall();
    if (!removed) return;
    if (this.ui.dialog.kind === "claudeRemove") this.closeDialog();
    this.hint("Claude Code integration removed.");
  };

  /** Moves a session up or down among the sessions of its group, as shown. */
  moveSession = async (id: SessionId, step: 1 | -1): Promise<void> => {
    const workspace = this.current;
    if (!workspace) return;
    const model = buildSidebar(this.sidebarOrder.arrange(workspace));
    const siblings =
      model.background.find((session) => session.id === id) !== undefined
        ? model.background.map((session) => session.id)
        : (model.groups
            .find((group) => group.sessions.some((session) => session.id === id))
            ?.sessions.map((session) => session.id) ?? []);
    const index = siblings.indexOf(id);
    if (index === -1) return;
    await this.placeSession(id, siblings, index + step);
  };

  /**
   * Puts `id` at `index` among `siblings`, the sessions of its group as the
   * sidebar shows them. Sorted by recent use, the sidebar first goes back to
   * the order of the user, keeping the order it shows.
   */
  placeSession = async (id: SessionId, siblings: readonly SessionId[], index: number) => {
    if (index < 0 || index >= siblings.length) return;
    const before = beforeFor(siblings, id, index);
    if (before === undefined) return;
    if (!(await this.keepShownOrder())) return;
    await this.run("reorder-session", () => this.backend.reorderSession(id, before));
  };

  /** Moves a project group up or down, as shown. */
  moveProject = async (key: string, step: 1 | -1): Promise<void> => {
    const workspace = this.current;
    if (!workspace) return;
    const keys = buildSidebar(this.sidebarOrder.arrange(workspace)).groups.map(
      (group) => group.project.key,
    );
    const index = keys.indexOf(key);
    if (index === -1) return;
    await this.placeProject(key, keys, index + step);
  };

  placeProject = async (key: string, keys: readonly string[], index: number) => {
    if (index < 0 || index >= keys.length) return;
    const before = beforeFor(keys, key, index);
    if (before === undefined) return;
    if (!(await this.keepShownOrder())) return;
    await this.run("reorder-project", () => this.backend.reorderProject(key, before));
  };

  // --- Sorting -----------------------------------------------------------------

  /** Sorts the sidebar as the user gave it, or by recent use (`sidebar.sort`). */
  setSidebarSort = async (mode: SidebarSort): Promise<void> => {
    if (this.ui.sortSwitched) this.setUi({ sortSwitched: null });
    if (this.sidebarOrder.getMode() === mode) return;
    await this.run("sidebar-sort", () =>
      this.config.set([{ op: "set", key: "sidebar.sort", value: mode }]),
    );
  };

  /** From one sort to the other, saying which it is now. */
  toggleSidebarSort = async (): Promise<void> => {
    const next = this.sidebarOrder.getMode() === "recent" ? "manual" : "recent";
    await this.setSidebarSort(next);
    if (this.sidebarOrder.getMode() !== next) return;
    this.hint(next === "recent" ? "Sorted by recent use" : "Sorted manually");
  };

  /**
   * Before a session or a project is moved by hand while the sidebar sorts
   * by recent use: the order shown becomes the order of the user, and the
   * sidebar sorts manually from then on, as a toast says, with Undo. Says
   * whether the move can go on.
   */
  private async keepShownOrder(): Promise<boolean> {
    if (this.sidebarOrder.getMode() !== "recent") return true;
    const workspace = this.current;
    if (!workspace) return false;
    const shown = buildSidebar(this.sidebarOrder.arrange(workspace));
    const projects = shown.groups.map((group) => group.project.key);
    const previous = {
      sessions: workspace.sessions.map((session) => session.id),
      projects: workspace.projects.map((project) => project.key),
    };
    const kept = await this.run("keep-order", async () => {
      await this.backend.setSessionOrder(shown.order, projects);
      return true;
    });
    if (!kept) return false;
    // Manual from the moment the workspace has the order shown: the rows do
    // not move in between.
    await this.whenOrdered(shown.order, projects);
    const change = await this.run("sidebar-sort", () =>
      this.config.set([{ op: "set", key: "sidebar.sort", value: "manual" }]),
    );
    if (!change?.applied) {
      // Still sorted by recent use: the order of the user is put back, and
      // nothing moves.
      await this.run("keep-order", () =>
        this.backend.setSessionOrder(previous.sessions, previous.projects),
      );
      if (change) {
        const why = change.problems.map((problem) => problem.message).join(" ");
        this.notify(`The sort could not switch to Manual. ${why}`.trim());
      }
      return false;
    }
    this.setUi({ sortSwitched: { id: this.nextMessage++, previous } });
    return true;
  }

  /** Undoes the switch to manual the toast offers: sorted by recent use, the order before kept. */
  undoSortSwitch = async (): Promise<void> => {
    const toast = this.ui.sortSwitched;
    if (!toast) return;
    this.setUi({ sortSwitched: null });
    await this.run("sidebar-sort", () =>
      this.config.set([{ op: "set", key: "sidebar.sort", value: "recent" }]),
    );
    // Hidden while sorted by recent use; shown again with "manual".
    await this.run("keep-order", () =>
      this.backend.setSessionOrder(toast.previous.sessions, toast.previous.projects),
    );
  };

  /** Hides the toast of the switch to manual `id`, if it is still the one shown. */
  dismissSortSwitched = (id: number): void => {
    if (this.ui.sortSwitched?.id === id) this.setUi({ sortSwitched: null });
  };

  /** Resolves once the workspace is in this order, or after `ORDER_WAIT_MS`. */
  private whenOrdered(sessions: readonly SessionId[], projects: readonly string[]): Promise<void> {
    const ordered = () => {
      const workspace = this.current;
      if (!workspace) return true;
      const model = buildSidebar(workspace);
      return (
        model.order.join("\u0000") === sessions.join("\u0000") &&
        model.groups.map((group) => group.project.key).join("\u0000") === projects.join("\u0000")
      );
    };
    if (ordered()) return Promise.resolve();
    return new Promise((resolve) => {
      const stop = this.workspace.subscribe(() => {
        if (!ordered()) return;
        clearTimeout(timer);
        stop();
        resolve();
      });
      const timer = setTimeout(() => {
        stop();
        resolve();
      }, ORDER_WAIT_MS);
    });
  }

  // --- Folders ---------------------------------------------------------------

  /** Shows the folder picker. Rejects, for the dialog to say why. */
  pickFolder(): Promise<string | null> {
    return this.backend.pickFolder();
  }

  forgetFolder = async (folder: string): Promise<void> => {
    await this.run("forget-folder", () => this.backend.forgetRecentFolder(folder));
  };

  // --- Panes -----------------------------------------------------------------

  /** Splits the focused pane; the new, empty pane takes the focus. */
  split = async (direction: SplitDirection): Promise<void> => {
    const workspace = this.current;
    if (!workspace) return;
    await this.run("split-pane", () => this.backend.splitPane(workspace.layout.focused, direction));
  };

  /** Splits `pane` and shows `session` in the new half. */
  splitWith = async (
    pane: number,
    direction: SplitDirection,
    placement: SplitPlacement,
    session: SessionId,
  ): Promise<void> => {
    await this.run("split-pane", () =>
      this.backend.splitPane(pane, direction, { placement, session }),
    );
  };

  /**
   * Closes a pane; its session keeps running. Nothing happens to the only
   * pane: Cmd+W, pressed out of habit, must not empty the window.
   */
  closePane = async (pane?: number): Promise<void> => {
    const workspace = this.current;
    if (!workspace || workspace.layout.root.type === "pane") return;
    const target = pane ?? workspace.layout.focused;
    await this.run("close-pane", () => this.backend.closePane(target));
  };

  focusPane = async (pane: number): Promise<void> => {
    const workspace = this.current;
    if (!workspace || workspace.layout.focused === pane) return;
    await this.run("focus-pane", () => this.backend.focusPane(pane));
  };

  /** Gives the focus to the pane next to the focused one. */
  focusDirection = async (direction: Direction): Promise<void> => {
    const workspace = this.current;
    if (!workspace) return;
    const next = neighbourPane(workspace.layout.root, workspace.layout.focused, direction);
    if (next !== null) await this.focusPane(next);
  };

  resizeSplit = async (split: number, ratio: number): Promise<void> => {
    await this.run("resize-split", () => this.backend.resizeSplit(split, ratio));
  };

  /** The window is closing, or termx quitting, while sessions run: ask. */
  requestQuit = (running: number): void => {
    const asked = this.ui.dialog.kind === "confirmQuit" ? this.ui.dialog.asked + 1 : 1;
    this.setUi({ dialog: { kind: "confirmQuit", running, asked } });
    // From now on a repeat shows the question again instead of quitting.
    void this.run("quit-shown", () => this.backend.quitShown());
  };

  /** The user confirmed quitting. */
  quit = async (): Promise<void> => {
    this.setUi({ dialog: { kind: "none" } });
    await this.run("quit", () => this.backend.quitApp());
  };

  /** Reads the Git branches again, for when the window gets the focus back. */
  refreshGit = (): void => {
    void this.run("refresh-git", () => this.backend.refreshGit());
  };
}

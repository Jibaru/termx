import { FitAddon } from "@xterm/addon-fit";
import { UnicodeGraphemesAddon } from "@xterm/addon-unicode-graphemes";
import { WebLinksAddon } from "@xterm/addon-web-links";
import { WebglAddon } from "@xterm/addon-webgl";
import { type ITerminalOptions, Terminal } from "@xterm/xterm";

import {
  FileLinkProvider,
  type LinkHost,
  linkActionOf,
  linkModifier,
  LinkTooltip,
} from "../links/fileLinkProvider";
import { OutputRate } from "../links/outputRate";
import { parseFileUri } from "../links/pathDetection";
import { reportError } from "../lib/errorReporting";
import {
  ackSession,
  attachSession,
  describeError,
  isCommandError,
  type LaunchMode,
  logFrontendEvent,
  openExternalUrl,
  type ResolvedPath,
  readClipboardText,
  reportSessionCwd,
  reportSessionTitle,
  resizeSession,
  type SessionExit,
  type SessionHandlers,
  type SessionId,
  type StartedSession,
  startSession,
  type StartSessionOptions,
  writeClipboardText,
  writeSession,
} from "../lib/ipc";
import { detectPlatform, type Platform } from "../lib/platform";
import { DEFAULT_TERMINAL_CONFIG, type TerminalConfig } from "./config";
import { isComposing, mapKey, OptionKeys, sanitizePaste } from "./keymap";
import { loseContexts, type WebglBudget, webglBudget, type WebglHolder } from "./webglBudget";
import { clipboardTextFromOsc52 } from "./osc52";

/**
 * One terminal: an xterm.js instance, the session it shows, and everything
 * that connects the two.
 *
 * The session is one of the workspace (`Session` in `lib/ipc.ts`) and
 * outlives the controller: the controller starts it in a terminal, shows
 * its output and sends it input, but never closes it. Closing a session is
 * `closeSession`; `dispose` only lets go of the screen.
 *
 * ```text
 * session channel --bytes--> terminal.write(bytes, done) --done--> ackSession
 * keys, paste     --text---> input queue ----------------------> writeSession
 * pane resized    --------> debounced fit --> terminal.resize --> resizeSession
 * ```
 *
 * The controller lives outside React. A component only gives it an element
 * to draw in (`attach`) and takes it away again (`detach`); the terminal and
 * its session survive in between, which is what lets several terminals exist
 * while only the active one is on screen.
 */

/** How long the size of the pane must be stable before the terminal is refitted. */
export const RESIZE_DEBOUNCE_MS = 50;

/**
 * Smallest pane the terminal is fitted to, in CSS pixels. A pane that is
 * hidden or still being laid out measures nothing, or a few pixels: fitting
 * then would resize the session to a couple of columns and make every
 * program in it redraw for nothing.
 */
export const MIN_FIT_WIDTH_PX = 48;
export const MIN_FIT_HEIGHT_PX = 24;

/**
 * How often WebGL is started again after its context was lost: at once
 * with `webgl`, the next time the terminal is shown with `auto`.
 */
export const MAX_WEBGL_RESTARTS = 3;

/**
 * How often, at most, the title of the terminal is reported. Claude Code
 * animates a mark in its title several times per second for as long as it
 * works; the sidebar needs the latest title now and then, not every frame.
 */
export const TITLE_REPORT_INTERVAL_MS = 250;

/**
 * Used until the session says how to batch acknowledgements. Must not be
 * larger than the low-water mark of the flow control in termx-core.
 */
const DEFAULT_ACK_BATCH_BYTES = 8 * 1024;

/**
 * Sent to the terminal before the notice that the process ended, to undo
 * what a program that died without cleaning up may have left behind: the
 * alternate screen, mouse reporting, bracketed paste, a synchronized update
 * in progress, application cursor keys, a hidden cursor, colours.
 *
 * The alternate screen is left with mode 1047, not the usual 1049: 1049 also
 * restores the saved cursor position, which would move the notice to
 * wherever the cursor was saved last when no alternate screen was in use.
 */
const RESTORE_TERMINAL =
  "\x1b[?1047l\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1006l\x1b[?2004l\x1b[?2026l\x1b[?1l\x1b>\x1b[?25h\x1b[0m";

/** The state of the session behind a terminal. */
export type TerminalStatus =
  /** No session was started yet: the terminal was never shown. */
  | { kind: "idle" }
  /**
   * The session was restored from the previous run and nothing runs. It
   * waits for the user: Enter resumes it.
   */
  | { kind: "dormant" }
  | { kind: "starting" }
  | { kind: "running"; terminal: number }
  /** The process ended. Enter starts a new one. */
  | { kind: "exited"; exit: SessionExit }
  /** The session could not be started. Enter tries again. */
  | { kind: "failed"; message: string };

/** See `TerminalControllerOptions.autoStart`. */
export type AutoStart = LaunchMode | "dormant" | "reattach" | { exited: SessionExit } | false;

/** What a controller needs from the outside. Tests replace it. */
export interface TerminalBackend {
  startSession: (
    id: SessionId,
    options: StartSessionOptions,
    handlers: SessionHandlers,
  ) => Promise<StartedSession>;
  attachSession: (
    id: SessionId,
    size: { cols: number; rows: number },
    handlers: SessionHandlers,
  ) => Promise<StartedSession>;
  writeSession: (terminal: number, data: string, binary?: boolean) => Promise<void>;
  resizeSession: (terminal: number, cols: number, rows: number) => Promise<void>;
  ackSession: (terminal: number, bytes: number) => Promise<void>;
  reportSessionTitle: (id: SessionId, title: string) => Promise<void>;
  reportSessionCwd: (id: SessionId, cwd: string) => Promise<void>;
  openExternalUrl: (url: string) => Promise<void>;
  readClipboardText: () => Promise<string>;
  writeClipboardText: (text: string) => Promise<void>;
}

const TAURI_BACKEND: TerminalBackend = {
  startSession,
  attachSession,
  writeSession,
  resizeSession,
  ackSession,
  reportSessionTitle,
  reportSessionCwd,
  openExternalUrl,
  readClipboardText,
  writeClipboardText,
};

export interface TerminalControllerOptions {
  /** The session of the workspace this terminal shows. */
  sessionId: SessionId;
  /**
   * How the session is started when the terminal is first shown: from
   * scratch by default, `resume` to carry on, `dormant` for a session
   * restored from the previous run (a notice says so, and Enter resumes
   * it: nothing starts on its own), `reattach` for a session that already
   * runs in a terminal this page did not start (the page was reloaded):
   * it is attached to, never restarted; `{ exited }` for a session whose
   * process ended before this terminal existed (Enter starts it again), or
   * `false` to wait for `start` to be called.
   */
  autoStart?: AutoStart;
  config?: TerminalConfig;
  platform?: Platform;
  backend?: TerminalBackend;
  /**
   * The size of the terminal until it is first fitted to a pane: what a
   * session started before it is shown (`startDetached`) is told. 80 by 24
   * when omitted.
   */
  size?: { cols: number; rows: number };
  /** The WebGL contexts the terminals share. The one of the window by default. */
  webglBudget?: WebglBudget;
  /**
   * What file paths printed in the terminal open: without it, only web
   * links are links.
   */
  links?: LinkHost;
  /**
   * Where fonts are loaded: `document.fonts` by default. A font that
   * arrives after the terminal opened (a subset loaded for the first
   * character that needs it) makes the terminal measure itself again.
   */
  fonts?: Pick<FontFaceSet, "addEventListener" | "removeEventListener"> | null;
}

interface PendingInput {
  data: string;
  binary: boolean;
}

/** The message shown in the terminal when its process has ended. */
export function exitNotice(exit: SessionExit): string {
  let what: string;
  if (exit.failure) {
    // termx knows what went wrong, and says it in words for the user.
    return notice(`${exit.failure.message} Press Enter to try again.`);
  }
  if (exit.signal !== null) {
    what = `The process was terminated (${exit.signal}).`;
  } else if (exit.code !== null) {
    what = `The process exited with code ${String(exit.code)}.`;
  } else {
    what = "The process exited.";
  }
  return notice(`${what} Press Enter to restart.`);
}

/** The message shown in the terminal of a session restored from the last run. */
export function dormantNotice(): string {
  return notice("This session was restored and is not running. Press Enter to start it.");
}

/** The message shown in the terminal of a session that stopped running meanwhile. */
export function notRunningNotice(): string {
  return notice("This session is not running. Press Enter to start it.");
}

/** The message shown in the terminal when its session could not be started. */
export function failureNotice(message: string): string {
  return notice(`Could not start the shell: ${message}. Press Enter to try again.`);
}

/**
 * The message shown in the terminal when termx refuses to start its session
 * again (a resume that failed, a conversation that is gone, an elevated
 * command). Enter does not help: the pane offers what can be done instead.
 */
export function blockedNotice(message: string): string {
  return notice(message);
}

/** A line of termx's own, set apart from the output of programs. */
function notice(text: string): string {
  return `${RESTORE_TERMINAL}\r\n\x1b[7m termx \x1b[0m ${text}\r\n`;
}

function xtermOptions(config: TerminalConfig): ITerminalOptions {
  return {
    // Needed for the Unicode provider and the parser hooks.
    allowProposedApi: true,
    allowTransparency: false,
    cursorBlink: config.cursorBlink,
    cursorStyle: config.cursorStyle,
    cursorInactiveStyle: "outline",
    fontFamily: config.fontFamily,
    fontSize: config.fontSize,
    lineHeight: config.lineHeight,
    letterSpacing: config.letterSpacing,
    // On macOS this is switched per key: see `syncOptionKey`.
    macOptionIsMeta: config.optionAsMeta === "both",
    macOptionClickForcesSelection: true,
    minimumContrastRatio: config.minimumContrastRatio,
    scrollback: config.scrollback,
    theme: { ...config.theme },
  };
}

export class TerminalController implements WebglHolder {
  readonly terminal: Terminal;

  private config: TerminalConfig;
  private readonly platform: Platform;
  private readonly backend: TerminalBackend;
  /** The session of the workspace this terminal shows. */
  readonly sessionId: SessionId;
  private readonly autoStart: AutoStart;

  private readonly fitAddon = new FitAddon();
  private webglAddon: WebglAddon | null = null;
  private readonly fonts: Pick<FontFaceSet, "addEventListener" | "removeEventListener"> | null;
  /** The canvases of `webglAddon`, whose contexts are lost explicitly. */
  private webglCanvases: HTMLCanvasElement[] = [];
  private readonly webglBudget: WebglBudget;
  /** WebGL cannot be used, or was lost too often to be tried again. */
  private webglGivenUp = false;
  /** How often WebGL was started again after losing its context. */
  private webglRestarts = 0;
  private readonly optionKeys = new OptionKeys();

  private status: TerminalStatus = { kind: "idle" };
  private readonly listeners = new Set<() => void>();

  /**
   * Counts the sessions this terminal has had. What a previous session
   * still delivers, or a start that resolves after the terminal moved on,
   * is recognised by its number and ignored.
   */
  private generation = 0;
  /** The terminal the session runs in, while it does. */
  private terminalId: number | null = null;
  private ackBatchBytes = DEFAULT_ACK_BATCH_BYTES;
  /** Bytes processed by xterm.js and not acknowledged yet. */
  private unacknowledged = 0;
  /** The size the session was last told. */
  private sessionSize: { cols: number; rows: number } | null = null;

  private readonly pendingInput: PendingInput[] = [];
  /** When output of the program last reached the screen, in milliseconds since 1970. */
  private lastOutputAt: number | null = null;
  private writing = false;

  private container: HTMLElement | null = null;
  private opened = false;
  private disposed = false;
  private resizeObserver: ResizeObserver | null = null;
  private resizeTimer: ReturnType<typeof setTimeout> | null = null;
  /** How the session was last started, to try again the same way. */
  private lastMode: LaunchMode = "fresh";
  private titleTimer: ReturnType<typeof setTimeout> | null = null;
  private pendingTitle: string | null = null;

  /** How fast output arrives, to leave links alone during a flood. */
  private readonly outputRate = new OutputRate();
  private readonly linkTooltip = new LinkTooltip();
  private readonly links: LinkHost | null;
  /** The file paths of the terminal, when there is somewhere to open them. */
  readonly fileLinks: FileLinkProvider | null = null;

  constructor(options: TerminalControllerOptions) {
    this.config = options.config ?? DEFAULT_TERMINAL_CONFIG;
    this.platform = options.platform ?? detectPlatform();
    this.backend = options.backend ?? TAURI_BACKEND;
    this.sessionId = options.sessionId;
    this.autoStart = options.autoStart ?? "fresh";
    this.webglBudget = options.webglBudget ?? webglBudget;
    this.links = options.links ?? null;
    this.fonts =
      options.fonts === undefined
        ? typeof document === "undefined"
          ? null
          : ((document as Partial<Document>).fonts ?? null)
        : options.fonts;
    this.fonts?.addEventListener("loadingdone", this.handleFontsLoaded);

    this.terminal = new Terminal({
      ...xtermOptions(this.config),
      ...(options.size ? { cols: options.size.cols, rows: options.size.rows } : {}),
      // OSC 8 hyperlinks. The default handler asks for confirmation in a
      // dialog and opens a browser window, neither of which exists here.
      // `file://` ones open in the preview, like the paths of the text;
      // `activate` refuses every other scheme but http and https.
      linkHandler: {
        allowNonHttpProtocols: true,
        activate: (event, uri) => {
          if (/^file:/i.test(uri)) this.openFileUri(event, uri);
          else this.openLink(event, uri);
        },
        hover: (event, uri) => {
          this.showLinkTooltip(event, uri);
        },
        leave: () => {
          this.linkTooltip.hide();
        },
      },
    });

    // The Unicode version decides how wide each character is, and xterm.js
    // stores that width in the cells as it writes them: it has to be
    // settled before the first byte of output.
    this.terminal.loadAddon(new UnicodeGraphemesAddon());
    this.terminal.unicode.activeVersion = this.config.unicodeVersion;

    this.terminal.loadAddon(this.fitAddon);
    this.terminal.loadAddon(
      new WebLinksAddon(
        (event, uri) => {
          this.openLink(event, uri);
        },
        {
          hover: (event, uri) => {
            this.showLinkTooltip(event, uri);
          },
          leave: () => {
            this.linkTooltip.hide();
          },
        },
      ),
    );
    if (this.links) {
      this.fileLinks = new FileLinkProvider(
        this.terminal,
        this.sessionId,
        this.links,
        this.platform,
        this.outputRate,
        this.linkTooltip,
      );
      this.terminal.registerLinkProvider(this.fileLinks);
      // Rows that scroll into view are checked ahead too, once things settle.
      this.terminal.onScroll(() => {
        this.fileLinks?.noteOutput();
        // What the card showed has moved from under the pointer.
        this.links?.hover?.dismiss(this.sessionId);
      });
    }

    this.terminal.attachCustomKeyEventHandler((event) => this.handleKey(event));
    this.terminal.onData((data) => {
      this.links?.hover?.dismiss(this.sessionId);
      this.handleInput(data, false);
    });
    this.terminal.onBinary((data) => {
      this.handleInput(data, true);
    });
    this.terminal.onResize(() => {
      this.syncSessionSize();
    });
    this.terminal.parser.registerOscHandler(52, (payload) => {
      this.handleClipboardRequest(payload);
      return true;
    });
    // OSC 0 and 2: the title of the session, unless the user named it.
    this.terminal.onSelectionChange(() => {
      if (this.config.copyOnSelect) this.copySelection();
    });
    this.terminal.onTitleChange((title) => {
      this.scheduleTitleReport(title);
    });
    // OSC 7: the folder the program is in, which the project and the
    // branch shown for the session follow.
    this.terminal.parser.registerOscHandler(7, (payload) => {
      if (!this.disposed) {
        void this.backend.reportSessionCwd(this.sessionId, payload).catch(ignore);
      }
      return true;
    });
  }

  /**
   * Applies a change of the configuration to the terminal as it runs: its
   * scrollback, its session and its WebGL context stay. A change of the
   * font fits the terminal to its pane again; a change of the renderer
   * starts or releases WebGL.
   */
  setConfig(config: TerminalConfig): void {
    const previous = this.config;
    this.config = config;
    if (this.disposed) return;
    const options = this.terminal.options;
    const next = xtermOptions(config);
    for (const key of [
      "cursorBlink",
      "cursorStyle",
      "fontFamily",
      "fontSize",
      "lineHeight",
      "letterSpacing",
      "macOptionIsMeta",
      "minimumContrastRatio",
      "scrollback",
    ] as const) {
      if (options[key] !== next[key]) (options as Record<string, unknown>)[key] = next[key];
    }
    if (JSON.stringify(previous.theme) !== JSON.stringify(config.theme)) {
      options.theme = { ...config.theme };
    }
    if (previous.renderer !== config.renderer) {
      if (config.renderer === "dom") {
        this.releaseWebgl();
      } else if (!this.webglAddon && this.container) {
        // A renderer chosen anew gets its chances again.
        this.webglGivenUp = false;
        this.webglRestarts = 0;
        this.enableWebgl();
      }
    }
    const font =
      previous.fontFamily !== config.fontFamily ||
      previous.fontSize !== config.fontSize ||
      previous.lineHeight !== config.lineHeight ||
      previous.letterSpacing !== config.letterSpacing;
    if (font) this.fit();
  }

  /** The configuration the terminal uses now. */
  getConfig = (): TerminalConfig => this.config;

  /** The state of the session behind this terminal. */
  getStatus = (): TerminalStatus => this.status;

  /** Calls `listener` whenever the status changes. Returns how to stop. */
  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  /**
   * Shows the terminal in `container`, and starts its session if it has
   * none yet. The session is started here rather than earlier so that it is
   * created at the size of the pane: a shell started at 80 columns and
   * resized at once would draw its first prompt twice.
   *
   * The terminal takes the keyboard unless `focus` is `false`: of several
   * panes shown at once, only the focused one should.
   */
  attach(container: HTMLElement, { focus = true }: { focus?: boolean } = {}): void {
    if (this.disposed) return;
    this.detach();
    this.container = container;

    if (this.opened) {
      // xterm.js can only be opened once; afterwards its element is moved.
      if (this.terminal.element) container.appendChild(this.terminal.element);
      // A terminal that lost its context while off the screen gets one again.
      if (this.webglAddon) this.webglBudget.shown(this);
      else this.enableWebgl();
    } else {
      this.terminal.open(container);
      this.opened = true;
      this.enableWebgl();
    }

    this.fit();
    this.resizeObserver = new ResizeObserver(() => {
      this.scheduleFit();
    });
    this.resizeObserver.observe(container);
    // In the capture phase, before xterm.js sees the event: see `handlePaste`.
    container.addEventListener("paste", this.handlePaste, true);
    window.addEventListener("blur", this.handleWindowBlur);
    if (focus) this.terminal.focus();

    if (this.status.kind !== "idle") return;
    if (this.autoStart === "dormant") {
      // A session restored from the last run waits for the user: a
      // background command or an agent is never started behind their back.
      this.setStatus({ kind: "dormant" });
      this.terminal.write(dormantNotice());
    } else if (this.autoStart === "reattach") {
      this.reattach();
    } else if (typeof this.autoStart === "object") {
      this.setStatus({ kind: "exited", exit: this.autoStart.exited });
      this.terminal.write(exitNotice(this.autoStart.exited));
    } else if (this.autoStart !== false) {
      this.start(this.autoStart);
    }
  }

  /**
   * Takes the terminal off the screen. Its session keeps running, and its
   * output keeps being parsed and acknowledged, so that its scrollback is
   * complete when it is shown again and its program is never held back.
   *
   * It keeps its WebGL context, so that showing it again is instant, until
   * a terminal on screen needs the context (see `webglBudget.ts`).
   */
  detach(): void {
    if (this.webglAddon) this.webglBudget.hidden(this);
    this.resizeObserver?.disconnect();
    this.resizeObserver = null;
    if (this.resizeTimer !== null) {
      clearTimeout(this.resizeTimer);
      this.resizeTimer = null;
    }
    const element = this.terminal.element;
    if (this.container && element?.parentElement === this.container) {
      this.container.removeChild(element);
    }
    this.container?.removeEventListener("paste", this.handlePaste, true);
    window.removeEventListener("blur", this.handleWindowBlur);
    this.container = null;
  }

  /**
   * Clears the screen and the scrollback, as Cmd+K does in Terminal.app
   * and iTerm2: the line of the cursor (the prompt) stays, at the top.
   * Nothing is sent to the program.
   */
  clearScrollback(): void {
    this.terminal.clear();
  }

  /** Gives the keyboard to the terminal. */
  focus(): void {
    this.terminal.focus();
  }

  /**
   * The rows on screen now, top to bottom, as text without trailing
   * spaces: what the user would read in the pane. Never the scrollback.
   */
  screenLines(): string[] {
    const buffer = this.terminal.buffer.active;
    const lines: string[] = [];
    for (let row = 0; row < this.terminal.rows; row++) {
      lines.push(buffer.getLine(buffer.baseY + row)?.translateToString(true) ?? "");
    }
    return lines;
  }

  /**
   * When output of the program last reached the screen (milliseconds since
   * 1970), or `null` before any did: how long the screen has been still.
   */
  outputAt(): number | null {
    return this.lastOutputAt;
  }

  /**
   * Types `keys` into the running program, as if the user pressed them,
   * behind whatever they typed before. Nothing is sent, and `false` is
   * returned, unless a process runs: unlike a key pressed in the pane,
   * this never starts or resumes a session.
   */
  typeKeys(keys: string): boolean {
    if (this.disposed || this.status.kind !== "running" || this.terminalId === null) return false;
    this.pendingInput.push({ data: keys, binary: false });
    this.flushInput();
    return true;
  }

  /**
   * Releases the terminal. It cannot be used again.
   *
   * The session is not closed: it belongs to the workspace. Whoever wants
   * it gone calls `closeSession`, before or after.
   */
  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.generation += 1;
    this.detach();
    this.releaseWebgl();
    this.fonts?.removeEventListener("loadingdone", this.handleFontsLoaded);
    if (this.titleTimer !== null) clearTimeout(this.titleTimer);
    this.titleTimer = null;
    this.terminalId = null;
    this.listeners.clear();
    this.fileLinks?.dispose();
    this.linkTooltip.hide();
    this.terminal.dispose();
  }

  // --- Session -------------------------------------------------------------

  /**
   * Starts the session in a new terminal of the size of the pane: from
   * scratch, or resuming where it was. A session that is running is
   * restarted. Does nothing before the terminal was first shown.
   */
  start(mode: LaunchMode = "fresh"): void {
    if (this.disposed || !this.opened) return;
    this.launch(mode);
  }

  /**
   * Starts the session before its terminal is shown, at the size the
   * terminal has (see `TerminalControllerOptions.size`); it is fitted to its
   * pane once it is shown. Used to resume sessions that are not on screen.
   */
  startDetached(mode: LaunchMode = "fresh"): void {
    if (this.disposed) return;
    this.launch(mode);
  }

  /**
   * Attaches to the terminal the session already runs in: its recent
   * output arrives first and repaints this terminal, then what follows.
   * Nothing is started. Works whether or not the terminal is shown, and
   * does nothing unless the terminal has no session yet. If the session
   * stopped running meanwhile, the terminal says so and Enter starts it.
   */
  reattach(): void {
    if (this.disposed || this.status.kind !== "idle") return;
    const generation = ++this.generation;
    this.terminalId = null;
    this.unacknowledged = 0;
    const size = { cols: this.terminal.cols, rows: this.terminal.rows };
    this.sessionSize = size;
    this.setStatus({ kind: "starting" });

    this.backend
      .attachSession(this.sessionId, size, {
        onOutput: (bytes) => {
          this.handleOutput(generation, bytes);
        },
        onExit: (exit) => {
          this.handleExit(generation, exit);
        },
      })
      .then((attached) => {
        if (generation !== this.generation) return;
        this.connected(attached);
      })
      .catch(() => {
        if (generation !== this.generation) return;
        // It ended between the snapshot and now: resuming is the user's
        // choice, as for a restored session.
        this.lastMode = "resume";
        this.setStatus({ kind: "dormant" });
        this.terminal.write(notRunningNotice());
      });
  }

  /**
   * Gives a new Windows pseudo-console the blank screen it assumes.
   *
   * ConPTY paints its screen with absolute cursor positions, counted from a
   * screen that starts empty with the cursor at the top. When the terminal
   * already shows something (a notice, the output of a previous process),
   * everything it paints lands that many rows off: its prompt overwrites
   * an earlier line and what is typed is drawn in the wrong place. So what
   * is on screen is scrolled into the scrollback first, where it stays,
   * and the cursor goes to the top.
   */
  private clearScreenForConpty(): void {
    const buffer = this.terminal.buffer.active;
    if (buffer.baseY === 0 && buffer.cursorY === 0 && buffer.cursorX === 0) return;
    this.terminal.write(`${"\r\n".repeat(this.terminal.rows)}\x1b[H`);
  }

  /** The session runs in `started`: talk to it. */
  private connected(started: StartedSession): void {
    if (started.windowsBuildNumber !== null) {
      this.terminal.options.windowsPty = {
        backend: "conpty",
        buildNumber: started.windowsBuildNumber,
      };
    }
    this.ackBatchBytes = started.ackBatchBytes;
    // A process that ended at once has reported its exit already: there
    // is no session left to talk to.
    if (this.status.kind !== "starting") return;

    this.terminalId = started.terminal;
    this.setStatus({ kind: "running", terminal: started.terminal });
    // Whatever happened while the session was starting.
    this.acknowledge();
    this.syncSessionSize();
    this.flushInput();
  }

  private launch(mode: LaunchMode): void {
    const generation = ++this.generation;
    this.lastMode = mode;
    this.terminalId = null;
    this.unacknowledged = 0;
    this.pendingInput.length = 0;
    if (this.platform === "windows") this.clearScreenForConpty();
    const size = { cols: this.terminal.cols, rows: this.terminal.rows };
    this.sessionSize = size;
    this.setStatus({ kind: "starting" });

    this.backend
      .startSession(
        this.sessionId,
        { mode, ...size },
        {
          onOutput: (bytes) => {
            this.handleOutput(generation, bytes);
          },
          onExit: (exit) => {
            this.handleExit(generation, exit);
          },
        },
      )
      .then((started) => {
        // The terminal was disposed of, or started again, in the meantime.
        if (generation !== this.generation) return;
        this.connected(started);
      })
      .catch((error: unknown) => {
        if (generation !== this.generation) return;
        if (isCommandError(error) && error.kind === "resumeBlocked") {
          this.setStatus({ kind: "failed", message: error.message });
          this.terminal.write(blockedNotice(error.message));
          return;
        }
        const message = describeError(error);
        this.setStatus({ kind: "failed", message });
        this.terminal.write(failureNotice(message));
      });
  }

  private handleOutput(generation: number, bytes: Uint8Array): void {
    if (generation !== this.generation) return;
    this.outputRate.record(bytes.length);
    this.fileLinks?.noteOutput();
    // Acknowledged once xterm.js has parsed the bytes, not when they
    // arrive: acknowledging on receipt would hide the backlog of xterm.js
    // from the flow control, which exists to bound exactly that.
    this.terminal.write(bytes, () => {
      if (generation !== this.generation) return;
      this.lastOutputAt = Date.now();
      this.unacknowledged += bytes.length;
      this.acknowledge();
    });
  }

  private acknowledge(): void {
    if (this.terminalId === null || this.unacknowledged < this.ackBatchBytes) return;
    const bytes = this.unacknowledged;
    this.unacknowledged = 0;
    void this.backend.ackSession(this.terminalId, bytes).catch(ignore);
  }

  private handleExit(generation: number, exit: SessionExit): void {
    if (generation !== this.generation) return;
    this.terminalId = null;
    this.pendingInput.length = 0;
    this.setStatus({ kind: "exited", exit });
    // Written like any output, so it appears after everything the process
    // printed, which xterm.js may still be working through.
    this.terminal.write(exitNotice(exit));
  }

  private setStatus(status: TerminalStatus): void {
    this.status = status;
    for (const listener of this.listeners) listener();
  }

  /**
   * Reports the latest title, at most once per `TITLE_REPORT_INTERVAL_MS`.
   * The timer is not started over by a new title: a title that never stops
   * changing, as while Claude Code works, is still reported.
   */
  private scheduleTitleReport(title: string): void {
    if (this.disposed) return;
    this.pendingTitle = title;
    if (this.titleTimer !== null) return;
    this.titleTimer = setTimeout(() => {
      this.titleTimer = null;
      const settled = this.pendingTitle;
      this.pendingTitle = null;
      if (settled === null || this.disposed) return;
      void this.backend.reportSessionTitle(this.sessionId, settled).catch(ignore);
    }, TITLE_REPORT_INTERVAL_MS);
  }

  // --- Input ---------------------------------------------------------------

  private handleInput(data: string, binary: boolean): void {
    if (this.disposed) return;
    if (
      this.status.kind === "exited" ||
      this.status.kind === "failed" ||
      this.status.kind === "dormant"
    ) {
      // Only Enter does something in a terminal without a process: a
      // restored session is resumed, a start that failed is tried again
      // as it was asked, and a session that ended is started from scratch.
      if (data.includes("\r")) {
        const mode =
          this.status.kind === "dormant"
            ? "resume"
            : this.status.kind === "failed"
              ? this.lastMode
              : "fresh";
        this.start(mode);
      }
      return;
    }
    if (this.status.kind === "idle") return;

    // Adjacent input of the same kind is sent together.
    const last = this.pendingInput.at(-1);
    if (last?.binary === binary) {
      last.data += data;
    } else {
      this.pendingInput.push({ data, binary });
    }
    this.flushInput();
  }

  /**
   * Sends the queued input, one call at a time: the next one starts when
   * the previous one has returned, which keeps keys in the order they were
   * typed however the calls are scheduled on the other side. What is typed
   * in the meantime, or while the session is starting, waits in the queue.
   */
  private flushInput(): void {
    if (this.writing || this.terminalId === null) return;
    const input = this.pendingInput.shift();
    if (!input) return;

    this.writing = true;
    this.backend
      .writeSession(this.terminalId, input.data, input.binary)
      // A failed write is logged where it failed. The input is lost; the
      // rest must still go through.
      .catch(ignore)
      .finally(() => {
        this.writing = false;
        this.flushInput();
      });
  }

  /**
   * Makes xterm.js treat Option as Meta, or not, for the key at hand.
   *
   * xterm.js has one switch for both Option keys. With it on, Option+key
   * sends `ESC` and the key; with it off, the key is left to the system,
   * which types the alternate character of the layout or starts a dead key.
   * Setting the switch before each key lets the two Option keys differ,
   * while xterm.js keeps doing the encoding and the composition it is good
   * at.
   */
  private syncOptionKey(event: KeyboardEvent): void {
    if (this.platform !== "macos") return;
    this.optionKeys.track(event);
    // The switch only matters for the key Option modifies, so it is left
    // alone when an Option key itself moves, and during a composition.
    if (event.key === "Alt" || isComposing(event)) return;
    const meta = this.optionKeys.actsAsMeta(this.config.optionAsMeta);
    if (this.terminal.options.macOptionIsMeta !== meta) {
      this.terminal.options.macOptionIsMeta = meta;
    }
  }

  /**
   * A font finished loading after the terminal opened: xterm.js measured
   * its cells with the fallback, and the WebGL renderer drew its glyphs
   * with it. The font is applied again, which measures the cells anew
   * (xterm.js only does so when the option changes, hence the step through
   * another value), the glyphs are drawn again, and the terminal is fitted
   * to its pane with the new cells.
   */
  private readonly handleFontsLoaded = (): void => {
    if (this.disposed || !this.opened) return;
    const family = this.config.fontFamily;
    this.terminal.options.fontFamily = `${family} `;
    this.terminal.options.fontFamily = family;
    this.webglAddon?.clearTextureAtlas();
    this.fit();
  };

  private readonly handleWindowBlur = (): void => {
    // A key released in another window is never reported here.
    this.optionKeys.reset();
  };

  private handleKey(event: KeyboardEvent): boolean {
    this.syncOptionKey(event);
    const action = mapKey(event, this.platform);
    if (action.kind === "default") return true;

    // The key is ours: xterm.js must not encode it and the webview must not
    // act on it. Only the key going down triggers the action.
    event.preventDefault();
    if (event.type !== "keydown") return false;

    switch (action.kind) {
      case "send":
        this.handleInput(action.data, false);
        break;
      case "copy":
        this.copySelection();
        break;
      case "paste":
        this.pasteClipboard();
        break;
    }
    return false;
  }

  private copySelection(): void {
    const selection = this.terminal.getSelection();
    if (selection === "") return;
    this.backend.writeClipboardText(selection).catch((error: unknown) => {
      reportError("terminal-copy", error);
    });
  }

  private pasteClipboard(): void {
    this.backend
      .readClipboardText()
      .then((text) => {
        this.paste(text);
      })
      .catch((error: unknown) => {
        reportError("terminal-paste", error);
      });
  }

  /**
   * Every paste the webview performs itself (Cmd+V, the Edit menu, the
   * context menu) arrives here before it reaches xterm.js, so that pasted
   * text is sanitised whatever way it comes in.
   */
  private readonly handlePaste = (event: ClipboardEvent): void => {
    event.preventDefault();
    event.stopPropagation();
    this.paste(event.clipboardData?.getData("text/plain") ?? "");
  };

  /**
   * Pastes `text` into the terminal. xterm.js wraps it in the bracketed
   * paste markers when the program asked for them, and turns its line
   * endings into carriage returns either way; the text itself must not
   * contain the end marker.
   */
  private paste(text: string): void {
    const clean = sanitizePaste(text);
    if (clean !== "" && !this.disposed) this.terminal.paste(clean);
  }

  /** A program asked to access the clipboard (OSC 52). */
  private handleClipboardRequest(payload: string): void {
    if (!this.config.allowOsc52Write) return;
    const text = clipboardTextFromOsc52(payload);
    if (text === null) return;
    this.backend.writeClipboardText(text).catch((error: unknown) => {
      reportError("terminal-osc52", error);
    });
  }

  /**
   * Opens a link of the terminal in the system browser when it is clicked
   * with Cmd (macOS) or Ctrl held, as in most terminals: a plain click
   * belongs to the program, or to the selection.
   */
  private openLink(event: MouseEvent, uri: string): void {
    const modifier = this.platform === "macos" ? event.metaKey : event.ctrlKey;
    if (!modifier) return;

    let url: URL;
    try {
      url = new URL(uri);
    } catch {
      return;
    }
    if (url.protocol !== "http:" && url.protocol !== "https:") return;
    this.backend.openExternalUrl(url.href).catch((error: unknown) => {
      reportError("terminal-link", error);
    });
  }

  /**
   * A `file://` link of the program (OSC 8) clicked: the file opens in the
   * preview, or in the editor with Shift, as the paths of the text do.
   */
  private openFileUri(event: MouseEvent, uri: string): void {
    const links = this.links;
    const action = linkActionOf(event, this.platform);
    const parsed = parseFileUri(uri);
    if (!links || !action || !parsed) return;
    void links.resolver.first(this.sessionId, [parsed.path]).then((resolved) => {
      if (!resolved || this.disposed) return;
      const target: ResolvedPath = {
        ...resolved,
        ...(parsed.line === undefined ? {} : { line: parsed.line }),
        ...(parsed.column === undefined ? {} : { column: parsed.column }),
      };
      links.openPath(this.sessionId, target, action);
    });
  }

  private showLinkTooltip(event: MouseEvent, uri: string): void {
    const keys = linkModifier(this.platform);
    const text = /^file:/i.test(uri)
      ? this.links
        ? `Preview (${keys.preview}) · Open in the editor (${keys.external})`
        : null
      : /^https?:/i.test(uri)
        ? `Open in the browser (${keys.preview})`
        : null;
    if (text !== null) this.linkTooltip.show(this.terminal.element, event, text);
  }

  /** The file path printed last in this terminal that exists, if any. */
  lastPrintedPath(): Promise<ResolvedPath | null> {
    return this.fileLinks?.lastPrintedPath() ?? Promise.resolve(null);
  }

  // --- Size ----------------------------------------------------------------

  private scheduleFit(): void {
    if (this.resizeTimer !== null) clearTimeout(this.resizeTimer);
    this.resizeTimer = setTimeout(() => {
      this.resizeTimer = null;
      this.fit();
    }, RESIZE_DEBOUNCE_MS);
  }

  /** Resizes the terminal to its pane, if the pane has a usable size. */
  private fit(): void {
    const size = this.paneSize();
    if (!size || (size.cols === this.terminal.cols && size.rows === this.terminal.rows)) return;
    // Fires `onResize`, which tells the session.
    this.terminal.resize(size.cols, size.rows);
  }

  /** The size in cells the pane holds now, or `null` when it is too small or not measurable. */
  private paneSize(): { cols: number; rows: number } | null {
    const container = this.container;
    if (!container) return null;
    if (container.clientWidth < MIN_FIT_WIDTH_PX || container.clientHeight < MIN_FIT_HEIGHT_PX) {
      return null;
    }
    const proposed = this.fitAddon.proposeDimensions();
    if (!proposed || !Number.isFinite(proposed.cols) || !Number.isFinite(proposed.rows))
      return null;
    return {
      cols: Math.max(2, Math.floor(proposed.cols)),
      rows: Math.max(1, Math.floor(proposed.rows)),
    };
  }

  /**
   * Whether the terminal has the size its pane gives it now. `false` from
   * the moment the pane changes size (another pane opened beside it, the
   * window resized) until the terminal is refitted to it, `RESIZE_DEBOUNCE_MS`
   * after the pane settles, or later on a busy page. The end-to-end suite
   * waits on it: a refit reflows the rows and drops the link under the pointer.
   */
  fitsItsPane(): boolean {
    if (this.resizeTimer !== null) return false;
    const size = this.paneSize();
    return size === null || (size.cols === this.terminal.cols && size.rows === this.terminal.rows);
  }

  /** Tells the session the size of the terminal, if it does not know it. */
  private syncSessionSize(): void {
    if (this.terminalId === null) return;
    const { cols, rows } = this.terminal;
    if (this.sessionSize?.cols === cols && this.sessionSize.rows === rows) return;
    this.sessionSize = { cols, rows };
    void this.backend.resizeSession(this.terminalId, cols, rows).catch(ignore);
  }

  // --- Renderer ------------------------------------------------------------

  /**
   * Draws with WebGL unless the configuration says `dom`, within the
   * budget of contexts of the window. Without WebGL, xterm.js draws with
   * its DOM renderer, which is slower but works everywhere.
   *
   * When the context is lost (the GPU process restarted, the machine woke
   * up, the webview dropped it...), `webgl` starts WebGL again at once and
   * `auto` the next time the terminal is shown, a few times at most, so
   * that a machine that keeps losing it does not loop. A loss is never
   * the end of WebGL for the terminal by itself.
   */
  private enableWebgl(): void {
    if (this.config.renderer === "dom" || this.webglGivenUp || this.disposed) return;
    if (!this.webglBudget.acquire(this)) return;
    const element = this.terminal.element;
    const before = new Set(element ? element.querySelectorAll("canvas") : []);
    try {
      const addon = new WebglAddon();
      addon.onContextLoss(() => {
        // A context given back on purpose is not a loss.
        if (this.webglAddon !== addon) return;
        this.webglAddon = null;
        this.webglCanvases = [];
        this.webglBudget.release(this);
        addon.dispose();
        const retry = this.webglRestarts < MAX_WEBGL_RESTARTS && !this.disposed;
        void logFrontendEvent({
          level: "warn",
          source: "terminal-renderer",
          message: retry
            ? "the WebGL context was lost; WebGL will be started again"
            : "the WebGL context was lost too often; the terminal now uses the DOM renderer",
        });
        if (!retry) {
          this.webglGivenUp = true;
          return;
        }
        this.webglRestarts += 1;
        if (this.config.renderer === "webgl") this.enableWebgl();
      });
      this.terminal.loadAddon(addon);
      this.webglAddon = addon;
      this.webglCanvases = element
        ? [...element.querySelectorAll("canvas")].filter((canvas) => !before.has(canvas))
        : [];
    } catch (error) {
      this.webglAddon = null;
      this.webglBudget.release(this);
      this.webglGivenUp = true;
      void logFrontendEvent({
        level: "warn",
        source: "terminal-renderer",
        message: `WebGL is not available; the terminal uses the DOM renderer (${
          error instanceof Error ? error.name : typeof error
        })`,
      });
    }
  }

  /** The budget needs the context of this terminal for one on screen. */
  evictWebgl(): void {
    this.releaseWebgl();
  }

  /** Gives the WebGL context back, explicitly, and draws with the DOM renderer. */
  private releaseWebgl(): void {
    const addon = this.webglAddon;
    if (!addon) return;
    this.webglAddon = null;
    this.webglBudget.release(this);
    loseContexts(this.webglCanvases);
    this.webglCanvases = [];
    addon.dispose();
  }

  /** Which renderer draws the terminal. */
  get renderer(): "webgl" | "dom" {
    return this.webglAddon ? "webgl" : "dom";
  }
}

/** For calls whose failure was already logged by the IPC layer. */
function ignore(): void {
  // Nothing to do.
}

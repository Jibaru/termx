import type { IBufferRange, ILink, ILinkProvider } from "@xterm/xterm";

import type { LinkHover, Rect } from "../filePreview/hoverStore";
import type { ResolvedPath, SessionId } from "../lib/ipc";
import type { Platform } from "../lib/platform";
import {
  type BufferLike,
  type LineLike,
  type LogicalLine,
  rangeOf,
  readLogicalLine,
  touchesRow,
  wrappedRows,
} from "./bufferLines";
import type { OutputRate } from "./outputRate";
import { findPathCandidates, mayHoldPath, type PathCandidate } from "./pathDetection";
import type { PathResolver } from "./pathResolver";

/**
 * Underlines the file paths of a terminal that exist, and opens them.
 *
 * - xterm.js asks for the links of a row when the pointer is over it. The
 *   row's logical line (its wrapped rows joined) is scanned, its candidates
 *   checked through the `PathResolver`, and only those that exist come back.
 * - Once output has been quiet for `scanDelayMs`, the rows on screen are
 *   scanned ahead and checked in one batch, so that hovering finds the
 *   answer kept already. Never on every chunk of output, never off screen.
 * - While output streams fast (`OutputRate`), nothing is scanned: a hovered
 *   row gets no links until the flood is over.
 * - Any failure gives no links: a link is never worth breaking the terminal.
 */

/** What to do with a path: show it in the preview pane, or open it in the editor. */
export type LinkAction = "preview" | "external";

/** What the links of a terminal need from the window. */
export interface LinkHost {
  readonly resolver: PathResolver;
  /** Opens a path; `target.line` is where the text pointed, if it said. */
  openPath(sessionId: SessionId, target: ResolvedPath, action: LinkAction): void;
  /** The card shown when the pointer rests on a path, if the window has one. */
  readonly hover?: LinkHover;
}

export interface TerminalLike {
  readonly rows: number;
  readonly cols: number;
  readonly element: HTMLElement | undefined;
  readonly buffer: { readonly active: BufferLike & { readonly viewportY: number } };
}

/** How long output must be quiet before the rows on screen are scanned ahead. */
export const SCAN_DELAY_MS = 400;
/** At most this many candidates are checked ahead at once. */
export const MAX_SCAN_CANDIDATES = 64;

/** The modifier that opens a link on `platform`, as the user reads it. */
export function linkModifier(platform: Platform): { preview: string; external: string } {
  return platform === "macos"
    ? { preview: "⌘-click", external: "⇧⌘-click" }
    : { preview: "Ctrl+click", external: "Ctrl+Shift+click" };
}

/**
 * What a click on a link does: `null` without the modifier of the platform
 * (Cmd on macOS, Ctrl elsewhere), which leaves plain clicks to the program
 * and to the selection.
 */
export function linkActionOf(event: MouseEvent, platform: Platform): LinkAction | null {
  const modifier = platform === "macos" ? event.metaKey : event.ctrlKey;
  if (!modifier) return null;
  return event.shiftKey ? "external" : "preview";
}

/** Timing of the last scans, for the numbers that keep links cheap. */
export interface ScanStats {
  rows: number;
  candidates: number;
  ms: number;
}

export class FileLinkProvider implements ILinkProvider {
  private scanTimer: ReturnType<typeof setTimeout> | null = null;
  private disposed = false;
  /** The last scan ahead of the rows on screen. */
  lastScan: ScanStats | null = null;

  constructor(
    private readonly terminal: TerminalLike,
    private readonly sessionId: SessionId,
    private readonly host: LinkHost,
    private readonly platform: Platform,
    private readonly rate: OutputRate,
    private readonly tooltip: LinkTooltip = new LinkTooltip(),
    private readonly now: () => number = () => performance.now(),
  ) {}

  provideLinks(row: number, callback: (links: ILink[] | undefined) => void): void {
    try {
      if (this.disposed || this.rate.streaming) {
        callback(undefined);
        return;
      }
      const buffer = this.terminal.buffer.active;
      const { first, last } = wrappedRows(buffer, row - 1);
      const line = readLogicalLine(buffer, first, last);
      const found = findPathCandidates(line.text)
        .map((candidate) => ({ candidate, range: rangeOf(line, candidate.start, candidate.end) }))
        .filter(({ range }) => touchesRow(range, row));
      if (found.length === 0) {
        callback(undefined);
        return;
      }
      void this.linksFor(line, found).then(callback, () => {
        callback(undefined);
      });
    } catch {
      callback(undefined);
    }
  }

  private async linksFor(
    line: LogicalLine,
    found: { candidate: PathCandidate; range: IBufferRange }[],
  ): Promise<ILink[] | undefined> {
    const answers = await this.host.resolver.resolve(
      this.sessionId,
      found.flatMap(({ candidate }) => candidate.paths),
    );
    if (this.disposed) return undefined;
    const links: ILink[] = [];
    for (const { candidate, range } of found) {
      const resolved = candidate.paths.map((path) => answers.get(path)).find(Boolean);
      if (!resolved) continue;
      const target = withPosition(resolved, candidate);
      links.push(this.link(line.text.slice(candidate.start, candidate.end), range, target));
    }
    return links.length > 0 ? links : undefined;
  }

  private link(text: string, range: IBufferRange, target: ResolvedPath): ILink {
    return {
      range,
      text,
      decorations: { pointerCursor: true, underline: true },
      activate: (event) => {
        const action = linkActionOf(event, this.platform);
        if (action) this.host.openPath(this.sessionId, target, action);
      },
      hover: (event) => {
        this.showTooltip(event, tooltipText(target, this.platform));
        // The card, once shown, says what the tooltip said.
        this.host.hover?.enter(
          this.sessionId,
          target,
          { x: event.clientX, y: event.clientY },
          () => {
            this.hideTooltip();
          },
          this.rectOf(range),
        );
      },
      leave: () => {
        this.hideTooltip();
        this.host.hover?.leave();
      },
    };
  }

  /**
   * Where `range` is drawn, in the coordinates of the window: its cells on
   * one row, or the full width of the rows of a link that wraps. `undefined`
   * when the terminal is not laid out.
   */
  rectOf(range: IBufferRange): Rect | undefined {
    const screen = this.terminal.element?.querySelector(".xterm-screen");
    if (!screen) return undefined;
    const bounds = screen.getBoundingClientRect();
    const { cols, rows } = this.terminal;
    if (bounds.width <= 0 || bounds.height <= 0 || cols <= 0 || rows <= 0) return undefined;
    const cellWidth = bounds.width / cols;
    const cellHeight = bounds.height / rows;
    const top = this.terminal.buffer.active.viewportY;
    const first = range.start.y - 1 - top;
    const last = range.end.y - 1 - top;
    const oneRow = first === last;
    return {
      left: oneRow ? bounds.left + (range.start.x - 1) * cellWidth : bounds.left,
      right: oneRow ? bounds.left + range.end.x * cellWidth : bounds.right,
      top: bounds.top + first * cellHeight,
      bottom: bounds.top + (last + 1) * cellHeight,
    };
  }

  /**
   * Output arrived: once it has been quiet for a while, the rows on screen
   * are scanned ahead. Costs a comparison per chunk, never a timer per chunk.
   */
  noteOutput(): void {
    if (this.disposed || this.scanTimer !== null) return;
    this.scanTimer = setTimeout(this.scanWhenQuiet, SCAN_DELAY_MS);
  }

  private readonly scanWhenQuiet = (): void => {
    this.scanTimer = null;
    if (this.disposed) return;
    const quietFor = this.now() - this.rate.lastOutputAt;
    if (this.rate.streaming || quietFor < SCAN_DELAY_MS) {
      this.scanTimer = setTimeout(this.scanWhenQuiet, Math.max(50, SCAN_DELAY_MS - quietFor));
      return;
    }
    this.scanVisible();
  };

  /** Checks the candidates of the rows on screen, in one batch. Nothing while off screen. */
  scanVisible(): void {
    if (this.disposed || !this.terminal.element?.isConnected) return;
    const started = this.now();
    const paths = this.visibleCandidates().flatMap((candidate) => candidate.paths);
    const rows = this.terminal.rows;
    this.lastScan = { rows, candidates: paths.length, ms: this.now() - started };
    if (paths.length > 0) void this.host.resolver.resolve(this.sessionId, paths);
  }

  /** The candidates of the rows on screen, top to bottom. */
  visibleCandidates(): PathCandidate[] {
    const buffer = this.terminal.buffer.active;
    const top = buffer.viewportY;
    const bottom = Math.min(buffer.length - 1, top + this.terminal.rows - 1);
    return candidatesOfRows(buffer, top, bottom, MAX_SCAN_CANDIDATES);
  }

  /**
   * The path printed last that exists, looking back over at most
   * `maxRows` rows from the bottom: what "Preview the last file path" opens.
   */
  async lastPrintedPath(maxRows = 500, maxCandidates = 50): Promise<ResolvedPath | null> {
    const buffer = this.terminal.buffer.active;
    const ordered: PathCandidate[] = [];
    let y = buffer.length - 1;
    const top = Math.max(0, y - maxRows);
    while (y >= top && ordered.length < maxCandidates) {
      const { first, last } = wrappedRows(buffer, y);
      if (groupMayHoldPath(buffer, first, last)) {
        ordered.push(...findPathCandidates(readLogicalLine(buffer, first, last).text).reverse());
      }
      y = first - 1;
    }
    if (ordered.length === 0) return null;
    const answers = await this.host.resolver.resolve(
      this.sessionId,
      ordered.flatMap((candidate) => candidate.paths),
    );
    for (const candidate of ordered) {
      // A path outside the folders of the session opens only on a click on
      // it, never from a key that did not name it.
      const resolved = candidate.paths
        .map((path) => answers.get(path))
        .find((answer) => answer && !answer.outside);
      if (resolved) return withPosition(resolved, candidate);
    }
    return null;
  }

  private showTooltip(event: MouseEvent, text: string): void {
    this.tooltip.show(this.terminal.element, event, text);
  }

  private hideTooltip(): void {
    this.tooltip.hide();
  }

  dispose(): void {
    this.disposed = true;
    this.host.hover?.dismiss(this.sessionId);
    if (this.scanTimer !== null) clearTimeout(this.scanTimer);
    this.scanTimer = null;
    this.hideTooltip();
  }
}

/**
 * The candidates of rows `top` to `bottom` (from 0), in order, at most
 * `limit`. A row without a dot, a separator or a well-known name is passed
 * over without reading its cells.
 */
export function candidatesOfRows(
  buffer: BufferLike,
  top: number,
  bottom: number,
  limit: number,
): PathCandidate[] {
  const found: PathCandidate[] = [];
  let y = top;
  while (y <= bottom && found.length < limit) {
    const { first, last } = wrappedRows(buffer, y);
    if (!groupMayHoldPath(buffer, first, last)) {
      y = last + 1;
      continue;
    }
    found.push(...findPathCandidates(readLogicalLine(buffer, first, last).text));
    y = last + 1;
  }
  return found.slice(0, limit);
}

function groupMayHoldPath(buffer: BufferLike, first: number, last: number): boolean {
  for (let y = first; y <= last; y++) {
    const line: LineLike | undefined = buffer.getLine(y);
    if (line && mayHoldPath(line.translateToString(true))) return true;
  }
  return false;
}

/** The resolved path, with the line and column the text pointed at. */
export function withPosition(resolved: ResolvedPath, candidate: PathCandidate): ResolvedPath {
  const line = resolved.line ?? candidate.line;
  const column = resolved.column ?? candidate.column;
  return {
    ...resolved,
    ...(line === undefined ? {} : { line }),
    ...(column === undefined ? {} : { column }),
  };
}

/** What the tooltip of a link says: what a click does, and with which keys. */
export function tooltipText(target: ResolvedPath, platform: Platform): string {
  const keys = linkModifier(platform);
  const where = target.line === undefined ? "" : ` at line ${String(target.line)}`;
  const outside = target.outside ? "Outside the project: " : "";
  return `${outside}${target.kind === "directory" ? "Show the folder" : "Preview"} (${keys.preview}) · Open in the editor${where} (${keys.external})`;
}

/**
 * The tooltip of the links of a terminal: what a click does, near the
 * pointer, inside the element of xterm.js.
 */
export class LinkTooltip {
  private element: HTMLElement | null = null;

  show(host: HTMLElement | undefined, event: MouseEvent, text: string): void {
    if (!host) return;
    if (!this.element) {
      this.element = document.createElement("div");
      // `xterm-hover` keeps the pointer events of the tooltip from the links.
      this.element.className = "link-tooltip xterm-hover";
      this.element.setAttribute("role", "tooltip");
    }
    this.element.textContent = text;
    const bounds = host.getBoundingClientRect();
    this.element.style.left = `${String(Math.max(0, event.clientX - bounds.left + 8))}px`;
    this.element.style.top = `${String(Math.max(0, event.clientY - bounds.top + 16))}px`;
    if (this.element.parentElement !== host) host.appendChild(this.element);
  }

  hide(): void {
    this.element?.remove();
  }
}

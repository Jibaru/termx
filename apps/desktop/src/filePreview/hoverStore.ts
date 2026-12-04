import type { PathResolver } from "../links/pathResolver";
import { isCommandError, type FilePreview, type ResolvedPath, type SessionId } from "../lib/ipc";
import type { PreviewBackend } from "./backend";
import { HOVER_PDF_MAX_BYTES, hoverViewOf, type HoverView, type PdfPeek } from "./hoverContent";
import { type PreviewError, toPreviewError } from "./previewStore";

/**
 * The card shown when the pointer rests on a path in a terminal.
 *
 * - Nothing is read until the pointer has rested on the link for the delay
 *   of `preview.hover_delay_ms` (350 ms by default). Leaving it before
 *   cancels the wait.
 * - Once shown, the card stays while the pointer is on the link or on the
 *   card; leaving both closes it after `LEAVE_GRACE_MS`, the time to move
 *   from one to the other. Scrolling, typing, Escape, a click elsewhere
 *   and the window losing the focus close it at once (`dismiss`).
 * - What it reads (`peekPreview`, and the bytes of a PDF) is dropped when
 *   the card closes or moves to another path before the answer comes: an
 *   answer that comes late is never shown. Answers are kept for
 *   `CACHE_TTL_MS`, for the `CACHE_SIZE` paths hovered last.
 * - A path outside the folders of the session is never read on hover: the
 *   card says it opens on a click.
 */

/** How long the pointer may be off both the link and the card before the card closes. */
export const LEAVE_GRACE_MS = 200;
/** How long what the card read is kept. */
export const CACHE_TTL_MS = 30_000;
/** How many paths the card keeps what it read for. */
export const CACHE_SIZE = 24;
/** The size the first page of a PDF is drawn at, at most, in CSS pixels. */
export const PDF_THUMBNAIL = { width: 280, height: 220 } as const;

/** How far from the pointer the card is drawn. */
export const CARD_OFFSET = { x: 12, y: 18 } as const;
/** How far the card stays from the edges of the window. */
export const CARD_MARGIN = 8;

/** Where the card goes: right of and below the pointer, else left or above, inside the window. */
export function placeCard(
  point: Point,
  size: { width: number; height: number },
  viewport: { width: number; height: number },
): { left: number; top: number } {
  let left = point.x + CARD_OFFSET.x;
  if (left + size.width > viewport.width - CARD_MARGIN) left = point.x - CARD_OFFSET.x - size.width;
  let top = point.y + CARD_OFFSET.y;
  if (top + size.height > viewport.height - CARD_MARGIN)
    top = point.y - CARD_OFFSET.y - size.height;
  const clamp = (value: number, extent: number, room: number) =>
    Math.max(CARD_MARGIN, Math.min(value, room - extent - CARD_MARGIN));
  return {
    left: clamp(left, size.width, viewport.width),
    top: clamp(top, size.height, viewport.height),
  };
}

/** The bounds of `preview.hover_delay_ms`, as the schema has them. */
export const MIN_DELAY_MS = 100;
export const MAX_DELAY_MS = 3000;

/** `preview.hover` and `preview.hover_delay_ms` of `config.toml`. */
export interface HoverSettings {
  enabled: boolean;
  delayMs: number;
}

export const DEFAULT_HOVER_SETTINGS: HoverSettings = { enabled: true, delayMs: 350 };

/** Where the pointer was when it came onto the link, in the coordinates of the window. */
export interface Point {
  x: number;
  y: number;
}

export type HoverContent =
  | { status: "loading" }
  | { status: "outside" }
  | { status: "ready"; view: HoverView }
  | { status: "error"; error: PreviewError };

export type HoverState =
  | { status: "hidden" }
  | {
      status: "shown";
      sessionId: SessionId;
      target: ResolvedPath;
      point: Point;
      content: HoverContent;
    };

const HIDDEN: HoverState = { status: "hidden" };

/** Whether `signal` was aborted, read anew after an `await` (TypeScript keeps the last check). */
function isAborted(signal: AbortSignal): boolean {
  return signal.aborted;
}

/** Draws the first page of a PDF. Tests give their own. */
export type ThumbnailMaker = (bytes: ArrayBuffer, signal: AbortSignal) => Promise<PdfPeek>;

const drawThumbnail: ThumbnailMaker = async (bytes, signal) => {
  const { pdfThumbnail } = await import("./pdf");
  return pdfThumbnail(bytes, PDF_THUMBNAIL.width, PDF_THUMBNAIL.height, signal);
};

export interface HoverStoreOptions {
  /** Opens a path in the preview pane: "Open in preview pane". */
  openInPane?: (sessionId: SessionId, target: ResolvedPath) => void;
  thumbnail?: ThumbnailMaker;
  now?: () => number;
}

interface Cached {
  preview: FilePreview;
  pdf?: { thumbnail?: PdfPeek; problem?: string };
  at: number;
}

/** Where a link is drawn, in the coordinates of the window. */
export interface Rect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/**
 * Without the rectangle of its link, the pointer has left it once it is
 * this far above or below where it came onto it.
 */
export const ROW_SLACK_PX = 28;

/** How far around the rectangle of its link the pointer is still on it. */
const ANCHOR_SLACK_PX = 2;

interface Pending {
  sessionId: SessionId;
  target: ResolvedPath;
  point: Point;
  onShow?: () => void;
  anchor?: Rect;
}

/** What a link of a terminal tells the card. `FileLinkProvider` calls it. */
export interface LinkHover {
  /**
   * The pointer came onto the link of `target`, at `point`. `onShow`: the
   * card is shown. `anchor`: where the link is drawn, which the pointer
   * leaves it by.
   */
  enter(
    sessionId: SessionId,
    target: ResolvedPath,
    point: Point,
    onShow?: () => void,
    anchor?: Rect,
  ): void;
  /** The pointer left the link. */
  leave(): void;
  /**
   * Close it now: the terminal scrolled, the user typed or clicked. With
   * `sessionId`, only a card (shown or waiting) of that session: another
   * terminal's output never closes it.
   */
  dismiss(sessionId?: SessionId): void;
}

export class HoverStore implements LinkHover {
  private state: HoverState = HIDDEN;
  private readonly listeners = new Set<() => void>();
  private settings: HoverSettings = DEFAULT_HOVER_SETTINGS;
  private showTimer: ReturnType<typeof setTimeout> | null = null;
  private closeTimer: ReturnType<typeof setTimeout> | null = null;
  private pending: Pending | null = null;
  private loading: AbortController | null = null;
  private onCard = false;
  /** Where the link of the card shown is drawn. */
  private anchor: Rect | null = null;
  private readonly cache = new Map<string, Cached>();
  private readonly thumbnail: ThumbnailMaker;
  private readonly now: () => number;
  private readonly openInPane: (sessionId: SessionId, target: ResolvedPath) => void;

  constructor(
    private readonly backend: PreviewBackend,
    private readonly resolver: PathResolver,
    options: HoverStoreOptions = {},
  ) {
    this.thumbnail = options.thumbnail ?? drawThumbnail;
    this.now = options.now ?? (() => Date.now());
    this.openInPane = options.openInPane ?? (() => undefined);
  }

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getState = (): HoverState => this.state;

  private set(state: HoverState): void {
    this.state = state;
    for (const listener of this.listeners) listener();
  }

  /** Follows `preview.hover` and `preview.hover_delay_ms`. Turned off, it closes. */
  configure(settings: HoverSettings): void {
    this.settings = {
      enabled: settings.enabled,
      // The bounds of `preview.hover_delay_ms` in the schema.
      delayMs: Math.min(MAX_DELAY_MS, Math.max(MIN_DELAY_MS, settings.delayMs)),
    };
    if (!settings.enabled) this.dismiss();
  }

  getSettings = (): HoverSettings => this.settings;

  // --- What the link and the card say ----------------------------------------

  enter = (
    sessionId: SessionId,
    target: ResolvedPath,
    point: Point,
    onShow?: () => void,
    anchor?: Rect,
  ): void => {
    if (!this.settings.enabled) return;
    this.clearClose();
    const shown = this.state.status === "shown" ? this.state : null;
    if (shown?.sessionId === sessionId && shown.target.token === target.token) {
      // Back onto the link of the card shown.
      return;
    }
    this.clearShow();
    this.pending = {
      sessionId,
      target,
      point,
      ...(onShow ? { onShow } : {}),
      ...(anchor ? { anchor } : {}),
    };
    this.showTimer = setTimeout(this.showPending, this.settings.delayMs);
  };

  leave = (): void => {
    if (this.showTimer !== null) {
      // Not shown yet: nothing was read, nothing will be.
      this.clearShow();
      this.pending = null;
    }
    if (this.state.status === "shown" && !this.onCard) this.closeSoon();
  };

  /**
   * The pointer moved to `x`, `y`, on the card or not. What it is over now
   * decides, whatever enter and leave events said before (a card that
   * appears under a pointer that does not move gets an enter, and no leave
   * may follow): on the card or on its link, the card stays; anywhere else,
   * it closes after `LEAVE_GRACE_MS`.
   */
  pointerAt = (x: number, y: number, overCard: boolean): void => {
    if (this.state.status !== "shown") return;
    if (overCard) {
      this.cardEnter();
      return;
    }
    this.onCard = false;
    const anchor = this.anchor;
    const onLink =
      anchor !== null &&
      x >= anchor.left - ANCHOR_SLACK_PX &&
      x <= anchor.right + ANCHOR_SLACK_PX &&
      y >= anchor.top - ANCHOR_SLACK_PX &&
      y <= anchor.bottom + ANCHOR_SLACK_PX;
    if (onLink) this.clearClose();
    else if (this.closeTimer === null) this.closeSoon();
  };

  /** The pointer came onto the card: it stays. */
  cardEnter = (): void => {
    this.onCard = true;
    this.clearClose();
  };

  /** The pointer left the card. */
  cardLeave = (): void => {
    this.onCard = false;
    if (this.state.status === "shown") this.closeSoon();
  };

  dismiss = (sessionId?: SessionId): void => {
    if (sessionId !== undefined) {
      const owner =
        this.state.status === "shown" ? this.state.sessionId : (this.pending?.sessionId ?? null);
      if (owner !== sessionId) return;
    }
    this.clearShow();
    this.clearClose();
    this.pending = null;
    this.onCard = false;
    this.abort();
    if (this.state.status !== "hidden") this.set(HIDDEN);
  };

  /** "Open in preview pane": the file of the card, in the pane, and the card closes. */
  openShownInPane = (): void => {
    if (this.state.status !== "shown") return;
    const { sessionId, target } = this.state;
    this.dismiss();
    this.openInPane(sessionId, target);
  };

  // --- Timers -----------------------------------------------------------------

  private clearShow(): void {
    if (this.showTimer !== null) clearTimeout(this.showTimer);
    this.showTimer = null;
  }

  private clearClose(): void {
    if (this.closeTimer !== null) clearTimeout(this.closeTimer);
    this.closeTimer = null;
  }

  /**
   * Hides the card shown after `LEAVE_GRACE_MS`. A link the pointer went
   * on to meanwhile keeps its wait: its card shows when that ends.
   */
  private closeSoon(): void {
    this.clearClose();
    this.closeTimer = setTimeout(() => {
      this.closeTimer = null;
      this.onCard = false;
      this.anchor = null;
      this.abort();
      if (this.state.status !== "hidden") this.set(HIDDEN);
    }, LEAVE_GRACE_MS);
  }

  private abort(): void {
    this.loading?.abort();
    this.loading = null;
  }

  private readonly showPending = (): void => {
    this.showTimer = null;
    const pending = this.pending;
    this.pending = null;
    if (!pending || !this.settings.enabled) return;
    this.abort();
    this.onCard = false;
    const { sessionId, target, point } = pending;
    this.anchor = pending.anchor ?? {
      left: -Infinity,
      right: Infinity,
      top: point.y - ROW_SLACK_PX,
      bottom: point.y + ROW_SLACK_PX,
    };
    const shown = (content: HoverContent) => {
      this.set({ status: "shown", sessionId, target, point, content });
    };
    pending.onShow?.();
    if (target.outside) {
      // Read only on a click, never on hover.
      shown({ status: "outside" });
      return;
    }
    const cached = this.cached(sessionId, target);
    if (cached) {
      shown({ status: "ready", view: hoverViewOf(cached.preview, target.line, cached.pdf) });
      return;
    }
    shown({ status: "loading" });
    const controller = new AbortController();
    this.loading = controller;
    void this.load(sessionId, target, controller.signal).then((content) => {
      if (controller.signal.aborted) return;
      if (this.loading === controller) this.loading = null;
      const current = this.state;
      if (current.status !== "shown" || current.target.token !== target.token) return;
      this.set({ ...current, content });
    });
  };

  // --- Reading ----------------------------------------------------------------

  private key(sessionId: SessionId, target: ResolvedPath): string {
    return `${sessionId}\u0000${target.path}`;
  }

  private cached(sessionId: SessionId, target: ResolvedPath): Cached | null {
    const key = this.key(sessionId, target);
    const entry = this.cache.get(key);
    if (!entry) return null;
    if (this.now() - entry.at > CACHE_TTL_MS) {
      this.cache.delete(key);
      return null;
    }
    // Most recently used last.
    this.cache.delete(key);
    this.cache.set(key, entry);
    return entry;
  }

  private remember(sessionId: SessionId, target: ResolvedPath, entry: Omit<Cached, "at">): void {
    const key = this.key(sessionId, target);
    this.cache.delete(key);
    this.cache.set(key, { ...entry, at: this.now() });
    while (this.cache.size > CACHE_SIZE) {
      const oldest = this.cache.keys().next().value;
      if (oldest === undefined) break;
      this.cache.delete(oldest);
    }
  }

  /** Forgets what was read: the files may have changed. */
  clearCache(): void {
    this.cache.clear();
  }

  private async load(
    sessionId: SessionId,
    target: ResolvedPath,
    signal: AbortSignal,
  ): Promise<HoverContent> {
    let token = target.token;
    let preview: FilePreview;
    try {
      try {
        preview = await this.backend.peekPreview({ token, sessionId });
      } catch (error) {
        if (!(isCommandError(error) && error.kind === "tokenExpired") || signal.aborted) {
          throw error;
        }
        // The link outlived its token: the path is looked for again, once.
        this.resolver.invalidate(sessionId);
        const renewed = await this.resolver.first(sessionId, [target.path]);
        if (!renewed || renewed.outside) throw error;
        token = renewed.token;
        preview = await this.backend.peekPreview({ token, sessionId });
      }
    } catch (error) {
      return { status: "error", error: toPreviewError(error) };
    }
    if (signal.aborted) return { status: "loading" };

    let pdf: Cached["pdf"];
    if (preview.kind === "pdf" && !preview.truncated && preview.sizeBytes <= HOVER_PDF_MAX_BYTES) {
      pdf = await this.firstPage(token, sessionId, signal);
      // Closed or moved on while the page was drawn.
      if (isAborted(signal)) return { status: "loading" };
    }
    this.remember(sessionId, target, { preview, ...(pdf ? { pdf } : {}) });
    return { status: "ready", view: hoverViewOf(preview, target.line, pdf) };
  }

  private async firstPage(
    token: string,
    sessionId: SessionId,
    signal: AbortSignal,
  ): Promise<NonNullable<Cached["pdf"]>> {
    try {
      const bytes = await this.backend.readPdf({ token, sessionId });
      if (signal.aborted) return {};
      return { thumbnail: await this.thumbnail(bytes, signal) };
    } catch (error) {
      const problem =
        error instanceof Error && error.name === "PdfError"
          ? error.message
          : toPreviewError(error).message;
      return { problem };
    }
  }
}

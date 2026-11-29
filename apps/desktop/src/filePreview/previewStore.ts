import type { PathResolver } from "../links/pathResolver";
import { reportError } from "../lib/errorReporting";
import {
  describeError,
  type GitFileDiff,
  isCommandError,
  type FilePreview,
  type GitRepoChanges,
  type ResolvedPath,
  type SessionId,
} from "../lib/ipc";
import { isNetworkPath, isSuspiciousLink } from "../links/networkPaths";
import type { PreviewBackend } from "./backend";
import { isLocalImageUrl } from "./urls";

/**
 * What the preview pane shows, and the way back to what it showed before.
 *
 * One thing at a time: a file (its content, or how it differs from Git), or
 * the changes of the repository of a session. Opening something adds it to
 * a short history, which Back and Forward go through. The content of a file
 * on screen is watched, and read again when it changes on disk; what was
 * shown stays until the new content is there, so the view keeps its place.
 */

export type PreviewTarget =
  | {
      kind: "file";
      sessionId: SessionId;
      file: ResolvedPath;
      /** The content of the file, or its diff against Git. */
      mode: "content" | "diff";
    }
  | { kind: "changes"; sessionId: SessionId };

/** Why something cannot be shown, in a few kinds the pane has words for. */
export interface PreviewError {
  kind: "notFound" | "tooLarge" | "notPermitted" | "other";
  message: string;
}

export type Loadable<T> =
  { status: "loading" } | { status: "ready"; value: T } | { status: "error"; error: PreviewError };

export interface PreviewState {
  /** Whether the pane is on screen. */
  visible: boolean;
  history: readonly PreviewTarget[];
  /** Where in `history` the pane is; -1 while it is empty. */
  index: number;
  /** The content of the file shown, when it shows one. */
  content: Loadable<FilePreview> | null;
  /** Its diff, once asked for. */
  diff: Loadable<GitFileDiff> | null;
  /** The changes of the repository, in the changes view. */
  changes: Loadable<GitRepoChanges> | null;
  /**
   * Counts the times what is shown was read again because it changed on
   * disk: a view keeps its scroll position across these, and may mark what
   * changed.
   */
  revision: number;
  /** Counts the requests to search in the file (Cmd+F, Ctrl+F in the pane). */
  findRequest: number;
}

/** How many targets the history keeps. */
export const HISTORY_LIMIT = 50;

const INITIAL: PreviewState = {
  visible: false,
  history: [],
  index: -1,
  content: null,
  diff: null,
  changes: null,
  revision: 0,
  findRequest: 0,
};

export interface PreviewStoreOptions {
  /** Says something short to the user (a hint, announced too). */
  hint?: (text: string) => void;
}

export class PreviewStore {
  private state: PreviewState = INITIAL;
  private readonly listeners = new Set<() => void>();
  /** Counts loads, so that an answer to an older one is dropped. */
  private loads = 0;
  private watched: string | null = null;
  private listening: Promise<() => void> | null = null;
  private readonly hint: (text: string) => void;

  constructor(
    readonly backend: PreviewBackend,
    readonly resolver: PathResolver,
    options: PreviewStoreOptions = {},
  ) {
    this.hint = options.hint ?? (() => undefined);
  }

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getState = (): PreviewState => this.state;

  private set(change: Partial<PreviewState>): void {
    this.state = { ...this.state, ...change };
    for (const listener of this.listeners) listener();
  }

  /** What the pane shows now. */
  get current(): PreviewTarget | null {
    return this.state.history[this.state.index] ?? null;
  }

  get canGoBack(): boolean {
    return this.state.index > 0;
  }

  get canGoForward(): boolean {
    return this.state.index < this.state.history.length - 1;
  }

  // --- The pane ----------------------------------------------------------------

  show = (visible: boolean): void => {
    if (this.state.visible !== visible) this.set({ visible });
  };

  toggle = (): void => {
    this.show(!this.state.visible);
  };

  // --- Opening -----------------------------------------------------------------

  /** Shows a file (or a folder), at its line if it has one. */
  open = (sessionId: SessionId, file: ResolvedPath, mode: "content" | "diff" = "content"): void => {
    this.push({ kind: "file", sessionId, file, mode });
  };

  /** Shows the changed files of the repository of a session. */
  openChanges = (sessionId: SessionId): void => {
    this.push({ kind: "changes", sessionId });
  };

  private push(target: PreviewTarget): void {
    this.listen();
    const kept = this.state.history.slice(0, this.state.index + 1);
    const last = kept.at(-1);
    // Opening what is shown again only goes to its line.
    if (last && sameTarget(last, target)) kept.pop();
    const history = [...kept, target].slice(-HISTORY_LIMIT);
    this.set({ history, index: history.length - 1, visible: true });
    this.load(false);
  }

  back = (): void => {
    if (!this.canGoBack) return;
    this.set({ index: this.state.index - 1 });
    this.load(false);
  };

  forward = (): void => {
    if (!this.canGoForward) return;
    this.set({ index: this.state.index + 1 });
    this.load(false);
  };

  /** Shows the content of the file shown, or its diff. */
  setMode = (mode: "content" | "diff"): void => {
    const current = this.current;
    if (current?.kind !== "file" || current.mode === mode) return;
    this.replaceCurrent({ ...current, mode });
    this.load(false);
  };

  /** Opens the search of the file shown. */
  requestFind = (): void => {
    this.set({ visible: true, findRequest: this.state.findRequest + 1 });
  };

  /**
   * Where an image of the Markdown file shown, relative to it, can be
   * loaded from: the termx-preview URL of the file, or `null` when it is not an
   * image termx may show.
   */
  imageUrlFor = async (src: string): Promise<string | null> => {
    const current = this.current;
    if (current?.kind !== "file") return null;
    const path = src.split(/[?#]/, 1)[0] ?? "";
    if (path === "") return null;
    let decoded = path;
    try {
      decoded = decodeURIComponent(path);
    } catch {
      // As written.
    }
    // Never looked up on another machine, however the file spelled it.
    if (isSuspiciousLink(path) || isSuspiciousLink(decoded)) return null;
    const absolute = decoded.startsWith("/")
      ? decoded
      : joinPath(parentOf(current.file.path), decoded);
    const resolved = await this.resolver.first(current.sessionId, [normalise(absolute)]);
    if (!resolved) return null;
    try {
      const content = await this.backend.readPreview({ token: resolved.token });
      return content.kind === "image" && content.imageUrl && isLocalImageUrl(content.imageUrl)
        ? content.imageUrl
        : null;
    } catch {
      return null;
    }
  };

  /** Reads what is shown again. */
  refresh = (): void => {
    this.load(true);
  };

  /** Opens an entry of the folder shown. */
  openEntry = async (name: string): Promise<void> => {
    const current = this.current;
    if (current?.kind !== "file") return;
    await this.openPath(current.sessionId, joinPath(current.file.path, name));
  };

  /**
   * Opens a link of a Markdown file: a path relative to the file, with an
   * optional `#L12` for the line. Says so when nothing is there.
   */
  openRelative = async (href: string): Promise<void> => {
    const current = this.current;
    if (current?.kind !== "file") return;
    const [rawPath = "", fragment = ""] = href.split("#", 2);
    let path: string;
    try {
      path = decodeURIComponent(rawPath);
    } catch {
      path = rawPath;
    }
    if (path === "") return;
    // What the file wrote, before it is joined: `\\host\x` is no relative path.
    if (isSuspiciousLink(rawPath) || isSuspiciousLink(path)) {
      this.hint("termx does not open paths on other machines.");
      return;
    }
    const line = /^L(\d+)/.exec(fragment)?.[1];
    const base = path.startsWith("/") ? path : joinPath(parentOf(current.file.path), path);
    await this.openPath(
      current.sessionId,
      normalise(base),
      line === undefined ? undefined : Number(line),
    );
  };

  /** Opens the file of a change in the changes view, as a diff. */
  openChange = (sessionId: SessionId, file: ResolvedPath): void => {
    this.open(sessionId, file, "diff");
  };

  private async openPath(sessionId: SessionId, path: string, line?: number): Promise<void> {
    // Checked here as well as by the resolver: what a file links to is
    // never looked up on another machine.
    if (isNetworkPath(path)) {
      this.hint("termx does not open paths on other machines.");
      return;
    }
    const resolved = await this.resolver.first(sessionId, [path]);
    if (!resolved) {
      this.hint(`Nothing to preview at ${path}.`);
      return;
    }
    this.open(sessionId, line === undefined ? resolved : { ...resolved, line });
  }

  // --- Actions on the file shown -------------------------------------------------

  /** Opens a file in the editor, at its line. */
  openExternally = async (file: ResolvedPath): Promise<void> => {
    try {
      const { opened } = await this.backend.openExternal({
        token: file.token,
        ...(file.line === undefined ? {} : { line: file.line }),
        ...(file.column === undefined ? {} : { column: file.column }),
      });
      this.hint(opened === "vscode" ? "Opened in VS Code." : "Opened in the default application.");
    } catch (error) {
      if (!isCommandError(error)) reportError("preview-open-external", error);
      this.hint(`Could not open ${file.displayPath}: ${describeError(error)}`);
    }
  };

  copyPath = async (file: ResolvedPath): Promise<void> => {
    try {
      await this.backend.writeClipboardText(file.path);
      this.hint("Path copied.");
    } catch (error) {
      reportError("preview-copy-path", error);
      this.hint("Could not copy the path.");
    }
  };

  // --- Loading -------------------------------------------------------------------

  private replaceCurrent(target: PreviewTarget): void {
    const history = [...this.state.history];
    history[this.state.index] = target;
    this.set({ history });
  }

  /**
   * Reads what the current target needs. `again`: it is shown already and
   * changed, so the old value stays until the new one is there.
   */
  private load(again: boolean, retried = false): void {
    const target = this.current;
    const load = ++this.loads;
    const live = () => load === this.loads;
    if (!target) {
      this.watch(null);
      this.set({ content: null, diff: null, changes: null });
      return;
    }

    if (target.kind === "changes") {
      this.watch(null);
      this.set({
        content: null,
        diff: null,
        changes: again && this.state.changes ? this.state.changes : { status: "loading" },
      });
      this.backend.gitRepoChanges({ sessionId: target.sessionId }).then(
        (changes) => {
          if (live())
            this.set({ changes: { status: "ready", value: changes }, ...this.bumped(again) });
        },
        (error: unknown) => {
          if (live()) this.set({ changes: { status: "error", error: toPreviewError(error) } });
        },
      );
      return;
    }

    const { file } = target;
    this.watch(file.kind === "file" ? file.token : null);
    const keep = <T>(value: Loadable<T> | null): Loadable<T> =>
      again && value?.status === "ready" ? value : { status: "loading" };
    const wantDiff = target.mode === "diff";
    this.set({
      changes: null,
      content: keep(this.state.content),
      diff: wantDiff ? keep(this.state.diff) : null,
    });

    const expired = (error: unknown) =>
      isCommandError(error) && (error.kind as string) === "tokenExpired" && !retried;

    this.backend.readPreview({ token: file.token }).then(
      (content) => {
        if (live())
          this.set({
            content: { status: "ready", value: content },
            ...this.bumped(again && !wantDiff),
          });
      },
      (error: unknown) => {
        if (!live()) return;
        if (expired(error)) {
          void this.renew(target, again);
          return;
        }
        this.set({ content: { status: "error", error: toPreviewError(error) } });
      },
    );
    if (!wantDiff) return;
    this.backend.gitFileDiff({ token: file.token }).then(
      (diff) => {
        if (live()) this.set({ diff: { status: "ready", value: diff }, ...this.bumped(again) });
      },
      (error: unknown) => {
        if (!live() || expired(error)) return;
        this.set({ diff: { status: "error", error: toPreviewError(error) } });
      },
    );
  }

  private bumped(again: boolean): Partial<PreviewState> {
    return again ? { revision: this.state.revision + 1 } : {};
  }

  /** The token of the file shown expired: the path is resolved again, once. */
  private async renew(
    target: Extract<PreviewTarget, { kind: "file" }>,
    again: boolean,
  ): Promise<void> {
    this.resolver.invalidate(target.sessionId);
    const renewed = await this.resolver.first(target.sessionId, [target.file.path]);
    if (this.current !== target) return;
    if (!renewed) {
      this.set({
        content: {
          status: "error",
          error: { kind: "notFound", message: "This file no longer exists." },
        },
      });
      return;
    }
    const file: ResolvedPath = {
      ...renewed,
      ...(target.file.line === undefined ? {} : { line: target.file.line }),
      ...(target.file.column === undefined ? {} : { column: target.file.column }),
    };
    this.replaceCurrent({ ...target, file });
    this.load(again, true);
  }

  // --- Watching ------------------------------------------------------------------

  private listen(): void {
    this.listening ??= this.backend
      .onPreviewChanged((token) => {
        const current = this.current;
        if (current?.kind === "file" && current.file.token === token) this.load(true);
      })
      .catch((error: unknown) => {
        reportError("preview-listen", error);
        return () => undefined;
      });
  }

  private watch(token: string | null): void {
    if (token === this.watched) return;
    const previous = this.watched;
    this.watched = token;
    if (previous !== null) void this.backend.unwatchPreview({ token: previous }).catch(ignore);
    if (token !== null) void this.backend.watchPreview({ token }).catch(ignore);
  }

  /** Stops watching and listening. */
  dispose(): void {
    this.watch(null);
    void this.listening?.then((stop) => {
      stop();
    });
    this.listening = null;
  }
}

function sameTarget(a: PreviewTarget, b: PreviewTarget): boolean {
  if (a.kind === "changes" || b.kind === "changes") {
    return a.kind === b.kind && a.sessionId === b.sessionId;
  }
  return a.file.path === b.file.path && a.mode === b.mode;
}

/** What the pane says about a failure to read. */
export function toPreviewError(error: unknown): PreviewError {
  const kind = isCommandError(error) ? (error.kind as string) : null;
  switch (kind) {
    case "notFound":
      return { kind: "notFound", message: "This file no longer exists." };
    case "tooLarge":
      return { kind: "tooLarge", message: "This file is too large to preview." };
    case "notPermitted":
    case "permissionDenied":
      return { kind: "notPermitted", message: "termx may not show this file." };
    default:
      return { kind: "other", message: describeError(error) };
  }
}

function separatorOf(path: string): string {
  return path.includes("\\") && !path.includes("/") ? "\\" : "/";
}

/** `dir` and `name` joined with the separator `dir` uses. */
export function joinPath(dir: string, name: string): string {
  const separator = separatorOf(dir);
  return dir.endsWith("/") || dir.endsWith("\\") ? `${dir}${name}` : `${dir}${separator}${name}`;
}

/** The folder of a path. */
export function parentOf(path: string): string {
  const index = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return index <= 0 ? path.slice(0, index + 1) || "/" : path.slice(0, index);
}

/**
 * `a/./b/../c` as `a/c`. Never climbs above the root, and drops empty
 * parts after the first, so the result never holds `//`: joining cannot
 * turn a local path into one on another machine.
 */
export function normalise(path: string): string {
  const separator = separatorOf(path);
  const [head = "", ...rest] = path.split(/[/\\]/);
  const out: string[] = [head];
  for (const part of rest) {
    if (part === "." || part === "") continue;
    if (part === "..") {
      if (out.length > 1) out.pop();
      // Above a relative start, `..` is kept; above the root it is nothing.
      else if (head !== "" && !/^[A-Za-z]:$/.test(head)) out.push(part);
      continue;
    }
    out.push(part);
  }
  return out.length === 1 && head === "" ? separator : out.join(separator);
}

function ignore(): void {
  // Logged where it failed.
}

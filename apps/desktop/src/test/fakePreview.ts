import type { PreviewBackend } from "../filePreview/backend";
import type {
  PreviewOpenRequested,
  GitChangedFile,
  CommandError,
  GitFileDiff,
  PathResolution,
  FilePreview,
  GitRepoChanges,
  ResolvedPath,
} from "../lib/ipc";

/**
 * The preview commands of the Rust side, as far as the interface can
 * tell: files a test puts there, answers recorded, changes fired on demand.
 */

export function resolved(path: string, extra: Partial<ResolvedPath> = {}): ResolvedPath {
  return {
    path: `/repo/${path}`,
    displayPath: path,
    kind: "file",
    token: `t:${path}`,
    ...extra,
    outside: extra.outside ?? false,
  };
}

export function content(path: string, extra: Partial<FilePreview> = {}): FilePreview {
  return {
    path: `/repo/${path}`,
    displayPath: path,
    kind: "code",
    language: "typescript",
    text: "const a = 1;\n",
    truncated: false,
    sizeBytes: 13,
    modifiedAt: 0,
    ...extra,
    lossy: extra.lossy ?? false,
  };
}

export function commandError(kind: string, message = kind): CommandError {
  return { command: "test", kind: kind as CommandError["kind"], message };
}

export interface FakePreviewOptions {
  /** Paths that exist, as `resolvePaths` gets them. */
  files?: Record<string, ResolvedPath>;
  /** What `readPreview` returns for a token, or throws. */
  contents?: Record<string, FilePreview | CommandError>;
  /** What `peekPreview` returns for a token, or throws; `contents` when absent. */
  peeks?: Record<string, FilePreview | CommandError>;
  /** The bytes `readPdf` returns for a token, or what it throws. */
  pdfs?: Record<string, ArrayBuffer | CommandError>;
  diffs?: Record<string, GitFileDiff | CommandError>;
  changes?: GitRepoChanges | CommandError;
}

export function fakePreview(options: FakePreviewOptions = {}) {
  const state = {
    files: { ...options.files },
    contents: { ...options.contents },
    peeks: { ...options.peeks },
    pdfs: { ...options.pdfs },
    diffs: { ...options.diffs },
    changes: options.changes,
  };
  const calls: { command: keyof PreviewBackend; args: unknown }[] = [];
  let changed: ((token: string) => void) | null = null;
  let unwatched: ((token: string) => void) | null = null;
  let openRequested: ((request: PreviewOpenRequested) => void) | null = null;

  const answer = <T>(value: T | CommandError | undefined, what: string): Promise<T> => {
    if (value === undefined) {
      // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors
      return Promise.reject(commandError("notFound", `no ${what}`));
    }
    if (typeof value === "object" && value !== null && "kind" in value && "command" in value) {
      // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors
      return Promise.reject(value);
    }
    return Promise.resolve(value as T);
  };

  const backend: PreviewBackend = {
    resolvePaths: (request) => {
      calls.push({ command: "resolvePaths", args: request });
      return Promise.resolve(
        request.candidates.map((candidate): PathResolution => ({
          candidate,
          resolved: state.files[candidate] ?? null,
        })),
      );
    },
    readPreview: (request) => {
      calls.push({ command: "readPreview", args: request });
      return answer(state.contents[request.token], `content for ${request.token}`);
    },
    peekPreview: (request) => {
      calls.push({ command: "peekPreview", args: request });
      return answer(
        state.peeks[request.token] ?? state.contents[request.token],
        `peek for ${request.token}`,
      );
    },
    readPdf: (request) => {
      calls.push({ command: "readPdf", args: request });
      return answer(state.pdfs[request.token], `pdf for ${request.token}`);
    },
    gitFileDiff: (request) => {
      calls.push({ command: "gitFileDiff", args: request });
      return answer(state.diffs[request.token], `diff for ${request.token}`);
    },
    gitRepoChanges: (request) => {
      calls.push({ command: "gitRepoChanges", args: request });
      return answer(state.changes, "changes");
    },
    openExternal: (request) => {
      calls.push({ command: "openExternal", args: request });
      return Promise.resolve({ opened: "vscode" as const });
    },
    watchPreview: (request) => {
      calls.push({ command: "watchPreview", args: request });
      return Promise.resolve();
    },
    unwatchPreview: (request) => {
      calls.push({ command: "unwatchPreview", args: request });
      return Promise.resolve();
    },
    onPreviewUnwatched: (handler) => {
      unwatched = handler;
      return Promise.resolve(() => {
        unwatched = null;
      });
    },
    onPreviewOpenRequested: (handler) => {
      openRequested = handler;
      return Promise.resolve(() => {
        openRequested = null;
      });
    },
    onPreviewChanged: (handler) => {
      changed = handler;
      return Promise.resolve(() => {
        changed = null;
      });
    },
    openExternalUrl: (url) => {
      calls.push({ command: "openExternalUrl", args: url });
      return Promise.resolve();
    },
    writeClipboardText: (text) => {
      calls.push({ command: "writeClipboardText", args: text });
      return Promise.resolve();
    },
  };

  return {
    backend,
    state,
    calls,
    /** A program in a session asks to show a file (`termx open`). */
    requestOpen: (request: PreviewOpenRequested) => {
      if (!openRequested) throw new Error("nobody listens to preview-open-requested");
      openRequested(request);
    },
    callsOf: (command: keyof PreviewBackend) =>
      calls.filter((call) => call.command === command).map((call) => call.args),
    /** The Rust side saw the file of `token` change. */
    fireChanged: (token: string) => {
      changed?.(token);
    },
    /** The Rust side stopped watching `token` on its own. */
    fireUnwatched: (token: string) => {
      unwatched?.(token);
    },
  };
}

export function changedFile(
  path: string,
  status: GitChangedFile["status"],
  extra: Partial<GitChangedFile> = {},
): GitChangedFile {
  return { path, status, token: `c:${path}`, ...extra };
}

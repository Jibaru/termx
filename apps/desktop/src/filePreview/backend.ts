import * as ipc from "../lib/ipc";

/**
 * The commands of links and the preview pane, in one place: the window goes
 * through this object, never through `ipc.ts` directly, so that tests swap
 * every command at once.
 */
export interface PreviewBackend {
  resolvePaths: typeof ipc.resolvePaths;
  readPreview: typeof ipc.readPreview;
  peekPreview: typeof ipc.peekPreview;
  readPdf: typeof ipc.readPdf;
  gitFileDiff: typeof ipc.gitFileDiff;
  gitRepoChanges: typeof ipc.gitRepoChanges;
  openExternal: typeof ipc.openExternal;
  watchPreview: typeof ipc.watchPreview;
  unwatchPreview: typeof ipc.unwatchPreview;
  onPreviewChanged: typeof ipc.onPreviewChanged;
  onPreviewUnwatched: typeof ipc.onPreviewUnwatched;
  onPreviewOpenRequested: typeof ipc.onPreviewOpenRequested;
  openExternalUrl: typeof ipc.openExternalUrl;
  writeClipboardText: typeof ipc.writeClipboardText;
}

/** What `NO_PREVIEW` rejects with. */
export class PreviewUnavailableError extends Error {
  constructor() {
    super("this window has no preview");
    this.name = "PreviewUnavailableError";
  }
}

function unavailable(): Promise<never> {
  return Promise.reject(new PreviewUnavailableError());
}

/**
 * No preview: paths are never found, so nothing is underlined. The default
 * where no backend is given.
 */
export const NO_PREVIEW: PreviewBackend = {
  resolvePaths: ({ candidates }) =>
    Promise.resolve(candidates.map((candidate) => ({ candidate, resolved: null }))),
  readPreview: unavailable,
  peekPreview: unavailable,
  readPdf: unavailable,
  gitFileDiff: unavailable,
  gitRepoChanges: unavailable,
  openExternal: unavailable,
  watchPreview: () => Promise.resolve(),
  unwatchPreview: () => Promise.resolve(),
  onPreviewChanged: () => Promise.resolve(() => undefined),
  onPreviewUnwatched: () => Promise.resolve(() => undefined),
  onPreviewOpenRequested: () => Promise.resolve(() => undefined),
  openExternalUrl: unavailable,
  writeClipboardText: unavailable,
};

/** The real commands, on the Rust side. */
export const TAURI_PREVIEW: PreviewBackend = {
  resolvePaths: ipc.resolvePaths,
  readPreview: ipc.readPreview,
  peekPreview: ipc.peekPreview,
  readPdf: ipc.readPdf,
  gitFileDiff: ipc.gitFileDiff,
  gitRepoChanges: ipc.gitRepoChanges,
  openExternal: ipc.openExternal,
  watchPreview: ipc.watchPreview,
  unwatchPreview: ipc.unwatchPreview,
  onPreviewChanged: ipc.onPreviewChanged,
  onPreviewUnwatched: ipc.onPreviewUnwatched,
  onPreviewOpenRequested: ipc.onPreviewOpenRequested,
  openExternalUrl: ipc.openExternalUrl,
  writeClipboardText: ipc.writeClipboardText,
};

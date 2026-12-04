import { type KeyboardEvent, lazy, type ReactNode, Suspense, useState } from "react";

import {
  BackIcon,
  ChangesIcon,
  CloseIcon,
  CopyIcon,
  DiffIcon,
  ExternalIcon,
  FileIcon,
  FolderIcon,
  ForwardIcon,
  RefreshIcon,
  SearchIcon,
  WarningIcon,
  WrapIcon,
} from "../icons/glyphs";
import type { GitChangedFile, FilePreview, ResolvedPath, SessionId } from "../lib/ipc";
import { isBoolean, readPref, writePref } from "../lib/prefs";
import { useShortcut, useWorkbench, useWorkbenchContext, withShortcut } from "../workspace/context";
import { CodeView } from "./CodeView";
import { formatSize } from "./format";
import {
  joinPath,
  type Loadable,
  type PreviewError,
  type PreviewState,
  type PreviewStore,
  type PreviewTarget,
} from "./previewStore";
import { PdfView } from "./PdfView";
import { ChangesView, DiffView, DirectoryView, ImageView } from "./PreviewViews";
import { usePreview } from "./usePreview";

/** Loaded the first time a Markdown file is previewed. */
const MarkdownView = lazy(() => import("./MarkdownView"));

const WRAP_PREF = "previewWrap";

/**
 * The preview pane, on the right of the window: one file, folder or diff
 * at a time, or the changes of a repository, with the way back to what it
 * showed before.
 */
export function PreviewPane() {
  const workbench = useWorkbench();
  const { preview } = workbench;
  const state = usePreview();
  const target = preview.current;
  const [wrap, setWrap] = useState(() => readPref(WRAP_PREF, false, isBoolean));
  const [markdownSource, setMarkdownSource] = useState(false);
  const toggleShortcut = useShortcut("togglePreview");
  const findShortcut = useShortcut("findInPreview");

  const close = () => {
    preview.show(false);
    workbench.returnFocus();
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key !== "Escape" || event.defaultPrevented) return;
    if (event.target instanceof HTMLInputElement) return;
    event.preventDefault();
    workbench.returnFocus();
  };

  return (
    <aside
      className="preview-pane"
      aria-label="Preview"
      data-testid="preview-pane"
      tabIndex={-1}
      onKeyDown={onKeyDown}
    >
      <header className="preview-header">
        <button
          type="button"
          className="icon-button"
          aria-label="Back"
          title="Back"
          disabled={!preview.canGoBack}
          onClick={preview.back}
        >
          <BackIcon />
        </button>
        <button
          type="button"
          className="icon-button"
          aria-label="Forward"
          title="Forward"
          disabled={!preview.canGoForward}
          onClick={preview.forward}
        >
          <ForwardIcon />
        </button>
        {target ? <Title target={target} /> : <span className="preview-title">Preview</span>}
        <span className="preview-actions">
          {target?.kind === "file" && (
            <FileActions
              target={target}
              content={state.content}
              wrap={wrap}
              markdownSource={markdownSource}
              findShortcut={findShortcut}
              onWrap={() => {
                setWrap(!wrap);
                writePref(WRAP_PREF, !wrap);
              }}
              onMarkdownSource={() => {
                setMarkdownSource(!markdownSource);
              }}
            />
          )}
          {target && (
            <button
              type="button"
              className="icon-button"
              aria-label="Refresh"
              title="Refresh"
              onClick={preview.refresh}
            >
              <RefreshIcon />
            </button>
          )}
          <button
            type="button"
            className="icon-button"
            data-testid="preview-close"
            aria-label={withShortcut("Close the preview", toggleShortcut)}
            title={withShortcut("Close the preview", toggleShortcut)}
            onClick={close}
          >
            <CloseIcon />
          </button>
        </span>
      </header>
      <div className="preview-body">
        {target?.kind === "file" && target.file.outside && (
          <div className="preview-note preview-warning" role="alert" data-testid="preview-outside">
            <WarningIcon tone="warning" />
            <span>
              Outside the folders of this session and its project:{" "}
              <code className="preview-location">{target.file.path}</code>
            </span>
          </div>
        )}
        {state.liveStopped && (
          <div className="preview-note" role="status" data-testid="preview-live-stopped">
            <span>Live refresh stopped: this preview no longer follows the file.</span>
            <button type="button" className="button button-small" onClick={preview.refresh}>
              Refresh
            </button>
          </div>
        )}
        {target ? (
          <Body
            store={preview}
            state={state}
            target={target}
            wrap={wrap}
            markdownSource={markdownSource}
          />
        ) : (
          <EmptyPreview />
        )}
      </div>
    </aside>
  );
}

function Title({ target }: { target: PreviewTarget }) {
  if (target.kind === "changes") {
    return (
      <span className="preview-title">
        <ChangesIcon />
        <span>Changes</span>
      </span>
    );
  }
  const { file } = target;
  return (
    <span className="preview-title" title={file.path}>
      {file.kind === "directory" ? <FolderIcon /> : <FileIcon />}
      <span className="preview-path" dir="auto">
        {file.displayPath}
      </span>
      {file.line !== undefined && (
        <span className="preview-line">
          :{file.line}
          {file.column !== undefined ? `:${String(file.column)}` : ""}
        </span>
      )}
      {target.mode === "diff" && <span className="preview-badge">diff</span>}
    </span>
  );
}

function FileActions({
  target,
  content,
  wrap,
  markdownSource,
  findShortcut,
  onWrap,
  onMarkdownSource,
}: {
  target: Extract<PreviewTarget, { kind: "file" }>;
  content: Loadable<FilePreview> | null;
  wrap: boolean;
  markdownSource: boolean;
  findShortcut: string | null;
  onWrap: () => void;
  onMarkdownSource: () => void;
}) {
  const { preview } = useWorkbench();
  const kind = content?.status === "ready" ? content.value.kind : null;
  const textual =
    target.mode === "content" &&
    (kind === "code" || kind === "text" || (kind === "markdown" && markdownSource));
  const isFile = target.file.kind === "file";
  return (
    <>
      {isFile && (
        <button
          type="button"
          className="icon-button"
          data-testid="preview-diff"
          aria-pressed={target.mode === "diff"}
          aria-label={target.mode === "diff" ? "Show the file" : "Show the diff"}
          title={target.mode === "diff" ? "Show the file" : "Show the diff against Git"}
          onClick={() => {
            preview.setMode(target.mode === "diff" ? "content" : "diff");
          }}
        >
          <DiffIcon />
        </button>
      )}
      {target.mode === "content" && kind === "markdown" && (
        <button
          type="button"
          className="icon-button preview-text-button"
          aria-pressed={markdownSource}
          aria-label={markdownSource ? "Show it rendered" : "Show the source"}
          title={markdownSource ? "Show it rendered" : "Show the source"}
          onClick={onMarkdownSource}
        >
          {"</>"}
        </button>
      )}
      {textual && (
        <>
          <button
            type="button"
            className="icon-button"
            aria-pressed={wrap}
            aria-label="Wrap long lines"
            title="Wrap long lines"
            onClick={onWrap}
          >
            <WrapIcon />
          </button>
          <button
            type="button"
            className="icon-button"
            aria-label={withShortcut("Find in the file", findShortcut)}
            title={withShortcut("Find in the file", findShortcut)}
            onClick={preview.requestFind}
          >
            <SearchIcon />
          </button>
        </>
      )}
      <button
        type="button"
        className="icon-button"
        aria-label="Copy the path"
        title="Copy the path"
        onClick={() => void preview.copyPath(target.file)}
      >
        <CopyIcon />
      </button>
      {isFile && <OpenExternally file={target.file} />}
    </>
  );
}

function OpenExternally({ file, asButton = false }: { file: ResolvedPath; asButton?: boolean }) {
  const { preview } = useWorkbench();
  const sessionId = preview.current?.sessionId;
  const label =
    file.line === undefined
      ? "Open in the editor"
      : `Open in the editor at line ${String(file.line)}`;
  if (asButton) {
    return (
      <button
        type="button"
        className="button"
        onClick={() => void preview.openExternally(file, sessionId)}
      >
        <ExternalIcon size={12} />
        {label}
      </button>
    );
  }
  return (
    <button
      type="button"
      className="icon-button"
      data-testid="preview-open-external"
      aria-label={label}
      title={label}
      onClick={() => void preview.openExternally(file, sessionId)}
    >
      <ExternalIcon />
    </button>
  );
}

function Body({
  store,
  state,
  target,
  wrap,
  markdownSource,
}: {
  store: PreviewStore;
  state: PreviewState;
  target: PreviewTarget;
  wrap: boolean;
  markdownSource: boolean;
}) {
  if (target.kind === "changes") {
    return (
      <Loaded value={state.changes}>
        {(changes) => (
          <ChangesView
            changes={changes}
            onOpen={(file) => {
              store.openChange(target.sessionId, changedPath(changes.root, file));
            }}
          />
        )}
      </Loaded>
    );
  }

  const { file } = target;
  if (target.mode === "diff") {
    return (
      <Loaded value={state.diff} file={file}>
        {(diff) => <DiffView diff={diff} />}
      </Loaded>
    );
  }
  return (
    <Loaded value={state.content} file={file}>
      {(content) => (
        <Content
          key={file.path}
          store={store}
          content={content}
          file={file}
          sessionId={target.sessionId}
          revision={state.revision}
          findRequest={state.findRequest}
          wrap={wrap}
          markdownSource={markdownSource}
        />
      )}
    </Loaded>
  );
}

function Content({
  store,
  content,
  file,
  sessionId,
  revision,
  findRequest,
  wrap,
  markdownSource,
}: {
  store: PreviewStore;
  content: FilePreview;
  file: ResolvedPath;
  sessionId: SessionId;
  revision: number;
  findRequest: number;
  wrap: boolean;
  markdownSource: boolean;
}) {
  // The search opens for the requests made while this file is shown.
  const [findBase] = useState(findRequest);
  const code = (language?: string) => (
    <CodeView
      text={content.text ?? ""}
      {...(language === undefined ? {} : { language })}
      {...(file.line === undefined ? {} : { line: file.line })}
      revision={revision}
      wrap={wrap}
      findRequest={findRequest - findBase}
      label={`Contents of ${content.displayPath}`}
    />
  );

  let view: ReactNode;
  switch (content.kind) {
    case "markdown":
      view = markdownSource ? (
        code("markdown")
      ) : (
        <Suspense fallback={<p className="preview-message">Loading…</p>}>
          <MarkdownView
            text={content.text ?? ""}
            onOpenRelative={(href) => void store.openRelative(href)}
            onOpenExternal={(url) => {
              store.backend.openExternalUrl(url).catch(() => undefined);
            }}
            resolveImage={store.imageFor}
          />
        </Suspense>
      );
      break;
    case "code":
      view = code(content.language);
      break;
    case "text":
      view = code();
      break;
    case "image":
      view = <ImageView content={content} />;
      break;
    case "pdf":
      view = (
        <PdfView
          // A new document, or the same one changed on disk: drawn afresh
          // from its first page, the one before released.
          key={`${file.token}:${String(revision)}`}
          backend={store.backend}
          content={content}
          token={file.token}
          sessionId={sessionId}
          revision={revision}
          allowOutside={file.outside}
        />
      );
      break;
    case "directory":
      view = <DirectoryView content={content} onOpen={(name) => void store.openEntry(name)} />;
      break;
    default:
      // `binary`, and any kind this version does not know.
      view = (
        <div className="preview-message">
          <p>This file is not text, and termx cannot show it.</p>
          <OpenExternally file={file} asButton />
        </div>
      );
  }

  return (
    <>
      {content.lossy && (
        <div className="preview-note" role="status" data-testid="preview-lossy">
          Some bytes of this file are not valid text: they are shown as �.
        </div>
      )}
      {content.encoding && content.encoding !== "utf8" && (
        <div className="preview-note" role="status" data-testid="preview-encoding">
          Read as {content.encoding === "utf16le" ? "UTF-16 LE" : "UTF-16 BE"}.
        </div>
      )}
      {content.truncated &&
        content.kind !== "directory" &&
        content.kind !== "image" &&
        content.kind !== "pdf" && (
          <div className="preview-note" role="status">
            Only the beginning of this file is shown ({formatSize(content.sizeBytes)} in all).
            <OpenExternally file={file} asButton />
          </div>
        )}
      {view}
    </>
  );
}

/** A value being read: what it is once there, and what to say until then. */
function Loaded<T>({
  value,
  file,
  children,
}: {
  value: Loadable<T> | null;
  file?: ResolvedPath;
  children: (value: T) => ReactNode;
}) {
  if (value === null || value.status === "loading") {
    return (
      <p className="preview-message" role="status">
        Loading…
      </p>
    );
  }
  if (value.status === "error") return <PreviewFailure error={value.error} file={file} />;
  return children(value.value);
}

function PreviewFailure({ error, file }: { error: PreviewError; file: ResolvedPath | undefined }) {
  return (
    <div
      className="preview-message"
      role="alert"
      data-testid="preview-error"
      data-kind={error.kind}
    >
      <p>{error.message}</p>
      {file && error.kind !== "notFound" && file.kind === "file" && (
        <OpenExternally file={file} asButton />
      )}
    </div>
  );
}

function EmptyPreview() {
  const workbench = useWorkbench();
  const changes = useShortcut("openChanges");
  const last = useShortcut("previewLastPath");
  const { platform } = useWorkbenchContext();
  const click = platform === "macos" ? "Cmd+click" : "Ctrl+click";
  return (
    <div className="preview-empty" data-testid="preview-empty">
      <p>{click} a file path in a terminal to preview it here.</p>
      <button
        type="button"
        className="button"
        onClick={() => {
          void workbench.previewLastPath();
        }}
      >
        {withShortcut("Preview the last file path", last)}
      </button>
      <button
        type="button"
        className="button"
        onClick={() => {
          workbench.openChanges();
        }}
      >
        {withShortcut("Show the changes of this repository", changes)}
      </button>
    </div>
  );
}

/** The file of a change, as a path the preview opens. */
function changedPath(root: string, file: GitChangedFile): ResolvedPath {
  return {
    path: joinPath(root, file.path),
    displayPath: file.path,
    kind: "file",
    outside: false,
    token: file.token,
  };
}

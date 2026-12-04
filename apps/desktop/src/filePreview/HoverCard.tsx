import {
  lazy,
  type ReactNode,
  Suspense,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { createPortal } from "react-dom";

import { FileIcon, FolderIcon, PreviewPaneIcon, SymlinkIcon, WarningIcon } from "../icons/glyphs";
import { linkModifier } from "../links/fileLinkProvider";
import type { ResolvedPath } from "../lib/ipc";
import { useWorkbench, useWorkbenchContext } from "../workspace/context";
import { formatModified, formatSize } from "./format";
import { highlightLines } from "./highlight";
import type { HoverView } from "./hoverContent";
import {
  CARD_OFFSET,
  type HoverContent,
  type HoverStore,
  placeCard,
  type Point,
} from "./hoverStore";

/** Loaded the first time a Markdown file is shown in the card (or the pane). */
const MarkdownView = lazy(() => import("./MarkdownView"));

/**
 * The card shown when the pointer rests on a path in a terminal: a quick
 * look at the file, next to the pointer, inside the window.
 *
 * It never takes the keyboard: the terminal keeps the focus, a press on the
 * card does not move it, and nothing in it is focused on its own. Escape
 * closes it (and is not passed to the program in the terminal); any other
 * key, a click elsewhere, a scroll or the window losing the focus close it
 * as well. It is a non-modal `dialog`, since it holds a button.
 */
export function HoverCard() {
  const { hover } = useWorkbench();
  const state = useSyncExternalStore(hover.subscribe, hover.getState);
  if (state.status !== "shown") return null;
  return createPortal(
    <Card
      key={`${state.sessionId}:${state.target.token}`}
      store={hover}
      target={state.target}
      point={state.point}
      content={state.content}
    />,
    document.body,
  );
}

const MODIFIERS = new Set(["Shift", "Control", "Alt", "Meta", "CapsLock", "Fn", "OS", "Hyper"]);

function Card({
  store,
  target,
  point,
  content,
}: {
  store: HoverStore;
  target: ResolvedPath;
  point: Point;
  content: HoverContent;
}) {
  const card = useRef<HTMLDivElement>(null);
  const [position, setPosition] = useState<{ left: number; top: number } | null>(null);
  const { platform } = useWorkbenchContext();

  // Placed once its size is known, and again when its content changes it.
  useLayoutEffect(() => {
    const element = card.current;
    if (!element) return;
    const place = () => {
      const rect = element.getBoundingClientRect();
      setPosition(
        placeCard(
          point,
          { width: rect.width, height: rect.height },
          { width: window.innerWidth, height: window.innerHeight },
        ),
      );
    };
    place();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(place);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [point]);

  useEffect(() => {
    const inside = (event: Event) =>
      event.target instanceof Node && card.current?.contains(event.target) === true;
    const onKey = (event: KeyboardEvent) => {
      if (MODIFIERS.has(event.key)) return;
      if (event.key === "Escape") {
        // For the card only: the program in the terminal never sees it.
        event.preventDefault();
        event.stopPropagation();
      }
      store.dismiss();
    };
    const onPointer = (event: Event) => {
      if (!inside(event)) store.dismiss();
    };
    const onWheel = (event: Event) => {
      if (!inside(event)) store.dismiss();
    };
    const onBlur = () => {
      store.dismiss();
    };
    // Where the pointer is decides, on every move, before any element sees
    // it: enter and leave events can be missed (xterm.js not telling the
    // link, a card appearing under a pointer that does not move).
    const onMove = (event: MouseEvent) => {
      store.pointerAt(event.clientX, event.clientY, inside(event));
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("pointermove", onMove, { capture: true, passive: true });
    window.addEventListener("mousemove", onMove, { capture: true, passive: true });
    window.addEventListener("pointerdown", onPointer, true);
    window.addEventListener("wheel", onWheel, { capture: true, passive: true });
    window.addEventListener("blur", onBlur);
    window.addEventListener("resize", onBlur);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("pointermove", onMove, { capture: true });
      window.removeEventListener("mousemove", onMove, { capture: true });
      window.removeEventListener("pointerdown", onPointer, true);
      window.removeEventListener("wheel", onWheel, { capture: true });
      window.removeEventListener("blur", onBlur);
      window.removeEventListener("resize", onBlur);
    };
  }, [store]);

  const keys = linkModifier(platform);
  return (
    <div
      ref={card}
      className="hover-card"
      role="dialog"
      aria-modal="false"
      aria-label={`Quick preview of ${target.displayPath}`}
      data-testid="hover-card"
      data-status={content.status}
      data-kind={content.status === "ready" ? content.view.kind : undefined}
      style={
        position
          ? { left: `${String(position.left)}px`, top: `${String(position.top)}px` }
          : {
              left: `${String(point.x + CARD_OFFSET.x)}px`,
              top: `${String(point.y + CARD_OFFSET.y)}px`,
            }
      }
      data-placed={position ? "true" : "false"}
      onPointerEnter={store.cardEnter}
      onPointerLeave={store.cardLeave}
      // The terminal keeps the keyboard: pressing the card focuses nothing.
      onMouseDown={(event) => {
        event.preventDefault();
      }}
    >
      <header className="hover-card-header">
        {target.kind === "directory" ? <FolderIcon size={12} /> : <FileIcon size={12} />}
        <span className="hover-card-path" dir="auto" title={target.path}>
          {target.displayPath}
          {target.line !== undefined && (
            <span className="hover-card-line">
              :{target.line}
              {target.column !== undefined ? `:${String(target.column)}` : ""}
            </span>
          )}
        </span>
      </header>
      <div className="hover-card-body">
        <Body content={content} target={target} previewKey={keys.preview} />
      </div>
      <footer className="hover-card-footer">
        <button
          type="button"
          className="hover-card-action"
          tabIndex={-1}
          data-testid="hover-card-open"
          onClick={store.openShownInPane}
        >
          <PreviewPaneIcon size={12} />
          Open in preview pane
        </button>
        <span className="hover-card-hint">{keys.preview}</span>
      </footer>
    </div>
  );
}

function Body({
  content,
  target,
  previewKey,
}: {
  content: HoverContent;
  target: ResolvedPath;
  previewKey: string;
}) {
  switch (content.status) {
    case "loading":
      return (
        <p className="hover-card-quiet" role="status">
          Loading…
        </p>
      );
    case "outside":
      return (
        <p className="hover-card-quiet" data-testid="hover-card-outside">
          <WarningIcon size={12} tone="warning" /> Outside the folders of this session: termx shows
          it only when you {previewKey} it.
        </p>
      );
    case "error":
      return (
        <p
          className="hover-card-quiet"
          data-testid="hover-card-error"
          data-kind={content.error.kind}
        >
          {content.error.message}
        </p>
      );
    case "ready":
      return <View view={content.view} target={target} />;
  }
}

function Meta({ children }: { children: ReactNode }) {
  return <p className="hover-card-meta">{children}</p>;
}

function join(...parts: (string | false | undefined)[]): string {
  return parts.filter(Boolean).join(" · ");
}

function View({ view, target }: { view: HoverView; target: ResolvedPath }) {
  switch (view.kind) {
    case "image":
      return (
        <>
          {view.url ? (
            <div className="hover-card-media">
              <img
                className="image-checkerboard"
                src={view.url}
                alt=""
                decoding="async"
                draggable={false}
              />
            </div>
          ) : (
            <p className="hover-card-quiet">Too large for a quick look: open it in the pane.</p>
          )}
          <Meta>
            {join(
              view.typeLabel,
              view.dimensions &&
                `${String(view.dimensions.width)} × ${String(view.dimensions.height)}`,
              formatSize(view.sizeBytes),
            )}
          </Meta>
        </>
      );
    case "pdf":
      return (
        <>
          {view.thumbnail ? (
            <div className="hover-card-media hover-card-page">
              <img
                src={view.thumbnail.url}
                alt=""
                width={view.thumbnail.width}
                height={view.thumbnail.height}
                draggable={false}
              />
            </div>
          ) : (
            <p className="hover-card-quiet">
              {view.problem ??
                (view.tooLarge
                  ? "Too large for a quick look: open it in the pane."
                  : "The first page could not be drawn.")}
            </p>
          )}
          <Meta>
            {join(
              "PDF document",
              view.thumbnail &&
                `${String(view.thumbnail.pages)} ${view.thumbnail.pages === 1 ? "page" : "pages"}`,
              formatSize(view.sizeBytes),
            )}
          </Meta>
        </>
      );
    case "code":
      return <CodeExcerpt view={view} />;
    case "markdown":
      return (
        <div className="hover-card-markdown">
          <Suspense fallback={<p className="hover-card-quiet">Loading…</p>}>
            <MarkdownView
              text={view.text}
              onOpenRelative={ignore}
              onOpenExternal={ignore}
              resolveImage={noImage}
            />
          </Suspense>
          {view.more && <p className="hover-card-more">…</p>}
        </div>
      );
    case "media":
      return (
        <>
          <p className="hover-card-quiet">
            {view.media === "video" ? "A video" : "A sound"}: termx does not play it here.
          </p>
          <Meta>
            {join(view.typeLabel, formatSize(view.sizeBytes), formatModified(view.modifiedAt))}
          </Meta>
        </>
      );
    case "directory":
      return view.entries.length === 0 ? (
        <p className="hover-card-quiet">This folder is empty.</p>
      ) : (
        <ul className="hover-card-entries" aria-label={`Contents of ${target.displayPath}`}>
          {view.entries.map((entry) => (
            <li key={entry.name} data-kind={entry.kind}>
              {entry.kind === "directory" ? (
                <FolderIcon size={12} />
              ) : entry.kind === "symlink" ? (
                <SymlinkIcon size={12} />
              ) : (
                <FileIcon size={12} />
              )}
              <span dir="auto">
                {entry.name}
                {entry.kind === "directory" ? "/" : ""}
              </span>
            </li>
          ))}
          {view.more && <li className="hover-card-more">…</li>}
        </ul>
      );
    case "file":
      return (
        <dl className="hover-card-facts">
          <dt>Type</dt>
          <dd>{view.typeLabel}</dd>
          <dt>Size</dt>
          <dd>{formatSize(view.sizeBytes)}</dd>
          {view.modifiedAt > 0 && (
            <>
              <dt>Modified</dt>
              <dd>{formatModified(view.modifiedAt)}</dd>
            </>
          )}
        </dl>
      );
  }
}

/** The lines of a file, highlighted once highlight.js is there, plain until then. */
function CodeExcerpt({ view }: { view: Extract<HoverView, { kind: "code" }> }) {
  const [html, setHtml] = useState<string[] | null>(null);
  useEffect(() => {
    let live = true;
    if (!view.language) return;
    void highlightLines(view.text, view.language).then((lines) => {
      if (live && lines)
        setHtml(lines.slice(view.firstLine - 1, view.firstLine - 1 + view.lines.length));
    });
    return () => {
      live = false;
    };
  }, [view]);
  if (view.lines.length === 0 || (view.lines.length === 1 && view.lines[0] === "")) {
    return <p className="hover-card-quiet">This file is empty.</p>;
  }
  const width = String(view.firstLine + view.lines.length - 1).length;
  return (
    <pre className="hover-card-code" data-testid="hover-card-code">
      {view.lines.map((line, index) => {
        const number = view.firstLine + index;
        const highlighted = html?.[index];
        return (
          <div
            key={number}
            className="hover-card-code-line"
            {...(number === view.markedLine ? { "data-marked": "true" } : {})}
          >
            <span className="hover-card-code-number" aria-hidden="true">
              {String(number).padStart(width, " ")}
            </span>
            {highlighted === undefined ? (
              <code>{line}</code>
            ) : (
              // highlight.js escapes the text and only adds spans (see highlight.ts).
              <code dangerouslySetInnerHTML={{ __html: highlighted }} />
            )}
          </div>
        );
      })}
      {view.more && <div className="hover-card-more">…</div>}
    </pre>
  );
}

function ignore(): void {
  // Links of a Markdown file do nothing in the card: the pane follows them.
}

function noImage(): Promise<{ kind: "none" }> {
  // No image of a Markdown file is loaded on hover.
  return Promise.resolve({ kind: "none" });
}

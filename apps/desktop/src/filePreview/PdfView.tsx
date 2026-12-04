import { type KeyboardEvent, useEffect, useRef, useState } from "react";

import { BackIcon, ForwardIcon } from "../icons/glyphs";
import type { FilePreview, SessionId } from "../lib/ipc";
import type { PreviewBackend } from "./backend";
import { formatSize } from "./format";
import { toPreviewError } from "./previewStore";
import type { PdfDocument } from "./pdf";

/** The zoom levels, as a factor of the width that fits the pane. */
const ZOOM_STEPS = [0.5, 0.75, 1, 1.25, 1.5, 2, 3, 4] as const;
const FIT = 2;

type Loaded =
  | { status: "loading" }
  | { status: "ready"; document: PdfDocument }
  | { status: "error"; message: string };

/** Opens a PDF document. Tests give their own. */
export type PdfOpener = (bytes: ArrayBuffer) => Promise<PdfDocument>;

const openWithPdfJs: PdfOpener = async (bytes) => {
  const { openPdf } = await import("./pdf");
  return openPdf(bytes);
};

/**
 * A PDF document in the preview pane: one page at a time, drawn by pdf.js
 * into a canvas, with the way to the other pages and a zoom. Its bytes are
 * read by token, like every file of the preview; it is read again when the
 * file changes on disk (`revision`).
 */
export function PdfView({
  backend,
  content,
  token,
  sessionId,
  revision,
  allowOutside = false,
  open = openWithPdfJs,
}: {
  backend: Pick<PreviewBackend, "readPdf">;
  content: FilePreview;
  token: string;
  sessionId: SessionId;
  revision: number;
  /** The file is outside the session, and the user clicked it open. */
  allowOutside?: boolean;
  open?: PdfOpener;
}) {
  const [loaded, setLoaded] = useState<Loaded>({ status: "loading" });
  const [page, setPage] = useState(1);
  /** What is typed in the page field, while it is edited. */
  const [pageText, setPageText] = useState<string | null>(null);
  const [zoom, setZoom] = useState<number>(FIT);
  const [width, setWidth] = useState(0);
  const frame = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    if (content.truncated) return;
    const run = new AbortController();
    // Read anew after each `await`.
    const aborted = () => run.signal.aborted;
    let opened: PdfDocument | null = null;
    void (async () => {
      try {
        const bytes = await backend.readPdf({ token, sessionId, allowOutside });
        if (aborted()) return;
        const document = await open(bytes);
        opened = document;
        if (aborted()) {
          document.destroy();
          return;
        }
        setLoaded({ status: "ready", document });
        setPage((current) => Math.min(current, document.pages));
      } catch (error) {
        if (aborted()) return;
        const message =
          error instanceof Error && error.name === "PdfError"
            ? error.message
            : toPreviewError(error).message;
        setLoaded({ status: "error", message });
      }
    })();
    return () => {
      run.abort();
      opened?.destroy();
    };
  }, [backend, token, sessionId, revision, allowOutside, open, content.truncated]);

  // The width the page fits, followed as the pane is resized.
  useEffect(() => {
    const element = frame.current;
    if (!element) return;
    const measure = () => {
      setWidth(element.clientWidth);
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [loaded.status]);

  const document = loaded.status === "ready" ? loaded.document : null;
  useEffect(() => {
    if (!document || !canvas.current) return;
    const run = new AbortController();
    const target = canvas.current;
    void (async () => {
      try {
        const size = await document.pageSize(page);
        if (run.signal.aborted) return;
        const fit = width > 0 ? Math.max(0.1, (width - 24) / size.width) : 1;
        await document.render(page, target, fit * (ZOOM_STEPS[zoom] ?? 1));
      } catch {
        // A draw cancelled for the next one, or a broken page: the canvas stays as it was.
      }
    })();
    return () => {
      run.abort();
    };
  }, [document, page, zoom, width]);

  if (content.truncated) {
    return (
      <p className="preview-message">
        This PDF is larger than 64 MiB ({formatSize(content.sizeBytes)}): termx does not show it.
      </p>
    );
  }
  if (loaded.status === "error") {
    return (
      <p className="preview-message" role="alert" data-testid="pdf-error">
        {loaded.message}
      </p>
    );
  }

  const pages = document?.pages ?? 0;
  const go = (next: number) => {
    if (pages === 0) return;
    setPageText(null);
    setPage(Math.min(Math.max(1, next), pages));
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.target instanceof HTMLInputElement) return;
    const actions: Record<string, () => void> = {
      PageDown: () => {
        go(page + 1);
      },
      PageUp: () => {
        go(page - 1);
      },
      ArrowRight: () => {
        go(page + 1);
      },
      ArrowLeft: () => {
        go(page - 1);
      },
      Home: () => {
        go(1);
      },
      End: () => {
        go(pages);
      },
      "+": () => {
        setZoom((z) => Math.min(ZOOM_STEPS.length - 1, z + 1));
      },
      "=": () => {
        setZoom((z) => Math.min(ZOOM_STEPS.length - 1, z + 1));
      },
      "-": () => {
        setZoom((z) => Math.max(0, z - 1));
      },
      "0": () => {
        setZoom(FIT);
      },
    };
    const action = actions[event.key];
    if (!action || event.metaKey || event.ctrlKey || event.altKey) return;
    event.preventDefault();
    action();
  };

  const percent = Math.round((ZOOM_STEPS[zoom] ?? 1) * 100);
  return (
    <div className="pdf-view" data-testid="pdf-view">
      <div className="pdf-toolbar" role="toolbar" aria-label="Pages and zoom">
        <button
          type="button"
          className="icon-button"
          aria-label="Previous page"
          title="Previous page"
          disabled={page <= 1 || pages === 0}
          onClick={() => {
            go(page - 1);
          }}
        >
          <BackIcon />
        </button>
        <label className="pdf-page">
          <span className="visually-hidden">Page</span>
          <input
            className="pdf-page-input"
            data-testid="pdf-page"
            inputMode="numeric"
            value={pageText ?? String(page)}
            disabled={pages === 0}
            onChange={(event) => {
              setPageText(event.target.value);
            }}
            onBlur={() => {
              setPageText(null);
            }}
            onKeyDown={(event) => {
              if (event.key !== "Enter") return;
              const wanted = Number.parseInt(pageText ?? "", 10);
              if (Number.isFinite(wanted)) go(wanted);
              else setPageText(null);
            }}
          />
          <span data-testid="pdf-pages">of {pages === 0 ? "…" : String(pages)}</span>
        </label>
        <button
          type="button"
          className="icon-button"
          aria-label="Next page"
          title="Next page"
          disabled={page >= pages}
          onClick={() => {
            go(page + 1);
          }}
        >
          <ForwardIcon />
        </button>
        <span className="pdf-zoom">
          <button
            type="button"
            className="icon-button preview-text-button"
            aria-label="Zoom out"
            title="Zoom out"
            disabled={zoom === 0}
            onClick={() => {
              setZoom((z) => Math.max(0, z - 1));
            }}
          >
            −
          </button>
          <button
            type="button"
            className="pdf-zoom-level"
            data-testid="pdf-zoom"
            aria-label={`Zoom ${String(percent)}%: fit the width`}
            title="Fit the width"
            onClick={() => {
              setZoom(FIT);
            }}
          >
            {percent}%
          </button>
          <button
            type="button"
            className="icon-button preview-text-button"
            aria-label="Zoom in"
            title="Zoom in"
            disabled={zoom === ZOOM_STEPS.length - 1}
            onClick={() => {
              setZoom((z) => Math.min(ZOOM_STEPS.length - 1, z + 1));
            }}
          >
            +
          </button>
        </span>
      </div>
      <div
        ref={frame}
        className="pdf-frame"
        role="region"
        aria-label={`Page ${String(page)} of ${content.displayPath}`}
        tabIndex={0}
        onKeyDown={onKeyDown}
      >
        {loaded.status === "loading" ? (
          <p className="preview-message" role="status">
            Loading…
          </p>
        ) : (
          <canvas ref={canvas} className="pdf-page-canvas" data-testid="pdf-canvas" />
        )}
      </div>
    </div>
  );
}

/**
 * PDF documents, drawn with pdf.js (Apache-2.0, pinned in package.json)
 * into a canvas. Loaded the first time a PDF is shown, so that a window
 * that never shows one never pays for it.
 *
 * What keeps a PDF from doing anything but being drawn:
 *
 * - Its bytes come from `readPdf`, by token, like every file of the
 *   preview: pdf.js is never given a URL, and is told to fetch nothing
 *   (no CMaps, standard fonts, colour profiles or WebAssembly from
 *   anywhere). It runs in a worker bundled with termx (`?url`), never one
 *   from the network.
 * - Only the page itself is drawn, to a canvas: no annotation layer (no
 *   links, no forms), no text layer, no XFA, and no scripting: the
 *   sandbox of pdf.js, which runs the JavaScript of a PDF, is never
 *   loaded. pdf.js 6 has no `eval` left to turn off.
 * - Images in the document are bounded (`maxImageSize`), and so is the
 *   canvas (`MAX_CANVAS_PIXELS`): a page at a high zoom is drawn at a
 *   lower resolution instead of failing.
 */

import type { PDFDocumentProxy, PDFPageProxy, RenderTask } from "pdfjs-dist";

/** Most pixels of a canvas a page is drawn into: what WebKit allows, with room. */
export const MAX_CANVAS_PIXELS = 16_000_000;

/** Most pixels of an image inside a PDF that pdf.js decodes. */
export const MAX_PDF_IMAGE_PIXELS = 50_000_000;

type PdfJs = typeof import("pdfjs-dist");

let library: Promise<PdfJs> | null = null;

function pdfjs(): Promise<PdfJs> {
  library ??= Promise.all([
    import("pdfjs-dist/legacy/build/pdf.mjs") as Promise<PdfJs>,
    import("pdfjs-dist/legacy/build/pdf.worker.min.mjs?url"),
  ]).then(([module, worker]) => {
    module.GlobalWorkerOptions.workerSrc = worker.default;
    return module;
  });
  // A failed load is tried again next time.
  library.catch(() => {
    library = null;
  });
  return library;
}

/** Why a PDF cannot be drawn, in words for the user. */
export class PdfError extends Error {
  constructor(
    readonly reason: "password" | "invalid" | "failed" | "timeout",
    message: string,
  ) {
    super(message);
    this.name = "PdfError";
  }
}

function pdfError(error: unknown): PdfError {
  const name = error instanceof Error ? error.name : "";
  if (name === "PasswordException") {
    return new PdfError("password", "This PDF is protected by a password.");
  }
  if (name === "InvalidPDFException") {
    return new PdfError("invalid", "This file is not a valid PDF document.");
  }
  return new PdfError("failed", "termx could not draw this PDF.");
}

/** The size a page is drawn at, in CSS pixels. */
export interface PageSize {
  width: number;
  height: number;
}

/** An open PDF document. */
export interface PdfDocument {
  /** How many pages it has. */
  readonly pages: number;
  /** The size of page `number` (from 1) at a scale of 1, in CSS pixels. */
  pageSize(number: number): Promise<PageSize>;
  /**
   * Draws page `number` (from 1) into `canvas` at `scale` (1: its size in
   * CSS pixels). A draw still under way in the same canvas is cancelled,
   * and so is this one when `signal` aborts. Resolves with the size drawn,
   * in CSS pixels.
   */
  render(
    number: number,
    canvas: HTMLCanvasElement,
    scale: number,
    signal?: AbortSignal,
  ): Promise<PageSize>;
  /** Releases the document and its worker. */
  destroy(): void;
}

/**
 * Opens the PDF document in `bytes`. `signal` cancels the opening. Rejects
 * with a `PdfError`.
 */
export async function openPdf(bytes: ArrayBuffer, signal?: AbortSignal): Promise<PdfDocument> {
  const module = await pdfjs().catch((error: unknown) => {
    throw pdfError(error);
  });
  if (signal?.aborted) throw new PdfError("failed", "Cancelled.");
  const task = module.getDocument({
    data: new Uint8Array(bytes),
    enableXfa: false,
    useWasm: false,
    useWorkerFetch: false,
    useSystemFonts: true,
    stopAtErrors: false,
    maxImageSize: MAX_PDF_IMAGE_PIXELS,
    canvasMaxAreaInBytes: MAX_CANVAS_PIXELS * 4,
  });
  let cancel: () => void = () => undefined;
  // Destroying the task stops the work in the worker; the wait ends at once.
  const cancelled = new Promise<never>((_, reject) => {
    cancel = () => {
      void task.destroy();
      reject(new PdfError("failed", "Cancelled."));
    };
  });
  signal?.addEventListener("abort", cancel, { once: true });
  let document: PDFDocumentProxy;
  try {
    document = await Promise.race([task.promise, cancelled]);
  } catch (error) {
    throw error instanceof PdfError ? error : pdfError(error);
  } finally {
    signal?.removeEventListener("abort", cancel);
  }
  return new Document(module, document, () => {
    void task.destroy();
  });
}

class Document implements PdfDocument {
  private readonly drawing = new WeakMap<HTMLCanvasElement, RenderTask>();

  constructor(
    private readonly module: PdfJs,
    private readonly document: PDFDocumentProxy,
    private readonly release: () => void,
  ) {}

  get pages(): number {
    return this.document.numPages;
  }

  private page(number: number): Promise<PDFPageProxy> {
    const clamped = Math.min(Math.max(1, Math.round(number)), this.pages);
    return this.document.getPage(clamped);
  }

  async pageSize(number: number): Promise<PageSize> {
    const viewport = (await this.page(number)).getViewport({ scale: 1 });
    return { width: viewport.width, height: viewport.height };
  }

  async render(
    number: number,
    canvas: HTMLCanvasElement,
    scale: number,
    signal?: AbortSignal,
  ): Promise<PageSize> {
    this.drawing.get(canvas)?.cancel();
    const page = await this.page(number);
    if (signal?.aborted) throw new PdfError("failed", "Cancelled.");
    const viewport = page.getViewport({ scale });
    const ratio = outputRatio(viewport.width, viewport.height);
    canvas.width = Math.max(1, Math.floor(viewport.width * ratio));
    canvas.height = Math.max(1, Math.floor(viewport.height * ratio));
    canvas.style.width = `${String(Math.floor(viewport.width))}px`;
    canvas.style.height = `${String(Math.floor(viewport.height))}px`;
    const task = page.render({
      canvas,
      viewport,
      ...(ratio === 1 ? {} : { transform: [ratio, 0, 0, ratio, 0, 0] }),
      annotationMode: this.module.AnnotationMode.DISABLE,
    });
    this.drawing.set(canvas, task);
    const cancel = () => {
      task.cancel();
    };
    signal?.addEventListener("abort", cancel, { once: true });
    try {
      await task.promise;
    } catch (error) {
      if (error instanceof Error && error.name === "RenderingCancelledException") throw error;
      throw pdfError(error);
    } finally {
      signal?.removeEventListener("abort", cancel);
      if (this.drawing.get(canvas) === task) this.drawing.delete(canvas);
    }
    return { width: viewport.width, height: viewport.height };
  }

  destroy(): void {
    this.release();
  }
}

/**
 * How many canvas pixels per CSS pixel a page of `width` by `height` CSS
 * pixels is drawn with: those of the screen, fewer when the canvas would
 * be larger than `MAX_CANVAS_PIXELS`.
 */
export function outputRatio(width: number, height: number, devicePixelRatio?: number): number {
  const screen =
    devicePixelRatio ?? (typeof window === "undefined" ? 1 : window.devicePixelRatio || 1);
  const area = Math.max(1, width * height);
  return Math.min(screen, Math.sqrt(MAX_CANVAS_PIXELS / area));
}

/** Whether `error` is a draw that was cancelled for another one. */
export function isCancelled(error: unknown): boolean {
  return error instanceof Error && error.name === "RenderingCancelledException";
}

/** The first page of a document, small, as an image, with how many pages it has. */
export interface PdfThumbnail {
  pages: number;
  /** A `data:` URL of a PNG. */
  url: string;
  width: number;
  height: number;
}

/** How long the card shown on hover gives a PDF to open and draw its first page. */
export const THUMBNAIL_TIMEOUT_MS = 3000;

/**
 * Draws the first page of the PDF in `bytes` to fit `maxWidth` by
 * `maxHeight` CSS pixels, for the card shown on hover. Gives up after
 * `timeoutMs` (a document that is slow to parse, or a page that is slow to
 * draw), destroying the document and its work in the worker. Rejects with a
 * `PdfError`.
 */
export async function pdfThumbnail(
  bytes: ArrayBuffer,
  maxWidth: number,
  maxHeight: number,
  signal?: AbortSignal,
  timeoutMs = THUMBNAIL_TIMEOUT_MS,
): Promise<PdfThumbnail> {
  const stop = new AbortController();
  const timer = setTimeout(() => {
    stop.abort("timeout");
  }, timeoutMs);
  const follow = () => {
    stop.abort();
  };
  signal?.addEventListener("abort", follow, { once: true });
  let document: PdfDocument | null = null;
  try {
    document = await openPdf(bytes, stop.signal);
    if (isAborted(stop.signal)) throw new PdfError("failed", "Cancelled.");
    const size = await untilAborted(document.pageSize(1), stop.signal);
    const scale = Math.min(maxWidth / size.width, maxHeight / size.height, 2);
    const canvas = window.document.createElement("canvas");
    const drawn = await document.render(1, canvas, scale, stop.signal);
    if (isAborted(stop.signal)) throw new PdfError("failed", "Cancelled.");
    return {
      pages: document.pages,
      url: canvas.toDataURL("image/png"),
      width: Math.floor(drawn.width),
      height: Math.floor(drawn.height),
    };
  } catch (error) {
    if (stop.signal.reason === "timeout") {
      throw new PdfError("timeout", "Too slow to draw for a quick look: open it in the pane.");
    }
    throw error;
  } finally {
    clearTimeout(timer);
    signal?.removeEventListener("abort", follow);
    document?.destroy();
  }
}

/** Whether `signal` was aborted, read anew after an `await`. */
function isAborted(signal: AbortSignal): boolean {
  return signal.aborted;
}

/** `work`, or a rejection as soon as `signal` aborts, whichever comes first. */
function untilAborted<T>(work: Promise<T>, signal: AbortSignal): Promise<T> {
  if (signal.aborted) return Promise.reject(new PdfError("failed", "Cancelled."));
  return new Promise<T>((resolve, reject) => {
    const stop = () => {
      reject(new PdfError("failed", "Cancelled."));
    };
    signal.addEventListener("abort", stop, { once: true });
    work.then(
      (value) => {
        signal.removeEventListener("abort", stop);
        resolve(value);
      },
      (error: unknown) => {
        signal.removeEventListener("abort", stop);
        reject(error instanceof Error ? error : new PdfError("failed", String(error)));
      },
    );
  });
}

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

/** pdf.js, as far as `pdf.ts` uses it: what it is asked, and a document of one page. */
const pdfjs = vi.hoisted(() => {
  const state = {
    options: null as Record<string, unknown> | null,
    destroyed: 0,
    cancelled: 0,
    /** Whether the document never finishes opening. */
    hang: false,
    /** Whether its first page never comes. */
    hangPage: false,
  };
  const page = {
    getViewport: ({ scale }: { scale: number }) => ({ width: 200 * scale, height: 300 * scale }),
    render: () => ({
      promise: Promise.resolve(),
      cancel: () => {
        state.cancelled += 1;
      },
    }),
  };
  const module = {
    GlobalWorkerOptions: { workerSrc: "" },
    AnnotationMode: { DISABLE: 0 },
    getDocument: (options: Record<string, unknown>) => {
      state.options = options;
      return {
        promise: state.hang
          ? new Promise(() => undefined)
          : Promise.resolve({
              numPages: 3,
              getPage: () =>
                state.hangPage ? new Promise(() => undefined) : Promise.resolve(page),
            }),
        destroy: () => {
          state.destroyed += 1;
          return Promise.resolve();
        },
      };
    },
  };
  return { state, module };
});

vi.mock("pdfjs-dist/legacy/build/pdf.mjs", () => pdfjs.module);
vi.mock("pdfjs-dist/legacy/build/pdf.worker.min.mjs?url", () => ({
  default: "/assets/pdf.worker.min.mjs",
}));

import { MAX_CANVAS_PIXELS, MAX_PDF_IMAGE_PIXELS, openPdf, pdfThumbnail } from "./pdf";

beforeEach(() => {
  pdfjs.state.options = null;
  pdfjs.state.destroyed = 0;
  pdfjs.state.cancelled = 0;
  pdfjs.state.hang = false;
  pdfjs.state.hangPage = false;
  HTMLCanvasElement.prototype.toDataURL = () => "data:image/png;base64,AA";
});

afterEach(() => {
  vi.useRealTimers();
});

describe("pdf.js, as termx runs it", () => {
  it("is given the bytes, never a URL, and told to fetch, run and render nothing else", async () => {
    const bytes = new Uint8Array([37, 80, 68, 70]).buffer;
    const document = await openPdf(bytes);
    expect(document.pages).toBe(3);
    const options = pdfjs.state.options ?? {};
    expect(options.data).toBeInstanceOf(Uint8Array);
    expect(options).not.toHaveProperty("url");
    expect(options).toMatchObject({
      enableXfa: false,
      useWasm: false,
      useWorkerFetch: false,
      maxImageSize: MAX_PDF_IMAGE_PIXELS,
      canvasMaxAreaInBytes: MAX_CANVAS_PIXELS * 4,
    });
    for (const fetches of ["cMapUrl", "standardFontDataUrl", "wasmUrl", "iccUrl", "docBaseUrl"]) {
      expect(options).not.toHaveProperty(fetches);
    }
    // Its own worker, bundled with termx.
    expect(pdfjs.module.GlobalWorkerOptions.workerSrc).toBe("/assets/pdf.worker.min.mjs");
    document.destroy();
    expect(pdfjs.state.destroyed).toBe(1);
  });

  it("draws the first page small, and releases the document", async () => {
    const thumbnail = await pdfThumbnail(new ArrayBuffer(4), 100, 100);
    expect(thumbnail).toMatchObject({ pages: 3, url: "data:image/png;base64,AA", height: 100 });
    expect(pdfjs.state.destroyed).toBe(1);
  });

  it("gives up on a document too slow to open, and destroys it", async () => {
    vi.useFakeTimers();
    pdfjs.state.hang = true;
    const drawing = pdfThumbnail(new ArrayBuffer(4), 100, 100, undefined, 3000);
    const failed = expect(drawing).rejects.toMatchObject({ name: "PdfError", reason: "timeout" });
    await vi.advanceTimersByTimeAsync(3000);
    await failed;
    expect(pdfjs.state.destroyed).toBeGreaterThanOrEqual(1);
  });

  it("gives up on a first page too slow to come", async () => {
    vi.useFakeTimers();
    pdfjs.state.hangPage = true;
    const drawing = pdfThumbnail(new ArrayBuffer(4), 100, 100, undefined, 3000);
    const failed = expect(drawing).rejects.toMatchObject({ name: "PdfError", reason: "timeout" });
    await vi.advanceTimersByTimeAsync(3000);
    await failed;
    expect(pdfjs.state.destroyed).toBe(1);
  });

  it("stops when the card closes", async () => {
    pdfjs.state.hang = true;
    const stop = new AbortController();
    const drawing = pdfThumbnail(new ArrayBuffer(4), 100, 100, stop.signal);
    await Promise.resolve();
    await Promise.resolve();
    stop.abort();
    await expect(drawing).rejects.toMatchObject({ name: "PdfError" });
    expect(pdfjs.state.destroyed).toBeGreaterThanOrEqual(1);
  });
});

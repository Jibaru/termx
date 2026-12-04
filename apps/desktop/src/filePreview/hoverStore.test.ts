import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { PathResolver } from "../links/pathResolver";
import type { FilePreview, ResolvedPath } from "../lib/ipc";
import { commandError, content, fakePreview, resolved } from "../test/fakePreview";
import type { PdfPeek } from "./hoverContent";
import {
  CACHE_SIZE,
  CACHE_TTL_MS,
  HoverStore,
  type HoverState,
  LEAVE_GRACE_MS,
  placeCard,
  type ThumbnailMaker,
} from "./hoverStore";

const POINT = { x: 100, y: 120 };
const NOTES = resolved("notes.md");
const IMAGE = resolved("logo.png");

interface Setup {
  contents?: Record<string, FilePreview | ReturnType<typeof commandError>>;
  pdfs?: Record<string, ArrayBuffer>;
  files?: Record<string, ResolvedPath>;
  thumbnail?: ThumbnailMaker;
}

function setup({ contents = {}, pdfs = {}, files = {}, thumbnail }: Setup = {}) {
  const preview = fakePreview({ contents, pdfs, files });
  let clock = 0;
  const opened: { sessionId: string; target: ResolvedPath }[] = [];
  const resolver = new PathResolver(preview.backend.resolvePaths, { batchDelayMs: 0 });
  const store = new HoverStore(preview.backend, resolver, {
    now: () => clock,
    openInPane: (sessionId, target) => {
      opened.push({ sessionId, target });
    },
    ...(thumbnail ? { thumbnail } : {}),
  });
  return {
    store,
    preview,
    opened,
    advanceClock: (ms: number) => {
      clock += ms;
    },
    peeks: () => preview.callsOf("peekPreview"),
  };
}

/** Lets the promises of the fake backend settle, without moving the timers. */
async function settle(): Promise<void> {
  for (let i = 0; i < 6; i++) await Promise.resolve();
}

function shown(state: HoverState) {
  if (state.status !== "shown") throw new Error(`the card is ${state.status}`);
  return state;
}

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

describe("the card shown on hover, in time", () => {
  it("reads nothing until the pointer has rested for the delay", async () => {
    const { store, peeks } = setup({ contents: { [NOTES.token]: content("notes.md") } });
    store.enter("s-1", NOTES, POINT);
    await vi.advanceTimersByTimeAsync(349);
    expect(peeks()).toEqual([]);
    expect(store.getState().status).toBe("hidden");

    await vi.advanceTimersByTimeAsync(1);
    expect(peeks()).toEqual([{ token: NOTES.token, sessionId: "s-1" }]);
    await settle();
    const state = shown(store.getState());
    expect(state.content).toMatchObject({ status: "ready", view: { kind: "code" } });
    expect(state.point).toEqual(POINT);
  });

  it("follows the delay of the configuration, and turned off shows nothing", async () => {
    const { store, peeks } = setup({ contents: { [NOTES.token]: content("notes.md") } });
    store.configure({ enabled: true, delayMs: 800 });
    store.enter("s-1", NOTES, POINT);
    await vi.advanceTimersByTimeAsync(799);
    expect(peeks()).toEqual([]);
    await vi.advanceTimersByTimeAsync(1);
    expect(peeks()).toHaveLength(1);

    store.configure({ enabled: false, delayMs: 800 });
    expect(store.getState().status).toBe("hidden");
    store.enter("s-1", IMAGE, POINT);
    await vi.advanceTimersByTimeAsync(5000);
    expect(peeks()).toHaveLength(1);
    expect(store.getState().status).toBe("hidden");
  });

  it("keeps the delay within the bounds of the schema", () => {
    const { store } = setup();
    store.configure({ enabled: true, delayMs: 0 });
    expect(store.getSettings().delayMs).toBe(100);
    store.configure({ enabled: true, delayMs: 60_000 });
    expect(store.getSettings().delayMs).toBe(3000);
  });

  it("is closed by its own terminal only: another one scrolling leaves it", async () => {
    const { store } = setup({ contents: { [NOTES.token]: content("notes.md") } });
    store.enter("s-1", NOTES, POINT);
    await vi.advanceTimersByTimeAsync(350);
    store.dismiss("s-2");
    expect(store.getState().status).toBe("shown");
    store.dismiss("s-1");
    expect(store.getState().status).toBe("hidden");

    // While it waits, too.
    store.enter("s-1", NOTES, POINT);
    store.dismiss("s-2");
    await vi.advanceTimersByTimeAsync(350);
    expect(store.getState().status).toBe("shown");
  });

  it("leaving the link before the delay cancels it: nothing is read", async () => {
    const { store, peeks } = setup({ contents: { [NOTES.token]: content("notes.md") } });
    store.enter("s-1", NOTES, POINT);
    await vi.advanceTimersByTimeAsync(200);
    store.leave();
    await vi.advanceTimersByTimeAsync(2000);
    expect(peeks()).toEqual([]);
    expect(store.getState().status).toBe("hidden");
  });

  it("moving to another link starts the wait again, for that link", async () => {
    const { store, peeks } = setup({
      contents: { [NOTES.token]: content("notes.md"), [IMAGE.token]: content("logo.png") },
    });
    store.enter("s-1", NOTES, POINT);
    await vi.advanceTimersByTimeAsync(300);
    store.leave();
    store.enter("s-1", IMAGE, { x: 10, y: 10 });
    await vi.advanceTimersByTimeAsync(300);
    expect(peeks()).toEqual([]);
    await vi.advanceTimersByTimeAsync(50);
    expect(peeks()).toEqual([{ token: IMAGE.token, sessionId: "s-1" }]);
  });

  it("stays while the pointer goes from the link to the card, and closes when it leaves both", async () => {
    const { store } = setup({ contents: { [NOTES.token]: content("notes.md") } });
    store.enter("s-1", NOTES, POINT);
    await vi.advanceTimersByTimeAsync(350);
    await settle();

    store.leave();
    await vi.advanceTimersByTimeAsync(LEAVE_GRACE_MS - 50);
    store.cardEnter();
    await vi.advanceTimersByTimeAsync(5000);
    expect(store.getState().status).toBe("shown");

    store.cardLeave();
    await vi.advanceTimersByTimeAsync(LEAVE_GRACE_MS - 1);
    expect(store.getState().status).toBe("shown");
    await vi.advanceTimersByTimeAsync(1);
    expect(store.getState().status).toBe("hidden");
  });

  it("goes by where the pointer is: on the link or the card it stays, elsewhere it closes", async () => {
    const { store } = setup({ contents: { [NOTES.token]: content("notes.md") } });
    const link = { left: 90, right: 190, top: 110, bottom: 130 };
    store.enter("s-1", NOTES, POINT, undefined, link);
    await vi.advanceTimersByTimeAsync(350);
    await settle();

    // The card appeared under a pointer that then never moved: an enter
    // event, and no leave.
    store.cardEnter();
    store.pointerAt(150, 125, false);
    await vi.advanceTimersByTimeAsync(5000);
    expect(store.getState().status).toBe("shown");

    // Along the row, past the end of the link.
    store.pointerAt(400, 120, false);
    await vi.advanceTimersByTimeAsync(LEAVE_GRACE_MS - 1);
    // Back on the link in time.
    store.pointerAt(120, 120, false);
    await vi.advanceTimersByTimeAsync(5000);
    expect(store.getState().status).toBe("shown");

    store.pointerAt(400, 120, true);
    await vi.advanceTimersByTimeAsync(5000);
    expect(store.getState().status).toBe("shown");
    store.pointerAt(120, 300, false);
    await vi.advanceTimersByTimeAsync(LEAVE_GRACE_MS);
    expect(store.getState().status).toBe("hidden");
  });

  it("shows the card of the next link the pointer goes straight onto", async () => {
    const { store } = setup({
      contents: { [NOTES.token]: content("notes.md"), [IMAGE.token]: content("logo.png") },
    });
    const a = { left: 90, right: 190, top: 110, bottom: 130 };
    const b = { left: 90, right: 190, top: 130, bottom: 150 };
    store.enter("s-1", NOTES, POINT, undefined, a);
    await vi.advanceTimersByTimeAsync(350);
    await settle();
    expect(shown(store.getState()).target.token).toBe(NOTES.token);

    // The row below: off link A, onto link B.
    store.leave();
    store.enter("s-1", IMAGE, { x: 120, y: 140 }, undefined, b);
    for (let step = 0; step < 8; step++) {
      store.pointerAt(120 + step * 5, 140, false);
      await vi.advanceTimersByTimeAsync(50);
    }
    await settle();
    const state = shown(store.getState());
    expect(state.target.token).toBe(IMAGE.token);
    // And it stays while the pointer is on B.
    store.pointerAt(150, 145, false);
    await vi.advanceTimersByTimeAsync(2000);
    expect(shown(store.getState()).target.token).toBe(IMAGE.token);
  });

  it("without where the link is drawn, a pointer rows away has left it", async () => {
    const { store } = setup({ contents: { [NOTES.token]: content("notes.md") } });
    store.enter("s-1", NOTES, POINT);
    await vi.advanceTimersByTimeAsync(350);
    store.pointerAt(900, POINT.y + 10, false);
    await vi.advanceTimersByTimeAsync(1000);
    expect(store.getState().status).toBe("shown");
    store.pointerAt(POINT.x, POINT.y + 60, false);
    await vi.advanceTimersByTimeAsync(LEAVE_GRACE_MS);
    expect(store.getState().status).toBe("hidden");
  });

  it("coming back onto the link of the card keeps it, without reading again", async () => {
    const { store, peeks } = setup({ contents: { [NOTES.token]: content("notes.md") } });
    store.enter("s-1", NOTES, POINT);
    await vi.advanceTimersByTimeAsync(350);
    await settle();
    store.leave();
    await vi.advanceTimersByTimeAsync(100);
    store.enter("s-1", NOTES, POINT);
    await vi.advanceTimersByTimeAsync(1000);
    expect(store.getState().status).toBe("shown");
    expect(peeks()).toHaveLength(1);
  });

  it("closes at once when dismissed, and an answer that comes late is dropped", async () => {
    const { store, preview } = setup();
    let answer: (value: FilePreview) => void = () => undefined;
    preview.backend.peekPreview = () =>
      new Promise<FilePreview>((resolve) => {
        answer = resolve;
      });
    store.enter("s-1", NOTES, POINT);
    await vi.advanceTimersByTimeAsync(350);
    expect(shown(store.getState()).content.status).toBe("loading");

    store.dismiss();
    expect(store.getState().status).toBe("hidden");
    answer(content("notes.md"));
    await settle();
    expect(store.getState().status).toBe("hidden");
  });

  it("drops the answer for a link the pointer left for another one", async () => {
    const { store, preview } = setup({ contents: { [IMAGE.token]: content("logo.png") } });
    const answers: ((value: FilePreview) => void)[] = [];
    const real = preview.backend.peekPreview;
    preview.backend.peekPreview = (request) =>
      request.token === NOTES.token
        ? new Promise<FilePreview>((resolve) => {
            answers.push(resolve);
          })
        : real(request);
    store.enter("s-1", NOTES, POINT);
    await vi.advanceTimersByTimeAsync(350);
    store.leave();
    store.enter("s-1", IMAGE, POINT);
    await vi.advanceTimersByTimeAsync(350);
    await settle();
    answers[0]?.(content("notes.md", { text: "stale" }));
    await settle();
    const state = shown(store.getState());
    expect(state.target.token).toBe(IMAGE.token);
    expect(state.content).toMatchObject({ status: "ready" });
  });

  it("opens the file of the card in the pane, and closes", async () => {
    const { store, opened } = setup({ contents: { [NOTES.token]: content("notes.md") } });
    store.enter("s-1", NOTES, POINT);
    await vi.advanceTimersByTimeAsync(350);
    store.openShownInPane();
    expect(opened).toEqual([{ sessionId: "s-1", target: NOTES }]);
    expect(store.getState().status).toBe("hidden");
  });

  it("calls back once shown, so that the tooltip of the link goes", async () => {
    const { store } = setup({ contents: { [NOTES.token]: content("notes.md") } });
    const onShow = vi.fn();
    store.enter("s-1", NOTES, POINT, onShow);
    await vi.advanceTimersByTimeAsync(349);
    expect(onShow).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(onShow).toHaveBeenCalledOnce();
  });
});

describe("what the card shown on hover reads", () => {
  it("never reads a path outside the folders of the session", async () => {
    const outside = resolved("etc/hosts", { outside: true });
    const { store, preview } = setup({ contents: { [outside.token]: content("etc/hosts") } });
    store.enter("s-1", outside, POINT);
    await vi.advanceTimersByTimeAsync(350);
    await settle();
    expect(shown(store.getState()).content).toEqual({ status: "outside" });
    expect(preview.calls).toEqual([]);
  });

  it("keeps what it read for a while, then reads again", async () => {
    const { store, peeks, advanceClock } = setup({
      contents: { [NOTES.token]: content("notes.md") },
    });
    const hover = async () => {
      store.enter("s-1", NOTES, POINT);
      await vi.advanceTimersByTimeAsync(350);
      await settle();
      store.dismiss();
    };
    await hover();
    await hover();
    expect(peeks()).toHaveLength(1);
    advanceClock(CACHE_TTL_MS + 1);
    await hover();
    expect(peeks()).toHaveLength(2);
  });

  it("keeps at most a few paths, the last hovered", async () => {
    const files = Array.from({ length: CACHE_SIZE + 1 }, (_, index) =>
      resolved(`f${String(index)}.txt`),
    );
    const contents = Object.fromEntries(
      files.map((file) => [file.token, content(file.displayPath)]),
    );
    const { store, peeks } = setup({ contents });
    for (const file of files) {
      store.enter("s-1", file, POINT);
      await vi.advanceTimersByTimeAsync(350);
      await settle();
      store.dismiss();
    }
    expect(peeks()).toHaveLength(CACHE_SIZE + 1);
    // The first one was forgotten, the last one was not.
    for (const file of [files[0], files.at(-1)].filter((f) => f !== undefined)) {
      store.enter("s-1", file, POINT);
      await vi.advanceTimersByTimeAsync(350);
      await settle();
      store.dismiss();
    }
    expect(peeks()).toHaveLength(CACHE_SIZE + 2);
  });

  it("says why, quietly, when the file cannot be read", async () => {
    const { store } = setup({
      contents: { [NOTES.token]: commandError("notFound") },
    });
    store.enter("s-1", NOTES, POINT);
    await vi.advanceTimersByTimeAsync(350);
    await settle();
    expect(shown(store.getState()).content).toEqual({
      status: "error",
      error: { kind: "notFound", message: "This file no longer exists." },
    });
  });

  it("looks the path up again, once, when its link expired", async () => {
    const renewed = resolved("notes.md", { token: "t:renewed" });
    const { store, peeks } = setup({
      contents: {
        [NOTES.token]: commandError("tokenExpired"),
        [renewed.token]: content("notes.md"),
      },
      files: { [NOTES.path]: renewed },
    });
    store.enter("s-1", NOTES, POINT);
    await vi.advanceTimersByTimeAsync(350);
    await vi.advanceTimersByTimeAsync(10);
    await settle();
    expect(peeks()).toEqual([
      { token: NOTES.token, sessionId: "s-1" },
      { token: renewed.token, sessionId: "s-1" },
    ]);
    expect(shown(store.getState()).content).toMatchObject({ status: "ready" });
  });

  it("draws the first page of a PDF, and only of one small enough", async () => {
    const page: PdfPeek = { pages: 12, url: "data:image/png;base64,AA", width: 200, height: 260 };
    const thumbnail = vi.fn<ThumbnailMaker>(() => Promise.resolve(page));
    const small = resolved("design.pdf");
    const large = resolved("scan.pdf");
    const { store, preview } = setup({
      contents: {
        [small.token]: content("design.pdf", { kind: "pdf", sizeBytes: 4096 }),
        [large.token]: content("scan.pdf", { kind: "pdf", sizeBytes: 40 * 1024 * 1024 }),
      },
      pdfs: { [small.token]: new ArrayBuffer(8) },
      thumbnail,
    });
    store.enter("s-1", small, POINT);
    await vi.advanceTimersByTimeAsync(350);
    await settle();
    expect(shown(store.getState()).content).toEqual({
      status: "ready",
      view: { kind: "pdf", sizeBytes: 4096, tooLarge: false, thumbnail: page },
    });
    store.dismiss();

    store.enter("s-1", large, POINT);
    await vi.advanceTimersByTimeAsync(350);
    await settle();
    expect(shown(store.getState()).content).toMatchObject({
      status: "ready",
      view: { kind: "pdf", tooLarge: true },
    });
    expect(preview.callsOf("readPdf")).toEqual([{ token: small.token, sessionId: "s-1" }]);
    expect(thumbnail).toHaveBeenCalledOnce();
  });

  it("says why the first page of a PDF could not be drawn", async () => {
    const pdf = resolved("locked.pdf");
    const failure = Object.assign(new Error("This PDF is protected by a password."), {
      name: "PdfError",
    });
    const { store } = setup({
      contents: { [pdf.token]: content("locked.pdf", { kind: "pdf", sizeBytes: 10 }) },
      pdfs: { [pdf.token]: new ArrayBuffer(8) },
      thumbnail: () => Promise.reject(failure),
    });
    store.enter("s-1", pdf, POINT);
    await vi.advanceTimersByTimeAsync(350);
    await settle();
    expect(shown(store.getState()).content).toMatchObject({
      status: "ready",
      view: { kind: "pdf", problem: "This PDF is protected by a password." },
    });
  });

  it("stops drawing a PDF when the card closes", async () => {
    const pdf = resolved("design.pdf");
    let signal: AbortSignal | null = null;
    const { store } = setup({
      contents: { [pdf.token]: content("design.pdf", { kind: "pdf", sizeBytes: 10 }) },
      pdfs: { [pdf.token]: new ArrayBuffer(8) },
      thumbnail: (_bytes, given) => {
        signal = given;
        return new Promise<PdfPeek>(() => undefined);
      },
    });
    store.enter("s-1", pdf, POINT);
    await vi.advanceTimersByTimeAsync(350);
    await settle();
    expect(signal).not.toBeNull();
    expect((signal as AbortSignal | null)?.aborted).toBe(false);
    store.dismiss();
    expect((signal as AbortSignal | null)?.aborted).toBe(true);
  });
});

describe("where the card goes", () => {
  const viewport = { width: 1000, height: 800 };
  const size = { width: 300, height: 200 };

  it("goes below and right of the pointer", () => {
    expect(placeCard({ x: 100, y: 100 }, size, viewport)).toEqual({ left: 112, top: 118 });
  });

  it("goes left of or above the pointer near the edges, and stays in the window", () => {
    expect(placeCard({ x: 900, y: 700 }, size, viewport)).toEqual({ left: 588, top: 482 });
    expect(placeCard({ x: 5, y: 5 }, { width: 1200, height: 900 }, viewport)).toEqual({
      left: 8,
      top: 8,
    });
  });
});

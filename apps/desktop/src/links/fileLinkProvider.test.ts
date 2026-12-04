import type { ILink } from "@xterm/xterm";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { LinkHover } from "../filePreview/hoverStore";
import type { ResolvedPath } from "../lib/ipc";
import type { Platform } from "../lib/platform";
import { fakeBuffer, type FakeRow, wrap } from "../test/fakeBuffer";
import { fakePreview, resolved } from "../test/fakePreview";
import {
  candidatesOfRows,
  FileLinkProvider,
  linkActionOf,
  type LinkHost,
  SCAN_DELAY_MS,
  tooltipText,
} from "./fileLinkProvider";
import { OutputRate } from "./outputRate";
import { PathResolver } from "./pathResolver";

function setup(
  rows: (string | FakeRow)[],
  options: { cols?: number; files?: string[]; platform?: Platform; hover?: LinkHover } = {},
) {
  const cols = options.cols ?? 80;
  const buffer = fakeBuffer(rows, cols);
  const element = document.createElement("div");
  document.body.appendChild(element);
  const terminal = { rows: 24, cols, element, buffer: { active: buffer } };
  const preview = fakePreview({
    files: Object.fromEntries((options.files ?? []).map((path) => [path, resolved(path)])),
  });
  const resolver = new PathResolver(preview.backend.resolvePaths);
  const opened: { target: ResolvedPath; action: string }[] = [];
  const host: LinkHost = {
    resolver,
    openPath: (_session, target, action) => {
      opened.push({ target, action });
    },
    ...(options.hover ? { hover: options.hover } : {}),
  };
  const rate = new OutputRate();
  const provider = new FileLinkProvider(terminal, "s1", host, options.platform ?? "linux", rate);
  return { provider, preview, resolver, opened, rate, buffer, element };
}

function links(provider: FileLinkProvider, row: number): Promise<ILink[] | undefined> {
  return new Promise((resolve) => {
    provider.provideLinks(row, resolve);
  });
}

function click(init: MouseEventInit): MouseEvent {
  return new MouseEvent("click", init);
}

describe("file links in the terminal", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
    document.body.innerHTML = "";
  });

  it("underline only the paths that exist", async () => {
    const { provider } = setup(["M src/a.ts and src/missing.ts:3"], { files: ["src/a.ts"] });

    const found = links(provider, 1);
    await vi.runAllTimersAsync();

    const result = await found;
    expect(result?.map((link) => link.text)).toEqual(["src/a.ts"]);
    expect(result?.[0]?.range).toEqual({ start: { x: 3, y: 1 }, end: { x: 10, y: 1 } });
  });

  it("give nothing for a row without paths, without asking", async () => {
    const { provider, preview } = setup(["just words here"]);

    expect(await links(provider, 1)).toBeUndefined();
    expect(preview.callsOf("resolvePaths")).toHaveLength(0);
  });

  it("find a path wrapped over rows from each of its rows", async () => {
    const { provider } = setup(wrap("see src/components/deep/Thing.tsx:12 ok", 16), {
      cols: 16,
      files: ["src/components/deep/Thing.tsx"],
    });

    for (const row of [1, 2, 3]) {
      const found = links(provider, row);
      await vi.runAllTimersAsync();
      const [link] = (await found) ?? [];
      expect(link?.text).toBe("src/components/deep/Thing.tsx:12");
      expect(link?.range).toEqual({ start: { x: 5, y: 1 }, end: { x: 4, y: 3 } });
    }
  });

  it.each([
    ["macos", { metaKey: true }, "preview"],
    ["macos", { metaKey: true, shiftKey: true }, "external"],
    ["macos", { ctrlKey: true }, null],
    ["linux", { ctrlKey: true }, "preview"],
    ["windows", { ctrlKey: true, shiftKey: true }, "external"],
    ["windows", { metaKey: true }, null],
    ["linux", {}, null],
  ] as const)("on %s, a click with %j does %s", async (platform, modifiers, action) => {
    expect(linkActionOf(click(modifiers), platform)).toBe(action);

    const { provider, opened } = setup(["src/a.ts:7"], { files: ["src/a.ts"], platform });
    const found = links(provider, 1);
    await vi.runAllTimersAsync();
    (await found)?.[0]?.activate(click(modifiers), "src/a.ts:7");

    if (action === null) {
      expect(opened).toEqual([]);
    } else {
      expect(opened).toEqual([{ target: { ...resolved("src/a.ts"), line: 7 }, action }]);
    }
  });

  it("show what a click does, and with which keys, on hover", async () => {
    const { provider, element } = setup(["src/a.ts:7"], { files: ["src/a.ts"], platform: "macos" });
    const found = links(provider, 1);
    await vi.runAllTimersAsync();
    const [link] = (await found) ?? [];

    link?.hover?.(click({ clientX: 10, clientY: 10 }), "src/a.ts:7");
    expect(element.querySelector('[role="tooltip"]')?.textContent).toBe(
      "Preview (⌘-click) · Open in the editor at line 7 (⇧⌘-click)",
    );
    link?.leave?.(click({}), "src/a.ts:7");
    expect(element.querySelector('[role="tooltip"]')).toBeNull();

    expect(tooltipText(resolved("src", { kind: "directory" }), "linux")).toBe(
      "Show the folder (Ctrl+click) · Open in the editor (Ctrl+Shift+click)",
    );
  });

  it("tell the card shown on hover where the pointer rests, and when it leaves", async () => {
    const hover = { enter: vi.fn(), leave: vi.fn(), dismiss: vi.fn() };
    const { provider, element } = setup(["src/a.ts:7"], { files: ["src/a.ts"], hover });
    const found = links(provider, 1);
    await vi.runAllTimersAsync();
    const [link] = (await found) ?? [];

    // The screen of xterm.js, laid out: 80 columns of 8 px, 24 rows of 20 px.
    const screen = document.createElement("div");
    screen.className = "xterm-screen";
    screen.getBoundingClientRect = () =>
      ({ left: 100, top: 50, right: 740, bottom: 530, width: 640, height: 480 }) as DOMRect;
    element.appendChild(screen);

    link?.hover?.(click({ clientX: 130, clientY: 60 }), "src/a.ts:7");
    expect(hover.enter).toHaveBeenCalledWith(
      "s1",
      { ...resolved("src/a.ts"), line: 7 },
      { x: 130, y: 60 },
      expect.any(Function),
      // `src/a.ts:7`, cells 1 to 10 of the first row.
      { left: 100, right: 180, top: 50, bottom: 70 },
    );
    // Once the card shows, the tooltip goes: the card says what it said.
    expect(element.querySelector('[role="tooltip"]')).not.toBeNull();
    const onShow = hover.enter.mock.calls[0]?.[3] as () => void;
    onShow();
    expect(element.querySelector('[role="tooltip"]')).toBeNull();

    link?.leave?.(click({}), "src/a.ts:7");
    expect(hover.leave).toHaveBeenCalledOnce();
    provider.dispose();
    expect(hover.dismiss).toHaveBeenCalledExactlyOnceWith("s1");
  });

  it("check the rows on screen ahead, in one batch, once output is quiet", async () => {
    const rows = Array.from(
      { length: 30 },
      (_, index) => `row ${String(index)} src/f${String(index)}.ts`,
    );
    const { provider, preview, rate } = setup(rows);

    for (let chunk = 0; chunk < 20; chunk++) {
      rate.record(100);
      provider.noteOutput();
      await vi.advanceTimersByTimeAsync(50);
    }
    // Still within the quiet time after the last output.
    expect(preview.callsOf("resolvePaths")).toHaveLength(0);
    await vi.advanceTimersByTimeAsync(SCAN_DELAY_MS + 100);

    const calls = preview.callsOf("resolvePaths") as { candidates: string[] }[];
    expect(calls).toHaveLength(1);
    // Only the 24 rows on screen.
    expect(calls[0]?.candidates).toHaveLength(24);
    expect(calls[0]?.candidates[0]).toBe("src/f0.ts");
  });

  it("check nothing ahead while the terminal is off screen", async () => {
    const { provider, preview, element } = setup(["src/a.ts"]);
    element.remove();

    provider.noteOutput();
    await vi.advanceTimersByTimeAsync(SCAN_DELAY_MS * 3);

    expect(preview.callsOf("resolvePaths")).toHaveLength(0);
  });

  it("are left alone while output floods the terminal", async () => {
    const { provider, preview, rate } = setup(["src/a.ts"], { files: ["src/a.ts"] });

    // A flood: 1 MiB in under a second.
    for (let chunk = 0; chunk < 64; chunk++) {
      rate.record(16 * 1024);
      provider.noteOutput();
      await vi.advanceTimersByTimeAsync(10);
    }
    expect(rate.streaming).toBe(true);
    expect(await links(provider, 1)).toBeUndefined();
    expect(preview.callsOf("resolvePaths")).toHaveLength(0);

    // Once it is over, links come back.
    await vi.advanceTimersByTimeAsync(2_000);
    expect(rate.streaming).toBe(false);
    const found = links(provider, 1);
    await vi.runAllTimersAsync();
    expect((await found)?.map((link) => link.text)).toEqual(["src/a.ts"]);
  });

  it("find the path printed last that exists", async () => {
    const { provider } = setup(["src/old.ts", "src/a.ts:3 and src/b.ts", "src/missing.ts", "$ "], {
      files: ["src/old.ts", "src/a.ts"],
    });

    const found = provider.lastPrintedPath();
    await vi.runAllTimersAsync();

    expect(await found).toEqual({ ...resolved("src/a.ts"), line: 3 });
  });

  it("never preview a path outside the project from the key that names none", async () => {
    const { provider, resolver } = setup(["src/a.ts", "/etc/hosts"], { files: ["src/a.ts"] });
    const etc = resolved("hosts", { path: "/etc/hosts", outside: true });
    (resolver as unknown as { store: (s: string, p: string, r: unknown) => void }).store(
      "s1",
      "/etc/hosts",
      etc,
    );

    const found = provider.lastPrintedPath();
    await vi.runAllTimersAsync();

    expect((await found)?.displayPath).toBe("src/a.ts");
    expect(tooltipText(etc, "linux")).toMatch(/^Outside the project: Preview/);
  });

  it("never throw into xterm.js", () => {
    const { provider } = setup(["src/a.ts"]);
    const broken = provider as unknown as { terminal: unknown };
    broken.terminal = { buffer: null };
    const callback = vi.fn();

    provider.provideLinks(1, callback);

    expect(callback).toHaveBeenCalledWith(undefined);
  });
});

describe("the cost of looking for links", () => {
  it("stays small per row on a full screen of output", () => {
    vi.useRealTimers();
    const lines = [
      "   Compiling termx-core v0.1.0 (/Users/me/termx/crates/termx-core)",
      "error[E0308]: mismatched types --> src/session.rs:120:17",
      "  12:30:45 info  request took 12.5ms, version 1.2.3, 3/4 done",
      "⏺ Update(apps/desktop/src/links/pathDetection.ts) with 42 additions",
      "plain text without anything to find in it at all, just words and words",
      ' File "/srv/app/main.py", line 42, in handler',
    ];
    const rows = Array.from({ length: 60 }, (_, index) => lines[index % lines.length] ?? "");
    const buffer = fakeBuffer(rows, 200);

    // Warm up the regular expressions, then measure.
    candidatesOfRows(buffer, 0, 59, 1_000);
    const runs = 50;
    const started = performance.now();
    for (let run = 0; run < runs; run++) candidatesOfRows(buffer, 0, 59, 1_000);
    const perRow = (performance.now() - started) / (runs * 60);

    // A frame is 16 ms; a full screen of 60 rows of 200 columns must cost a
    // small part of one. The budget is loose for slow CI machines: locally
    // it is a few microseconds per row.
    expect(perRow).toBeLessThan(0.25);
    console.info(`link detection: ${(perRow * 1000).toFixed(1)} µs per row of 200 columns`);
  });

  it("reads no cell of a row that cannot hold a path", () => {
    const buffer = fakeBuffer(["nothing here", "nor here"], 200);

    expect(candidatesOfRows(buffer, 0, 1, 10)).toEqual([]);
    expect(buffer.lines.map((line) => line.cellReads)).toEqual([0, 0]);
  });
});

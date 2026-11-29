import { describe, expect, it, vi } from "vitest";

import { changedRange, findMatches, MAX_MATCHES, splitLines } from "./codeText";
import {
  highlightingIdle,
  highlightLines,
  languageOf,
  MAX_HIGHLIGHT_BYTES,
  splitHtmlLines,
} from "./highlight";

/**
 * The SQL language loads only once the test opens this gate, so that a load
 * is certainly under way while `highlightingIdle()` waits.
 */
const sqlGate = vi.hoisted(() => {
  const gate: { opened?: Promise<void>; open?: () => void } = {};
  gate.opened = new Promise<void>((resolve) => {
    gate.open = resolve;
  });
  return gate as { opened: Promise<void>; open: () => void };
});

vi.mock("highlight.js/lib/languages/sql", async (importOriginal) => {
  await sqlGate.opened;
  return importOriginal();
});

describe("the text of a file", () => {
  it("is split in lines, without the empty one after a final line break", () => {
    expect(splitLines("a\nb\n")).toEqual(["a", "b"]);
    expect(splitLines("a\r\nb")).toEqual(["a", "b"]);
    expect(splitLines("")).toEqual([""]);
  });

  it("tells which lines changed between two versions", () => {
    expect(changedRange(["a", "b", "c"], ["a", "B", "c"])).toEqual({ from: 2, to: 2 });
    expect(changedRange(["a", "c"], ["a", "b1", "b2", "c"])).toEqual({ from: 2, to: 3 });
    expect(changedRange(["a", "b", "c"], ["a", "c"])).toEqual({ from: 2, to: 2 });
    expect(changedRange(["a"], ["a"])).toBeNull();
  });

  it("is searched without regard to case, every match counted", () => {
    expect(findMatches(["Abc abc", "x"], "abc")).toEqual([
      { line: 1, start: 0, end: 3 },
      { line: 1, start: 4, end: 7 },
    ]);
    expect(findMatches(["a"], "")).toEqual([]);
    expect(
      findMatches(
        Array.from({ length: MAX_MATCHES + 10 }, () => "x"),
        "x",
      ),
    ).toHaveLength(MAX_MATCHES);
  });
});

describe("highlighting", () => {
  it("keeps each line standalone when a span goes over a line break", () => {
    expect(splitHtmlLines('a<span class="c">/* one\ntwo */</span>b\nc')).toEqual([
      'a<span class="c">/* one</span>',
      '<span class="c">two */</span>b',
      "c",
    ]);
  });

  it("knows languages by the names the Rust side and Markdown give them", () => {
    expect(languageOf("TypeScript")).toBe("typescript");
    expect(languageOf("tsx")).toBe("typescript");
    expect(languageOf("rs")).toBe("rust");
    expect(languageOf("toml")).toBe("ini");
    expect(languageOf("klingon")).toBeNull();
    expect(languageOf(undefined)).toBeNull();
  });

  it("escapes the text it colours", async () => {
    const lines = await highlightLines('const s = "<img onerror=x>";', "javascript");
    expect(lines?.[0]).toContain("&lt;img onerror=x&gt;");
    expect(lines?.[0]).not.toContain("<img");
  });

  it("leaves too much text, and unknown languages, without colours", async () => {
    expect(await highlightLines("x".repeat(MAX_HIGHLIGHT_BYTES + 1), "javascript")).toBeNull();
    expect(await highlightLines("x", "klingon")).toBeNull();
  });

  it("says when no load is under way any more, so that none outlives a test", async () => {
    let finished = false;
    let idle = false;
    // A language no other test of this file loads, held back by its gate.
    void highlightLines("SELECT 1;", "sql").then(() => {
      finished = true;
    });
    const waiting = highlightingIdle().then(() => {
      idle = true;
    });

    // While the load is held back, it keeps waiting.
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(idle).toBe(false);
    expect(finished).toBe(false);

    sqlGate.open();
    await waiting;
    expect(idle).toBe(true);
    // The import is done: what the caller does with it is only queued.
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(finished).toBe(true);
  });
});

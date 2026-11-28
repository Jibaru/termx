import { describe, expect, it } from "vitest";

import { fakeBuffer, wrap } from "../test/fakeBuffer";
import { MAX_WRAPPED_ROWS, rangeOf, readLogicalLine, touchesRow, wrappedRows } from "./bufferLines";
import { findPathCandidates } from "./pathDetection";

describe("logical lines", () => {
  it("join the rows xterm.js wrapped, from any of them", () => {
    const buffer = fakeBuffer(
      ["before", ...wrap("see src/components/deep/Thing.tsx:12 ok", 16), "after"],
      16,
    );

    expect(wrappedRows(buffer, 2)).toEqual({ first: 1, last: 3 });
    expect(wrappedRows(buffer, 0)).toEqual({ first: 0, last: 0 });
    const line = readLogicalLine(buffer, 1, 3);
    expect(line.text).toBe("see src/components/deep/Thing.tsx:12 ok");
  });

  it("map a path that spans rows back to where it is on screen", () => {
    const buffer = fakeBuffer(wrap("see src/components/deep/Thing.tsx:12 ok", 16), 16);
    const line = readLogicalLine(buffer, 0, 2);
    const [candidate] = findPathCandidates(line.text);
    if (!candidate) throw new Error("no candidate");

    const range = rangeOf(line, candidate.start, candidate.end);

    // 1-based, the end inclusive: "src/" starts at column 5 of row 1,
    // ":12" ends at column 4 of row 3.
    expect(range).toEqual({ start: { x: 5, y: 1 }, end: { x: 4, y: 3 } });
    expect(touchesRow(range, 2)).toBe(true);
    expect(touchesRow(range, 4)).toBe(false);
  });

  it("count wide characters as the two cells they take", () => {
    const buffer = fakeBuffer(["編集 src/a.ts"], 40);
    const line = readLogicalLine(buffer, 0, 0);
    const [candidate] = findPathCandidates(line.text);
    if (!candidate) throw new Error("no candidate");

    // Two wide characters (4 cells) and a space: the path starts at column 6.
    expect(rangeOf(line, candidate.start, candidate.end)).toEqual({
      start: { x: 6, y: 1 },
      end: { x: 13, y: 1 },
    });
  });

  it("stop joining after a few rows", () => {
    const buffer = fakeBuffer(wrap("x".repeat(40 * 4), 4), 4);
    const { first, last } = wrappedRows(buffer, 20);
    expect(last - first).toBeLessThanOrEqual(2 * MAX_WRAPPED_ROWS);
    expect(20 - first).toBeLessThanOrEqual(MAX_WRAPPED_ROWS);
  });
});

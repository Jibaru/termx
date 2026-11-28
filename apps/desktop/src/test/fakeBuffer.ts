import type { BufferLike, CellLike, LineLike } from "../links/bufferLines";

/**
 * A buffer of xterm.js as far as links read it: rows of cells, wide
 * characters taking two (the second one empty, of width 0), and the rows
 * that continue the one above (`wrapped`).
 */

interface FakeCell extends CellLike {
  chars: string;
  width: number;
}

function isWide(char: string): boolean {
  const code = char.codePointAt(0) ?? 0;
  return (
    (code >= 0x1100 && code <= 0x115f) ||
    (code >= 0x2e80 && code <= 0xa4cf) ||
    (code >= 0xac00 && code <= 0xd7a3) ||
    (code >= 0xff00 && code <= 0xff60) ||
    code >= 0x1f300
  );
}

function cellsOf(text: string, cols: number): FakeCell[] {
  const cells: FakeCell[] = [];
  for (const char of text) {
    const width = isWide(char) ? 2 : 1;
    cells.push({ chars: char, width, getChars: () => char, getWidth: () => width });
    if (width === 2) cells.push({ chars: "", width: 0, getChars: () => "", getWidth: () => 0 });
  }
  while (cells.length < cols)
    cells.push({ chars: "", width: 1, getChars: () => "", getWidth: () => 1 });
  return cells.slice(0, cols);
}

export interface FakeRow {
  text: string;
  wrapped?: boolean;
}

export function fakeLine(
  text: string,
  cols: number,
  wrapped = false,
): LineLike & { cellReads: number } {
  const cells = cellsOf(text, cols);
  const line = {
    isWrapped: wrapped,
    length: cols,
    cellReads: 0,
    getCell: (x: number) => {
      line.cellReads += 1;
      return cells[x];
    },
    translateToString: (trimRight?: boolean) => {
      const joined = cells.map((cell) => (cell.width === 0 ? "" : cell.chars || " ")).join("");
      return trimRight ? joined.trimEnd() : joined;
    },
  };
  return line;
}

export function fakeBuffer(
  rows: (string | FakeRow)[],
  cols = 80,
): BufferLike & { viewportY: number; lines: ReturnType<typeof fakeLine>[] } {
  const lines = rows.map((row) =>
    typeof row === "string" ? fakeLine(row, cols) : fakeLine(row.text, cols, row.wrapped),
  );
  return {
    viewportY: 0,
    lines,
    get length() {
      return lines.length;
    },
    getLine: (y: number) => lines[y],
  };
}

/**
 * Text as a terminal of `cols` columns shows it: split into rows, the ones
 * after the first marked as wrapped.
 */
export function wrap(text: string, cols: number): FakeRow[] {
  const rows: FakeRow[] = [];
  for (let start = 0; start < text.length || rows.length === 0; start += cols) {
    rows.push({ text: text.slice(start, start + cols), wrapped: start > 0 });
  }
  return rows;
}

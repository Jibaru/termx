import type { IBufferRange } from "@xterm/xterm";

/**
 * The text of the terminal as paths are looked for in it: a logical line is
 * the rows that xterm.js wrapped because the text was wider than the
 * terminal, joined, with where each of its characters is on screen.
 *
 * Only the parts of the xterm.js buffer used here are named, so that tests
 * can build one.
 */

export interface CellLike {
  getChars(): string;
  getWidth(): number;
}

export interface LineLike {
  readonly isWrapped: boolean;
  readonly length: number;
  getCell(x: number, cell?: CellLike): CellLike | undefined;
  translateToString(trimRight?: boolean): string;
}

export interface BufferLike {
  readonly length: number;
  getLine(y: number): LineLike | undefined;
}

/** A path spread over more rows than this is not looked for. */
export const MAX_WRAPPED_ROWS = 16;

export interface LogicalLine {
  text: string;
  /** The first and last rows of the buffer it covers, from 0. */
  firstRow: number;
  lastRow: number;
  /** The row and column (from 0) of each character of `text`, and its width in cells. */
  rows: Int32Array;
  columns: Int32Array;
  widths: Int8Array;
}

/** The rows of the logical line `row` (from 0) is part of. */
export function wrappedRows(buffer: BufferLike, row: number): { first: number; last: number } {
  let first = row;
  while (first > 0 && row - first < MAX_WRAPPED_ROWS && buffer.getLine(first)?.isWrapped) first--;
  let last = row;
  while (
    last + 1 < buffer.length &&
    last - first < MAX_WRAPPED_ROWS &&
    buffer.getLine(last + 1)?.isWrapped
  ) {
    last++;
  }
  return { first, last };
}

/**
 * The text of rows `first` to `last`, joined, read cell by cell so that
 * wide characters (CJK, emoji) map back to their columns.
 */
export function readLogicalLine(
  buffer: BufferLike,
  first: number,
  last: number,
  cell?: CellLike,
): LogicalLine {
  const chars: string[] = [];
  const rows: number[] = [];
  const columns: number[] = [];
  const widths: number[] = [];
  let scratch = cell;
  for (let y = first; y <= last; y++) {
    const line = buffer.getLine(y);
    if (!line) break;
    for (let x = 0; x < line.length; x++) {
      const current = line.getCell(x, scratch);
      if (!current) break;
      scratch ??= current;
      const width = current.getWidth();
      // The second half of a wide character.
      if (width === 0) continue;
      const text = current.getChars() || " ";
      // Per code unit, as the string is indexed.
      for (const unit of text.split("")) {
        chars.push(unit);
        rows.push(y);
        columns.push(x);
        widths.push(width);
      }
    }
  }
  return {
    text: chars.join("").trimEnd(),
    firstRow: first,
    lastRow: last,
    rows: Int32Array.from(rows),
    columns: Int32Array.from(columns),
    widths: Int8Array.from(widths),
  };
}

/** Where the characters `start` to `end` (exclusive) of a logical line are, as xterm.js counts. */
export function rangeOf(line: LogicalLine, start: number, end: number): IBufferRange {
  const last = Math.max(start, end - 1);
  return {
    start: { x: (line.columns[start] ?? 0) + 1, y: (line.rows[start] ?? line.firstRow) + 1 },
    end: {
      x: (line.columns[last] ?? 0) + (line.widths[last] ?? 1),
      y: (line.rows[last] ?? line.firstRow) + 1,
    },
  };
}

/** Whether a range touches the row `row` (from 1, as xterm.js asks). */
export function touchesRow(range: IBufferRange, row: number): boolean {
  return range.start.y <= row && range.end.y >= row;
}

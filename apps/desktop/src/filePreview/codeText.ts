/** The text of a file in the preview: its lines, what changed, a search. */

/** How long lines that changed on disk stay marked. */
export const FLASH_MS = 1_200;

/** More matches than this are not marked: the count says so. */
export const MAX_MATCHES = 5_000;

export interface Match {
  /** From 1. */
  line: number;
  start: number;
  end: number;
}

/** The lines of a text, without the empty one after a final line break. */
export function splitLines(text: string): string[] {
  const lines = text.split(/\r?\n/);
  if (lines.length > 1 && lines.at(-1) === "") lines.pop();
  return lines;
}

/** The first and last lines (from 1) that differ between two versions, if any. */
export function changedRange(
  before: readonly string[],
  after: readonly string[],
): { from: number; to: number } | null {
  let start = 0;
  while (start < before.length && start < after.length && before[start] === after[start]) start++;
  if (start === before.length && start === after.length) return null;
  let endBefore = before.length - 1;
  let endAfter = after.length - 1;
  while (endBefore >= start && endAfter >= start && before[endBefore] === after[endAfter]) {
    endBefore--;
    endAfter--;
  }
  // Only lines removed: the line where they were is marked.
  return { from: start + 1, to: Math.max(start + 1, endAfter + 1) };
}

/**
 * Where `query` is in `lines`, ignoring case. `lowered`, the lines in lower
 * case worked out once per text, saves doing it again on every key typed.
 */
export function findMatches(
  lines: readonly string[],
  query: string,
  lowered?: readonly string[],
): Match[] {
  if (query === "") return [];
  const needle = query.toLowerCase();
  const matches: Match[] = [];
  for (let index = 0; index < lines.length && matches.length < MAX_MATCHES; index++) {
    const haystack = lowered?.[index] ?? (lines[index] ?? "").toLowerCase();
    for (
      let at = haystack.indexOf(needle);
      at !== -1;
      at = haystack.indexOf(needle, at + needle.length)
    ) {
      matches.push({ line: index + 1, start: at, end: at + needle.length });
      if (matches.length >= MAX_MATCHES) break;
    }
  }
  return matches;
}

// --- The rows on screen -------------------------------------------------------
//
// Only the lines in view, and a few around them, are in the page: a file of
// tens of thousands of lines costs what a screenful does. Without wrapping
// every line is one row high; with it, a line takes as many rows as its
// characters need at the width of the pane, which a monospaced font makes
// a good estimate (spacers above and below absorb what it misses).

/** The height of a row of the code view, in CSS pixels (`line-height` in `styles.css`). */
export const ROW_HEIGHT = 18;
/** Lines rendered above and below what is in view. */
export const OVERSCAN = 30;
/** The height assumed before the pane is measured (and in tests, which have no layout). */
export const FALLBACK_VIEWPORT = 720;
const TAB_WIDTH = 8;

/** How many columns `line` takes, tabs counted to the next stop. */
export function displayWidth(line: string): number {
  if (!line.includes("\t")) return line.length;
  let width = 0;
  for (const char of line)
    width = char === "\t" ? width + TAB_WIDTH - (width % TAB_WIDTH) : width + 1;
  return width;
}

/**
 * Where each line starts, in pixels from the top, and where the last one
 * ends (`length` is the number of lines plus one). `columns` is how many
 * characters fit in a row when lines wrap; `null` when they do not.
 */
export function lineOffsets(lines: readonly string[], columns: number | null): Float64Array {
  const offsets = new Float64Array(lines.length + 1);
  for (let index = 0; index < lines.length; index++) {
    const rows =
      columns === null ? 1 : Math.max(1, Math.ceil(displayWidth(lines[index] ?? "") / columns));
    offsets[index + 1] = (offsets[index] ?? 0) + rows * ROW_HEIGHT;
  }
  return offsets;
}

/** The index of the line at `top` pixels from the top. */
export function lineAt(offsets: Float64Array, top: number): number {
  let low = 0;
  let high = offsets.length - 2;
  while (low < high) {
    const middle = (low + high + 1) >> 1;
    if ((offsets[middle] ?? 0) <= top) low = middle;
    else high = middle - 1;
  }
  return Math.max(0, low);
}

/** The lines to render (indexes, the last one included) for a view at `top`. */
export function visibleRange(
  offsets: Float64Array,
  top: number,
  viewport: number,
  overscan = OVERSCAN,
): { first: number; last: number } {
  const count = offsets.length - 1;
  if (count <= 0) return { first: 0, last: -1 };
  const first = Math.max(0, lineAt(offsets, top) - overscan);
  const last = Math.min(count - 1, lineAt(offsets, top + viewport) + overscan);
  return { first, last };
}

/** Where to scroll for line `index` to be in the middle of the view. */
export function centredTop(offsets: Float64Array, index: number, viewport: number): number {
  const start = offsets[index] ?? 0;
  const end = offsets[index + 1] ?? start;
  return Math.max(0, (start + end) / 2 - viewport / 2);
}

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

/** Where `query` is in `lines`, ignoring case. */
export function findMatches(lines: readonly string[], query: string): Match[] {
  if (query === "") return [];
  const needle = query.toLowerCase();
  const matches: Match[] = [];
  for (let index = 0; index < lines.length && matches.length < MAX_MATCHES; index++) {
    const haystack = (lines[index] ?? "").toLowerCase();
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

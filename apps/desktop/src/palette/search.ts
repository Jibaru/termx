import {
  type Binding,
  COMMAND_LABELS,
  type CommandId,
  formatChord,
} from "../keybindings/keybindings";
import type { Session, SessionId } from "../lib/ipc";
import type { Platform } from "../lib/platform";

/**
 * What the command palette lists and how it finds it: every command that
 * can be bound to a key, with its shortcut, and every session, to go to it.
 * Plain functions, so that the ranking is tested without a window.
 */

export type PaletteItem =
  | {
      kind: "command";
      /** Unique among the items. */
      key: string;
      command: CommandId;
      label: string;
      /** The shortcut as the user types it, or `null` without one. */
      shortcut: string | null;
    }
  | {
      kind: "session";
      key: string;
      session: SessionId;
      label: string;
      /** Its project. */
      detail: string;
      /** What runs in it, for its glyph. */
      sessionKind: Session["kind"];
      /** Its "go to session n" shortcut, for the first nine; else `null`. */
      shortcut: string | null;
    };

/** Commands the palette does not offer: opening itself. */
const HIDDEN: ReadonlySet<CommandId> = new Set<CommandId>(["openCommandPalette"]);

/**
 * The items of the palette: the commands, then the sessions in `order`,
 * with the shortcuts of `keyEquivalents` (see `sessionKeyEquivalents`).
 */
export function paletteItems(
  bindings: readonly Binding[],
  platform: Platform,
  sessions: readonly Session[],
  keyEquivalents: ReadonlyMap<SessionId, string> = new Map(),
): PaletteItem[] {
  const commands = (Object.keys(COMMAND_LABELS) as CommandId[])
    .filter((command) => !HIDDEN.has(command))
    .map((command): PaletteItem => {
      const binding = bindings.find((candidate) => candidate.command === command);
      return {
        kind: "command",
        key: `command:${command}`,
        command,
        label: COMMAND_LABELS[command],
        shortcut: binding ? formatChord(binding.chord, platform) : null,
      };
    });
  const goTo = sessions.map((session): PaletteItem => ({
    kind: "session",
    key: `session:${session.id}`,
    session: session.id,
    label: session.title,
    detail: session.project.name,
    sessionKind: session.kind,
    shortcut: keyEquivalents.get(session.id) ?? null,
  }));
  return [...commands, ...goTo];
}

/** Where the query was found in a text, and how well. */
export interface FuzzyMatch {
  score: number;
  /**
   * The characters of the text that matched, in order, as indices of its
   * code points (`[...text]`), not of its UTF-16 units.
   */
  positions: number[];
}

const WORD_CHARACTER = /[\p{L}\p{N}]/u;

function isWordStart(chars: readonly string[], index: number): boolean {
  if (index === 0) return true;
  return !WORD_CHARACTER.test(chars[index - 1] ?? " ");
}

/**
 * Whether every character of `query` is in `text`, in order (case and
 * accents aside), and how well: a match at the start of words, characters
 * in a row and the text starting with the query rank higher; letters
 * skipped rank a little lower. `null` when it is not there. Spaces in the
 * query are ignored: "go ses" finds "Go to session".
 */
export function fuzzyMatch(query: string, text: string): FuzzyMatch | null {
  const needle = fold(query).filter((char) => !/\s/u.test(char));
  const first = needle[0];
  if (first === undefined) return { score: 0, positions: [] };
  const haystack = fold(text);
  // Tried from the first occurrence of the first character, and from each
  // word that starts with it: small texts, few tries.
  const starts: number[] = [];
  haystack.forEach((char, index) => {
    if (char === first && (starts.length === 0 || isWordStart(haystack, index))) {
      starts.push(index);
    }
  });
  let best: FuzzyMatch | null = null;
  for (const start of starts) {
    const found = matchFrom(needle, haystack, start);
    if (found && (!best || found.score > best.score)) best = found;
  }
  return best;
}

function matchFrom(
  needle: readonly string[],
  haystack: readonly string[],
  start: number,
): FuzzyMatch | null {
  const positions: number[] = [];
  let score = 0;
  let at = start;
  for (const char of needle) {
    const previous = positions.at(-1);
    let found = -1;
    // The next character in a row, else the next word that starts with
    // it, else its next occurrence.
    for (let index = at; index < haystack.length; index += 1) {
      if (haystack[index] !== char) continue;
      if (found === -1) found = index;
      if ((previous !== undefined && index === previous + 1) || isWordStart(haystack, index)) {
        found = index;
        break;
      }
    }
    if (found === -1) return null;
    score += 1;
    if (isWordStart(haystack, found)) score += 6;
    if (previous !== undefined && found === previous + 1) score += 7;
    if (previous !== undefined) score -= Math.min(found - previous - 1, 10) * 0.5;
    positions.push(found);
    at = found + 1;
  }
  if (positions[0] === 0) score += 6;
  if (needle.every((char, index) => haystack[index] === char)) score += 10;
  return { score, positions };
}

/** The code points of `text`, in lower case and without accents, one for each. */
function fold(text: string): string[] {
  return Array.from(text).map((char) => {
    const plain = Array.from(char.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase());
    return plain.length === 1 && plain[0] !== undefined ? plain[0] : char;
  });
}

export interface RankedItem {
  item: PaletteItem;
  /** The characters of the label that matched, to highlight them. */
  positions: number[];
}

/**
 * The items that match `query`, best first. A session is also found by its
 * project, and by "session"; a command also by its shortcut is not: keys
 * are not words. Equal scores keep the order of `items`. Without a query,
 * every item, in order.
 */
export function searchPalette(items: readonly PaletteItem[], query: string): RankedItem[] {
  if (query.trim() === "") return items.map((item) => ({ item, positions: [] }));
  const ranked: { item: PaletteItem; positions: number[]; score: number; order: number }[] = [];
  items.forEach((item, order) => {
    const onLabel = fuzzyMatch(query, item.label);
    let score = onLabel?.score ?? null;
    if (item.kind === "session") {
      const onDetail = fuzzyMatch(query, `${item.label} ${item.detail} session`);
      // Found through its project: below a match on the title itself.
      if (onDetail && (score === null || onDetail.score - 1 > score)) score = onDetail.score - 1;
    }
    if (score === null) return;
    ranked.push({ item, positions: onLabel?.positions ?? [], score, order });
  });
  ranked.sort((a, b) => b.score - a.score || a.order - b.order);
  return ranked.map(({ item, positions }) => ({ item, positions }));
}

/** The results of one kind, under a small header. */
export interface PaletteGroup {
  kind: PaletteItem["kind"];
  title: string;
  results: RankedItem[];
}

const GROUP_TITLES: Record<PaletteItem["kind"], string> = {
  command: "Commands",
  session: "Sessions",
};

/**
 * `results` in groups of one kind, as the palette shows them: the group of
 * the best result first, and the order of `results` within each. The
 * selection moves through them in this order.
 */
export function groupResults(results: readonly RankedItem[]): PaletteGroup[] {
  const groups: PaletteGroup[] = [];
  for (const result of results) {
    let group = groups.find((candidate) => candidate.kind === result.item.kind);
    if (!group) {
      group = { kind: result.item.kind, title: GROUP_TITLES[result.item.kind], results: [] };
      groups.push(group);
    }
    group.results.push(result);
  }
  return groups;
}

import type { Session } from "../lib/ipc";
import { isLive } from "../workspace/describe";

/**
 * The permission prompt of Claude Code, read from the screen of a session,
 * and how the window answers it.
 *
 * The hooks of the termx plugin say *that* Claude Code waits for a
 * permission (`waitingForPermission`), never what it asks: by design they
 * send no tool input, which can hold secrets. What it asks is on the
 * screen of the session, where the user would read it:
 *
 * ```text
 * ╭──────────────────────────────────────────────╮
 * │ Bash command                                 │
 * │                                              │
 * │   pnpm test auth                             │
 * │   Run the auth tests                         │
 * │                                              │
 * │ Do you want to proceed?                      │
 * │ ❯ 1. Yes                                     │
 * │   2. Yes, and don't ask again for pnpm test… │
 * │   3. No, and tell Claude what to do… (esc)   │
 * ╰──────────────────────────────────────────────╯
 * ```
 *
 * The window answers by typing the number of the option the user picked,
 * which Claude Code takes as choosing it: the same key the user would
 * press in the pane. It does so only:
 *
 * - for a fresh `waitingForPermission` reported by the hooks (whose
 *   messages carry the ticket of the session), never for a state a
 *   program claimed about itself (`OSC 7501`);
 * - after reading the screen again, at the moment of the click, and
 *   finding the very prompt the user was shown (`signature`);
 * - for an option whose words say what it does: "Yes", "Yes, and don't
 *   ask again…", "No…". A prompt without both a yes and a no is not
 *   answered from the window at all.
 *
 * Nothing here ever answers on its own: `answerPermission` is called from
 * a click or Enter on a button that shows what will be allowed.
 */

/** What the user can answer. */
export type PermissionChoice = "allow" | "always" | "deny";

export interface PermissionOption {
  /** The key that picks it: its number. */
  key: string;
  /** Its words, as Claude Code shows them, cleaned (`cleanText`). */
  label: string;
  choice: PermissionChoice;
}

export interface PermissionPrompt {
  /** What is asked, in Claude Code's words: "Bash command", "Edit file". */
  tool: string;
  /**
   * Every row of the prompt between what is asked and the question: the
   * command or the file on as many rows as it takes, and the description,
   * as the screen shows them (cleaned, common indentation removed).
   */
  body: string[];
  /**
   * The first row of `body`, for one line (a row of the sidebar, the
   * island), ending in "…" when there is more; `null` without a body.
   */
  summary: string | null;
  /** The question: "Do you want to proceed?". */
  question: string;
  /** The options the window can answer with, in their order. */
  options: PermissionOption[];
  /**
   * The whole prompt as the screen shows it, from under the top of its box
   * to its last option, cleaned: what the popover shows, and what is
   * compared when the screen is read again.
   */
  text: string;
  /** The same for the same prompt read twice, different for another one: `text`. */
  signature: string;
}

/** The longest row kept; a longer one is not a prompt the window can show whole. */
const MAX_ROW = 400;
/** At most this many rows between the top of the box and the question. */
const MAX_HEADER_ROWS = 24;
/** A prompt with more than this many rows below its options is history, not a prompt. */
const MAX_TRAILING_ROWS = 4;
/** The longest summary, before its "…". */
const MAX_SUMMARY = 160;

const QUESTION = /^Do you want to .{1,120}\?$/;
const OPTION = /^(?:[❯›>▶]\s*)?([1-9])[.)]\s+(.+)$/;
/** The top of a box: corners and a rule of box-drawing characters, nothing else. */
const BOX_TOP = /^\s*╭─{3,}╮$/;
const BOX_BOTTOM = /^\s*╰─{3,}╯$/;
/** A row inside a box: a side, then the content, then a side. */
const BOX_ROW = /^\s*│(.*)│$/;
/** A rule across the screen, from its first column, above a prompt drawn without sides. */
const RULE = /^[─━]{10,}$/;
/** A row made only of a rule, wherever it starts. */
const ANY_RULE = /^\s*[─━]{3,}\s*$/;
/** A rule from the first column, as under a prompt drawn without sides. */
const COLUMN_RULE = /^[─━]{3,}/;

/**
 * `text` as plain words to show: no control characters, no characters that
 * change the direction of text or hide themselves, spaces collapsed, cut to
 * a sensible length. Rendered as text, never as markup.
 */
export function cleanText(text: string, max = 240): string {
  const plain = stripHidden(text).replace(/\s+/g, " ").trim();
  return plain.length > max ? `${plain.slice(0, max - 1)}…` : plain;
}

/** `text` without the characters `isHidden` names; spaces are kept. */
function stripHidden(text: string): string {
  return Array.from(text, (char) => (isHidden(char.codePointAt(0) ?? 0) ? "" : char)).join("");
}

/**
 * C0 and C1 controls, the marks that change the direction of text, and the
 * invisible characters that could make one string look like another.
 */
function isHidden(code: number): boolean {
  return (
    code <= 0x1f ||
    (code >= 0x7f && code <= 0x9f) ||
    (code >= 0x200b && code <= 0x200f) ||
    (code >= 0x202a && code <= 0x202e) ||
    (code >= 0x2060 && code <= 0x2069) ||
    code === 0xfeff
  );
}

function classify(label: string): PermissionChoice | null {
  if (/^yes,? and don[’']?t ask again\b/i.test(label)) return "always";
  if (/^yes,? allow all\b.*\bduring this session\b/i.test(label)) return "always";
  if (/^yes\b/i.test(label)) return "allow";
  if (/^no\b/i.test(label)) return "deny";
  return null;
}

/** The content of `row` of a box, or `null` when it is not a row of a box. */
function insideBox(row: string): string | null {
  const match = BOX_ROW.exec(row.trimEnd());
  return match ? (match[1] ?? "").replace(/^ /, "").trimEnd() : null;
}

/** Rows without their common indentation, and without blank rows at either end. */
function dedent(rows: string[]): string[] {
  let first = 0;
  let last = rows.length - 1;
  while (first <= last && (rows[first] ?? "").trim() === "") first++;
  while (last >= first && (rows[last] ?? "").trim() === "") last--;
  const kept = rows.slice(first, last + 1);
  const indent = Math.min(
    ...kept.filter((row) => row.trim() !== "").map((row) => /^ */.exec(row)?.[0].length ?? 0),
  );
  return kept.map((row) => (row.trim() === "" ? "" : row.slice(indent)));
}

/**
 * The permission prompt at the bottom of `rows` (the screen of a session,
 * top to bottom), or `null` when there is none, or it cannot be read whole
 * and bounded with confidence: then the window offers no answer at all,
 * rather than one for something the user was not shown.
 *
 * Two layouts are read: a box with sides (`╭─╮`, `│ … │`, `╰─╯`), whose
 * every row from its top to its last option must have both sides; and a
 * rule across the whole width of the screen (`cols` columns) from its first
 * column, under which every row of the prompt is indented or blank, and no
 * other row is a rule. A line inside the prompt (a heredoc, a `---`, a short
 * rule a carriage return put in the first column) can therefore never pass
 * for the top of the box: the prompt is then not read at all.
 */
export function parsePermissionPrompt(
  screen: readonly string[],
  cols: number,
): PermissionPrompt | null {
  const raw = screen.map((row) => stripHidden(row).trimEnd());
  if (raw.some((row) => row.length > MAX_ROW)) return null;
  // Where the question and the options are, read through a box's sides if any.
  const loose = raw.map((row) => insideBox(row) ?? row);

  // The last question on screen: a prompt is drawn at the bottom.
  let question = -1;
  for (let i = loose.length - 1; i >= 0; i--) {
    if (QUESTION.test((loose[i] ?? "").trim())) {
      question = i;
      break;
    }
  }
  if (question < 0) return null;

  const options: { key: string; label: string }[] = [];
  let end = question + 1;
  for (; end < loose.length; end++) {
    const match = OPTION.exec((loose[end] ?? "").trim());
    if (!match) break;
    const key = match[1] ?? "";
    // Numbered 1, 2, 3… in order, or it is not a list of options.
    if (key !== String(options.length + 1)) return null;
    options.push({ key, label: cleanText(match[2] ?? "") });
  }
  if (options.length < 2) return null;
  const trailing = raw
    .slice(end)
    .filter((row) => row.trim() !== "" && !BOX_BOTTOM.test(row) && insideBox(row)?.trim() !== "");
  if (trailing.length > MAX_TRAILING_ROWS) return null;
  // A rule from the first column under the options: a prompt drawn over the
  // input box of Claude Code, not one of its prompts.
  if (raw.slice(end).some((row) => COLUMN_RULE.test(row))) return null;

  // Up from the question to the top of the box, within MAX_HEADER_ROWS.
  let top = -1;
  for (let i = question - 1; i >= 0 && question - i <= MAX_HEADER_ROWS + 1; i--) {
    const row = raw[i] ?? "";
    if (BOX_TOP.test(row) || (RULE.test(row) && row.length >= cols - 1)) {
      top = i;
      break;
    }
  }
  if (top < 0) return null;
  const boxed = BOX_TOP.test(raw[top] ?? "");
  // Any other rule between the top and the question: the top may not be
  // the real one.
  if (raw.slice(top + 1, question).some((row) => ANY_RULE.test(row))) return null;

  // Every row of the prompt, from under the top to the last option, must
  // belong to it: the content of a box row, or an indented or blank row
  // under a rule. A row that does not (one the terminal wrapped, text that
  // is not the prompt's) means the prompt cannot be bounded.
  const rows: string[] = [];
  for (let i = top + 1; i < end; i++) {
    const row = raw[i] ?? "";
    if (boxed) {
      const content = insideBox(row);
      if (content === null) return null;
      rows.push(content);
    } else {
      if (row !== "" && !row.startsWith(" ")) return null;
      rows.push(row);
    }
  }
  const header = dedent(rows.slice(0, question - top - 1));
  const tool = (header[0] ?? "").trim();
  if (tool === "") return null;
  const body = dedent(header.slice(1));

  const answerable: PermissionOption[] = [];
  const seen = new Set<PermissionChoice>();
  for (const option of options) {
    const choice = classify(option.label);
    // One option per choice: the first that says it.
    if (choice === null || seen.has(choice)) continue;
    seen.add(choice);
    answerable.push({ ...option, choice });
  }
  if (!seen.has("allow") || !seen.has("deny")) return null;

  const first = body[0] === undefined ? null : cleanText(body[0], MAX_SUMMARY);
  const summary =
    first === null ? null : body.length > 1 && !first.endsWith("…") ? `${first} …` : first;
  const text = dedent(rows).join("\n");
  return {
    tool,
    body,
    summary,
    question: cleanText(loose[question] ?? ""),
    options: answerable,
    text,
    signature: text,
  };
}

/** The short name of what is asked, for a label: "Bash" for "Bash command". */
export function toolName(prompt: PermissionPrompt): string {
  return prompt.tool.replace(/\s+command$/i, "");
}

/** How long the screen must be still before a prompt on it may be answered. */
export const SETTLE_MS = 300;
/**
 * How long before the wait was reported the screen may have last changed:
 * the hook and the drawing of the prompt race, by little. A screen that has
 * been still since long before the wait shows a prompt that is not its.
 */
export const ORDER_SLACK_MS = 2000;

/** What the window reads and types, by session. Tests replace it. */
export interface PermissionTarget {
  /** The rows on screen of the session, or `null` without a terminal. */
  screen: (session: Session) => { rows: readonly string[]; cols: number } | null;
  /** When the screen of the session last changed (ms since 1970), or `null`. */
  changedAt: (session: Session) => number | null;
  /** Types `keys` into the session; `false` if nothing was sent. */
  type: (session: Session, keys: string) => boolean;
}

/** A prompt on screen, with whether it may be answered yet. */
export interface ReadPrompt extends PermissionPrompt {
  /** The screen has been still for `SETTLE_MS`: the prompt may be answered. */
  settled: boolean;
}

/**
 * Whether the window may read and answer the permission prompt of
 * `session`: its process runs, and the hooks (not the program itself)
 * report a fresh wait for a permission.
 */
export function canAnswer(session: Session): boolean {
  const agent = session.agent;
  return (
    isLive(session) &&
    agent?.source === "hooks" &&
    agent.status === "waitingForPermission" &&
    !agent.stale
  );
}

/**
 * The prompt of `session`, when the window may answer it and it is on
 * screen: only if the screen changed since about when the wait was
 * reported (the prompt came with the wait, it was not there before it).
 */
export function readPrompt(
  session: Session,
  target: PermissionTarget,
  now = Date.now(),
): ReadPrompt | null {
  if (!canAnswer(session)) return null;
  const screen = target.screen(session);
  const changedAt = target.changedAt(session);
  const since = session.agent?.waitingSince ?? null;
  if (!screen || changedAt === null || since === null) return null;
  if (changedAt < since - ORDER_SLACK_MS) return null;
  const prompt = parsePermissionPrompt(screen.rows, screen.cols);
  return prompt ? { ...prompt, settled: now - changedAt >= SETTLE_MS } : null;
}

/**
 * What became of an answer: `sent` (the key was typed), `changed` (the
 * prompt on screen is no longer the one shown, it is gone, or the screen
 * is still changing) or `unavailable` (the session no longer waits, or the
 * prompt has no such option).
 */
export type AnswerResult = "sent" | "changed" | "unavailable";

/**
 * Answers the prompt of `session` with `choice`, if it is still `expected`,
 * the prompt the user was shown, and the screen is still.
 */
export function answerPrompt(
  session: Session,
  expected: PermissionPrompt,
  choice: PermissionChoice,
  target: PermissionTarget,
): AnswerResult {
  if (!canAnswer(session)) return "unavailable";
  const now = readPrompt(session, target);
  if (now?.signature !== expected.signature || !now.settled) return "changed";
  const option = now.options.find((each) => each.choice === choice);
  if (!option) return "unavailable";
  return target.type(session, option.key) ? "sent" : "unavailable";
}

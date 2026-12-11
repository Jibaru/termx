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
  /** The command or the file, on its first line, when the prompt shows one. */
  detail: string | null;
  /** The question: "Do you want to proceed?". */
  question: string;
  /** The options the window can answer with, in their order. */
  options: PermissionOption[];
  /** The same for the same prompt read twice, different for another one. */
  signature: string;
}

/** The longest text kept from the screen. */
const MAX_TEXT = 240;
/** At most this many rows of the dialog above its question are read. */
const MAX_HEADER_ROWS = 14;
/** A prompt with more than this many rows below its options is history, not a prompt. */
const MAX_TRAILING_ROWS = 4;

const QUESTION = /^Do you want to .{1,120}\?$/;
const OPTION = /^(?:[❯›>▶]\s*)?([1-9])[.)]\s+(.+)$/;
const BORDER = /^[\s─━═╭╮╰╯┌┐└┘╔╗╚╝-]{3,}$/;

/**
 * `text` as plain words to show: no control characters, no characters that
 * change the direction of text or hide themselves, spaces collapsed, cut to
 * a sensible length. Rendered as text, never as markup.
 */
export function cleanText(text: string, max = MAX_TEXT): string {
  const plain = Array.from(text, (char) => (isHidden(char.codePointAt(0) ?? 0) ? "" : char))
    .join("")
    .replace(/\s+/g, " ")
    .trim();
  return plain.length > max ? `${plain.slice(0, max - 1)}…` : plain;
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

/** A row of the screen without the sides of the box Claude Code draws around a dialog. */
function unbox(row: string): string {
  return row
    .replace(/^\s*[│┃║|]\s?/, "")
    .replace(/\s*[│┃║|]\s*$/, "")
    .trimEnd();
}

function classify(label: string): PermissionChoice | null {
  if (/^yes,? and don[’']?t ask again\b/i.test(label)) return "always";
  if (/^yes,? allow all\b.*\bduring this session\b/i.test(label)) return "always";
  if (/^yes\b/i.test(label)) return "allow";
  if (/^no\b/i.test(label)) return "deny";
  return null;
}

/**
 * The permission prompt at the bottom of `rows` (the screen of a session,
 * top to bottom), or `null` when there is none, or it does not read as one
 * the window can answer.
 */
export function parsePermissionPrompt(rows: readonly string[]): PermissionPrompt | null {
  const lines = rows.map(unbox);
  // The last question on screen: a prompt is drawn at the bottom.
  let question = -1;
  for (let i = lines.length - 1; i >= 0; i--) {
    if (QUESTION.test((lines[i] ?? "").trim())) {
      question = i;
      break;
    }
  }
  if (question < 0) return null;

  const options: { key: string; label: string }[] = [];
  let end = question + 1;
  for (; end < lines.length; end++) {
    const match = OPTION.exec((lines[end] ?? "").trim());
    if (!match) break;
    const key = match[1] ?? "";
    // Numbered 1, 2, 3… in order, or it is not a list of options.
    if (key !== String(options.length + 1)) return null;
    options.push({ key, label: cleanText(match[2] ?? "") });
  }
  if (options.length < 2) return null;
  const trailing = lines.slice(end).filter((line) => line.trim() !== "" && !BORDER.test(line));
  if (trailing.length > MAX_TRAILING_ROWS) return null;

  // Above the question, up to the top of the box: what is asked.
  // Without the top of the box in sight, what is asked cannot be told
  // apart from what was printed before: no prompt, rather than a wrong one.
  const header: string[] = [];
  let top = false;
  for (let i = question - 1; i >= 0 && question - i <= MAX_HEADER_ROWS; i--) {
    const line = lines[i] ?? "";
    if (BORDER.test(line)) {
      top = true;
      break;
    }
    if (line.trim() !== "") header.unshift(cleanText(line));
  }
  if (!top || header.length === 0) return null;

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

  const tool = header[0] ?? "";
  const detail = header[1] ?? null;
  const asked = cleanText(lines[question] ?? "");
  return {
    tool,
    detail,
    question: asked,
    options: answerable,
    signature: [tool, detail ?? "", asked, ...options.map((o) => `${o.key}.${o.label}`)].join("\n"),
  };
}

/** The short name of what is asked, for a label: "Bash" for "Bash command". */
export function toolName(prompt: PermissionPrompt): string {
  return prompt.tool.replace(/\s+command$/i, "");
}

/** What the window reads and types, by session. Tests replace it. */
export interface PermissionTarget {
  /** The rows on screen of the session, or `null` without a terminal. */
  screen: (session: Session) => readonly string[] | null;
  /** Types `keys` into the session; `false` if nothing was sent. */
  type: (session: Session, keys: string) => boolean;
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

/** The prompt of `session`, when the window may answer it and it is on screen. */
export function readPrompt(session: Session, target: PermissionTarget): PermissionPrompt | null {
  if (!canAnswer(session)) return null;
  const screen = target.screen(session);
  return screen ? parsePermissionPrompt(screen) : null;
}

/**
 * What became of an answer: `sent` (the key was typed), `changed` (the
 * prompt on screen is no longer the one shown, or it is gone) or
 * `unavailable` (the session no longer waits, or has no such option).
 */
export type AnswerResult = "sent" | "changed" | "unavailable";

/**
 * Answers the prompt of `session` with `choice`, if it is still `expected`,
 * the prompt the user was shown.
 */
export function answerPrompt(
  session: Session,
  expected: PermissionPrompt,
  choice: PermissionChoice,
  target: PermissionTarget,
): AnswerResult {
  if (!canAnswer(session)) return "unavailable";
  const now = readPrompt(session, target);
  if (now?.signature !== expected.signature) return "changed";
  const option = now.options.find((each) => each.choice === choice);
  if (!option) return "unavailable";
  return target.type(session, option.key) ? "sent" : "unavailable";
}

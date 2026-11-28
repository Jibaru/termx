/**
 * Finds what may be file paths in a line of terminal output. Nothing here
 * touches the file system: each candidate is checked by the Rust side
 * (`resolvePaths`) before it is underlined, so these rules aim at finding
 * every path a person would click while sending few strings that cannot be
 * one.
 *
 * The approach (find a line and column suffix, then the path before it; a
 * fallback for Python tracebacks; a cap on candidates per line) follows the
 * terminal link detection of VS Code (`terminalLinkParsing.ts`, MIT); the
 * code and the rules below are termx's own.
 *
 * What counts as a path:
 *
 * - Anything with a separator: `src/a.ts`, `./a`, `../a`, `~/a`, `/abs/a`,
 *   `C:\a\b`, `C:/a`, and local `file://` URIs.
 * - A bare file name with an extension (`README.md`, `x.py`, `.env`) or one
 *   of a few well-known names without one (`Makefile`, `Dockerfile`...).
 * - Followed, optionally, by `:line`, `:line:column`, `(line)`,
 *   `(line,column)` or `#Lline`; Python's `File "x", line N` too.
 * - Without what surrounds it: quotes, backticks, brackets, a leading `@`,
 *   the tool call Claude Code prints around it (`Edit(src/a.ts)`), a
 *   pytest test after `::`, and punctuation at the end of a sentence.
 *
 * What does not, so that it is never sent:
 *
 * - Text without a letter: version numbers (`1.2.3`), times (`12:30`),
 *   ratios and dates (`3/4`, `1/2/2024`), numbers (`3.14`, `12.5ms`).
 * - Paths on another machine or a device (`\\host\share`, `//host`,
 *   `\\?\`, `/net/host`, `file://host/`), however they are spelled or
 *   encoded: looking one up connects to that host (`networkPaths.ts`).
 * - URLs of any other scheme (the web links addon has them), e-mail
 *   addresses, globs (`src/**\/*.ts`), and paths shortened with `…`.
 * - Abbreviations such as `e.g` and `i.e`: a bare name needs a base or an
 *   extension of two characters or more.
 */

import { isNetworkPath, isRemoteFileUri } from "./networkPaths";

export interface PathCandidate {
  /** Where the link starts in the text, as an index of the string. */
  start: number;
  /** Where it ends, exclusive. It covers the line suffix too. */
  end: number;
  /**
   * The strings to ask the Rust side about, most likely first: `a/src/x.ts`
   * of a Git diff is also tried as `src/x.ts`.
   */
  paths: string[];
  line?: number;
  column?: number;
}

/** Lines longer than this are not scanned (minified code, base64 blobs). */
export const MAX_LINE_LENGTH = 4096;
/** At most this many candidates are taken from one line. */
export const MAX_CANDIDATES_PER_LINE = 10;
/** Longer strings are not paths anyone clicks. */
export const MAX_PATH_LENGTH = 1024;

/** Runs of text that may hold a path: no spaces, quotes, pipes or box drawing. */
const TOKEN = /[^\s"'`<>|=\u2500-\u257f]+/gu;
/** Python's traceback lines. */
const PYTHON_FRAME = /File "([^"\n]{1,1024})", line (\d+)/g;
/** A quoted path with spaces in it. */
const QUOTED = /(["'`])([^"'`\n]{2,1024}?)\1(?::(\d+)(?::(\d+))?)?/g;
/** A path that starts from somewhere: the root, home, here, a drive. */
const ROOTED = /^(?:~?\/|\.\.?[\\/]|[A-Za-z]:[\\/])[^\s]/;
const SCHEME = /^[a-z][a-z0-9+.-]*:\/\//i;
const LETTER = /\p{L}/u;
const WINDOWS_DRIVE = /^[A-Za-z]:[\\/]/;
/** What no path a person clicks contains. */
const FORBIDDEN = /[*?…\p{Cc}]/u;
const BARE_NAME = /^\.?[\p{L}\p{N}_-][\p{L}\p{N}_.+-]*$/u;
const EXTENSION = /\.([A-Za-z][A-Za-z0-9]{0,9})$/;
const DOTFILE = /^\.[A-Za-z][\w.-]*$/;
const WELL_KNOWN = new Set([
  "Makefile",
  "makefile",
  "GNUmakefile",
  "Dockerfile",
  "Containerfile",
  "Justfile",
  "justfile",
  "Procfile",
  "Gemfile",
  "Rakefile",
  "Vagrantfile",
  "Jenkinsfile",
  "LICENSE",
  "README",
  "CHANGELOG",
  "CODEOWNERS",
]);

/** Suffixes giving a line, tried at the end of a token, after the path. */
const SUFFIXES: readonly RegExp[] = [
  /:(\d+)(?::(\d+))?$/,
  /\((\d+)(?:,\s?(\d+))?\)$/,
  /#L(\d+)(?:C(\d+))?$/,
];

/** The name of a tool call, up to its opening parenthesis: `Edit(`. */
const TOOL_CALL = /^[A-Z][A-Za-z]{1,30}\(/;

const OPENERS = "([{<";
const CLOSERS = ")]}>";
const TRAILING = new Set([".", ",", ";", ":", "!", "?", "*", "'", '"']);

/** The candidates of `text`, in the order they appear. */
export function findPathCandidates(text: string): PathCandidate[] {
  if (text.length === 0 || text.length > MAX_LINE_LENGTH || !mayHoldPath(text)) return [];

  const found: PathCandidate[] = [];
  const taken: [number, number][] = [];
  const free = (start: number, end: number) =>
    taken.every(([from, to]) => end <= from || start >= to);
  const add = (candidate: PathCandidate) => {
    if (!free(candidate.start, candidate.end)) return;
    taken.push([candidate.start, candidate.end]);
    found.push(candidate);
  };

  for (const match of text.matchAll(PYTHON_FRAME)) {
    const path = match[1] ?? "";
    const start = match.index + 'File "'.length;
    if (!looksLikePath(path)) continue;
    add({ start, end: match.index + match[0].length, paths: [path], line: Number(match[2]) });
  }

  for (const match of text.matchAll(QUOTED)) {
    const inner = match[2] ?? "";
    // Without spaces, the token scan below finds it, with its suffix.
    // Only paths that say where they start: in prose, quotes are also
    // apostrophes, and "it's a/b c's" is no path.
    if (!/\s/.test(inner) || !ROOTED.test(inner) || !looksLikePath(inner)) continue;
    const start = match.index + 1;
    const line = match[3] === undefined ? undefined : Number(match[3]);
    const column = match[4] === undefined ? undefined : Number(match[4]);
    const end = line === undefined ? start + inner.length : match.index + match[0].length;
    add({
      start,
      end,
      paths: [inner],
      ...(line === undefined ? {} : { line }),
      ...(column === undefined ? {} : { column }),
    });
  }

  for (const match of text.matchAll(TOKEN)) {
    if (found.length >= MAX_CANDIDATES_PER_LINE) break;
    const candidate = parseToken(match[0], match.index);
    if (candidate) add(candidate);
  }

  return found.sort((a, b) => a.start - b.start).slice(0, MAX_CANDIDATES_PER_LINE);
}

/**
 * The quick refusal of most lines of output: no separator, no dot, no
 * well-known name. Cheap enough to run on every visible row.
 */
export function mayHoldPath(text: string): boolean {
  return /[./\\~]/.test(text) || hasWellKnownName(text);
}

function hasWellKnownName(text: string): boolean {
  for (const name of WELL_KNOWN) if (text.includes(name)) return true;
  return false;
}

/** The candidate a token of the line holds, if any. `offset` is where it starts. */
function parseToken(token: string, offset: number): PathCandidate | null {
  let start = 0;
  let end = token.length;

  // A Markdown link: the target is what can be a path.
  const markdown = token.indexOf("](");
  if (markdown !== -1) start = markdown + 2;

  // What wraps it in front.
  while (start < end && (OPENERS.includes(token[start] ?? "") || token[start] === "*")) start++;

  // And at the end: punctuation, and closing brackets that close nothing
  // in the token (`foo(12,3)` keeps its own).
  for (;;) {
    const last = token[end - 1] ?? "";
    if (end > start && TRAILING.has(last)) {
      end--;
      continue;
    }
    const closer = CLOSERS.indexOf(last);
    if (end > start && closer !== -1) {
      const body = token.slice(start, end);
      const opener = OPENERS[closer] ?? "";
      if (count(body, opener) < count(body, last)) {
        end--;
        continue;
      }
    }
    break;
  }
  if (end - start < 2) return null;

  // A tool call of Claude Code: `Edit(src/a.ts)`, `Read(src/a.ts)`. The
  // name and its parentheses are left out when they wrap the whole token.
  const call = TOOL_CALL.exec(token.slice(start, end));
  if (call && token[end - 1] === ")") {
    const inner = parseToken(
      token.slice(start + call[0].length, end - 1),
      offset + start + call[0].length,
    );
    if (inner) return inner;
  }

  let body = token.slice(start, end);
  let line: number | undefined;
  let column: number | undefined;

  const scheme = SCHEME.exec(body);
  if (scheme) {
    if (scheme[0].toLowerCase() !== "file://") return null;
    const parsed = parseFileUri(body);
    if (!parsed) return null;
    return {
      start: offset + start,
      end: offset + end,
      paths: [parsed.path],
      ...(parsed.line === undefined ? {} : { line: parsed.line }),
      ...(parsed.column === undefined ? {} : { column: parsed.column }),
    };
  }

  let path = body;
  // pytest's node ids: `tests/test_a.py::TestA::test_b[1]` is the file.
  const node = path.indexOf("::");
  if (node > 0) path = path.slice(0, node);
  for (const suffix of SUFFIXES) {
    const match = suffix.exec(path);
    if (!match) continue;
    path = path.slice(0, match.index);
    line = Number(match[1]);
    if (match[2] !== undefined) column = Number(match[2]);
    break;
  }
  // `src/a.ts:` at the end of a sentence, or before a message.
  while (path.endsWith(":") && !/^[A-Za-z]:$/.test(path)) path = path.slice(0, -1);

  const paths: string[] = [];
  if (looksLikePath(path)) paths.push(path);
  // Claude Code's mentions: `@src/a.ts`.
  if (path.startsWith("@") && /[/\\]/.test(path) && looksLikePath(path.slice(1))) {
    paths.push(path.slice(1));
  }
  // The sides of a Git diff: `a/src/a.ts`, `b/src/a.ts`.
  if (/^[ab]\/[^/\\]/.test(path) && looksLikePath(path.slice(2))) paths.push(path.slice(2));
  if (paths.length === 0) return null;

  body = token.slice(start, end);
  return {
    start: offset + start,
    end: offset + start + body.length,
    paths,
    ...(line === undefined ? {} : { line }),
    ...(column === undefined ? {} : { column }),
  };
}

function count(text: string, char: string): number {
  let n = 0;
  for (const each of text) if (each === char) n++;
  return n;
}

/** Whether `path` may be a path, by the rules at the top of this file. */
export function looksLikePath(path: string): boolean {
  if (path.length < 2 || path.length > MAX_PATH_LENGTH) return false;
  if (path.includes("://") || FORBIDDEN.test(path)) return false;
  // Never a path on another machine: looking it up would connect to it.
  if (isNetworkPath(path)) return false;
  if (!LETTER.test(path)) return false;
  if (path.startsWith("//")) return false;

  if (
    path.startsWith("~/") ||
    path.startsWith("./") ||
    path.startsWith("../") ||
    path.startsWith(".\\") ||
    path.startsWith("..\\") ||
    path.startsWith("/") ||
    WINDOWS_DRIVE.test(path)
  ) {
    return true;
  }
  if (/[/\\]/.test(path)) {
    // Relative: `src/a.ts`, `src\a.ts`. Each part has something in it.
    return (
      path
        .split(/[/\\]/)
        .slice(0, -1)
        .every((part) => part.length > 0) && !path.includes(":")
    );
  }

  // A bare name.
  if (path.includes("@") || path.includes(":")) return false;
  if (WELL_KNOWN.has(path)) return true;
  if (!BARE_NAME.test(path)) return false;
  if (DOTFILE.test(path)) return true;
  const extension = EXTENSION.exec(path);
  if (!extension) return false;
  const base = path.slice(0, extension.index);
  if (base.length === 0) return false;
  return base.length >= 2 || (extension[1] ?? "").length >= 2;
}

/**
 * The path of a `file://` URI, decoded, with the line of a `#L12` or a
 * `:12:3` at its end. Only local files: a host other than `localhost` is
 * refused.
 */
export function parseFileUri(uri: string): { path: string; line?: number; column?: number } | null {
  if (!/^file:\/\//i.test(uri) || isRemoteFileUri(uri)) return null;
  let rest = uri.slice("file://".length);
  let line: number | undefined;
  let column: number | undefined;

  const fragment = /#L(\d+)(?:C(\d+))?$/.exec(rest);
  if (fragment) {
    rest = rest.slice(0, fragment.index);
    line = Number(fragment[1]);
    if (fragment[2] !== undefined) column = Number(fragment[2]);
  } else {
    const suffix = /:(\d+)(?::(\d+))?$/.exec(rest);
    if (suffix) {
      rest = rest.slice(0, suffix.index);
      line = Number(suffix[1]);
      if (suffix[2] !== undefined) column = Number(suffix[2]);
    }
  }
  rest = rest.replace(/[?#].*$/, "");

  const slash = rest.indexOf("/");
  if (slash === -1) return null;
  const host = rest.slice(0, slash);
  if (host !== "" && host.toLowerCase() !== "localhost") return null;
  let path: string;
  try {
    path = decodeURIComponent(rest.slice(slash));
  } catch {
    return null;
  }
  // `file:///C:/x` is `C:/x` on Windows.
  if (/^\/[A-Za-z]:[\\/]/.test(path)) path = path.slice(1);
  if (path.length < 2 || FORBIDDEN.test(path) || isNetworkPath(path)) return null;
  return {
    path,
    ...(line === undefined ? {} : { line }),
    ...(column === undefined ? {} : { column }),
  };
}

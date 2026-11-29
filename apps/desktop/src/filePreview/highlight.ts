import type { HLJSApi, LanguageFn } from "highlight.js";

/**
 * Syntax highlighting for the preview, with highlight.js (BSD-3-Clause):
 * its core and each language are loaded the first time they are needed, so
 * that a window that never previews code never pays for them.
 *
 * highlight.js escapes the text it is given and only adds `<span>`s with
 * classes, so its output can be put in the page as HTML; nothing else is.
 * The classes are coloured from the palette (`.hljs-*` in `styles.css`).
 */

type Loader = () => Promise<{ default: LanguageFn }>;

/** The languages termx highlights, by the name highlight.js gives them. */
const LANGUAGES: Record<string, Loader> = {
  bash: () => import("highlight.js/lib/languages/bash"),
  c: () => import("highlight.js/lib/languages/c"),
  cpp: () => import("highlight.js/lib/languages/cpp"),
  csharp: () => import("highlight.js/lib/languages/csharp"),
  css: () => import("highlight.js/lib/languages/css"),
  diff: () => import("highlight.js/lib/languages/diff"),
  dockerfile: () => import("highlight.js/lib/languages/dockerfile"),
  go: () => import("highlight.js/lib/languages/go"),
  ini: () => import("highlight.js/lib/languages/ini"),
  java: () => import("highlight.js/lib/languages/java"),
  javascript: () => import("highlight.js/lib/languages/javascript"),
  json: () => import("highlight.js/lib/languages/json"),
  kotlin: () => import("highlight.js/lib/languages/kotlin"),
  lua: () => import("highlight.js/lib/languages/lua"),
  makefile: () => import("highlight.js/lib/languages/makefile"),
  markdown: () => import("highlight.js/lib/languages/markdown"),
  php: () => import("highlight.js/lib/languages/php"),
  powershell: () => import("highlight.js/lib/languages/powershell"),
  python: () => import("highlight.js/lib/languages/python"),
  ruby: () => import("highlight.js/lib/languages/ruby"),
  rust: () => import("highlight.js/lib/languages/rust"),
  scss: () => import("highlight.js/lib/languages/scss"),
  shell: () => import("highlight.js/lib/languages/shell"),
  sql: () => import("highlight.js/lib/languages/sql"),
  swift: () => import("highlight.js/lib/languages/swift"),
  typescript: () => import("highlight.js/lib/languages/typescript"),
  xml: () => import("highlight.js/lib/languages/xml"),
  yaml: () => import("highlight.js/lib/languages/yaml"),
};

/** Other names of those languages: what the Rust side and Markdown fences say. */
const ALIASES: Record<string, string> = {
  sh: "bash",
  zsh: "bash",
  console: "shell",
  h: "c",
  hpp: "cpp",
  "c++": "cpp",
  cs: "csharp",
  golang: "go",
  toml: "ini",
  js: "javascript",
  jsx: "javascript",
  mjs: "javascript",
  cjs: "javascript",
  jsonc: "json",
  kt: "kotlin",
  md: "markdown",
  ps1: "powershell",
  py: "python",
  rb: "ruby",
  rs: "rust",
  ts: "typescript",
  tsx: "typescript",
  mts: "typescript",
  html: "xml",
  svg: "xml",
  vue: "xml",
  yml: "yaml",
  docker: "dockerfile",
  make: "makefile",
  patch: "diff",
};

/** Text larger than this is shown without colours: highlighting it would stall. */
export const MAX_HIGHLIGHT_BYTES = 256 * 1024;
export const MAX_HIGHLIGHT_LINES = 20_000;

let core: Promise<HLJSApi> | null = null;
const loaded = new Map<string, Promise<boolean>>();
/** Loads of highlight.js or of a language that have not finished yet. */
const inFlight = new Set<Promise<unknown>>();

function track<T>(work: Promise<T>): Promise<T> {
  inFlight.add(work);
  const done = () => {
    inFlight.delete(work);
  };
  work.then(done, done);
  return work;
}

/**
 * Resolves once no load of highlight.js or of a language is under way. For
 * tests: a test that ends while one runs would otherwise let the import
 * finish after its environment is gone.
 */
export async function highlightingIdle(): Promise<void> {
  while (inFlight.size > 0) {
    await Promise.allSettled([...inFlight]);
  }
}

/** The name highlight.js knows `language` by, if termx highlights it. */
export function languageOf(language: string | undefined): string | null {
  if (!language) return null;
  const lower = language.toLowerCase();
  const name = ALIASES[lower] ?? lower;
  return name in LANGUAGES ? name : null;
}

async function ready(name: string): Promise<HLJSApi | null> {
  core ??= import("highlight.js/lib/core").then((module) => module.default);
  const hljs = await core;
  let registered = loaded.get(name);
  if (!registered) {
    const loader = LANGUAGES[name];
    registered = loader
      ? loader().then(
          (module) => {
            hljs.registerLanguage(name, module.default);
            return true;
          },
          () => false,
        )
      : Promise.resolve(false);
    loaded.set(name, registered);
  }
  return (await registered) ? hljs : null;
}

/**
 * The lines of `text` as highlighted HTML, one string per line, or `null`
 * when it is not highlighted (a language termx does not know, or too much
 * text).
 */
export async function highlightLines(
  text: string,
  language: string | undefined,
): Promise<string[] | null> {
  const name = languageOf(language);
  if (name === null || text.length > MAX_HIGHLIGHT_BYTES) return null;
  if (countLines(text) > MAX_HIGHLIGHT_LINES) return null;
  const hljs = await track(ready(name));
  if (!hljs) return null;
  try {
    return splitHtmlLines(hljs.highlight(text, { language: name, ignoreIllegals: true }).value);
  } catch {
    return null;
  }
}

function countLines(text: string): number {
  let lines = 1;
  for (let index = text.indexOf("\n"); index !== -1; index = text.indexOf("\n", index + 1)) lines++;
  return lines;
}

/**
 * Splits highlighted HTML into lines. A span that goes over a line break (a
 * comment, a string) is closed at the end of the line and opened again at
 * the start of the next, so that each line stands alone.
 */
export function splitHtmlLines(html: string): string[] {
  const lines: string[] = [];
  const open: string[] = [];
  let line = "";
  for (const part of html.split(/(<span[^>]*>|<\/span>|\n)/)) {
    if (part === "\n") {
      lines.push(line + "</span>".repeat(open.length));
      line = open.join("");
    } else if (part.startsWith("<span")) {
      open.push(part);
      line += part;
    } else if (part === "</span>") {
      open.pop();
      line += part;
    } else {
      line += part;
    }
  }
  lines.push(line + "</span>".repeat(open.length));
  return lines;
}

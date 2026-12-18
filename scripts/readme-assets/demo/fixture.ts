// The demo workspace the README pictures are taken of: made-up projects,
// sessions and terminal output. Nothing here is read from a real machine.

import type {
  AgentId,
  AgentStatus,
  GitFileDiff,
  GitRepoChanges,
  Project,
  Session,
  WorkspaceSnapshot,
} from "../../../apps/desktop/src/lib/ipc";

const HOME = "/Users/ada/code";

function project(name: string, kind: Project["kind"] = "git"): Project {
  const root = `${HOME}/${name}`;
  return { key: root, name, root, kind };
}

export const PROJECTS = {
  termx: project("termx"),
  api: project("acme-api"),
  site: project("acme-site"),
};

interface SessionSpec {
  id: string;
  kind: Session["kind"];
  title: string;
  project: Project;
  branch: string | null;
  worktree?: string;
  agent?: AgentStatus;
  /** The coding agent that runs in it: Claude Code for a Claude Code session. */
  agentId?: AgentId;
  /** How far along its work is, 0 to 100, when it says. */
  progress?: number;
  /** The user has already looked at this `done`: shown quietly. */
  seen?: boolean;
  /** How long ago, in seconds, it last printed something. */
  idle: number;
  /** How long ago, in seconds, the user last used it (showed, focused, typed in). */
  used: number;
  command?: string;
}

const now = Date.now();

function session(spec: SessionSpec, index: number): Session {
  const cwd = spec.worktree ? `${HOME}/${spec.worktree}` : spec.project.root;
  const lastActivityAt = now - spec.idle * 1000;
  return {
    id: spec.id,
    kind: spec.kind,
    cwd,
    liveCwd: cwd,
    command: spec.command ?? null,
    title: spec.title,
    name: null,
    taskTitle: null,
    autoTitle: spec.title,
    project: spec.project,
    git: spec.branch
      ? { branch: spec.branch, commit: null, worktree: spec.worktree ?? null }
      : null,
    state: { status: "running" },
    terminalId: index + 1,
    createdAt: now - 3_600_000,
    lastActivityAt,
    lastUsedAt: now - spec.used * 1000,
    agent: spec.agent
      ? {
          ...agentState(spec.agent, lastActivityAt),
          // Another agent than Claude Code reports itself (OSC 7501).
          ...(spec.kind === "claude" ? {} : { source: "programStatus" as const }),
          progress: spec.progress ?? null,
          seen: spec.seen ?? false,
        }
      : null,
    agentId: spec.agentId ?? (spec.kind === "claude" ? "claude-code" : null),
    claudeSessionId: spec.kind === "claude" ? `5f0c${String(index)}a1e-demo` : null,
    previousClaudeSessionId: null,
    warning: null,
    resumeArgs: [],
    droppedFlags: [],
    resumeBlock: null,
  };
}

export function agentState(status: AgentStatus, since = Date.now()): NonNullable<Session["agent"]> {
  const waits = status !== "working" && status !== "unknown";
  return {
    status,
    since,
    waitingSince: waits ? since : null,
    stale: false,
    source: "hooks",
    progress: null,
    message: null,
    app: null,
    seen: false,
  };
}

const SPECS: SessionSpec[] = [
  {
    id: "pty",
    kind: "claude",
    title: "Batch PTY output before it reaches the window",
    project: PROJECTS.termx,
    branch: "perf/pty-batching",
    worktree: "termx-pty-batching",
    agent: "working",
    progress: 64,
    idle: 1,
    used: 5,
  },
  {
    id: "conpty",
    kind: "claude",
    title: "Cover ConPTY resize with tests",
    project: PROJECTS.termx,
    branch: "main",
    agent: "done",
    idle: 240,
    used: 300,
  },
  {
    id: "ipc",
    kind: "claude",
    title: "Generate TypeScript types from the IPC contract",
    project: PROJECTS.termx,
    branch: "chore/ipc-types",
    agent: "error",
    idle: 380,
    used: 400,
  },
  {
    id: "dev",
    kind: "background",
    title: "pnpm dev",
    project: PROJECTS.termx,
    branch: "main",
    command: "pnpm dev",
    idle: 12,
    used: 900,
  },
  {
    id: "auth",
    kind: "claude",
    title: "Fix the flaky session refresh test",
    project: PROJECTS.api,
    branch: "fix/session-refresh",
    agent: "working",
    idle: 3,
    used: 60,
  },
  {
    id: "pg",
    kind: "shell",
    agentId: "codex",
    title: "Migrate the billing tables to Postgres 17",
    project: PROJECTS.api,
    branch: "chore/postgres-17",
    agent: "waitingForInput",
    idle: 95,
    used: 200,
  },
  {
    id: "shell",
    kind: "shell",
    title: "zsh",
    project: PROJECTS.api,
    branch: "fix/session-refresh",
    idle: 600,
    used: 700,
  },
  {
    id: "notes",
    kind: "shell",
    agentId: "gemini-cli",
    title: "Draft the 2.4 release notes",
    project: PROJECTS.site,
    branch: "docs/release-2-4",
    agent: "working",
    idle: 2,
    used: 120,
  },
  {
    id: "astro",
    kind: "claude",
    title: "Upgrade Astro and fix the build warnings",
    project: PROJECTS.site,
    branch: "chore/astro-6",
    agent: "done",
    seen: true,
    idle: 1500,
    used: 2000,
  },
];

/** `split`: the session that will ask for permission below the first. */
export function initialSnapshot(layout = "single"): WorkspaceSnapshot {
  return {
    revision: 1,
    sessions: SPECS.map(session),
    projects: [PROJECTS.termx, PROJECTS.api, PROJECTS.site],
    layout:
      layout === "split"
        ? {
            root: {
              type: "split",
              id: 3,
              direction: "column",
              ratio: 0.42,
              first: { type: "pane", id: 1, session: "pty" },
              second: { type: "pane", id: 2, session: "auth" },
            },
            focused: 1,
            nextId: 4,
          }
        : { root: { type: "pane", id: 1, session: "pty" }, focused: 1, nextId: 2 },
    recentFolders: [PROJECTS.termx.root, PROJECTS.api.root, PROJECTS.site.root],
    persistence: { mode: "primary" },
  };
}

// --- Terminal output -------------------------------------------------------

const ESC = "\x1b[";
const reset = `${ESC}0m`;
const bold = (s: string) => `${ESC}1m${s}${reset}`;
const fg = (n: number, s: string) => `${ESC}38;5;${String(n)}m${s}${reset}`;
/** Claude Code picks other colours on a light background, as this does. */
let light = false;

export function setLight(value: boolean): void {
  light = value;
}

const claude = (s: string) => fg(light ? 166 : 209, s);
const green = (s: string) => fg(light ? 28 : 114, s);
const red = (s: string) => fg(light ? 160 : 203, s);
const gray = (s: string) => fg(light ? 243 : 245, s);
const blue = (s: string) => fg(light ? 25 : 75, s);
const violet = (s: string) => fg(light ? 91 : 141, s);
const addBg = () => (light ? "48;2;214;244;218" : "48;2;22;60;32");
const delBg = () => (light ? "48;2;252;222;224" : "48;2;78;24;30");

let BOX = 62;

/** Claude Code draws its boxes across the terminal: the width to draw for. */
export function setColumns(cols: number): void {
  BOX = Math.max(40, Math.min(cols - 4, 160));
}

function boxed(lines: string[], color: (s: string) => string = gray): string[] {
  const visible = (s: string) => s.replace(/\x1b\[[0-9;]*m/g, "").length;
  return [
    color(`╭${"─".repeat(BOX)}╮`),
    ...lines.map(
      (line) =>
        `${color("│")} ${line}${" ".repeat(Math.max(0, BOX - 2 - visible(line)))} ${color("│")}`,
    ),
    color(`╰${"─".repeat(BOX)}╯`),
  ];
}

function welcome(cwd: string): string[] {
  return boxed(
    [
      `${claude("✻")} Welcome to ${bold("Claude Code")}!`,
      "",
      gray("  /help for help, /status for your current setup"),
      "",
      gray(`  cwd: ${cwd}`),
    ],
    claude,
  );
}

function prompt(text: string[]): string[] {
  return [`${gray(">")} ${text[0] ?? ""}`, ...text.slice(1).map((line) => `  ${line}`)];
}

const dot = (color: (s: string) => string = (s) => s) => color("⏺");
const tool = (name: string, arg: string) => `${dot(green)} ${bold(name)}(${arg})`;
const result = (text: string) => `  ${gray("⎿")}  ${text}`;
const more = (text: string) => `     ${text}`;

function diffLine(n: number, sign: " " | "+" | "-", code: string): string {
  const num = String(n).padStart(4);
  // The coloured bar ends before the edge of a narrow terminal.
  const width = Math.max(0, Math.min(54, BOX - 12));
  if (sign === "+") return `     ${ESC}${addBg()}m${num} + ${code.padEnd(width)}${reset}`;
  if (sign === "-") return `     ${ESC}${delBg()}m${num} - ${code.padEnd(width)}${reset}`;
  return `     ${gray(num)}   ${code}`;
}

/** The bottom of Claude Code: the input box and the hint below it. */
function inputBox(hint: string): string[] {
  return [...boxed([`${gray(">")} `]), `  ${hint}`];
}

/** Lines, then a cursor put back in the input box (three lines up). */
function screen(lines: string[], cursorUp = 2, cursorColumn = 5): string {
  return `${ESC}?25l${lines.join("\r\n")}${ESC}${String(cursorUp)}A\r${ESC}${String(cursorColumn - 1)}C${ESC}?25h`;
}

export const SPINNER_GLYPHS = ["·", "✢", "✳", "✶", "✻", "✽", "✻", "✶", "✳", "✢"];

/** Rewrites the spinner line, which is `up` lines above the cursor (in the input box). */
export function spinnerUpdate(verb: string, seconds: number, frame: number, up = 3): string {
  const glyph = SPINNER_GLYPHS[frame % SPINNER_GLYPHS.length] ?? "✻";
  const tokens = (1.2 + seconds * 0.07).toFixed(1);
  const line = `${claude(`${glyph} ${verb}…`)} ${gray(`(${String(seconds)}s · ↑ ${tokens}k tokens · esc to interrupt)`)}`;
  return `\x1b7${ESC}${String(up)}A\r${ESC}2K${line}\x1b8`;
}

const WORKING_HINT = `${violet("⏵⏵ accept edits on")} ${gray("(shift+tab to cycle)")}`;
const IDLE_HINT = gray("? for shortcuts");

export const PTY_SPINNER_VERB = "Batching";

export function ptyScreen(): string {
  // A long turn: the welcome box has scrolled away.
  return screen([
    ...prompt([
      "The PTY reader allocates a buffer per read and sends each one to the",
      "window. Reuse one buffer and batch the output in 16 KiB chunks.",
    ]),
    "",
    `${dot()} I'll read the reader loop first, then batch what it sends.`,
    "",
    tool("Read", "crates/termx-core/src/pty/reader.rs"),
    result(`Read ${bold("184")} lines ${gray("(ctrl+r to expand)")}`),
    "",
    tool("Update", "crates/termx-core/src/pty/reader.rs"),
    result(
      `Updated ${bold("src/pty/reader.rs")} with ${bold("9")} additions and ${bold("4")} removals`,
    ),
    diffLine(41, " ", "pub fn run(mut self) -> io::Result<()> {"),
    diffLine(42, "-", "    loop {"),
    diffLine(43, "-", "        let mut buf = vec![0u8; 8192];"),
    diffLine(42, "+", "    let mut buf = vec![0u8; READ_CHUNK];"),
    diffLine(43, "+", "    let mut batch = Batch::with_capacity(BATCH_BYTES);"),
    diffLine(44, "+", "    loop {"),
    diffLine(45, " ", "        let n = self.pty.read(&mut buf)?;"),
    "",
    tool("Bash", "cargo test -p termx-core pty::reader"),
    result("running 9 tests"),
    more(`test pty::reader::tests::batches_small_reads ... ${green("ok")}`),
    more(`test pty::reader::tests::flushes_on_idle ... ${green("ok")}`),
    more(gray("… +6 lines (ctrl+r to expand)")),
    more(`test result: ${green("ok")}. 9 passed; 0 failed; finished in 0.42s`),
    "",
    `${dot()} Tests pass. Measuring throughput with the flood example, before and after.`,
    "",
    tool("Bash", "cargo run --release --example flood -- --mb 256"),
    result(`before   256 MiB in 3.84s    66.7 MiB/s    41 fps`),
    more(`after    256 MiB in 0.97s   ${bold("263.9 MiB/s")}    ${green("60 fps")}`),
    "",
    `${claude("✻ Batching…")} ${gray("(41s · ↑ 4.1k tokens · esc to interrupt)")}`,
    "",
    ...inputBox(WORKING_HINT),
  ]);
}

const AUTH_HEAD = (): string[] => [
  ...welcome(`${HOME}/acme-api`),
  "",
  ...prompt([
    "session.test.ts fails about once in ten CI runs. Find out why and",
    "make it deterministic.",
  ]),
  "",
  tool("Read", "src/auth/session.test.ts"),
  result(`Read ${bold("96")} lines ${gray("(ctrl+r to expand)")}`),
  "",
  `${dot()} The test advances fake timers by 60 s, but ${blue("refreshSession")} reads`,
  `  ${blue("Date.now()")} before the timers are installed, so the expiry comes`,
  "  from the real clock. On a slow CI run the token has expired.",
  "",
];

const VITEST = "pnpm vitest run src/auth/session.test.ts --repeat 20";

/** Claude Code asks before running a command. */
export function authScreenPermission(): string {
  const lines = [
    ...AUTH_HEAD(),
    tool("Bash", VITEST),
    "",
    ...boxed(
      [
        bold("Bash command"),
        "",
        `  ${VITEST}`,
        gray("  Run the session tests 20 times to reproduce the flake"),
        "",
        "Do you want to proceed?",
        blue("❯ 1. Yes"),
        "  2. Yes, and don't ask again for pnpm vitest commands",
        `  3. No, and tell Claude what to do differently ${gray("(esc)")}`,
      ],
      blue,
    ),
  ];
  return `${ESC}?25l${lines.join("\r\n")}`;
}

export function authScreenWorking(): string {
  return screen([
    ...AUTH_HEAD(),
    `${claude("✻ Reproducing…")} ${gray("(18s · ↑ 2.3k tokens · esc to interrupt)")}`,
    "",
    ...inputBox(WORKING_HINT),
  ]);
}

export function authScreenApproved(): string {
  return screen([
    ...AUTH_HEAD(),
    tool("Bash", VITEST),
    result(`${red("✗")} 2 of 20 runs failed: ${red("TokenExpiredError")} at refresh.ts:57`),
    "",
    `${dot()} Reproduced. Installing fake timers before the session is created.`,
    "",
    tool("Update", "src/auth/session.test.ts"),
    result(
      `Updated ${bold("session.test.ts")} with ${bold("3")} additions and ${bold("2")} removals`,
    ),
    "",
    `${claude("✻ Verifying…")} ${gray("(4s · ↑ 3.0k tokens · esc to interrupt)")}`,
    "",
    ...inputBox(WORKING_HINT),
  ]);
}

export function pgScreen(): string {
  return screen([
    ...welcome(`${HOME}/acme-api`),
    "",
    ...prompt(["Move the billing tables to Postgres 17 and update the migrations."]),
    "",
    tool("Search", 'pattern: "CREATE TABLE billing_", path: "db/migrations"'),
    result(`Found ${bold("7")} files ${gray("(ctrl+r to expand)")}`),
    "",
    `${dot()} Two migrations use ${blue("money")} columns, which Postgres 17 still`,
    "  supports but the ORM maps to strings. Before I rewrite them:",
    "",
    `  ${bold("Should invoices keep `money`, or move to `numeric(12,2)`?")}`,
    `  ${gray("numeric is safer for the ORM, but needs a data migration.")}`,
    "",
    ...inputBox(IDLE_HINT),
  ]);
}

export function doneScreen(cwd: string, ask: string, summary: string[]): string {
  return screen([
    ...welcome(cwd),
    "",
    ...prompt([ask]),
    "",
    ...summary,
    "",
    ...inputBox(IDLE_HINT),
  ]);
}

export function conptyScreen(): string {
  return doneScreen(`${HOME}/termx`, "Add tests for resizing a ConPTY terminal while it prints.", [
    tool("Write", "crates/termx-core/tests/conpty_resize.rs"),
    result(`Wrote ${bold("88")} lines to ${bold("crates/termx-core/tests/conpty_resize.rs")}`),
    "",
    tool("Bash", "cargo test -p termx-core --test conpty_resize"),
    result(`test result: ${green("ok")}. 4 passed; 0 failed`),
    "",
    `${dot()} Added four tests: resize while idle, while printing, to a single`,
    "  column, and back. All pass on Windows 10 and 11 runners.",
  ]);
}

export function notesScreen(): string {
  return screen([
    ...welcome(`${HOME}/acme-site`),
    "",
    ...prompt(["Draft the 2.4 release notes from the merged pull requests."]),
    "",
    tool("Bash", 'gh pr list --state merged --search "milestone:2.4"'),
    result(`${bold("31")} pull requests`),
    "",
    tool("Write", "src/content/blog/release-2-4.md"),
    result(`Wrote ${bold("64")} lines to ${bold("src/content/blog/release-2-4.md")}`),
    "",
    `${claude("✻ Polishing…")} ${gray("(1m 12s · ↑ 6.8k tokens · esc to interrupt)")}`,
    "",
    ...inputBox(WORKING_HINT),
  ]);
}

export function astroScreen(): string {
  return doneScreen(`${HOME}/acme-site`, "Upgrade Astro to v6 and fix the build warnings.", [
    tool("Bash", "pnpm build"),
    result(`${green("✓")} Completed in 8.42s. ${bold("0")} warnings`),
    "",
    `${dot()} Astro is on 6.1 and the build is clean. Changed 5 files.`,
  ]);
}

export function ipcScreen(): string {
  return screen([
    ...welcome(`${HOME}/termx`),
    "",
    ...prompt(["Generate the TypeScript types of ipc.ts from ipc.contract.json."]),
    "",
    tool("Read", "apps/desktop/src/lib/ipc.contract.json"),
    result(`Read ${bold("1,412")} lines ${gray("(ctrl+r to expand)")}`),
    "",
    tool("Write", "scripts/gen-ipc-types.mjs"),
    result(`Wrote ${bold("118")} lines to ${bold("scripts/gen-ipc-types.mjs")}`),
    "",
    tool("Bash", "pnpm typecheck"),
    result(`${red("✗")} ${red("src/lib/ipc.ts(1355,18)")}: error TS2300: Duplicate identifier`),
    more("'WindowAppearance'."),
    "",
    `  ${red("⎿  API Error: 529")} ${gray('{"type":"error","error":{"type":"overloaded_error",')}`,
    `     ${gray('"message":"Overloaded"}}')}`,
    "",
    ...inputBox(IDLE_HINT),
  ]);
}

export function devScreen(): string {
  return [
    `${gray("$")} pnpm dev`,
    "",
    `  ${green(bold("VITE"))} ${green("v8.3.8")}  ready in ${bold("412")} ms`,
    "",
    `  ${green("➜")}  ${bold("Local")}:   ${blue("http://localhost:1420/")}`,
    `  ${green("➜")}  ${gray("Network: use --host to expose")}`,
    "",
    `${gray("10:41:07")} ${blue("[vite]")} ${green("hmr update")} ${gray("/src/components/SessionRow.tsx")}`,
    `${gray("10:42:30")} ${blue("[vite]")} ${green("hmr update")} ${gray("/src/styles.css")}`,
    "",
  ].join("\r\n");
}

export function shellScreen(): string {
  const p = `${blue("~/code/acme-api")} ${violet("fix/session-refresh")} ${green("❯")} `;
  return [
    `${p}git log --oneline -4`,
    `${fg(178, "a41c9e2")} test(auth): install fake timers before creating the session`,
    `${fg(178, "77d02f1")} fix(auth): refresh tokens 30 s before they expire`,
    `${fg(178, "e0b3a58")} chore: bump vitest to 5.1`,
    `${fg(178, "9c11f40")} feat(billing): export invoices as CSV`,
    `${p}`,
  ].join("\r\n");
}

/** Claude Code says what it wrote: paths to rest the pointer on (the card shown on hover). */
export function hoverScreen(): string {
  return screen([
    ...welcome(`${HOME}/termx-pty-batching`),
    "",
    ...prompt(["Write up the batching design, with a diagram, for the review."]),
    "",
    tool("Bash", "pandoc docs/pty-batching.md -o docs/pty-batching.pdf"),
    result(gray("(No content)")),
    "",
    tool("Bash", "d2 docs/architecture.d2 docs/architecture.png"),
    result(`${green("success")}: successfully compiled to docs/architecture.png in 412ms`),
    "",
    `${dot()} The design note is in ${blue("docs/pty-batching.pdf")} (3 pages), with the`,
    `  diagram in ${blue("docs/architecture.png")}. The reader now reuses one buffer: see`,
    "  crates/termx-core/src/pty/reader.rs:42 for the loop. I also removed",
    "  docs/old-plan.md, which the new design replaces.",
    "",
    ...inputBox(IDLE_HINT),
  ]);
}

/**
 * A PDF of the batching design, three pages of text and boxes, with its
 * cross-reference table counted from its bytes.
 */
export function designPdf(): ArrayBuffer {
  const text = (x: number, y: number, size: number, words: string) =>
    `BT /F1 ${String(size)} Tf ${String(x)} ${String(y)} Td (${words}) Tj ET`;
  const box = (x: number, y: number, w: number, h: number, rgb: string) =>
    `${rgb} rg ${String(x)} ${String(y)} ${String(w)} ${String(h)} re f`;
  const first = [
    box(0, 712, 612, 80, "0.07 0.15 0.24"),
    "1 1 1 rg",
    text(48, 744, 26, "PTY output batching"),
    "0.1 0.1 0.1 rg",
    text(48, 672, 13, "termx design note - review draft"),
    text(48, 630, 12, "The reader reuses one 8 KiB buffer and gathers output into"),
    text(48, 612, 12, "16 KiB batches, flushed when full or after 4 ms of quiet."),
    box(48, 420, 150, 90, "0.0 0.69 1.0"),
    box(231, 420, 150, 90, "0.37 0.84 0.0"),
    box(414, 420, 150, 90, "1.0 0.69 0.0"),
    "0.05 0.05 0.05 rg",
    text(70, 460, 14, "PTY reader"),
    text(268, 460, 14, "Batch"),
    text(440, 460, 14, "Window"),
    "0.4 0.4 0.4 rg",
    text(48, 380, 11, "Figure 1. One buffer, one batch, one message per 16 KiB."),
    text(48, 330, 12, "Results: 9x fewer IPC messages under heavy output."),
  ].join("\n");
  const other = (n: number) =>
    [text(48, 740, 18, `Section ${String(n)}`), text(48, 700, 12, "Details of the design.")].join(
      "\n",
    );
  const contents = [first, other(2), other(3)];
  const objects: string[] = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    `<< /Type /Pages /Kids [${contents.map((_, i) => `${String(4 + i * 2)} 0 R`).join(" ")}] /Count ${String(contents.length)} >>`,
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
  ];
  contents.forEach((content, i) => {
    objects.push(
      `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents ${String(5 + i * 2)} 0 R /Resources << /Font << /F1 3 0 R >> >> >>`,
      `<< /Length ${String(content.length)} >>\nstream\n${content}\nendstream`,
    );
  });
  let body = "%PDF-1.4\n";
  const offsets: number[] = [];
  objects.forEach((object, index) => {
    offsets.push(body.length);
    body += `${String(index + 1)} 0 obj\n${object}\nendobj\n`;
  });
  const xref = body.length;
  body += `xref\n0 ${String(objects.length + 1)}\n0000000000 65535 f \n`;
  for (const offset of offsets) body += `${String(offset).padStart(10, "0")} 00000 n \n`;
  body += `trailer\n<< /Size ${String(objects.length + 1)} /Root 1 0 R >>\nstartxref\n${String(xref)}\n%%EOF\n`;
  const bytes = new Uint8Array(body.length);
  for (let i = 0; i < body.length; i++) bytes[i] = body.charCodeAt(i) & 0xff;
  return bytes.buffer;
}

// --- Changes and diffs -----------------------------------------------------

export const PTY_CHANGES: GitRepoChanges = {
  available: true,
  root: `${HOME}/termx-pty-batching`,
  truncated: false,
  files: [
    { path: "crates/termx-core/src/pty/reader.rs", status: "modified", token: "tok-reader" },
    { path: "crates/termx-core/src/pty/batch.rs", status: "added", token: "tok-batch" },
    { path: "crates/termx-core/src/pty/mod.rs", status: "modified", token: "tok-mod" },
  ],
};

export const READER_DIFF: GitFileDiff = {
  available: true,
  binary: false,
  truncated: false,
  status: "modified",
  hunks: [
    {
      header: "@@ -1,9 +1,12 @@",
      lines: [
        { kind: "context", oldLine: 1, newLine: 1, text: "use std::io::{self, Read};" },
        { kind: "add", newLine: 2, text: "use std::time::Duration;" },
        { kind: "context", oldLine: 2, newLine: 3, text: "" },
        { kind: "add", newLine: 4, text: "use super::batch::Batch;" },
        { kind: "context", oldLine: 3, newLine: 5, text: "use super::Output;" },
        { kind: "context", oldLine: 4, newLine: 6, text: "" },
        { kind: "del", oldLine: 5, text: "const READ_CHUNK: usize = 8192;" },
        { kind: "add", newLine: 7, text: "const READ_CHUNK: usize = 64 * 1024;" },
        { kind: "add", newLine: 8, text: "const BATCH_BYTES: usize = 16 * 1024;" },
        { kind: "add", newLine: 9, text: "const IDLE_FLUSH: Duration = Duration::from_millis(4);" },
        { kind: "context", oldLine: 6, newLine: 10, text: "" },
        { kind: "context", oldLine: 7, newLine: 11, text: "pub struct Reader<R: Read> {" },
        { kind: "context", oldLine: 8, newLine: 12, text: "    pty: R," },
      ],
    },
    {
      header: "@@ -38,14 +41,19 @@ impl<R: Read> Reader<R> {",
      lines: [
        {
          kind: "context",
          oldLine: 38,
          newLine: 41,
          text: "    pub fn run(mut self) -> io::Result<()> {",
        },
        { kind: "del", oldLine: 39, text: "        loop {" },
        { kind: "del", oldLine: 40, text: "            let mut buf = vec![0u8; READ_CHUNK];" },
        { kind: "add", newLine: 42, text: "        let mut buf = vec![0u8; READ_CHUNK];" },
        {
          kind: "add",
          newLine: 43,
          text: "        let mut batch = Batch::with_capacity(BATCH_BYTES);",
        },
        { kind: "add", newLine: 44, text: "        loop {" },
        {
          kind: "context",
          oldLine: 41,
          newLine: 45,
          text: "            let n = self.pty.read(&mut buf)?;",
        },
        { kind: "context", oldLine: 42, newLine: 46, text: "            if n == 0 {" },
        { kind: "add", newLine: 47, text: "                batch.flush(&self.out)?;" },
        { kind: "context", oldLine: 43, newLine: 48, text: "                return Ok(());" },
        { kind: "context", oldLine: 44, newLine: 49, text: "            }" },
        {
          kind: "del",
          oldLine: 45,
          text: "            self.out.send(Output::Bytes(buf[..n].to_vec()))?;",
        },
        { kind: "add", newLine: 50, text: "            batch.push(&buf[..n]);" },
        {
          kind: "add",
          newLine: 51,
          text: "            if batch.len() >= BATCH_BYTES || self.pty.idle_for(IDLE_FLUSH) {",
        },
        { kind: "add", newLine: 52, text: "                batch.flush(&self.out)?;" },
        { kind: "add", newLine: 53, text: "            }" },
        { kind: "context", oldLine: 46, newLine: 54, text: "        }" },
        { kind: "context", oldLine: 47, newLine: 55, text: "    }" },
      ],
    },
  ],
};

export const BATCH_DIFF: GitFileDiff = {
  available: true,
  binary: false,
  truncated: false,
  status: "added",
  hunks: [
    {
      header: "@@ -0,0 +1,14 @@",
      lines: [
        "use super::Output;",
        "",
        "/// Output of the PTY, held until it is worth a message to the window.",
        "pub struct Batch {",
        "    bytes: Vec<u8>,",
        "}",
        "",
        "impl Batch {",
        "    pub fn with_capacity(capacity: usize) -> Self {",
        "        Self { bytes: Vec::with_capacity(capacity) }",
        "    }",
        "",
        "    pub fn push(&mut self, bytes: &[u8]) { self.bytes.extend_from_slice(bytes) }",
        "}",
      ].map((text, i) => ({ kind: "add" as const, newLine: i + 1, text })),
    },
  ],
};

export const MOD_DIFF: GitFileDiff = {
  available: true,
  binary: false,
  truncated: false,
  status: "modified",
  hunks: [
    {
      header: "@@ -1,4 +1,5 @@",
      lines: [
        { kind: "add", newLine: 1, text: "mod batch;" },
        { kind: "context", oldLine: 1, newLine: 2, text: "mod reader;" },
        { kind: "context", oldLine: 2, newLine: 3, text: "mod spawn;" },
      ],
    },
  ],
};

export const READER_SOURCE = `use std::io::{self, Read};
use std::time::Duration;

use super::batch::Batch;
use super::Output;

const READ_CHUNK: usize = 64 * 1024;
const BATCH_BYTES: usize = 16 * 1024;
const IDLE_FLUSH: Duration = Duration::from_millis(4);

pub struct Reader<R: Read> {
    pty: R,
    out: Output,
}
`;

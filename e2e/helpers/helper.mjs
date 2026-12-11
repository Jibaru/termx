// The programs the end-to-end tests run inside the terminal.
//
//   node helper.mjs <command> <id> [arguments]
//
// Everything a command prints carries the <id> of its run, so that a test
// never mistakes the output of an earlier run, or the echo of the command
// line itself, for the one it is waiting for. A command line never contains
// its own marker: markers put the id right after the name, command lines put
// a space in between.
//
// Plain Node.js without dependencies: it is the one interpreter every
// machine that runs the suite has, and it behaves the same under bash on
// macOS and Linux and under cmd.exe on Windows.

const [command, id = "", ...rest] = process.argv.slice(2);

const write = (text) => process.stdout.write(text);
const line = (text) => write(`${text}\r\n`);

/** Writes `text` and waits until the terminal has taken it. */
function writeAll(text) {
  return new Promise((resolve) => {
    if (process.stdout.write(text)) resolve();
    else process.stdout.once("drain", resolve);
  });
}

function requireTerminal() {
  if (process.stdin.isTTY && process.stdout.isTTY) return;
  line(`NOT-A-TERMINAL-${id}`);
  process.exit(2);
}

/**
 * What Claude Code gives a hook on its standard input for `event`, shaped as
 * the documentation describes it, with a prompt and tool inputs that must
 * never reach termx.
 */
function hookInput(event, conversation) {
  const common = {
    session_id: conversation,
    transcript_path: `/home/someone/.claude/projects/x/${conversation}.jsonl`,
    cwd: process.cwd(),
    permission_mode: "default",
    hook_event_name: event,
  };
  const bash = { command: "rm -rf build && echo secret-e2e-value", description: "Clean" };
  switch (event) {
    case "SessionStart":
      return { ...common, source: "startup", model: "claude" };
    case "UserPromptSubmit":
      return { ...common, prompt: "a private prompt of the e2e suite" };
    case "PreToolUse":
      return { ...common, tool_name: "Bash", tool_input: bash, tool_use_id: "toolu_e2e" };
    case "PermissionRequest":
      return { ...common, tool_name: "Bash", tool_input: bash };
    case "PostToolUse":
      return {
        ...common,
        tool_name: "Bash",
        tool_input: bash,
        tool_response: { stdout: "secret-e2e-value" },
        tool_use_id: "toolu_e2e",
      };
    case "AskUserQuestion":
      return {
        ...common,
        hook_event_name: "PreToolUse",
        tool_name: "AskUserQuestion",
        tool_input: { questions: [{ question: "Which one?" }] },
        tool_use_id: "toolu_e2e_2",
      };
    default:
      return common;
  }
}

const commands = {
  /**
   * Plays Claude Code for the hooks of the termx plugin: reads the hooks
   * the plugin installed (its `hooks/hooks.json`, the first argument), and
   * runs the hook command of each event the test types, one per line, with
   * the input Claude Code would give it: `FAKE-CLAUDE-<id>:<event>` once it
   * ran. `die` ends the program at once, without a final hook, as a Claude
   * Code that was killed.
   *
   * `PermissionDialog` runs the `PermissionRequest` hooks, then draws the
   * permission prompt of Claude Code for `pnpm test e2e` (after a line
   * `FAKE-CLAUDE-<id>:DIALOG`), reads one key as Claude Code's prompt
   * does, raw, and says which: `FAKE-CLAUDE-<id>:ANSWER:<hex>`.
   */
  async "fake-claude"() {
    const { readFileSync } = await import("node:fs");
    const { spawnSync } = await import("node:child_process");
    const hooks = JSON.parse(readFileSync(rest[0], "utf8")).hooks;
    const conversation = `e2e-${id}`;
    const fire = (step) => {
      const event = step === "AskUserQuestion" ? "PreToolUse" : step;
      for (const group of hooks[event] ?? []) {
        for (const hook of group.hooks) {
          const run = spawnSync(hook.command, hook.args ?? [], {
            input: JSON.stringify(hookInput(step, conversation)),
            encoding: "utf8",
          });
          const silent = run.status === 0 && run.stdout === "" && run.stderr === "";
          if (!silent) line(`FAKE-CLAUDE-NOISY-${id}:${step}:${String(run.status)}`);
        }
      }
      line(`FAKE-CLAUDE-${id}:${step}`);
    };
    const dialog = () => {
      requireTerminal();
      fire("PermissionRequest");
      line(`FAKE-CLAUDE-${id}:DIALOG`);
      const rows = [
        "Bash command",
        "",
        "  pnpm test e2e",
        "  Run the end-to-end tests",
        "",
        "Do you want to proceed?",
        "\u276f 1. Yes",
        "  2. Yes, and don't ask again for pnpm test commands",
        "  3. No, and tell Claude what to do differently (esc)",
      ];
      const width = 60;
      line(`\u256d${"\u2500".repeat(width)}\u256e`);
      for (const row of rows) line(`\u2502 ${row.padEnd(width - 2)} \u2502`);
      line(`\u2570${"\u2500".repeat(width)}\u256f`);
      process.stdin.setRawMode(true);
    };
    fire("SessionStart");
    process.stdin.setEncoding("utf8");
    let typed = "";
    let answering = false;
    for await (const chunk of process.stdin) {
      if (answering) {
        answering = false;
        process.stdin.setRawMode(false);
        const hex = Buffer.from(chunk, "utf8").toString("hex");
        line(`FAKE-CLAUDE-${id}:ANSWER:${hex}`);
        continue;
      }
      typed += chunk;
      let end;
      while ((end = typed.search(/\r?\n/)) >= 0) {
        const step = typed.slice(0, end).trim();
        typed = typed.slice(end).replace(/^\r?\n/, "");
        if (step === "die") process.exit(9);
        if (step === "PermissionDialog") {
          dialog();
          answering = true;
        } else if (step !== "") {
          fire(step);
        }
      }
    }
  },

  /**
   * Speaks the Program Status Protocol (`OSC 7501`) as a program would:
   * asks the terminal whether it speaks it, says `STATUS-ANSWERED-<id>`
   * once the answer came (`STATUS-UNANSWERED-<id>` after ten seconds
   * without one), then writes each line the test types as the body of a
   * report, and says `STATUS-<id>:<n>` once it wrote the n-th. `exit` ends
   * it.
   */
  async "program-status"() {
    requireTerminal();
    const { createInterface } = await import("node:readline");
    process.stdin.setRawMode(true);
    const answered = await new Promise((resolve) => {
      let received = "";
      const done = (value) => {
        clearTimeout(timer);
        process.stdin.off("data", onData);
        resolve(value);
      };
      const onData = (chunk) => {
        received += chunk.toString("latin1");
        if (received.includes("\x1b]7501;?:states=")) done(true);
      };
      const timer = setTimeout(() => {
        done(false);
      }, 10_000);
      process.stdin.on("data", onData);
      write("\x1b]7501;?\x1b\\");
    });
    process.stdin.setRawMode(false);
    line(`STATUS-${answered ? "ANSWERED" : "UNANSWERED"}-${id}`);
    let count = 0;
    const input = createInterface({ input: process.stdin });
    for await (const typed of input) {
      const body = typed.trim();
      if (body === "exit") process.exit(0);
      if (body === "") continue;
      count += 1;
      await writeAll(`\x1b]7501;${body}\x07`);
      line(`STATUS-${id}:${String(count)}`);
    }
  },

  /**
   * Prints every byte it receives, in hexadecimal, as one growing line per
   * read: `RAW-<id>:1b0d:END`. With `--bracketed` it asks for bracketed
   * paste first. Ctrl+C (the byte 03) ends it.
   */
  raw() {
    requireTerminal();
    const bracketed = rest.includes("--bracketed");
    process.stdin.setRawMode(true);
    if (bracketed) write("\x1b[?2004h");
    let hex = "";
    process.stdin.on("data", (chunk) => {
      let done = false;
      for (const byte of chunk) {
        if (byte === 0x03) {
          done = true;
          break;
        }
        hex += byte.toString(16).padStart(2, "0");
      }
      if (hex !== "") line(`RAW-${id}:${hex}:END`);
      if (done) {
        if (bracketed) write("\x1b[?2004l");
        line(`RAW-EXIT-${id}`);
        process.exit(0);
      }
    });
    line(`RAW-READY-${id}`);
  },

  /**
   * Prints the size of the terminal as the process sees it, now and every
   * time it changes: `SIZE-<id>:120x40`. Any key ends it.
   */
  size() {
    requireTerminal();
    const print = () => {
      line(`SIZE-${id}:${String(process.stdout.columns)}x${String(process.stdout.rows)}`);
    };
    process.stdout.on("resize", print);
    process.stdin.setRawMode(true);
    process.stdin.on("data", () => {
      line(`SIZE-EXIT-${id}`);
      process.exit(0);
    });
    print();
  },

  /**
   * Prints its own process identifier and the one of the shell that started
   * it, then stays until it is killed: `HOLD-<id>:shell=12:self=34`.
   */
  hold() {
    line(`HOLD-${id}:shell=${String(process.ppid)}:self=${String(process.pid)}`);
    setInterval(() => undefined, 60_000);
  },

  /**
   * Like `hold`, but ignores the hang-up signal that closing a terminal
   * sends, so that only the forced kill at the end of the grace period
   * ends it: `STUBBORN-<id>:shell=12:self=34`.
   */
  stubborn() {
    process.on("SIGHUP", () => undefined);
    line(`STUBBORN-${id}:shell=${String(process.ppid)}:self=${String(process.pid)}`);
    setInterval(() => undefined, 60_000);
  },

  /** Prints the UTF-8 text given in hexadecimal: `TEXT-<id>:<text>`. */
  text() {
    line(`TEXT-${id}:${Buffer.from(rest[0] ?? "", "hex").toString("utf8")}`);
  },

  /**
   * Asks the terminal to put the UTF-8 text given in hexadecimal on the
   * clipboard (OSC 52), then prints `COPY-<id>`.
   */
  copy() {
    const text = Buffer.from(rest[0] ?? "", "hex");
    write(`\x1b]52;c;${text.toString("base64")}\x07`);
    line(`COPY-${id}`);
  },

  /**
   * Prints, as JSON, the variables of its environment whose name starts
   * with `TERMX_`: `ENV-<id>:{"TERMX_LOG":"debug"}`.
   */
  env() {
    const entries = Object.entries(process.env).filter(([name]) =>
      name.toUpperCase().startsWith("TERMX_"),
    );
    line(`ENV-${id}:${JSON.stringify(Object.fromEntries(entries))}`);
  },

  /** Prints solid blocks (reverse video), then `PAINT-<id>`. */
  paint() {
    for (let row = 0; row < 6; row += 1) line(`\x1b[7m${" ".repeat(40)}\x1b[0m`);
    line(`PAINT-${id}`);
  },

  /**
   * Prints the given number of mebibytes as numbered lines, as fast as the
   * terminal takes them, then `BURST-<id>:lines=<count>`.
   */
  async burst() {
    const target = Number(rest[0] ?? "1") * 1024 * 1024;
    const filler = "x".repeat(60);
    let written = 0;
    let count = 0;
    while (written < target) {
      let block = "";
      for (let index = 0; index < 500; index += 1) {
        block += `burst ${String(count).padStart(8, "0")} ${filler}\r\n`;
        count += 1;
      }
      written += block.length;
      await writeAll(block);
    }
    await writeAll(`BURST-${id}:lines=${String(count)}\r\n`);
  },

  /**
   * Prints its process identifier, `TICKS-<id>:self=<pid>`, then
   * `TICK-<id>:<n>` for n from 1 to the count given, one every so many
   * milliseconds, then `TICKS-DONE-<id>`. A count of 0 ticks until Ctrl+C.
   */
  async ticks() {
    const count = Number(rest[0] ?? "10");
    const every = Number(rest[1] ?? "50");
    line(`TICKS-${id}:self=${String(process.pid)}`);
    for (let tick = 1; count === 0 || tick <= count; tick += 1) {
      await new Promise((resolve) => setTimeout(resolve, every));
      await writeAll(`TICK-${id}:${String(tick)}\r\n`);
    }
    line(`TICKS-DONE-${id}`);
  },

  /** Prints numbered lines for ever: `flood-<id> 12345`. Ctrl+C ends it. */
  async flood() {
    for (let count = 0; ; count += 500) {
      let block = "";
      for (let index = 0; index < 500; index += 1) {
        block += `flood-${id} ${String(count + index)}\r\n`;
      }
      await writeAll(block);
    }
  },
};

const run = commands[command];
if (!run) {
  line(`UNKNOWN-COMMAND-${id}`);
  process.exit(2);
}
await run();

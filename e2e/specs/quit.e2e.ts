import { describe, expect, it } from "vitest";

import { useApp } from "../src/fixture.ts";
import { isAlive } from "../src/processes.ts";
import { newShell } from "../src/sessions.ts";
import { Sidebar } from "../src/sidebar.ts";
import type { Terminal } from "../src/terminal.ts";
import { waitFor } from "../src/wait.ts";

/**
 * The longest quitting may take, from closing the window to the end of the
 * process: the deadline of quitting (5 s, `QUIT_DEADLINE` in
 * `src-tauri/src/shutdown.rs`), plus what the driver of the suite needs to
 * close the window and click the confirmation on a slow runner.
 */
const QUIT_BOUND_MS = 15_000;

/**
 * The longest the window may stay on screen once quitting is confirmed:
 * hiding it is the first thing done, on the event loop, before any session
 * is ended.
 */
const HIDE_BOUND_MS = 1_000;

/** How long after the confirmation termx says it hid its windows, from its log. */
function hiddenAfterMs(logs: string): number | undefined {
  for (const line of logs.split("\n")) {
    if (!line.includes("the windows are hidden while termx quits")) continue;
    const record = JSON.parse(line) as { fields?: { since_confirm_ms?: number } };
    return record.fields?.since_confirm_ms;
  }
  return undefined;
}

/** Starts a program that ignores the hang-up signal; returns its shell and its own process. */
async function startStubborn(terminal: Terminal): Promise<number[]> {
  const { id } = await terminal.startHelper("stubborn");
  return terminal.waitForLine("the process identifiers", (line) => {
    const match = new RegExp(`^STUBBORN-${id}:shell=(\\d+):self=(\\d+)$`).exec(line);
    return match ? [Number(match[1]), Number(match[2])] : undefined;
  });
}

describe("quitting with sessions running", () => {
  const fixture = useApp("quit-running");

  it("exits within the deadline once confirmed, and leaves no process behind", async () => {
    const { app, terminal } = fixture;
    const sidebar = new Sidebar(app.driver);
    // Two sessions, each running a program that only a forced kill ends.
    const processes = await startStubborn(terminal);
    await newShell(sidebar, terminal);
    processes.push(...(await startStubborn(terminal)));
    for (const pid of processes) expect(isAlive(pid)).toBe(true);

    // Closing the window asks to confirm; the answer is yes.
    const started = Date.now();
    const exit = await app.quit();
    const elapsed = Date.now() - started;
    console.log(`quit with 2 running sessions: process gone after ${String(elapsed)} ms`);

    expect(exit).toEqual({ code: 0, signal: null });
    expect(elapsed).toBeLessThan(QUIT_BOUND_MS);
    // Killed before the application exited: a moment for the system to
    // reap them is all that is allowed.
    await waitFor(() => processes.every((pid) => !isAlive(pid)), {
      what: "the shells and their programs to be gone",
      timeoutMs: 2_000,
      describe: () => processes.map((pid) => ({ pid, alive: isAlive(pid) })),
    });
    const logs = await app.readLogs();
    expect(logs).toMatch(/termx exited after \d+ ms/);
    // The window went away at once, not when the sessions were gone.
    const hidden = hiddenAfterMs(logs);
    console.log(`quit with 2 running sessions: window hidden ${String(hidden)} ms after the yes`);
    expect(hidden).toBeDefined();
    expect(hidden).toBeLessThan(HIDE_BOUND_MS);
    expect(logs).not.toContain("quitting ran out of time");
  });
});

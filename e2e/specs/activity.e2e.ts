import { describe, expect, it } from "vitest";

import { useApp } from "../src/fixture.ts";
import { chord } from "../src/keys.ts";
import { inFront, newShell } from "../src/sessions.ts";
import { Sidebar } from "../src/sidebar.ts";
import { waitFor } from "../src/wait.ts";

const MAC = process.platform === "darwin";

/** Cmd+. (Ctrl+Shift+. elsewhere): the next filter of the sidebar. */
const CYCLE_FILTER = MAC
  ? chord({ key: ".", code: "Period", keyCode: 190 }, { meta: true })
  : chord({ key: ">", code: "Period", keyCode: 190 }, { ctrl: true, shift: true });

/** Cmd+Shift+I (Ctrl+Shift+I elsewhere): the activity inbox. */
const OPEN_INBOX = MAC
  ? chord({ key: "i", code: "KeyI", keyCode: 73 }, { meta: true, shift: true })
  : chord({ key: "I", code: "KeyI", keyCode: 73 }, { ctrl: true, shift: true });

/**
 * The filter of the sidebar and the activity inbox, end to end: a program
 * in a shell session reports that it waits for a permission (`OSC 7501`,
 * no plugin needed), another session is put in front, and the shortcuts
 * filter the sidebar and open the inbox, from which the session that waits
 * is brought back.
 */
describe("the activity of the sessions", () => {
  const fixture = useApp("activity");

  interface Chip {
    filter: string | null;
    count: string | null;
    rows: string[];
  }

  function chip(): Promise<Chip> {
    return fixture.app.driver.execute<Chip>(
      `const chip = document.querySelector('[data-testid="activity-filter-chip"]');
       return {
         filter: chip ? chip.dataset.filter : null,
         count: chip ? chip.querySelector('.activity-filter-count').textContent : null,
         rows: [...document.querySelectorAll('[data-testid="session-row"]')].map((row) => row.dataset.sessionId),
       };`,
    );
  }

  async function waitForChip(what: string, check: (chip: Chip) => boolean): Promise<Chip> {
    let last: Chip | undefined;
    await waitFor(
      async () => {
        last = await chip();
        return check(last);
      },
      { what, describe: () => JSON.stringify(last) },
    );
    if (!last) throw new Error("unreachable");
    return last;
  }

  it("filters the sidebar and lists what waits in the inbox", async () => {
    const { app, terminal } = fixture;
    const sidebar = new Sidebar(app.driver);
    await sidebar.waitForRows("the session", (rows) => rows.length === 1);
    const blocked = (await terminal.state()).session;

    const { id } = await terminal.startHelper("program-status");
    await waitFor(
      async () => {
        const lines = await terminal.lines(200);
        return lines.some(
          (text) =>
            text.trim() === `STATUS-ANSWERED-${id}` || text.trim() === `STATUS-UNANSWERED-${id}`,
        );
      },
      { what: "the program to hear back about its query, or give up", timeoutMs: 30_000 },
    );
    await terminal.submit("state=blocked:kind=permission");
    await terminal.waitForExactLine(`STATUS-${id}:1`);
    await waitFor(
      () =>
        app.driver.execute<boolean>(
          `return document.querySelector('[data-testid="agent-slot"][data-status="waitingForPermission"]') !== null;`,
        ),
      { what: "the session to wait for a permission" },
    );

    // Another session in front: the one that waits is out of sight.
    const other = await newShell(sidebar, terminal);
    expect(other).not.toBe(blocked);

    // All → waiting: only the session that waits is listed.
    await terminal.keys(CYCLE_FILTER);
    const waiting = await waitForChip("the filter of waits", (each) => each.filter === "waiting");
    expect(waiting.count).toBe("1");
    expect(waiting.rows).toEqual([blocked]);
    // → working → done or failed → all again.
    await terminal.keys(CYCLE_FILTER);
    await waitForChip("the filter of work", (each) => each.filter === "working");
    await terminal.keys(CYCLE_FILTER);
    await waitForChip("the filter of finishes", (each) => each.filter === "finished");
    await terminal.keys(CYCLE_FILTER);
    const all = await waitForChip("no filter", (each) => each.filter === null);
    expect(all.rows).toHaveLength(2);

    // The inbox lists the wait, and brings its session back.
    await terminal.keys(OPEN_INBOX);
    await waitFor(() => sidebar.has('[data-testid="activity-inbox"]'), {
      what: "the activity inbox",
    });
    const listed = await app.driver.execute<{ id?: string; reason?: string }[]>(
      `return [...document.querySelectorAll('[data-testid="activity-item"]')]
         .map((item) => ({ id: item.dataset.sessionId, reason: item.dataset.reason }));`,
    );
    expect(listed).toEqual([{ id: blocked, reason: "waiting" }]);
    await sidebar.click(`[data-testid="activity-item"][data-session-id="${blocked}"]`);
    await waitFor(async () => !(await sidebar.has('[data-testid="activity-inbox"]')), {
      what: "the inbox to close",
    });
    await inFront(terminal, "the session that waits to be in front", (state) => {
      return state.session === blocked;
    });
  });
});

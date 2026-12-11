import { describe, expect, it } from "vitest";

import { useApp } from "../src/fixture.ts";
import { Sidebar } from "../src/sidebar.ts";
import { waitFor } from "../src/wait.ts";

/**
 * The Program Status Protocol (`OSC 7501`), end to end, without the Claude
 * Code plugin: a program in a shell session asks whether the terminal
 * speaks it, then reports its state in its own output, and the row of the
 * session and the header of its pane follow.
 */
describe("what a program reports about itself", () => {
  const fixture = useApp("program-status");

  interface Slot {
    status?: string;
    progress?: string;
    seen?: string | null;
    attention?: string;
    message: string | null;
    /** Elements inside the message: there must be none. */
    markup: number;
    header?: string;
  }

  /** What the only row of the sidebar, its pane and the toolbar show. */
  async function slot(): Promise<Slot> {
    return fixture.app.driver.execute<Slot>(
      `const row = document.querySelector('[data-testid="session-row"]');
       const slot = row?.querySelector('[data-testid="agent-slot"]');
       // What the program says is in the subtitle of the toolbar: the row
       // of the sidebar only ever shows termx's own words.
       const message = document.querySelector('[data-testid="toolbar-agent-message"]');
       return {
         status: slot?.dataset.status,
         progress: slot?.dataset.progress,
         seen: slot?.dataset.seen,
         attention: row?.dataset.attention,
         message: message ? message.textContent : null,
         markup: message ? message.children.length : 0,
         header: document.querySelector('[data-testid="pane-agent"]')?.dataset.status,
       };`,
    );
  }

  async function waitForSlot(what: string, check: (slot: Slot) => boolean): Promise<Slot> {
    let last: Slot | undefined;
    await waitFor(
      async () => {
        last = await slot();
        return check(last);
      },
      { what, describe: () => JSON.stringify(last) },
    );
    if (!last) throw new Error("unreachable");
    return last;
  }

  const base64 = (text: string) => Buffer.from(text, "utf8").toString("base64");

  it("answers the query, and shows each state in the row and the header", async () => {
    const { terminal } = fixture;
    const sidebar = new Sidebar(fixture.app.driver);
    await sidebar.waitForRows("the session", (rows) => rows.length === 1);
    expect((await slot()).status).toBe("none");

    const { id } = await terminal.startHelper("program-status");
    // termx answered the feature query: the program knows it may report.
    if (process.platform === "win32") {
      // The Windows console may not pass an OSC answer on to the program's
      // input. termx answers either way, and the reports below do not
      // depend on it: accept both outcomes here, and only here.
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
    } else {
      await terminal.waitForExactLine(`STATUS-ANSWERED-${id}`);
    }

    let reports = 0;
    const report = async (body: string) => {
      await terminal.submit(body);
      reports += 1;
      await terminal.waitForExactLine(`STATUS-${id}:${String(reports)}`);
    };

    // Markup in a message is text, never HTML.
    await report(`state=working:app=e2e:progress=40:msg=${base64("Building <b>it</b>")}`);
    const working = await waitForSlot("the program to work", (each) => each.status === "working");
    expect(working.progress).toBe("40");
    expect(working.message).toBe("e2e: Building <b>it</b>");
    expect(working.markup).toBe(0);
    expect(working.header).toBe("working");

    await report("state=blocked:kind=auth");
    const auth = await waitForSlot("a sign-in", (each) => each.status === "waitingForAuth");
    expect(auth.attention).toBe("true");
    expect(auth.message).toBeNull();

    // A report with a control character is refused whole: nothing changes.
    await report(`state=working:msg=${base64("a\nb")}`);
    await report("state=error");
    const error = await waitForSlot("the error", (each) => each.status === "error");
    // WebDriver sends a missing attribute back as null.
    expect(error.seen ?? null).toBeNull();

    // The program exits; the error stays until the user presses a key in
    // the terminal, then it is dimmed.
    await terminal.submit("exit");
    await terminal.waitForPrompt();
    await waitForSlot(
      "the error to be seen",
      (each) => each.status === "error" && each.seen === "true",
    );
  });
});

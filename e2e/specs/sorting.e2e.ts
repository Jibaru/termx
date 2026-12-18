import { describe, expect, it } from "vitest";

import { useApp } from "../src/fixture.ts";
import { inFront, newShell, stepTimer } from "../src/sessions.ts";
import { Sidebar } from "../src/sidebar.ts";

describe("the sidebar sorted by recent use", () => {
  const fixture = useApp("sorting", { config: '[sidebar]\nsort = "recent"\n' });

  it("puts the session the user used last first, and never one that only printed", async () => {
    const { app, terminal } = fixture;
    const step = stepTimer("sorting");
    const sidebar = new Sidebar(app.driver);
    const first = (await terminal.state()).session;
    // Rows move once the pointer is out of the sidebar. The suite never
    // moves the pointer of the machine, which may rest anywhere: it is taken
    // out of the sidebar, as far as the page can tell.
    const leaveSidebar = () =>
      app.driver.execute(
        `document.querySelector('[data-testid="sidebar"]')
           ?.dispatchEvent(new PointerEvent("pointerout", { bubbles: true, relatedTarget: null }));
         return true;`,
      );

    // A new session is shown in front: the one used last.
    const second = await newShell(sidebar, terminal);
    await leaveSidebar();
    await sidebar.waitForRows(
      "the new session first",
      (rows) => rows.map((row) => row.id).join() === [second, first].join(),
    );
    step("new session first");

    // Shown again, the first one goes back to the top.
    await sidebar.clickRow(first);
    await inFront(terminal, "the first session in front", (state) => state.session === first);
    await leaveSidebar();
    await sidebar.waitForRows(
      "the session clicked first",
      (rows) => rows.map((row) => row.id).join() === [first, second].join(),
    );
    step("clicked session first");

    // The first one prints for a while, behind the second: what a program
    // does is not a use.
    const run = await terminal.startHelper("ticks", "200", "20");
    await terminal.waitForLine("the program printing", (line) =>
      line.startsWith(`TICK-${run.id}:`),
    );
    await sidebar.clickRow(second);
    await inFront(terminal, "the second session in front", (state) => state.session === second);
    await leaveSidebar();
    await sidebar.waitForRows(
      "the second session first",
      (rows) => rows.map((row) => row.id).join() === [second, first].join(),
    );
    await new Promise((resolve) => setTimeout(resolve, 1_500));
    expect((await sidebar.rows()).map((row) => row.id)).toEqual([second, first]);
    step("output did not reorder");
  });
});

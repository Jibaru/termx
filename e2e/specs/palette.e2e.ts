import { readFileSync } from "node:fs";
import { join } from "node:path";

import { describe, expect, it } from "vitest";

import { configDir } from "../src/app.ts";
import { useApp } from "../src/fixture.ts";
import { chord, type Modifiers } from "../src/keys.ts";
import { inFront, newShell } from "../src/sessions.ts";
import { Sidebar } from "../src/sidebar.ts";
import { waitFor } from "../src/wait.ts";

const mac = process.platform === "darwin";

/** The modifiers of the shortcuts of the platform, with Shift outside macOS. */
const primary = (extra: Modifiers = {}): Modifiers =>
  mac ? { meta: true, ...extra } : { ctrl: true, shift: true, ...extra };

const letter = (key: string) => ({
  key: key.toUpperCase(),
  code: `Key${key.toUpperCase()}`,
  keyCode: key.toUpperCase().charCodeAt(0),
});

const CLOSE_SESSION = chord(letter("w"), primary(mac ? { shift: true } : {}));

/** Runs in the page: types `arguments[0]` into the field of the palette, as React sees typing. */
const TYPE_IN_PALETTE = `
  const input = document.querySelector('[data-testid="palette-input"]');
  if (!input) return false;
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
  setter.call(input, arguments[0]);
  input.dispatchEvent(new Event("input", { bubbles: true }));
  return true;
`;

/** Runs in the page: a key down on the focused element, with the modifiers of `arguments[1]`. */
const PRESS = `
  const [key, modifiers] = arguments;
  const target = document.activeElement ?? document.body;
  target.dispatchEvent(new KeyboardEvent("keydown", {
    key: key.key, code: key.code, bubbles: true, cancelable: true,
    ctrlKey: Boolean(modifiers.ctrl), shiftKey: Boolean(modifiers.shift),
    altKey: Boolean(modifiers.alt), metaKey: Boolean(modifiers.meta),
  }));
  return true;
`;

describe("undo close and the command palette", () => {
  const fixture = useApp("palette");

  const sidebar = () => new Sidebar(fixture.app.driver);
  const press = (key: { key: string; code: string }, modifiers: Modifiers = {}) =>
    fixture.app.driver.execute<boolean>(PRESS, key, modifiers);
  const openPalette = async () => {
    // From wherever the keyboard is: after a split, an empty pane has it.
    await press(letter("p"), primary(mac ? { shift: true } : {}));
    await waitFor(() => sidebar().has('[data-testid="command-palette"]'), {
      what: "the command palette to open",
    });
  };
  const typeInPalette = async (text: string) => {
    const typed = await fixture.app.driver.execute<boolean>(TYPE_IN_PALETTE, text);
    if (!typed) throw new Error("the palette has no field");
  };

  it("reopens a closed session where it was, with its name, running again", async () => {
    const { terminal } = fixture;
    const second = await newShell(sidebar(), terminal);
    await sidebar().rename(second, "Undo me");
    await sidebar().waitForRows("the new name", (rows) =>
      rows.some((row) => row.id === second && row.title === "Undo me"),
    );

    // Closing a running shell asks first; its process ends.
    await terminal.keys(CLOSE_SESSION);
    await sidebar().clickWhenThere('[data-testid="confirm-close"]');
    await sidebar().waitForRows("the session to be closed", (rows) =>
      rows.every((row) => row.id !== second),
    );
    // The row goes with the workspace update; the toast follows once the
    // window has recorded the close: wait for it rather than look once.
    await waitFor(() => sidebar().has('[data-testid="undo-toast"]'), {
      what: "the undo toast",
    });

    await sidebar().click('[data-testid="undo-close"]');
    const rows = await sidebar().waitForRows("the session to be back", (list) =>
      list.some((row) => row.id === second && row.title === "Undo me"),
    );
    expect(rows).toHaveLength(2);
    await inFront(
      terminal,
      "the reopened session to run in front",
      (state) => state.session === second && state.status.kind === "running",
    );
    await terminal.waitForPrompt();
    const token = terminal.token();
    await terminal.submit(`echo ${token}`);
    await terminal.waitForExactLine(token);
  });

  it("reopens the session closed last with its shortcut", async () => {
    const { terminal } = fixture;
    const before = await sidebar().waitForRows("a session in front", (rows) =>
      rows.some((row) => row.active),
    );
    const shown = before.find((row) => row.active);
    if (!shown) throw new Error("no session in front");
    await terminal.keys(CLOSE_SESSION);
    await sidebar().clickWhenThere('[data-testid="confirm-close"]');
    await sidebar().waitForRows("the session to be closed", (rows) =>
      rows.every((row) => row.id !== shown.id),
    );
    // The keyboard is in no terminal now: the shortcut goes to the page.
    if (mac) await press(letter("t"), { meta: true, alt: true });
    else await press(letter("z"), primary());
    await sidebar().waitForRows("the session to be back", (rows) =>
      rows.some((row) => row.id === shown.id),
    );
    await inFront(
      terminal,
      "the reopened session to run in front",
      (state) => state.session === shown.id && state.status.kind === "running",
    );
    await terminal.waitForPrompt();
  });

  it("clears the scrollback of the terminal with its shortcut", async () => {
    const { terminal } = fixture;
    const token = terminal.token("clear");
    await terminal.submit(`echo ${token}`);
    await terminal.waitForExactLine(token);
    await terminal.keys(chord(letter("k"), primary()));
    await waitFor(async () => !(await terminal.lines(2_000)).some((line) => line === token), {
      what: "the output to be cleared",
    });
  });

  it("runs a command found by a few letters", async () => {
    await openPalette();
    await typeInPalette("splt rgt");
    await press({ key: "Enter", code: "Enter" });
    await sidebar().waitForPanes("a second pane", (panes) => panes.length === 2);
    expect(await sidebar().has('[data-testid="command-palette"]')).toBe(false);
  });

  it("changes a shortcut, writes it to config.toml and uses it at once", async () => {
    await openPalette();
    await typeInPalette("split down");
    await press({ key: "Enter", code: "Enter" }, mac ? { meta: true } : { ctrl: true });
    await waitFor(() => sidebar().has('[data-testid="palette-recording"]'), {
      what: "the palette to wait for the new shortcut",
    });
    await press(letter("m"), primary({ shift: true }));
    const file = join(configDir(fixture.app.home), "config.toml");
    await waitFor(
      () => {
        try {
          return readFileSync(file, "utf8").includes('split_down = "shift+mod+m"');
        } catch {
          return false;
        }
      },
      { what: "the new shortcut in config.toml" },
    );
    await press({ key: "Escape", code: "Escape" });
    await waitFor(async () => !(await sidebar().has('[data-testid="command-palette"]')), {
      what: "the palette to close",
    });

    // The new chord splits the focused pane.
    const panes = (await sidebar().panes()).length;
    await press(letter("m"), primary({ shift: true }));
    await sidebar().waitForPanes("one more pane", (list) => list.length === panes + 1);
  });
});

import { describe, expect, it } from "vitest";

import { defaultBindings } from "../keybindings/keybindings";
import { session } from "../test/workspaceFixtures";
import { fuzzyMatch, groupResults, paletteItems, searchPalette } from "./search";

const api = { key: "/work/api", name: "api", root: "/work/api", kind: "git" as const };

const items = paletteItems(defaultBindings("linux"), "linux", [
  session("s-1", { title: "Fix login redirect bug" }),
  session("s-2", { title: "dev server", project: api }),
]);

const labels = (query: string) => searchPalette(items, query).map((result) => result.item.label);

describe("the items of the palette", () => {
  it("are every command with its shortcut, then every session", () => {
    const split = items.find((item) => item.kind === "command" && item.command === "splitRight");
    expect(split).toMatchObject({ label: "Split right", shortcut: "Ctrl+Shift+D" });
    const unbound = items.find(
      (item) => item.kind === "command" && item.command === "nextWaitingSession",
    );
    expect(unbound).toMatchObject({ shortcut: null });
    // Opening the palette from the palette is not offered.
    expect(
      items.some((item) => item.kind === "command" && item.command === "openCommandPalette"),
    ).toBe(false);
    expect(items.slice(-2)).toMatchObject([
      { kind: "session", session: "s-1", label: "Fix login redirect bug", detail: "app" },
      { kind: "session", session: "s-2", label: "dev server", detail: "api" },
    ]);
  });

  it("show the shortcuts of the platform", () => {
    const mac = paletteItems(defaultBindings("macos"), "macos", []);
    expect(mac.find((item) => item.label === "Split right")).toMatchObject({ shortcut: "⌘D" });
  });
});

describe("fuzzy matching", () => {
  it("finds the letters in order, whatever the case and the accents", () => {
    expect(fuzzyMatch("spr", "Split right")?.positions).toEqual([0, 1, 6]);
    expect(fuzzyMatch("SPLIT", "split right")).not.toBeNull();
    expect(fuzzyMatch("cafe", "Café au lait")?.positions).toEqual([0, 1, 2, 3]);
    expect(fuzzyMatch("rs", "Split right")).toBeNull();
    expect(fuzzyMatch("xyz", "Split right")).toBeNull();
  });

  it("ignores spaces in the query and counts code points, not UTF-16 units", () => {
    expect(fuzzyMatch("go ses", "Go to session")).not.toBeNull();
    // The emoji is one character: "a" is the third.
    expect(fuzzyMatch("a", "🚀 api")?.positions).toEqual([2]);
  });

  it("ranks the starts of words and letters in a row higher", () => {
    const words = fuzzyMatch("sd", "Split down");
    const inside = fuzzyMatch("sd", "Show the sidebar");
    expect(words && inside && words.score > inside.score).toBe(true);
    const together = fuzzyMatch("sess", "Close session");
    const apart = fuzzyMatch("sess", "Show the sidebar session");
    expect(together && apart && together.score >= apart.score).toBe(true);
  });
});

describe("searching", () => {
  it("lists everything, in order, without a query", () => {
    expect(labels("")).toHaveLength(items.length);
    expect(labels("  ")[0]).toBe(items[0]?.label);
  });

  it("puts the label that starts with the query first", () => {
    expect(labels("split")).toEqual(["Split right", "Split down"]);
    expect(labels("close")[0]).toBe("Close session");
    expect(labels("reopen")[0]).toBe("Reopen the session closed last");
  });

  it("finds a command by the initials of its words", () => {
    expect(labels("cp")[0]).toBe("Close pane");
    expect(labels("fpl")[0]).toBe("Focus the pane on the left");
  });

  it("finds a session by its title or its project", () => {
    expect(labels("login")[0]).toBe("Fix login redirect bug");
    expect(labels("api")).toContain("dev server");
    const byProject = searchPalette(items, "api").find(
      (result) => result.item.label === "dev server",
    );
    // Found through its project: nothing of the title is highlighted.
    expect(byProject?.positions).toEqual([]);
  });

  it("finds nothing for letters no item has", () => {
    expect(labels("qqqq")).toEqual([]);
  });
});

describe("the groups of the palette", () => {
  it("put commands and sessions under their own header, the best group first", () => {
    const all = groupResults(searchPalette(items, ""));
    expect(all.map((group) => group.title)).toEqual(["Commands", "Sessions"]);
    expect(all[1]?.results.map((result) => result.item.label)).toEqual([
      "Fix login redirect bug",
      "dev server",
    ]);
    // A session found first leads.
    const found = groupResults(searchPalette(items, "dev serv"));
    expect(found[0]?.title).toBe("Sessions");
    expect(found[0]?.results[0]?.item.label).toBe("dev server");
  });

  it("keep the rank within a group", () => {
    const ranked = searchPalette(items, "split");
    const grouped = groupResults(ranked).flatMap((group) => group.results);
    expect(grouped.map((result) => result.item.key)).toEqual(
      ranked.map((result) => result.item.key),
    );
  });

  it("give a session its go-to shortcut when it has one", () => {
    const withKeys = paletteItems(
      defaultBindings("linux"),
      "linux",
      [session("s-1"), session("s-2")],
      new Map([["s-1", "Ctrl+1"]]),
    );
    expect(withKeys.find((item) => item.key === "session:s-1")).toMatchObject({
      shortcut: "Ctrl+1",
    });
    expect(withKeys.find((item) => item.key === "session:s-2")).toMatchObject({ shortcut: null });
  });
});

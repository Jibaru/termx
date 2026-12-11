import { describe, expect, it } from "vitest";

import { actions, type Field, isSegmented, searchSettings, sections, stepOf } from "./schema";

const all = sections();
const bindable = actions();

const field = (overrides: Partial<Field>): Field => ({
  path: "x.y",
  title: "Y",
  description: "",
  kind: "integer",
  choices: [],
  default: 0,
  ...overrides,
});

describe("searching the settings", () => {
  it("finds every section without a query", () => {
    expect([...searchSettings(all, bindable, " ").keys()]).toEqual(all.map((s) => s.key));
  });

  it("finds a whole section by its title, and options by theirs", () => {
    const found = searchSettings(all, bindable, "FONT");
    expect(found.get("font")).toBe("all");
    const scrollback = searchSettings(all, bindable, "scrollback");
    // The option, and the action that clears it.
    expect([...scrollback.keys()]).toEqual(["terminal", "keybindings"]);
    expect(scrollback.get("terminal")).toEqual(new Set(["terminal.scrollback"]));
  });

  it("finds key bindings by the title of their action", () => {
    const split = bindable.find((action) => action.key === "split_right");
    if (!split) throw new Error("no split_right");
    const found = searchSettings(all, bindable, split.title);
    const keys = found.get("keybindings");
    expect(keys === "all" || keys?.has("keybindings.split_right")).toBe(true);
  });

  it("finds nothing for nonsense", () => {
    expect(searchSettings(all, bindable, "zzzzqq").size).toBe(0);
  });
});

describe("the controls of the settings", () => {
  it("draw two or three short choices as a segmented control, more as a pop-up", () => {
    const choices = (values: string[]) => values.map((value) => ({ value, description: "" }));
    expect(isSegmented(field({ kind: "choice", choices: choices(["a", "b"]) }))).toBe(true);
    expect(isSegmented(field({ kind: "choice", choices: choices(["a", "b", "c", "d"]) }))).toBe(
      false,
    );
    expect(
      isSegmented(field({ kind: "choice", choices: choices(["short", "a-rather-long-one"]) })),
    ).toBe(false);
    expect(isSegmented(field({ kind: "boolean" }))).toBe(false);
  });

  it("step a number by an amount that fits its range", () => {
    expect(stepOf(field({ kind: "number", minimum: 0.8, maximum: 3 }))).toBe(0.1);
    expect(stepOf(field({ kind: "number", minimum: 6, maximum: 72 }))).toBe(1);
    expect(stepOf(field({ minimum: 0, maximum: 100 }))).toBe(1);
    expect(stepOf(field({ minimum: 100, maximum: 3000 }))).toBe(10);
    expect(stepOf(field({ minimum: 0, maximum: 60000 }))).toBe(100);
  });
});

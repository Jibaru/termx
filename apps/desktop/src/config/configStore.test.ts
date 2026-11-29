import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { defaultView, fakeConfig } from "../test/fakeConfig";
import { ConfigStore, LEGACY_PREFS, MIGRATED_FLAG } from "./configStore";

beforeEach(() => {
  window.localStorage.clear();
});

afterEach(() => {
  window.localStorage.clear();
});

describe("the configuration of the window", () => {
  it("is read at start and follows every change of the file", async () => {
    const fake = fakeConfig();
    const store = new ConfigStore(fake.backend);
    const seen: number[] = [];
    store.subscribe(() => seen.push(store.getView()?.effective.config.font.size ?? 0));
    expect(store.getView()).toBeNull();

    await store.start();
    await store.start();
    expect(fake.callsOf("getConfig")).toHaveLength(1);
    expect(store.getView()?.effective.config.font.size).toBe(14);

    fake.edit((view) => {
      view.effective.config.font.size = 18;
      return view;
    });
    expect(store.getView()?.effective.config.font.size).toBe(18);
    expect(seen).toEqual([14, 18]);
  });

  it("never goes back to an older configuration", async () => {
    const store = new ConfigStore(fakeConfig().backend);
    await store.start();
    const newer = { ...defaultView(), generation: 10 };
    store.accept(newer);
    store.accept({ ...defaultView(), generation: 9 });
    expect(store.getView()).toBe(newer);
  });

  it("says when a change is refused, and keeps what is in effect", async () => {
    const fake = fakeConfig();
    const store = new ConfigStore(fake.backend);
    await store.start();
    fake.refuse({
      severity: "error",
      kind: "keybinding",
      file: "config.toml",
      key: "keybindings.new_session",
      line: null,
      column: null,
      message: "kept for the program in the terminal",
    });
    const change = await store.set([
      { op: "set", key: "keybindings.new_session", value: "ctrl+c" },
    ]);
    expect(change.applied).toBe(false);
    expect(change.problems[0]?.key).toBe("keybindings.new_session");
    expect(store.getView()?.effective.config.keybindings).toEqual({});
  });
});

describe("the preferences kept in local storage before config.toml", () => {
  it("move into the file once, and leave local storage", async () => {
    window.localStorage.setItem(LEGACY_PREFS.sidebarWidth, "333");
    window.localStorage.setItem(LEGACY_PREFS.notifyWhenDone, "true");
    window.localStorage.setItem(LEGACY_PREFS.notifyWhenWaiting, '"not a boolean"');
    const fake = fakeConfig();
    await new ConfigStore(fake.backend).start();

    expect(fake.callsOf("importConfigPrefs")).toEqual([
      [{ sidebarWidth: 333, notifyWhenDone: true }],
    ]);
    expect(fake.view.effective.config.sidebar.width).toBe(333);
    expect(window.localStorage.getItem(MIGRATED_FLAG)).toBe("true");
    expect(window.localStorage.getItem(LEGACY_PREFS.sidebarWidth)).toBeNull();

    // The next start does not do it again, even if a value came back.
    window.localStorage.setItem(LEGACY_PREFS.sidebarWidth, "400");
    const again = fakeConfig();
    await new ConfigStore(again.backend).start();
    expect(again.callsOf("importConfigPrefs")).toEqual([]);
  });

  it("stay in local storage when the file refuses them, for the next start", async () => {
    window.localStorage.setItem(LEGACY_PREFS.sidebarWidth, "333");
    const fake = fakeConfig();
    fake.refuse({
      severity: "error",
      kind: "syntax",
      file: "config.toml",
      key: null,
      line: 1,
      column: 1,
      message: "this is not valid TOML",
    });
    await new ConfigStore(fake.backend).start();
    expect(fake.callsOf("importConfigPrefs")).toHaveLength(1);
    expect(window.localStorage.getItem(MIGRATED_FLAG)).toBeNull();
    expect(window.localStorage.getItem(LEGACY_PREFS.sidebarWidth)).toBe("333");
  });

  it("are marked as moved when there were none", async () => {
    const fake = fakeConfig();
    await new ConfigStore(fake.backend).start();
    expect(fake.callsOf("importConfigPrefs")).toEqual([]);
    expect(window.localStorage.getItem(MIGRATED_FLAG)).toBe("true");
  });

  it("wait while the file has an error", async () => {
    window.localStorage.setItem(LEGACY_PREFS.sidebarVisible, "false");
    const broken = defaultView();
    broken.errors = [
      {
        severity: "error",
        kind: "syntax",
        file: "config.toml",
        key: null,
        line: 1,
        column: 1,
        message: "this is not valid TOML",
      },
    ];
    const fake = fakeConfig(broken);
    await new ConfigStore(fake.backend).start();
    expect(fake.callsOf("importConfigPrefs")).toEqual([]);
    expect(window.localStorage.getItem(MIGRATED_FLAG)).toBeNull();
    expect(window.localStorage.getItem(LEGACY_PREFS.sidebarVisible)).toBe("false");
  });
});

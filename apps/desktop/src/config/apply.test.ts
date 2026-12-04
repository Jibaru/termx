import { describe, expect, it } from "vitest";

import { defaultBindings } from "../keybindings/keybindings";
import contract from "../lib/ipc.contract.json";
import { DEFAULT_HOVER_SETTINGS } from "../filePreview/hoverStore";
import type { Config, ConfigView } from "../lib/ipc";
import type { Platform } from "../lib/platform";
import { DEFAULT_TERMINAL_CONFIG, DEFAULT_TERMINAL_THEME } from "../terminal/config";
import { DEFAULT_PALETTE } from "../theme/palette";
import {
  activeTheme,
  bindingsOf,
  fontStack,
  hoverSettingsOf,
  notificationSettingsOf,
  paletteOf,
  sidebarOf,
  terminalConfigOf,
  terminalThemeOf,
} from "./apply";
import { chordFromEvent, isComposing } from "./capture";
import { actions, sections } from "./schema";

/** The defaults of the Rust side (those of macOS), from the contract. */
const view = contract.config as unknown as ConfigView;
const { config, themes, keybindings } = view.effective;

describe("the defaults of the window", () => {
  it("are those of config.toml without a file: the palette", () => {
    expect(paletteOf(themes.dark)).toEqual(DEFAULT_PALETTE);
    // Every role of the window is in the theme, and no other.
    expect(Object.keys(themes.dark.ui).sort()).toEqual(Object.keys(DEFAULT_PALETTE).sort());
  });

  it("are those of config.toml without a file: the terminal", () => {
    expect(terminalThemeOf(themes.dark)).toEqual(DEFAULT_TERMINAL_THEME);
    expect(Object.keys(themes.dark.terminal).sort()).toEqual(
      Object.keys(DEFAULT_TERMINAL_THEME).sort(),
    );
    expect(terminalConfigOf(config, themes.dark)).toEqual(DEFAULT_TERMINAL_CONFIG);
  });

  it("are those of config.toml without a file: the keys", () => {
    expect(bindingsOf("macos", keybindings)).toEqual(defaultBindings("macos"));
  });

  it.each<Platform>(["macos", "windows", "linux"])(
    "are the defaults the schema documents on %s",
    (platform) => {
      for (const binding of defaultBindings(platform)) {
        const action = actions().find((candidate) => candidate.command === binding.command);
        expect(action, binding.command).toBeDefined();
        const documented = action?.defaults[platform];
        expect(documented, binding.command).toBeTypeOf("string");
        // The chord the schema writes is the one the window binds.
        const [key = "", ...modifiers] = (documented ?? "").split("+").reverse();
        const pressed = chordFromEvent(
          {
            code: binding.chord.code,
            ctrlKey: Boolean(binding.chord.ctrl),
            altKey: Boolean(binding.chord.alt),
            shiftKey: Boolean(binding.chord.shift),
            metaKey: Boolean(binding.chord.meta),
          },
          platform,
        );
        const normalise = (text: string) =>
          text
            .replace(/(^|\+)\]$/, "$1bracketright")
            .replace(/(^|\+)\[$/, "$1bracketleft")
            .split("+")
            .map((part) => {
              if (part === "mod") return platform === "macos" ? "cmd" : "ctrl";
              return part === "cmd" && platform !== "macos" ? "super" : part;
            })
            .sort()
            .join("+");
        expect(normalise(pressed ?? ""), binding.command).toBe(
          normalise([...modifiers.reverse(), key].join("+")),
        );
      }
      // And no action of the schema is missing from the window.
      const commands = new Set(defaultBindings(platform).map((binding) => binding.command));
      for (const action of actions()) {
        if (action.defaults[platform] !== null)
          expect(commands, action.key).toContain(action.command);
      }
    },
  );
});

describe("a captured chord", () => {
  const press = (init: Partial<KeyboardEvent>) => ({
    code: "KeyD",
    ctrlKey: false,
    altKey: false,
    shiftKey: false,
    metaKey: false,
    ...init,
  });

  it("is written with mod, so that it means the same on every platform", () => {
    expect(chordFromEvent(press({ metaKey: true, shiftKey: true }), "macos")).toBe("shift+mod+d");
    expect(chordFromEvent(press({ ctrlKey: true, shiftKey: true }), "linux")).toBe("shift+mod+d");
    expect(chordFromEvent(press({ ctrlKey: true }), "windows")).toBe("mod+d");
  });

  it("keeps the names of a modifier that is not the one of the platform", () => {
    expect(chordFromEvent(press({ ctrlKey: true }), "macos")).toBe("ctrl+d");
    expect(chordFromEvent(press({ ctrlKey: true, metaKey: true }), "macos")).toBe("ctrl+cmd+d");
    expect(chordFromEvent(press({ metaKey: true }), "linux")).toBe("super+d");
    expect(chordFromEvent(press({ code: "IntlRo" }), "linux")).toBeNull();
  });

  it("is not taken from an input method that composes", () => {
    expect(isComposing({ isComposing: true, keyCode: 0 })).toBe(true);
    expect(isComposing({ isComposing: false, keyCode: 229 })).toBe(true);
    expect(isComposing({ isComposing: false, keyCode: 68 })).toBe(false);
  });
});

describe("the configuration of the window", () => {
  it("puts the font first, before the fallbacks", () => {
    expect(fontStack("MesloLGS NF")).toBe(DEFAULT_TERMINAL_CONFIG.fontFamily);
    expect(fontStack("JetBrains Mono")).toBe(
      '"JetBrains Mono", "Fira Code", Menlo, Consolas, "DejaVu Sans Mono", monospace',
    );
    expect(fontStack('"Iosevka", monospace')).toBe('"Iosevka", monospace');
    expect(fontStack("  ")).toBe(DEFAULT_TERMINAL_CONFIG.fontFamily);
  });

  it("follows the system only when the theme says so", () => {
    const light = { ...themes.dark, id: "termx-light" };
    expect(activeTheme({ followSystem: true, dark: themes.dark, light }, false)).toBe(light);
    expect(activeTheme({ followSystem: true, dark: themes.dark, light }, true)).toBe(themes.dark);
    expect(activeTheme({ followSystem: false, dark: themes.dark, light }, false)).toBe(themes.dark);
  });

  it("maps every option to the module that uses it", () => {
    const changed = structuredClone(config);
    changed.font = { family: "Menlo", size: 16, line_height: 1.2 };
    changed.terminal.renderer = "dom";
    changed.terminal.cursor_style = "bar";
    changed.terminal.copy_on_select = true;
    changed.terminal.osc52_write = false;
    changed.notifications = { enabled: false, on_done: true };
    changed.sidebar = { width: 900, visible: false };
    const terminal = terminalConfigOf(changed, themes.dark);
    expect(terminal).toMatchObject({
      fontSize: 16,
      lineHeight: 1.2,
      renderer: "dom",
      cursorStyle: "bar",
      copyOnSelect: true,
      allowOsc52Write: false,
    });
    expect(notificationSettingsOf(changed)).toEqual({ waiting: false, done: true });
    expect(sidebarOf(changed)).toEqual({ width: 520, visible: false });
  });

  it("binds what the file binds, and nothing for a command without a key", () => {
    const bindings = bindingsOf("linux", {
      ...keybindings,
      splitRight: null,
      nextWaitingSession: { code: "KeyJ", ctrl: true, shift: true },
      unknownCommand: { code: "KeyX", meta: true },
    });
    expect(bindings.find((binding) => binding.command === "splitRight")).toBeUndefined();
    expect(bindings.find((binding) => binding.command === "nextWaitingSession")?.chord).toEqual({
      code: "KeyJ",
      ctrl: true,
      shift: true,
    });
    expect(bindings.some((binding) => (binding.command as string) === "unknownCommand")).toBe(
      false,
    );
  });

  it("draws the settings from the schema, section by section", () => {
    const keys = sections().map((section) => section.key);
    expect(keys).toEqual([
      "theme",
      "font",
      "terminal",
      "shell",
      "editor",
      "preview",
      "notifications",
      "sidebar",
      "keybindings",
      "log",
      "sessions",
      "updates",
    ]);
    const font = sections().find((section) => section.key === "font");
    expect(
      font?.fields.map((field) => [field.path, field.kind, field.minimum, field.maximum]),
    ).toEqual([
      ["font.family", "string", undefined, undefined],
      ["font.size", "number", 6, 72],
      ["font.line_height", "number", 0.8, 3],
    ]);
    const renderer = sections()
      .flatMap((section) => section.fields)
      .find((field) => field.path === "terminal.renderer");
    expect(renderer?.choices.map((choice) => choice.value)).toEqual(["auto", "webgl", "dom"]);
    expect(renderer?.default).toBe("auto");
  });

  it("draws the preview on hover in the settings, as the schema says", () => {
    const preview = sections().find((section) => section.key === "preview");
    expect(
      preview?.fields.map((field) => [
        field.path,
        field.kind,
        field.minimum,
        field.maximum,
        field.default,
      ]),
    ).toEqual([
      ["preview.hover", "boolean", undefined, undefined, true],
      ["preview.hover_delay_ms", "integer", 100, 3000, 350],
    ]);
  });

  it("takes the preview on hover from the configuration, with defaults for an older one", () => {
    expect(hoverSettingsOf(config)).toEqual({ enabled: true, delayMs: 350 });
    expect(hoverSettingsOf({ ...config, preview: { hover: false, hover_delay_ms: 900 } })).toEqual({
      enabled: false,
      delayMs: 900,
    });
    const older: Partial<Config> = { ...config };
    delete older.preview;
    expect(hoverSettingsOf(older as Config)).toEqual(DEFAULT_HOVER_SETTINGS);
  });
});

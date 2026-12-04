import { describe, expect, it } from "vitest";

import { defaultBindings, resolveBindings } from "../keybindings/keybindings";
import { chordText, configKeyOf, planRebind, platformChordText } from "./rebind";

const key = (
  code: string,
  modifiers: Partial<Record<"ctrl" | "shift" | "alt" | "meta", boolean>>,
) => ({
  code,
  ctrlKey: modifiers.ctrl ?? false,
  shiftKey: modifiers.shift ?? false,
  altKey: modifiers.alt ?? false,
  metaKey: modifiers.meta ?? false,
});

describe("changing a shortcut from the palette", () => {
  const linux = defaultBindings("linux");

  it("names the commands as config.toml does", () => {
    expect(configKeyOf("newSession")).toBe("new_session");
    expect(configKeyOf("jumpToSession3")).toBe("jump_to_session_3");
    expect(configKeyOf("openCommandPalette")).toBe("open_command_palette");
  });

  it("gives a free chord to the command, for every platform", () => {
    const plan = planRebind("splitRight", key("KeyM", { ctrl: true, shift: true }), linux, "linux");
    expect(plan).toEqual({
      kind: "set",
      shown: "Ctrl+Shift+M",
      changes: [{ op: "set", key: "keybindings.split_right", value: "shift+mod+m" }],
      fallback: [{ op: "set", key: "keybindings.split_right", value: { linux: "ctrl+shift+m" } }],
    });
  });

  it("changes only this platform's entry of a chord per platform", () => {
    const plan = planRebind(
      "splitRight",
      key("KeyM", { ctrl: true, shift: true }),
      linux,
      "linux",
      {
        split_right: { macos: "cmd+r", windows: "ctrl+shift+r" },
      },
    );
    expect(plan).toEqual({
      kind: "set",
      shown: "Ctrl+Shift+M",
      changes: [
        {
          op: "set",
          key: "keybindings.split_right",
          value: { macos: "cmd+r", windows: "ctrl+shift+r", linux: "ctrl+shift+m" },
        },
      ],
      fallback: [],
    });
  });

  it("says when the chord is the command's already, or a key termx does not know", () => {
    expect(
      planRebind("splitRight", key("KeyD", { ctrl: true, shift: true }), linux, "linux"),
    ).toEqual({
      kind: "unchanged",
      shown: "Ctrl+Shift+D",
    });
    expect(planRebind("splitRight", key("IntlRo", { ctrl: true }), linux, "linux")).toEqual({
      kind: "unknownKey",
    });
  });

  it("swaps with the command that has the chord, on this platform only", () => {
    // Ctrl+Shift+E is "Split down" on Linux; on macOS it is free.
    const plan = planRebind("splitRight", key("KeyE", { ctrl: true, shift: true }), linux, "linux");
    expect(plan).toEqual({
      kind: "conflict",
      shown: "Ctrl+Shift+E",
      other: "splitDown",
      otherLabel: "Split down",
      previous: "Ctrl+Shift+D",
      changes: [
        { op: "set", key: "keybindings.split_right", value: { linux: "ctrl+shift+e" } },
        { op: "set", key: "keybindings.split_down", value: { linux: "ctrl+shift+d" } },
      ],
    });
  });

  it("keeps the other platforms of both commands in a swap", () => {
    const mac = resolveBindings("macos");
    // Shift+Cmd+D is "Split down" on macOS only.
    const swap = planRebind("splitRight", key("KeyD", { meta: true, shift: true }), mac, "macos", {
      split_right: { windows: "ctrl+shift+r" },
      split_down: "mod+shift+x",
    });
    expect(swap).toEqual({
      kind: "conflict",
      shown: "⇧⌘D",
      other: "splitDown",
      otherLabel: "Split down",
      previous: "⌘D",
      changes: [
        {
          op: "set",
          key: "keybindings.split_right",
          value: { windows: "ctrl+shift+r", macos: "shift+cmd+d" },
        },
        {
          op: "set",
          key: "keybindings.split_down",
          value: { macos: "cmd+d", windows: "mod+shift+x", linux: "mod+shift+x" },
        },
      ],
    });
  });

  it("leaves the other command without a key here when this one had none", () => {
    const plan = planRebind(
      "nextWaitingSession",
      key("KeyE", { ctrl: true, shift: true }),
      linux,
      "linux",
    );
    expect(plan).toMatchObject({
      kind: "conflict",
      other: "splitDown",
      previous: null,
      changes: [
        { op: "set", key: "keybindings.next_waiting_session", value: { linux: "ctrl+shift+e" } },
        { op: "set", key: "keybindings.split_down", value: { linux: "none" } },
      ],
    });
  });

  it("writes chords the way config.toml reads them", () => {
    expect(chordText({ code: "KeyT", meta: true, alt: true }, "macos")).toBe("alt+mod+t");
    expect(chordText({ code: "ArrowLeft", alt: true, shift: true }, "linux")).toBe(
      "alt+shift+left",
    );
    expect(platformChordText({ code: "KeyT", meta: true, alt: true }, "macos")).toBe("alt+cmd+t");
    expect(platformChordText({ code: "BracketLeft", meta: true }, "linux")).toBe(
      "super+bracketleft",
    );
  });

  it("reads a real key event, whose fields are getters", () => {
    const event = new KeyboardEvent("keydown", {
      code: "KeyE",
      key: "E",
      ctrlKey: true,
      shiftKey: true,
    });
    expect(planRebind("splitRight", event, linux, "linux")).toMatchObject({
      kind: "conflict",
      other: "splitDown",
    });
    const own = new KeyboardEvent("keydown", { code: "KeyD", ctrlKey: true, shiftKey: true });
    expect(planRebind("splitRight", own, linux, "linux")).toMatchObject({ kind: "unchanged" });
  });
});

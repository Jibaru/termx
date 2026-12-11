import { renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { ConfigView } from "../lib/ipc";
import { defaultView } from "../test/fakeConfig";
import type { Workbench } from "../workspace/workbench";
import { useAppliedConfig } from "./useAppliedConfig";

const windowAppearance = vi.hoisted(() => ({
  syncWindowTheme: vi.fn(),
  mark: vi.fn(),
}));

vi.mock("../lib/windowAppearance", () => ({
  syncWindowTheme: windowAppearance.syncWindowTheme,
  windowReadiness: { mark: windowAppearance.mark },
}));

function workbench(): Workbench {
  return { terminals: { setConfig: vi.fn() } } as unknown as Workbench;
}

/** `view` with its theme set to `appearance`, or following the system. */
function withTheme(view: ConfigView, appearance: "dark" | "light" | "system"): ConfigView {
  const themes = view.effective.themes;
  const light = { ...themes.dark, appearance: "light" as const, id: "termx-light" };
  return {
    ...view,
    effective: {
      ...view.effective,
      themes:
        appearance === "system"
          ? { followSystem: true, dark: themes.dark, light }
          : { followSystem: false, dark: appearance === "light" ? light : themes.dark, light },
    },
  };
}

beforeEach(() => {
  windowAppearance.syncWindowTheme.mockClear();
  windowAppearance.mark.mockClear();
});

describe("the theme of the window", () => {
  it("is given to the window when the configuration loads, and again on a change", () => {
    const bench = workbench();
    const { rerender } = renderHook(
      ({ view }) => {
        useAppliedConfig(bench, view);
      },
      {
        initialProps: { view: null as ConfigView | null },
      },
    );
    expect(windowAppearance.syncWindowTheme).not.toHaveBeenCalled();
    expect(windowAppearance.mark).not.toHaveBeenCalled();

    rerender({ view: withTheme(defaultView(), "dark") });
    expect(windowAppearance.syncWindowTheme).toHaveBeenLastCalledWith("dark");
    // The window, created hidden, can be shown once this is painted.
    expect(windowAppearance.mark).toHaveBeenCalledWith("theme");

    rerender({ view: withTheme(defaultView(), "light") });
    expect(windowAppearance.syncWindowTheme).toHaveBeenLastCalledWith("light");

    // `theme = "system"`: the window follows the system.
    rerender({ view: withTheme(defaultView(), "system") });
    expect(windowAppearance.syncWindowTheme).toHaveBeenLastCalledWith(null);
  });
});

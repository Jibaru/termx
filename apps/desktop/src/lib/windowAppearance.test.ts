import { describe, expect, it, vi } from "vitest";

import styles from "../styles.css?raw";
import windowCss from "../styles/window.css?raw";
import { GLASS_TINT_ALPHA, MATERIAL_ALPHA } from "../theme/palette";

import type { WindowAppearance } from "./ipc";
import {
  type AppearanceBackend,
  applyWindowAttributes,
  createWindowReadiness,
  decideMaterial,
  defaultTitleBar,
  installWindowAppearance,
  NO_MEDIA_PREFERENCES,
  type TitleBarMouseEvent,
  titleBarDoubleClickHandlers,
} from "./windowAppearance";

const MAC_VIBRANT: WindowAppearance = {
  platform: "macos",
  titleBar: "overlay",
  material: "vibrant",
  reduceTransparency: false,
  increaseContrast: false,
  fullscreen: false,
};

const MAC_REDUCED: WindowAppearance = {
  ...MAC_VIBRANT,
  material: "opaque",
  reduceTransparency: true,
};

/** A backend that answers `initial` (when told, with `held`), and changes when told. */
function fakeBackend(initial: WindowAppearance, held = false) {
  let handler: ((appearance: WindowAppearance) => void) | null = null;
  let answer: (() => void) | null = null;
  const unlisten = vi.fn();
  const setPageOpaque = vi.fn(() => Promise.resolve());
  const backend: AppearanceBackend = {
    get: () =>
      held
        ? new Promise((resolve) => {
            answer = () => {
              resolve(initial);
            };
          })
        : Promise.resolve(initial),
    onChanged: (next) => {
      handler = next;
      return Promise.resolve(unlisten);
    },
    setPageOpaque,
  };
  return {
    backend,
    unlisten,
    setPageOpaque,
    answer: () => {
      answer?.();
    },
    change: (appearance: WindowAppearance) => {
      handler?.(appearance);
    },
  };
}

/** Media queries that match what `matching` names, and change when told. */
function fakeMedia(matching = new Set<string>()) {
  const lists = new Map<string, { list: MediaQueryList; listeners: Set<() => void> }>();
  const matchMedia = (query: string): MediaQueryList => {
    const existing = lists.get(query);
    if (existing) return existing.list;
    const listeners = new Set<() => void>();
    const list = {
      get matches() {
        return matching.has(query);
      },
      media: query,
      addEventListener: (_: string, listener: () => void) => {
        listeners.add(listener);
      },
      removeEventListener: (_: string, listener: () => void) => {
        listeners.delete(listener);
      },
    } as unknown as MediaQueryList;
    lists.set(query, { list, listeners });
    return list;
  };
  return {
    matchMedia,
    set: (query: string, on: boolean) => {
      if (on) matching.add(query);
      else matching.delete(query);
      for (const listener of lists.get(query)?.listeners ?? []) listener();
    },
  };
}

function mouse(overrides: Partial<TitleBarMouseEvent> = {}): TitleBarMouseEvent {
  return {
    button: 0,
    detail: 2,
    clientX: 10,
    clientY: 10,
    target: null,
    currentTarget: null,
    stopPropagation: vi.fn(),
    ...overrides,
  };
}

describe("the material of the window", () => {
  it("is vibrant only when the Rust side says so and nothing asks for opaque", () => {
    expect(decideMaterial(MAC_VIBRANT, NO_MEDIA_PREFERENCES)).toBe("vibrant");
    expect(decideMaterial(MAC_REDUCED, NO_MEDIA_PREFERENCES)).toBe("opaque");
    // Until the Rust side answers.
    expect(decideMaterial(null, NO_MEDIA_PREFERENCES)).toBe("opaque");
  });

  it("is opaque when the webview reports a setting against translucency", () => {
    for (const key of ["reducedTransparency", "moreContrast", "forcedColors"] as const) {
      expect(decideMaterial(MAC_VIBRANT, { ...NO_MEDIA_PREFERENCES, [key]: true })).toBe("opaque");
    }
  });

  it("has the title bar over the page on macOS only, before the Rust side answers", () => {
    expect(defaultTitleBar("macos")).toBe("overlay");
    expect(defaultTitleBar("windows")).toBe("native");
    expect(defaultTitleBar("linux")).toBe("native");
  });
});

describe("the attributes of the root element", () => {
  it("are written as the stylesheet reads them", () => {
    const root = document.createElement("html");
    applyWindowAttributes(root, {
      platform: "windows",
      titleBar: "native",
      material: "vibrant",
      fullscreen: false,
    });
    expect(root.dataset).toMatchObject({
      platform: "windows",
      titlebar: "native",
      material: "vibrant",
      fullscreen: "false",
    });
  });

  it("follow the Rust side and the media queries", async () => {
    const root = document.createElement("html");
    const { backend, change, unlisten, setPageOpaque } = fakeBackend(MAC_VIBRANT);
    const media = fakeMedia();
    const ready = { mark: vi.fn() };
    const stop = installWindowAppearance({
      root,
      platform: "macos",
      backend,
      matchMedia: media.matchMedia,
      ready,
    });

    // Opaque until the Rust side answers, the title bar already over the page.
    expect(root.dataset).toMatchObject({
      platform: "macos",
      titlebar: "overlay",
      material: "opaque",
    });
    await vi.waitFor(() => {
      expect(root.dataset.material).toBe("vibrant");
    });
    expect(ready.mark).toHaveBeenCalledWith("appearance");
    expect(setPageOpaque.mock.calls).toEqual([[false]]);

    change({ ...MAC_VIBRANT, fullscreen: true });
    expect(root.dataset.fullscreen).toBe("true");
    change(MAC_REDUCED);
    expect(root.dataset.material).toBe("opaque");
    change(MAC_VIBRANT);
    expect(root.dataset.material).toBe("vibrant");

    // The Rust side is told, so that it turns the native material off too.
    media.set("(prefers-contrast: more)", true);
    expect(root.dataset.material).toBe("opaque");
    expect(setPageOpaque).toHaveBeenLastCalledWith(true);
    media.set("(forced-colors: active)", true);
    expect(setPageOpaque).toHaveBeenCalledTimes(2);
    media.set("(forced-colors: active)", false);
    media.set("(prefers-contrast: more)", false);
    expect(root.dataset.material).toBe("vibrant");
    expect(setPageOpaque).toHaveBeenLastCalledWith(false);

    stop();
    await vi.waitFor(() => {
      expect(unlisten).toHaveBeenCalled();
    });
    change({ ...MAC_VIBRANT, fullscreen: true });
    expect(root.dataset.fullscreen).toBe("false");
  });

  it("keep a change that arrives before the first answer", async () => {
    const root = document.createElement("html");
    const { backend, change, answer } = fakeBackend(MAC_VIBRANT, true);
    const ready = { mark: vi.fn() };
    const stop = installWindowAppearance({
      root,
      platform: "macos",
      backend,
      matchMedia: null,
      ready,
    });
    await Promise.resolve();
    change(MAC_REDUCED);
    answer();
    await vi.waitFor(() => {
      expect(ready.mark).toHaveBeenCalledWith("appearance");
    });
    // The older answer does not undo the change.
    expect(root.dataset.material).toBe("opaque");
    stop();
  });

  it("stay opaque when the Rust side cannot be reached", async () => {
    const root = document.createElement("html");
    const ready = { mark: vi.fn() };
    const stop = installWindowAppearance({
      root,
      platform: "linux",
      backend: {
        get: () => Promise.reject(new Error("no IPC")),
        onChanged: () => Promise.reject(new Error("no IPC")),
        setPageOpaque: () => Promise.reject(new Error("no IPC")),
      },
      matchMedia: null,
      ready,
    });
    // The window is shown anyway.
    await vi.waitFor(() => {
      expect(ready.mark).toHaveBeenCalledWith("appearance");
    });
    expect(root.dataset).toMatchObject({
      platform: "linux",
      titlebar: "native",
      material: "opaque",
    });
    stop();
  });
});

describe("showing the window", () => {
  it("waits for the appearance and the theme, then for the next task", () => {
    const onReady = vi.fn();
    const tasks: (() => void)[] = [];
    const readiness = createWindowReadiness(onReady, (callback) => {
      tasks.push(callback);
    });
    readiness.mark("theme");
    readiness.mark("theme");
    expect(tasks).toHaveLength(0);
    readiness.mark("appearance");
    expect(onReady).not.toHaveBeenCalled();
    tasks.shift()?.();
    expect(onReady).toHaveBeenCalledTimes(1);
    // Once only.
    readiness.mark("appearance");
    expect(tasks).toHaveLength(0);
  });

  it("does not wait for an animation frame, which a hidden window never gets", () => {
    vi.useFakeTimers();
    const frame = vi.spyOn(globalThis, "requestAnimationFrame").mockImplementation(() => 0);
    try {
      const onReady = vi.fn();
      const readiness = createWindowReadiness(onReady);
      readiness.mark("appearance");
      readiness.mark("theme");
      vi.advanceTimersByTime(0);
      expect(onReady).toHaveBeenCalledTimes(1);
      expect(frame).not.toHaveBeenCalled();
    } finally {
      frame.mockRestore();
      vi.useRealTimers();
    }
  });
});

describe("a double click on a title bar region", () => {
  it("only counts where Tauri would drag the window", () => {
    const run = vi.fn();
    const handlers = titleBarDoubleClickHandlers(run);
    // A bare region drags on itself only, not on its children.
    const region = document.createElement("header");
    region.setAttribute("data-tauri-drag-region", "");
    const label = document.createElement("span");
    region.append(label);
    handlers.onMouseDown(mouse({ target: label, currentTarget: region }));
    handlers.onMouseUp(mouse({ target: label, currentTarget: region }));
    expect(run).not.toHaveBeenCalled();
    label.setAttribute("data-tauri-drag-region", "");
    handlers.onMouseDown(mouse({ target: label, currentTarget: region }));
    handlers.onMouseUp(mouse({ target: label, currentTarget: region }));
    expect(run).toHaveBeenCalledTimes(1);
  });

  it("does what the system settings say, instead of Tauri's zoom", () => {
    const run = vi.fn();
    const handlers = titleBarDoubleClickHandlers(run);
    const region = document.createElement("div");
    region.setAttribute("data-tauri-drag-region", "");
    handlers.onMouseDown(mouse({ target: region, currentTarget: region }));
    const up = mouse({ target: region, currentTarget: region });
    handlers.onMouseUp(up);
    expect(run).toHaveBeenCalledTimes(1);
    expect(up.stopPropagation).toHaveBeenCalled();
  });

  it("is left alone on a control, after a move, or on a single click", () => {
    const run = vi.fn();
    const handlers = titleBarDoubleClickHandlers(run);
    const region = document.createElement("header");
    region.setAttribute("data-tauri-drag-region", "deep");
    const button = document.createElement("button");
    const icon = document.createElement("span");
    button.append(icon);
    region.append(button);

    handlers.onMouseDown(mouse({ target: icon, currentTarget: region }));
    const onButton = mouse({ target: icon, currentTarget: region });
    handlers.onMouseUp(onButton);
    expect(onButton.stopPropagation).not.toHaveBeenCalled();

    handlers.onMouseDown(mouse({ target: region, currentTarget: region }));
    handlers.onMouseUp(mouse({ target: region, currentTarget: region, clientX: 30 }));

    handlers.onMouseDown(mouse({ detail: 1, target: region, currentTarget: region }));
    handlers.onMouseUp(mouse({ detail: 1, target: region, currentTarget: region }));

    expect(run).not.toHaveBeenCalled();
  });
});

describe("the stylesheet of the window", () => {
  it("shows the material through the one material model of the palette", () => {
    // Not an override of the sidebar's background: the hook of styles.css.
    expect(windowCss).toMatch(
      /:root\[data-material="vibrant"\] \{\s*--surface-sidebar: var\(--material-sidebar\);/,
    );
    expect(windowCss).not.toMatch(/\.sidebar[^{]*\{[^}]*background-color: transparent/);
    // The alpha of the material in styles.css is MATERIAL_ALPHA.
    expect(styles).toMatch(new RegExp(`--material-alpha: ${String(MATERIAL_ALPHA.dark)};`));
    expect(styles).toMatch(
      new RegExp(
        `:root\\[data-appearance="light"\\] \\{\\s*--material-alpha: ${String(MATERIAL_ALPHA.light)};`,
      ),
    );
  });

  it("greys the selection of an inactive window with a token of its own", () => {
    expect(windowCss).toContain("--color-selected: var(--color-selected-inactive);");
    // One token, defined once, in styles.css; one attribute, set by App.
    expect(windowCss).not.toContain("--color-selected-inactive:");
    expect(styles).toContain("--color-selected-inactive:");
    expect(windowCss).toContain('[data-window-focused="false"]');
    expect(windowCss).not.toContain("data-window-active");
  });

  it("floats the sidebar on macOS, inset with rounded corners, as the glass behind it", () => {
    expect(windowCss).toContain("--sidebar-inset: 8px;");
    expect(windowCss).toContain("--sidebar-radius: 12px;");
    expect(windowCss).toMatch(
      /:root\[data-titlebar="overlay"\] \.sidebar \{[^}]*border-radius: var\(--sidebar-radius\)/,
    );
  });

  it("lets the native material of macOS carry the look, with a light tint", () => {
    expect(windowCss).toContain(`--glass-tint-alpha: ${String(GLASS_TINT_ALPHA)};`);
    expect(GLASS_TINT_ALPHA).toBeLessThanOrEqual(0.15);
  });

  it("never blurs what is behind the terminals", () => {
    expect(windowCss).not.toContain("backdrop-filter:");
  });
});

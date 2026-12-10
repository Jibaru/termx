import { describe, expect, it, vi } from "vitest";

import type { WindowAppearance } from "./ipc";
import { manualFocusSource } from "./windowFocus";
import {
  type AppearanceBackend,
  applyWindowAttributes,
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
};

const MAC_REDUCED: WindowAppearance = {
  ...MAC_VIBRANT,
  material: "opaque",
  reduceTransparency: true,
};

/** A backend that answers `initial`, and changes when told. */
function fakeBackend(initial: WindowAppearance) {
  let handler: ((appearance: WindowAppearance) => void) | null = null;
  const unlisten = vi.fn();
  const backend: AppearanceBackend = {
    get: () => Promise.resolve(initial),
    onChanged(next) {
      handler = next;
      return Promise.resolve(unlisten);
    },
  };
  return {
    backend,
    unlisten,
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
      active: false,
    });
    expect(root.dataset).toMatchObject({
      platform: "windows",
      titlebar: "native",
      material: "vibrant",
      windowActive: "false",
    });
  });

  it("follow the Rust side, the media queries and the focus of the window", async () => {
    const root = document.createElement("html");
    const { backend, change, unlisten } = fakeBackend(MAC_VIBRANT);
    const focus = manualFocusSource(true);
    const media = fakeMedia();
    const stop = installWindowAppearance({
      root,
      platform: "macos",
      backend,
      focus,
      matchMedia: media.matchMedia,
    });

    // Opaque until the Rust side answers, the title bar already over the page.
    expect(root.dataset).toMatchObject({
      platform: "macos",
      titlebar: "overlay",
      material: "opaque",
      windowActive: "true",
    });
    await vi.waitFor(() => {
      expect(root.dataset.material).toBe("vibrant");
    });

    change(MAC_REDUCED);
    expect(root.dataset.material).toBe("opaque");
    change(MAC_VIBRANT);
    expect(root.dataset.material).toBe("vibrant");

    media.set("(prefers-contrast: more)", true);
    expect(root.dataset.material).toBe("opaque");
    media.set("(prefers-contrast: more)", false);
    expect(root.dataset.material).toBe("vibrant");

    focus.set(false);
    expect(root.dataset.windowActive).toBe("false");
    focus.set(true);
    expect(root.dataset.windowActive).toBe("true");

    stop();
    await vi.waitFor(() => {
      expect(unlisten).toHaveBeenCalled();
    });
    focus.set(false);
    expect(root.dataset.windowActive).toBe("true");
  });

  it("stay opaque when the Rust side cannot be reached", async () => {
    const root = document.createElement("html");
    const stop = installWindowAppearance({
      root,
      platform: "linux",
      backend: {
        get: () => Promise.reject(new Error("no IPC")),
        onChanged: () => Promise.reject(new Error("no IPC")),
      },
      focus: manualFocusSource(true),
      matchMedia: null,
    });
    await Promise.resolve();
    expect(root.dataset).toMatchObject({
      platform: "linux",
      titlebar: "native",
      material: "opaque",
    });
    stop();
  });
});

describe("a double click on a title bar region", () => {
  it("does what the system settings say, instead of Tauri's zoom", () => {
    const run = vi.fn();
    const handlers = titleBarDoubleClickHandlers(run);
    const region = document.createElement("div");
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

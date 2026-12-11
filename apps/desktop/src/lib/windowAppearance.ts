import { getCurrentWindow } from "@tauri-apps/api/window";

import {
  getWindowAppearance,
  onWindowAppearanceChanged,
  setWindowPageOpaque,
  type ThemeAppearance,
  titleBarDoubleClick,
  type WindowAppearance,
  type WindowMaterial,
  type WindowTitleBar,
  windowReady,
} from "./ipc";
import { detectPlatform, type Platform } from "./platform";

/**
 * How the window looks to the system, as attributes of the root element that
 * the stylesheet follows (`styles/window.css`):
 *
 * - `data-platform`: `macos`, `windows` or `linux`.
 * - `data-titlebar`: `overlay` when the page goes under the title bar
 *   (macOS), `native` otherwise.
 * - `data-material`: `vibrant` when the sidebar lets the material of the
 *   system show through, `opaque` otherwise. The terminals are opaque either
 *   way.
 * - `data-fullscreen`: `true` in the native full screen of macOS, where the
 *   traffic lights and the toolbar need no room.
 *
 * See docs/window-appearance.md.
 */
export interface WindowAttributes {
  platform: Platform;
  titleBar: WindowTitleBar;
  material: WindowMaterial;
  fullscreen: boolean;
}

/** The settings of the system the webview itself reports, as media queries. */
export interface MediaPreferences {
  /** `prefers-reduced-transparency: reduce`. */
  reducedTransparency: boolean;
  /** `prefers-contrast: more`. */
  moreContrast: boolean;
  /** `forced-colors: active`: High Contrast on Windows. */
  forcedColors: boolean;
}

export const NO_MEDIA_PREFERENCES: MediaPreferences = {
  reducedTransparency: false,
  moreContrast: false,
  forcedColors: false,
};

const MEDIA_QUERIES: Record<keyof MediaPreferences, string> = {
  reducedTransparency: "(prefers-reduced-transparency: reduce)",
  moreContrast: "(prefers-contrast: more)",
  forcedColors: "(forced-colors: active)",
};

/**
 * What the sidebar is painted with: vibrant only when the Rust side says the
 * material is there and on, and no setting the webview reports asks for
 * opaque colours. Opaque until the Rust side answers.
 */
export function decideMaterial(
  appearance: Pick<WindowAppearance, "material"> | null,
  media: MediaPreferences,
): WindowMaterial {
  if (appearance?.material !== "vibrant") return "opaque";
  if (pageAsksForOpaque(media)) return "opaque";
  return "vibrant";
}

/**
 * The title bar before the Rust side answers: only the window of macOS is
 * created with its title bar over the page.
 */
export function defaultTitleBar(platform: Platform): WindowTitleBar {
  return platform === "macos" ? "overlay" : "native";
}

/** Writes `attributes` on `root`. */
export function applyWindowAttributes(root: HTMLElement, attributes: WindowAttributes): void {
  root.dataset.platform = attributes.platform;
  root.dataset.titlebar = attributes.titleBar;
  root.dataset.material = attributes.material;
  root.dataset.fullscreen = String(attributes.fullscreen);
}

/** Whether a setting the webview reports asks for opaque colours. */
export function pageAsksForOpaque(media: MediaPreferences): boolean {
  return media.reducedTransparency || media.moreContrast || media.forcedColors;
}

/** Where the appearance comes from. Tests pass their own. */
export interface AppearanceBackend {
  get: () => Promise<WindowAppearance>;
  onChanged: (handler: (appearance: WindowAppearance) => void) => Promise<() => void>;
  /** Tells the Rust side whether the page asks for opaque colours. */
  setPageOpaque: (opaque: boolean) => Promise<void>;
}

const tauriBackend: AppearanceBackend = {
  get: getWindowAppearance,
  onChanged: onWindowAppearanceChanged,
  setPageOpaque: setWindowPageOpaque,
};

export interface InstallOptions {
  root?: HTMLElement;
  platform?: Platform;
  backend?: AppearanceBackend;
  matchMedia?: ((query: string) => MediaQueryList) | null;
  /** Told once the first appearance is applied (or cannot be had). */
  ready?: WindowReadiness;
}

/**
 * Keeps the attributes of the root element current: from the Rust side, the
 * media queries of the webview. (Whether the window has the focus is
 * `data-window-focused` on `.app-shell`, set by App.) Returns how to
 * stop.
 */
export function installWindowAppearance(options: InstallOptions = {}): () => void {
  const root = options.root ?? document.documentElement;
  const platform = options.platform ?? detectPlatform();
  const backend = options.backend ?? tauriBackend;
  const matchMedia = options.matchMedia === undefined ? defaultMatchMedia() : options.matchMedia;
  const ready = options.ready ?? windowReadiness;

  let appearance: WindowAppearance | null = null;
  // A change sent while `get()` was on its way is newer than its answer.
  let changed = false;
  let pageOpaque: boolean | null = null;
  let stopped = false;
  const queries = Object.entries(MEDIA_QUERIES).map(([key, query]) => ({
    key: key as keyof MediaPreferences,
    list: safeMatch(matchMedia, query),
  }));

  function media(): MediaPreferences {
    const preferences = { ...NO_MEDIA_PREFERENCES };
    for (const { key, list } of queries) preferences[key] = list?.matches ?? false;
    return preferences;
  }

  function update(): void {
    if (stopped) return;
    const preferences = media();
    applyWindowAttributes(root, {
      platform,
      titleBar: appearance?.titleBar ?? defaultTitleBar(platform),
      material: decideMaterial(appearance, preferences),
      fullscreen: appearance?.fullscreen ?? false,
    });
    const opaque = pageAsksForOpaque(preferences);
    if (opaque !== pageOpaque) {
      pageOpaque = opaque;
      backend.setPageOpaque(opaque).catch(ignoreFailure);
    }
  }

  function receive(next: WindowAppearance): void {
    appearance = next;
    update();
  }

  update();
  for (const { list } of queries) list?.addEventListener("change", update);
  backend.get().then(
    (initial) => {
      if (!changed) receive(initial);
      ready.mark("appearance");
    },
    () => {
      ready.mark("appearance");
    },
  );
  // Not listening is logged where it failed: the window keeps what it has.
  const stopListening = backend
    .onChanged((next) => {
      changed = true;
      receive(next);
    })
    .catch(() => noUnlisten);

  return () => {
    stopped = true;
    for (const { list } of queries) list?.removeEventListener("change", update);
    void stopListening.then((unlisten) => {
      unlisten();
    });
  };
}

/** What the page waits for before the window, created hidden, is shown. */
export type ReadyPart = "appearance" | "theme";

/** Says when the page has what it needs to be seen. */
export interface WindowReadiness {
  mark: (part: ReadyPart) => void;
}

/**
 * Calls `onReady` once, after every part was marked: both are marked once
 * their change is in the DOM (the appearance on the root element, the theme
 * from an effect after React's commit), so the next task is enough. Not an
 * animation frame: WebKit runs none in a window that was never shown, which
 * is the case here. Showing the window lays out and paints the page as it is
 * then. The Rust side shows the window anyway after 500 ms.
 */
export function createWindowReadiness(
  onReady: () => void,
  afterRender: (callback: () => void) => void = nextTask,
): WindowReadiness {
  const missing = new Set<ReadyPart>(["appearance", "theme"]);
  let done = false;
  return {
    mark(part) {
      missing.delete(part);
      if (done || missing.size > 0) return;
      done = true;
      afterRender(onReady);
    },
  };
}

/** Tells the Rust side, once, that the window can be shown. */
export const windowReadiness = createWindowReadiness(() => {
  windowReady().catch(ignoreFailure);
});

function nextTask(callback: () => void): void {
  setTimeout(callback, 0);
}

/**
 * Gives the window the appearance of the theme, so that the material of the
 * system behind the sidebar is dark under a dark theme and light under a
 * light one: `null` follows the system, for `theme = "system"`.
 */
export function syncWindowTheme(appearance: ThemeAppearance | null): void {
  try {
    getCurrentWindow().setTheme(appearance).catch(ignoreFailure);
  } catch {
    // Not in Tauri (tests, a plain browser): nothing to follow.
  }
}

/**
 * The answer to a double click on a title bar region of the page (macOS):
 * what the system settings say (zoom, minimise or nothing), instead of the
 * zoom Tauri's drag region always does. Like Tauri, only a double click that
 * did not move, outside any control, counts. Spread the handlers on the
 * element that has `data-tauri-drag-region`.
 */
export function titleBarDoubleClickHandlers(run: () => void = runDoubleClick): {
  onMouseDown: (event: TitleBarMouseEvent) => void;
  onMouseUp: (event: TitleBarMouseEvent) => void;
} {
  let down: { x: number; y: number } | null = null;
  return {
    onMouseDown(event) {
      down =
        event.button === 0 && event.detail === 2 ? { x: event.clientX, y: event.clientY } : null;
    },
    onMouseUp(event) {
      const start = down;
      down = null;
      if (event.button !== 0 || event.detail !== 2 || !start) return;
      if (start.x !== event.clientX || start.y !== event.clientY) return;
      if (!isDragTarget(event.target) || isOnControl(event.target, event.currentTarget)) return;
      // Tauri's own handler, on the document, would zoom whatever the
      // system settings say.
      event.stopPropagation();
      run();
    },
  };
}

/** What `titleBarDoubleClickHandlers` reads of a mouse event. */
export interface TitleBarMouseEvent {
  button: number;
  detail: number;
  clientX: number;
  clientY: number;
  target: EventTarget | null;
  currentTarget: EventTarget | null;
  stopPropagation: () => void;
}

const CONTROLS =
  'a, button, input, select, textarea, label, summary, [contenteditable]:not([contenteditable="false"]), [tabindex]:not([tabindex="-1"]), [role="button"], [role="link"], [role="menuitem"], [role="tab"], [role="checkbox"], [role="radio"], [role="switch"], [role="option"], [data-tauri-drag-region="false"]';

/**
 * Whether a click on `target` drags the window, as Tauri's drag script reads
 * `data-tauri-drag-region`: the element itself has it (not `false`), or one
 * of its ancestors has it as `deep`.
 */
function isDragTarget(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) return false;
  const own = target.getAttribute("data-tauri-drag-region");
  if (own !== null) return own !== "false";
  return target.closest('[data-tauri-drag-region="deep"]') !== null;
}

/** Whether `target` is in a control inside `region`: a click there is the control's. */
function isOnControl(target: EventTarget | null, region: EventTarget | null): boolean {
  if (!(target instanceof Element)) return false;
  const control = target.closest(CONTROLS);
  if (!control) return false;
  return !(region instanceof Element) || region.contains(control);
}

function runDoubleClick(): void {
  titleBarDoubleClick().catch(ignoreFailure);
}

function defaultMatchMedia(): ((query: string) => MediaQueryList) | null {
  return typeof window.matchMedia === "function" ? window.matchMedia.bind(window) : null;
}

function safeMatch(
  matchMedia: ((query: string) => MediaQueryList) | null,
  query: string,
): MediaQueryList | null {
  try {
    return matchMedia?.(query) ?? null;
  } catch {
    return null;
  }
}

/** What stops listening when listening never started. */
function noUnlisten(): void {
  // Nothing to stop.
}

function ignoreFailure(): void {
  // Logged where it failed (`call` in ipc.ts); the window stays as it is.
}

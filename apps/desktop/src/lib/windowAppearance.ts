import { getCurrentWindow } from "@tauri-apps/api/window";

import {
  getWindowAppearance,
  onWindowAppearanceChanged,
  type ThemeAppearance,
  titleBarDoubleClick,
  type WindowAppearance,
  type WindowMaterial,
  type WindowTitleBar,
} from "./ipc";
import { detectPlatform, type Platform } from "./platform";
import { type FocusSource, windowFocusSource } from "./windowFocus";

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
 * - `data-window-active`: `false` while another window has the focus.
 *
 * See docs/window-appearance.md.
 */
export interface WindowAttributes {
  platform: Platform;
  titleBar: WindowTitleBar;
  material: WindowMaterial;
  active: boolean;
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
  if (media.reducedTransparency || media.moreContrast || media.forcedColors) return "opaque";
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
  root.dataset.windowActive = String(attributes.active);
}

/** Where the appearance comes from. Tests pass their own. */
export interface AppearanceBackend {
  get(): Promise<WindowAppearance>;
  onChanged(handler: (appearance: WindowAppearance) => void): Promise<() => void>;
}

const tauriBackend: AppearanceBackend = {
  get: getWindowAppearance,
  onChanged: onWindowAppearanceChanged,
};

export interface InstallOptions {
  root?: HTMLElement;
  platform?: Platform;
  backend?: AppearanceBackend;
  focus?: FocusSource;
  matchMedia?: ((query: string) => MediaQueryList) | null;
}

/**
 * Keeps the attributes of the root element current: from the Rust side, the
 * media queries of the webview and the focus of the window. Returns how to
 * stop.
 */
export function installWindowAppearance(options: InstallOptions = {}): () => void {
  const root = options.root ?? document.documentElement;
  const platform = options.platform ?? detectPlatform();
  const backend = options.backend ?? tauriBackend;
  const focus = options.focus ?? windowFocusSource();
  const matchMedia = options.matchMedia === undefined ? defaultMatchMedia() : options.matchMedia;

  let appearance: WindowAppearance | null = null;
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
    applyWindowAttributes(root, {
      platform,
      titleBar: appearance?.titleBar ?? defaultTitleBar(platform),
      material: decideMaterial(appearance, media()),
      active: focus.focused(),
    });
  }

  function receive(next: WindowAppearance): void {
    appearance = next;
    update();
  }

  update();
  const stopFocus = focus.subscribe(update);
  for (const { list } of queries) list?.addEventListener("change", update);
  backend.get().then(receive, ignoreFailure);
  const stopListening = backend.onChanged(receive);

  return () => {
    stopped = true;
    stopFocus();
    for (const { list } of queries) list?.removeEventListener("change", update);
    stopListening.then((unlisten) => {
      unlisten();
    }, ignoreFailure);
  };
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
      if (isOnControl(event.target, event.currentTarget)) return;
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

function ignoreFailure(): void {
  // Logged where it failed (`call` in ipc.ts); the window stays as it is.
}

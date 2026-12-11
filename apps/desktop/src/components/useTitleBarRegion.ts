import { useMemo } from "react";

import { titleBarDoubleClickHandlers, type TitleBarMouseEvent } from "../lib/windowAppearance";
import { useWorkbenchContext } from "../workspace/context";

/** What answers a double click on a title bar region of the page. */
export interface TitleBarDoubleClickProps {
  onMouseDown?: (event: TitleBarMouseEvent) => void;
  onMouseUp?: (event: TitleBarMouseEvent) => void;
}

/** The props that make an element a title bar region of the page. */
export interface TitleBarRegionProps extends TitleBarDoubleClickProps {
  "data-tauri-drag-region": "deep";
}

/**
 * On macOS, where the title bar is laid over the page, the handlers that
 * answer a double click on the drag regions inside an element as the system
 * settings say (zoom, minimise or nothing) instead of Tauri's zoom. Nothing
 * on Windows and Linux, where Tauri's own answer is the system's.
 */
export function useTitleBarDoubleClick(): TitleBarDoubleClickProps {
  const { platform } = useWorkbenchContext();
  return useMemo(() => (platform === "macos" ? titleBarDoubleClickHandlers() : {}), [platform]);
}

/**
 * The props that let an element drag the window: anywhere in it but on its
 * controls, which keep their clicks. On macOS a double click there does what
 * the system settings say.
 */
export function useTitleBarRegion(): TitleBarRegionProps {
  const doubleClick = useTitleBarDoubleClick();
  return useMemo(() => ({ "data-tauri-drag-region": "deep", ...doubleClick }), [doubleClick]);
}

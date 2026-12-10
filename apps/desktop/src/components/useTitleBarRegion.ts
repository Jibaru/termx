import { useMemo } from "react";

import { titleBarDoubleClickHandlers, type TitleBarMouseEvent } from "../lib/windowAppearance";
import { useWorkbenchContext } from "../workspace/context";

/** The props that make an element a title bar region of the page. */
export interface TitleBarRegionProps {
  "data-tauri-drag-region"?: "deep";
  onMouseDown?: (event: TitleBarMouseEvent) => void;
  onMouseUp?: (event: TitleBarMouseEvent) => void;
}

/**
 * On macOS, where the title bar is laid over the page, the props that let
 * an element drag the window, and answer a double click as the system
 * settings say. Its controls keep their clicks. Nothing on Windows and
 * Linux, which keep the title bar of the system.
 */
export function useTitleBarRegion(): TitleBarRegionProps {
  const { platform } = useWorkbenchContext();
  return useMemo(
    () =>
      platform === "macos"
        ? { "data-tauri-drag-region": "deep", ...titleBarDoubleClickHandlers() }
        : {},
    [platform],
  );
}

import { useEffect, useState } from "react";

import type { ConfigView } from "../lib/ipc";
import { syncWindowTheme, windowReadiness } from "../lib/windowAppearance";
import { applyPalette } from "../theme/palette";
import type { Workbench } from "../workspace/workbench";
import { activeTheme, paletteOf, terminalConfigOf } from "./apply";

const DARK_QUERY = "(prefers-color-scheme: dark)";

function darkQuery(): MediaQueryList | null {
  try {
    return typeof window.matchMedia === "function" ? window.matchMedia(DARK_QUERY) : null;
  } catch {
    return null;
  }
}

/** Whether the system is in dark mode, kept current. Dark when unknown. */
export function useSystemDark(): boolean {
  const [dark, setDark] = useState(() => darkQuery()?.matches ?? true);
  useEffect(() => {
    const query = darkQuery();
    if (!query) return;
    const onChange = () => {
      setDark(query.matches);
    };
    onChange();
    query.addEventListener("change", onChange);
    return () => {
      query.removeEventListener("change", onChange);
    };
  }, []);
  return dark;
}

/**
 * Paints the window and its terminals with the configuration, and again
 * after every change of it or of the appearance of the system. Terminals
 * take the change as they run (`TerminalController.setConfig`).
 */
export function useAppliedConfig(workbench: Workbench, view: ConfigView | null): void {
  const dark = useSystemDark();
  useEffect(() => {
    if (!view) return;
    const theme = activeTheme(view.effective.themes, dark);
    const root = document.documentElement;
    applyPalette(paletteOf(theme), root);
    root.dataset.appearance = theme.appearance;
    root.style.colorScheme = theme.appearance;
    // The window too, for the material of the system behind the sidebar
    // and the title bar; with `theme = "system"` it follows the system.
    syncWindowTheme(view.effective.themes.followSystem ? null : theme.appearance);
    // The window was created hidden: it can be shown once painted.
    windowReadiness.mark("theme");
    workbench.terminals.setConfig(terminalConfigOf(view.effective.config, theme));
  }, [view, dark, workbench]);
}

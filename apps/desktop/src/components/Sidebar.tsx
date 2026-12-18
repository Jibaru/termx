import { useEffect } from "react";

import {
  useShortcut,
  useWorkbench,
  useWorkbenchContext,
  useWorkspaceState,
  withShortcut,
} from "../workspace/context";
import { ActivityFilterChip } from "./ActivityFilterChip";
import { PlusCircleIcon, SidebarIcon } from "../icons/glyphs";
import { SessionTree } from "./SessionTree";
import { SidebarFooter } from "./SidebarFooter";
import { useTitleBarRegion } from "./useTitleBarRegion";
import { useGlassFrame } from "./useGlassFrame";
import { holdKey } from "./useModifierHold";

interface SidebarProps {
  onHide: () => void;
}

/**
 * Left region, a source list: the sessions, grouped by project, and "New
 * Session" at the bottom, as in Notes. The footer under it names the
 * application, says where the Claude Code integration stands, and holds
 * the notifications and the diagnostics actions.
 *
 * What needs the user is in the attention island of the toolbar; the rows
 * of the sessions that wait grow a second line that says why.
 */
export function Sidebar({ onHide }: SidebarProps) {
  const workbench = useWorkbench();
  const state = useWorkspaceState();
  const newShortcut = useShortcut("newSession");
  const hideShortcut = useShortcut("toggleSidebar");
  const titleBar = useTitleBarRegion();
  const glassRef = useGlassFrame();
  const { platform } = useWorkbenchContext();
  const order = workbench.sidebarOrder;

  // Sorted by recent use, rows only move once the user is done here: not
  // under the pointer, nor while Cmd (Ctrl elsewhere) is held for the hints
  // and the shortcuts that count the rows.
  useEffect(() => {
    const modifier = holdKey(platform);
    const onDown = (event: KeyboardEvent) => {
      if (event.key === modifier) order.hold("modifier");
    };
    const onUp = (event: KeyboardEvent) => {
      if (event.key === modifier) order.release("modifier");
    };
    // The window lost the focus: whatever the pointer and the keys were
    // doing, the user is elsewhere. (A pointer still over the sidebar holds
    // it again as soon as it moves.)
    const onBlur = () => {
      order.release("modifier");
      order.release("pointer");
    };
    window.addEventListener("keydown", onDown, true);
    window.addEventListener("keyup", onUp, true);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("keydown", onDown, true);
      window.removeEventListener("keyup", onUp, true);
      window.removeEventListener("blur", onBlur);
      order.release("modifier");
      order.release("pointer");
    };
  }, [order, platform]);

  return (
    <aside
      ref={glassRef}
      className="sidebar"
      aria-label="Sessions"
      data-testid="sidebar"
      onPointerEnter={() => {
        order.hold("pointer");
      }}
      onPointerMove={() => {
        order.hold("pointer");
      }}
      onPointerLeave={() => {
        order.release("pointer");
      }}
    >
      <header className="sidebar-header" {...titleBar}>
        <h2 className="sidebar-title visually-hidden">Sessions</h2>
        <button
          type="button"
          className="toolbar-button sidebar-toggle"
          aria-label={withShortcut("Hide the sidebar", hideShortcut)}
          title={withShortcut("Hide the sidebar", hideShortcut)}
          onClick={onHide}
        >
          <SidebarIcon />
        </button>
      </header>
      {state.status === "ready" && <ActivityFilterChip workspace={state.workspace} />}
      <div className="sidebar-sessions">
        {state.status === "ready" && state.workspace.sessions.length > 0 && (
          <SessionTree workspace={state.workspace} />
        )}
        {state.status === "ready" && state.workspace.sessions.length === 0 && (
          <p className="sidebar-empty">No sessions yet.</p>
        )}
        {state.status === "failed" && (
          <p className="sidebar-empty" role="alert">
            The sessions could not be loaded: {state.message}
          </p>
        )}
      </div>
      <button
        type="button"
        className="sidebar-new-session"
        data-testid="new-session-button"
        aria-label={withShortcut("New Session", newShortcut)}
        title={withShortcut("New Session", newShortcut)}
        onClick={workbench.openNewSessionDialog}
      >
        <PlusCircleIcon />
        <span>New Session</span>
      </button>
      <SidebarFooter />
    </aside>
  );
}

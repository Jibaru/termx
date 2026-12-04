import { useEffect } from "react";

import { CloseIcon } from "../icons/glyphs";
import { useShortcut, useUi, useWorkbench, withShortcut } from "../workspace/context";

/** How long the toast stays. The session can be reopened for a minute. */
export const UNDO_TOAST_MS = 10_000;

/**
 * "Session closed — Undo", at the bottom of the main area for a few
 * seconds after the user closed a session. It takes no focus and blocks
 * nothing: the keys still go to the terminal, and the shortcut of
 * `reopenClosedSession` does the same for a minute.
 */
export function UndoToast() {
  const workbench = useWorkbench();
  const { closed } = useUi();
  const shortcut = useShortcut("reopenClosedSession");

  useEffect(() => {
    if (!closed) return;
    const timer = setTimeout(() => {
      workbench.dismissClosed(closed.id);
    }, UNDO_TOAST_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [closed, workbench]);

  if (!closed) return null;
  const undo = withShortcut("Undo", shortcut);
  return (
    <div className="undo-toast" role="status" data-testid="undo-toast">
      <span className="undo-toast-text">
        Session closed — <span dir="auto">{closed.title}</span>
      </span>
      <button
        type="button"
        className="button button-small"
        data-testid="undo-close"
        title={undo}
        aria-label={`Undo: reopen ${closed.title}${shortcut ? ` (${shortcut})` : ""}`}
        onMouseDown={(event) => {
          // The keyboard stays where it was: in the terminal.
          event.preventDefault();
        }}
        onClick={() => {
          void workbench.reopenClosed(closed.session);
        }}
      >
        Undo
        {shortcut && <kbd className="undo-toast-key">{shortcut}</kbd>}
      </button>
      <button
        type="button"
        className="icon-button"
        aria-label="Dismiss"
        onMouseDown={(event) => {
          event.preventDefault();
        }}
        onClick={() => {
          workbench.dismissClosed(closed.id);
        }}
      >
        <CloseIcon />
      </button>
    </div>
  );
}

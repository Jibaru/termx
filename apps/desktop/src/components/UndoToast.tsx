import { useEffect } from "react";

import { CloseIcon } from "../icons/glyphs";
import { useShortcut, useUi, useWorkbench, withShortcut } from "../workspace/context";

/** How long the toast stays. The session can be reopened for a minute. */
export const UNDO_TOAST_MS = 10_000;

/**
 * "Session closed — Undo", a capsule at the bottom centre of the main area
 * for a few seconds after the user closed a session. It takes no focus and blocks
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
    <div className="toast undo-toast" role="status" data-testid="undo-toast">
      <span className="toast-text">
        Session closed —{" "}
        <span className="toast-subject" dir="auto">
          {closed.title}
        </span>
      </span>
      <button
        type="button"
        className="toast-action"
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
        {shortcut && <kbd className="toast-key">{shortcut}</kbd>}
      </button>
      <button
        type="button"
        className="toast-dismiss"
        aria-label="Dismiss"
        onMouseDown={(event) => {
          event.preventDefault();
        }}
        onClick={() => {
          workbench.dismissClosed(closed.id);
        }}
      >
        <CloseIcon size={12} />
      </button>
    </div>
  );
}

/**
 * "Sorting switched to Manual — Undo", after the user moved a session or a
 * project by hand while the sidebar sorted by recent use: the order shown
 * was kept as theirs. Like the toast of a closed session, it takes no focus
 * and blocks nothing.
 */
export function SortSwitchedToast() {
  const workbench = useWorkbench();
  const { sortSwitched, closed } = useUi();

  // Behind the toast of a closed session, it waits: its time starts again
  // once it shows.
  const hidden = closed !== null;
  useEffect(() => {
    if (!sortSwitched || hidden) return;
    const timer = setTimeout(() => {
      workbench.dismissSortSwitched(sortSwitched.id);
    }, UNDO_TOAST_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [sortSwitched, hidden, workbench]);

  // One toast at a time, in the same place: a session just closed wins.
  if (!sortSwitched || closed) return null;
  return (
    <div className="toast undo-toast" role="status" data-testid="sort-switched-toast">
      <span className="toast-text">Sorting switched to Manual</span>
      <button
        type="button"
        className="toast-action"
        data-testid="undo-sort-switch"
        title="Undo: sort by recent use again"
        aria-label="Undo: sort by recent use again"
        onMouseDown={(event) => {
          event.preventDefault();
        }}
        onClick={() => {
          void workbench.undoSortSwitch();
        }}
      >
        Undo
      </button>
      <button
        type="button"
        className="toast-dismiss"
        aria-label="Dismiss"
        onMouseDown={(event) => {
          event.preventDefault();
        }}
        onClick={() => {
          workbench.dismissSortSwitched(sortSwitched.id);
        }}
      >
        <CloseIcon size={12} />
      </button>
    </div>
  );
}

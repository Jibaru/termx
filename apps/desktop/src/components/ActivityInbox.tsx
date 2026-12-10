import { type KeyboardEvent, useEffect, useMemo, useRef, useState } from "react";

import {
  type InboxEntry,
  type InboxReason,
  inboxEntries,
  keepSelection,
  moveSelection,
} from "../attention/activity";
import { viewAgent } from "../attention/agent";
import { StatusIcon } from "../icons/StatusIcon";
import { chordMatches } from "../keybindings/keybindings";
import type { SessionId } from "../lib/ipc";
import { useNow } from "../workspace/clock";
import {
  useAgentsReported,
  useWorkbench,
  useWorkbenchContext,
  useWorkspace,
} from "../workspace/context";
import { relativeTime, relativeTimeLong } from "../workspace/describe";
import { Modal } from "./Modal";

const REASON_TEXT: Record<InboxReason, string> = {
  waiting: "Needs you",
  error: "Failed",
  done: "Done",
  working: "Working",
};

/** The id of the element of a row, for `aria-activedescendant`. */
function optionId(id: SessionId): string {
  return `activity-option-${id}`;
}

/**
 * The activity inbox: every session that needs the user, failed, finished
 * unseen, or works and says how far along, in that order, kept current
 * while it is open. Up and Down (or Tab and Shift+Tab) move, Enter shows
 * the session and marks it seen, Escape closes.
 */
export function ActivityInbox() {
  const workbench = useWorkbench();
  const { bindings } = useWorkbenchContext();
  const workspace = useWorkspace();
  const list = useRef<HTMLUListElement>(null);
  const reported = useAgentsReported();
  const now = useNow();
  const entries = useMemo(
    () => (workspace ? inboxEntries(workspace, reported) : []),
    [workspace, reported],
  );
  const ids = useMemo(() => entries.map((entry) => entry.session.id), [entries]);
  // The selection, with the list it was made in: when the list changes
  // under it, it stays on its session, or goes to the one now in its place.
  const [selection, setSelection] = useState<{
    id: SessionId | null;
    list: readonly SessionId[];
  }>(() => ({ id: ids[0] ?? null, list: ids }));
  const current = keepSelection(ids, selection.id, selection.list);
  // The list changed: the selection is now the row that took its place,
  // so that it does not jump back if its session comes back later.
  if (selection.list !== ids) setSelection({ id: current, list: ids });
  const setSelected = (id: SessionId | null) => {
    setSelection({ id, list: ids });
  };
  const empty = entries.length === 0;

  // The list always has the keyboard, empty or not: Escape and the
  // shortcut must close the inbox, and nothing may reach the terminal
  // behind it.
  useEffect(() => {
    const element = list.current;
    if (element && !element.contains(document.activeElement)) element.focus();
  }, [empty]);

  useEffect(() => {
    if (current === null) return;
    document.getElementById(optionId(current))?.scrollIntoView({ block: "nearest" });
  }, [current]);

  const open = (id: SessionId | null) => {
    if (id !== null) void workbench.openFromActivity(id);
  };

  const onKeyDown = (event: KeyboardEvent) => {
    // The shortcut that opened the inbox closes it.
    const own = bindings.find((binding) => binding.command === "openActivity");
    if (own && chordMatches(own.chord, event.nativeEvent)) {
      event.preventDefault();
      event.stopPropagation();
      workbench.closeDialog();
      return;
    }
    if (event.altKey || event.ctrlKey || event.metaKey) return;
    let step: 1 | -1 | null = null;
    if (event.key === "ArrowDown" || (event.key === "Tab" && !event.shiftKey)) step = 1;
    if (event.key === "ArrowUp" || (event.key === "Tab" && event.shiftKey)) step = -1;
    if (step !== null) {
      event.preventDefault();
      // Tab moves in the list, not out of it.
      event.stopPropagation();
      setSelected(moveSelection(ids, current, step));
      return;
    }
    switch (event.key) {
      case "Home":
        event.preventDefault();
        setSelected(ids[0] ?? null);
        return;
      case "End":
        event.preventDefault();
        setSelected(ids.at(-1) ?? null);
        return;
      case "Enter":
        event.preventDefault();
        open(current);
        return;
    }
  };

  return (
    <Modal title="Activity" testId="activity-inbox" onClose={workbench.closeDialog}>
      <p className="modal-text activity-help" id="activity-help">
        ↑ ↓ to move, Enter to open, Esc to close.
      </p>
      <ul
        ref={list}
        role="listbox"
        aria-label="Sessions by activity"
        aria-describedby={empty ? "activity-help activity-empty" : "activity-help"}
        aria-activedescendant={current === null ? undefined : optionId(current)}
        tabIndex={0}
        data-autofocus
        className="activity-list"
        data-testid="activity-list"
        data-empty={empty || undefined}
        onKeyDown={onKeyDown}
      >
        {empty && (
          <li
            role="presentation"
            id="activity-empty"
            className="activity-empty"
            data-testid="activity-empty"
          >
            Nothing needs you, nothing failed or finished unseen, and nothing reports progress.
          </li>
        )}
        {entries.map((entry) => (
          <InboxRow
            key={entry.session.id}
            entry={entry}
            now={now}
            selected={entry.session.id === current}
            onOpen={() => {
              open(entry.session.id);
            }}
          />
        ))}
      </ul>
    </Modal>
  );
}

function InboxRow({
  entry,
  now,
  selected,
  onOpen,
}: {
  entry: InboxEntry;
  now: number;
  selected: boolean;
  onOpen: () => void;
}) {
  const { session, reason, since } = entry;
  const view = viewAgent(session.agent);
  if (!view) return null;
  const message = view.message ?? view.label;
  return (
    <li
      id={optionId(session.id)}
      role="option"
      aria-selected={selected}
      className="activity-item"
      data-testid="activity-item"
      data-session-id={session.id}
      data-reason={reason}
      data-tone={view.tone}
      aria-label={`${REASON_TEXT[reason]}: ${session.title}, ${session.project.name}. ${message}. ${relativeTimeLong(now, since)}`}
      onClick={onOpen}
    >
      <StatusIcon
        status={view.icon}
        progress={view.progress}
        seen={view.seen}
        size={16}
        decorative
      />
      <span className="activity-item-main">
        <span className="activity-item-head">
          <span className="activity-item-project" dir="auto">
            {session.project.name}
          </span>
          <span className="activity-item-title" dir="auto">
            {session.title}
          </span>
        </span>
        <span className="activity-item-message" dir="auto">
          {message}
        </span>
      </span>
      <span className="activity-item-age" title={relativeTimeLong(now, since)}>
        {relativeTime(now, since)}
      </span>
    </li>
  );
}

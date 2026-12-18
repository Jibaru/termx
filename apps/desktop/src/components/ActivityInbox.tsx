import { type KeyboardEvent, useEffect, useMemo, useRef, useState } from "react";

import {
  groupInbox,
  type InboxEntry,
  type InboxReason,
  inboxEntries,
  keepSelection,
  moveSelection,
  searchInbox,
} from "../attention/activity";
import { agentLabel } from "../agents/identity";
import { viewAgent } from "../attention/agent";
import { SearchIcon } from "../icons/glyphs";
import { StatusIcon } from "../icons/StatusIcon";
import { chordMatches } from "../keybindings/keybindings";
import type { SessionId } from "../lib/ipc";
import { useNow } from "../workspace/clock";
import {
  useAgentDisplay,
  useAgentsReported,
  useWorkbench,
  useWorkbenchContext,
  useShownWorkspace,
  useWorkspace,
} from "../workspace/context";
import { relativeTime, relativeTimeLong } from "../workspace/describe";
import { sessionKeyEquivalents } from "../workspace/keyEquivalents";
import { ActionBar } from "./ActionBar";
import { panelKeys } from "./panelKeys";
import { Modal } from "./Modal";

const REASON_TEXT: Record<InboxReason, string> = {
  waiting: "Needs you",
  error: "Failed",
  done: "Done",
  working: "Working",
};

/** The headers of the groups. */
const REASON_TITLES: Record<InboxReason, string> = {
  waiting: "Needs You",
  error: "Failed",
  done: "Done",
  working: "Working",
};

/** What the row of `entry` says the session does. */
function messageOf(entry: InboxEntry): string {
  const view = viewAgent(entry.session.agent);
  return view ? (view.message ?? view.label) : "";
}

/** The id of the element of a row, for `aria-activedescendant`. */
function optionId(id: SessionId): string {
  return `activity-option-${id}`;
}

/**
 * The activity inbox: every session that needs the user, failed, finished
 * unseen, or works and says how far along, in that order and under a
 * header for each, kept current while it is open. Typing finds sessions by
 * their title, project or message. Up and Down (or Tab and Shift+Tab)
 * move, Home and End go to the ends while nothing is typed, Enter shows
 * the session and marks it seen, Escape closes.
 */
export function ActivityInbox() {
  const workbench = useWorkbench();
  const { bindings, platform } = useWorkbenchContext();
  const workspace = useShownWorkspace(useWorkspace());
  const field = useRef<HTMLInputElement>(null);
  const reported = useAgentsReported();
  const now = useNow();
  const [query, setQuery] = useState("");
  const all = useMemo(
    () => (workspace ? inboxEntries(workspace, reported) : []),
    [workspace, reported],
  );
  const entries = useMemo(() => searchInbox(all, query, messageOf), [all, query]);
  const groups = useMemo(() => groupInbox(entries), [entries]);
  const keyEquivalents = useMemo(
    () =>
      workspace
        ? sessionKeyEquivalents(workspace, bindings, platform)
        : new Map<SessionId, string>(),
    [workspace, bindings, platform],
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
  const keys = panelKeys(platform);

  // The field always has the keyboard, empty or not: Escape and the
  // shortcut must close the inbox, and nothing may reach the terminal
  // behind it.
  useEffect(() => {
    const element = field.current;
    if (element && document.activeElement !== element) element.focus();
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
      case "End":
        // With text typed, they move in the field.
        if (query !== "") return;
        event.preventDefault();
        setSelected((event.key === "Home" ? ids[0] : ids.at(-1)) ?? null);
        return;
      case "Enter":
        event.preventDefault();
        open(current);
        return;
    }
  };

  const emptyText =
    all.length === 0
      ? "Nothing needs you, nothing failed or finished unseen, and nothing reports progress."
      : "No session matches.";

  return (
    <Modal title="Activity" testId="activity-inbox" onClose={workbench.closeDialog} variant="panel">
      <div className="panel-search">
        <SearchIcon size={20} className="panel-search-icon" />
        <input
          ref={field}
          type="text"
          className="panel-search-input"
          data-testid="activity-search"
          data-autofocus
          role="combobox"
          aria-label="Find a session by its title, project or message"
          aria-expanded={!empty}
          aria-controls="activity-list"
          aria-autocomplete="list"
          aria-describedby={empty ? "activity-help activity-empty" : "activity-help"}
          aria-activedescendant={current === null ? undefined : optionId(current)}
          placeholder="Search activity…"
          spellCheck={false}
          autoComplete="off"
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
          }}
          onKeyDown={onKeyDown}
        />
      </div>
      <div
        id="activity-list"
        role="listbox"
        aria-label="Sessions by activity"
        className="panel-list"
        data-testid="activity-list"
        data-empty={empty || undefined}
      >
        {empty && (
          <div
            role="presentation"
            id="activity-empty"
            className="panel-empty"
            data-testid="activity-empty"
          >
            {emptyText}
          </div>
        )}
        {groups.map((group) => (
          <div
            key={group.reason}
            role="group"
            aria-labelledby={`activity-group-${group.reason}`}
            className="panel-group"
            data-testid="activity-group"
            data-reason={group.reason}
          >
            <div
              id={`activity-group-${group.reason}`}
              role="presentation"
              className="panel-group-title"
            >
              {REASON_TITLES[group.reason]}
            </div>
            {group.entries.map((entry) => (
              <InboxRow
                key={entry.session.id}
                entry={entry}
                now={now}
                shortcut={keyEquivalents.get(entry.session.id) ?? null}
                selected={entry.session.id === current}
                onOpen={() => {
                  open(entry.session.id);
                }}
              />
            ))}
          </div>
        ))}
      </div>
      <ActionBar
        label="Actions"
        testId="activity-actions"
        actions={[
          {
            keys: keys.enter,
            label: "Open",
            ariaLabel: "Open the session",
            testId: "activity-open",
            disabled: current === null,
            onSelect: () => {
              open(current);
            },
          },
          {
            keys: keys.escape,
            label: "Close",
            testId: "activity-close",
            onSelect: workbench.closeDialog,
          },
        ]}
      />
      <p className="visually-hidden" id="activity-help">
        Up and Down to move, {keys.enter} to open, {keys.escape} to close.
      </p>
    </Modal>
  );
}

function InboxRow({
  entry,
  now,
  shortcut,
  selected,
  onOpen,
}: {
  entry: InboxEntry;
  now: number;
  shortcut: string | null;
  selected: boolean;
  onOpen: () => void;
}) {
  const { session, reason, since } = entry;
  const agentDisplay = useAgentDisplay();
  const view = viewAgent(session.agent);
  const agent = agentLabel(session, agentDisplay);
  if (!view) return null;
  const message = view.message ?? view.label;
  return (
    <div
      id={optionId(session.id)}
      role="option"
      aria-selected={selected}
      className="panel-row panel-row-tall"
      data-testid="activity-item"
      data-session-id={session.id}
      data-reason={reason}
      data-tone={view.tone}
      aria-label={`${REASON_TEXT[reason]}: ${session.title}, ${session.project.name}${agent ? `, ${agent.name}` : ""}. ${message}. ${relativeTimeLong(now, since)}`}
      onMouseDown={(event) => {
        // The field keeps the keyboard.
        event.preventDefault();
      }}
      onClick={onOpen}
    >
      <StatusIcon
        status={view.icon}
        progress={view.progress}
        seen={view.seen}
        size={16}
        decorative
      />
      <span className="panel-row-main">
        <span className="panel-row-label" dir="auto">
          {session.title}
        </span>
        <span className="panel-row-subtitle">
          <span className="panel-row-project" dir="auto">
            {session.project.name}
          </span>
          <span className="panel-row-dot" aria-hidden="true">
            ·
          </span>
          {agent && (
            <>
              <span className="panel-row-agent" data-testid="activity-item-agent">
                {agent.name}
              </span>
              <span className="panel-row-dot" aria-hidden="true">
                ·
              </span>
            </>
          )}
          <span className="panel-row-message" dir="auto">
            {message}
          </span>
          <span className="panel-row-dot" aria-hidden="true">
            ·
          </span>
          <span className="panel-row-age" title={relativeTimeLong(now, since)}>
            {relativeTime(now, since)}
          </span>
        </span>
      </span>
      {shortcut && <kbd className="panel-row-shortcut">{shortcut}</kbd>}
    </div>
  );
}

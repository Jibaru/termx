import {
  type DragEvent,
  type KeyboardEvent,
  memo,
  type MouseEvent,
  useEffect,
  useRef,
} from "react";

import { agentTooltip, isWaiting, shownAgent, viewAgent } from "../attention/agent";
import type { Session, SessionId } from "../lib/ipc";
import { useNow } from "../workspace/clock";
import {
  blocksResume,
  describeState,
  KIND_LABELS,
  relativeTime,
  relativeTimeLong,
  statusOf,
} from "../workspace/describe";
import { isComposing } from "../terminal/keymap";
import { AgentMessage } from "./AgentMessage";
import { rowElementId } from "./elementIds";
import { SessionGlyph } from "./SessionGlyph";
import { BranchIcon, ResumeIcon, WorktreeIcon } from "../icons/glyphs";

export interface SessionRowProps {
  session: Session;
  /** Shown in the focused pane. */
  active: boolean;
  /** Shown in some pane. */
  visible: boolean;
  /** The item of the sidebar that takes the Tab key. */
  tabbable: boolean;
  renaming: boolean;
  /** Where a session being dragged over this row would land. */
  dropAt: "before" | "after" | null;
  /** Shows the project name: in the background section, rows mix projects. */
  showProject?: boolean;
  /**
   * The plugin of Claude Code reports: show what its hooks say the agent
   * does. Without it they are not shown, rather than a state that may not
   * be true; what a program reports itself (`OSC 7501`) always is.
   */
  agentsShown?: boolean;
  /** What the row does, the same object for every row and every render. */
  actions: RowActions;
}

/**
 * What a row can do, by the id of its session. The tree passes one object
 * that never changes, so that a row only renders again when its session or
 * its own flags change.
 */
export interface RowActions {
  activate: (id: SessionId) => void;
  rename: (id: SessionId, name: string) => void;
  cancelRename: () => void;
  startRename: (id: SessionId) => void;
  resume: (id: SessionId) => void;
  contextMenu: (id: SessionId, event: MouseEvent) => void;
  focus: (id: SessionId) => void;
  dragStart: (id: SessionId, event: DragEvent) => void;
  dragOver: (id: SessionId, event: DragEvent) => void;
  drop: (id: SessionId, event: DragEvent) => void;
  dragEnd: () => void;
}

/**
 * One session in the sidebar.
 *
 * ```text
 * [glyph] Title, on up to two lines
 *         branch  worktree     status       last activity
 *         what the program says it does, when it says so
 * ```
 *
 * The glyph carries the whole state (`SessionGlyph`); the status in words
 * is only there while the process does not plainly run ("Exited with code
 * 1", "Not running"), never a "Running" on every row.
 */
export const SessionRow = memo(function SessionRow(props: SessionRowProps) {
  const { session, actions } = props;
  const now = useNow();
  const status = describeState(session);
  const agentState = shownAgent(session.agent, props.agentsShown !== false);
  const agent = viewAgent(agentState);
  const branch = session.git ? (session.git.branch ?? session.git.commit) : null;
  // A restored session termx will not resume offers nothing to resume.
  const dormant = session.state.status === "dormant" && !blocksResume(session);
  // Loud only for a fresh wait of a session that runs.
  const attention = agentState !== null && isWaiting(session);
  const process = statusOf(session);

  const label = [
    session.title,
    attention ? "needs you" : null,
    KIND_LABELS[session.kind],
    status.label,
    branch ? `branch ${branch}` : null,
    session.git?.worktree ? `worktree ${session.git.worktree}` : null,
    props.showProject ? `project ${session.project.name}` : null,
    agent ? `agent: ${agentTooltip(agent, now)}` : null,
    `active ${relativeTimeLong(now, session.lastActivityAt)}`,
  ]
    .filter((part) => part !== null)
    .join(", ");

  return (
    <li
      id={rowElementId(session.id)}
      role="treeitem"
      aria-level={2}
      aria-selected={props.active}
      aria-label={label}
      tabIndex={props.tabbable ? 0 : -1}
      className="session-row"
      data-testid="session-row"
      data-session-id={session.id}
      data-status={session.state.status}
      data-active={props.active || undefined}
      data-visible={props.visible || undefined}
      data-attention={attention || undefined}
      data-agent-stale={agent?.stale === true || undefined}
      data-drop={props.dropAt ?? undefined}
      draggable={!props.renaming}
      onClick={(event) => {
        if (props.renaming) return;
        event.stopPropagation();
        actions.activate(session.id);
      }}
      onDoubleClick={(event) => {
        event.stopPropagation();
        actions.startRename(session.id);
      }}
      onContextMenu={(event) => {
        actions.contextMenu(session.id, event);
      }}
      onFocus={(event) => {
        if (event.target === event.currentTarget) actions.focus(session.id);
      }}
      onDragStart={(event) => {
        actions.dragStart(session.id, event);
      }}
      onDragOver={(event) => {
        actions.dragOver(session.id, event);
      }}
      onDrop={(event) => {
        actions.drop(session.id, event);
      }}
      onDragEnd={actions.dragEnd}
    >
      <div className="row-line">
        <SessionGlyph session={session} agent={agentState} />
        {props.renaming ? (
          <RenameInput
            session={session}
            onCommit={(name) => {
              actions.rename(session.id, name);
            }}
            onCancel={actions.cancelRename}
          />
        ) : (
          <span className="row-title" dir="auto" title={session.title}>
            {session.title}
          </span>
        )}
      </div>
      <div className="row-line row-meta">
        {props.showProject && <span className="row-project">{session.project.name}</span>}
        {branch !== null && (
          <span className="row-branch" title={`Branch ${branch}`}>
            <BranchIcon />
            <span className="row-branch-name">{branch}</span>
          </span>
        )}
        {session.git?.worktree && (
          <span
            className="row-worktree"
            data-testid="worktree-marker"
            title={`Worktree ${session.git.worktree}`}
          >
            <WorktreeIcon size={12} />
            {session.git.worktree}
          </span>
        )}
        {process !== "running" && (
          <span
            className="row-status"
            data-tone={status.tone}
            data-testid="session-status"
            title={status.detail ?? status.label}
          >
            {status.label}
          </span>
        )}
        {dormant && (
          <button
            type="button"
            className="row-resume"
            tabIndex={-1}
            data-testid="row-resume"
            onClick={(event) => {
              event.stopPropagation();
              actions.resume(session.id);
            }}
          >
            <ResumeIcon size={12} />
            Resume
          </button>
        )}
        <time
          className="row-time"
          dateTime={new Date(session.lastActivityAt).toISOString()}
          title={`Last activity ${new Date(session.lastActivityAt).toLocaleString()}`}
        >
          {relativeTime(now, session.lastActivityAt)}
        </time>
      </div>
      {agent?.message != null && !agent.stale && (
        <div className="row-line row-agent">
          <AgentMessage agent={agentState} />
        </div>
      )}
    </li>
  );
});

function RenameInput({
  session,
  onCommit,
  onCancel,
}: {
  session: Session;
  onCommit: (name: string) => void;
  onCancel: () => void;
}) {
  const input = useRef<HTMLInputElement>(null);
  const done = useRef(false);
  const initial = session.name ?? session.title;

  useEffect(() => {
    input.current?.focus();
    input.current?.select();
  }, []);

  const commit = () => {
    if (done.current) return;
    done.current = true;
    const value = input.current?.value ?? initial;
    if (value.trim() === initial.trim()) onCancel();
    else onCommit(value);
  };

  return (
    <input
      ref={input}
      className="rename-input"
      dir="auto"
      data-testid="rename-input"
      aria-label="Session name. Leave empty to use the automatic title."
      defaultValue={initial}
      placeholder={session.autoTitle ?? KIND_LABELS[session.kind]}
      onClick={(event) => {
        event.stopPropagation();
      }}
      onKeyDown={(event: KeyboardEvent) => {
        // The keys of the input stay in it, away from the tree.
        event.stopPropagation();
        // Enter that confirms what an input method composed is not a commit.
        if (isComposing(event.nativeEvent)) return;
        if (event.key === "Enter") {
          event.preventDefault();
          commit();
        } else if (event.key === "Escape") {
          event.preventDefault();
          done.current = true;
          onCancel();
        }
      }}
      onBlur={commit}
    />
  );
}

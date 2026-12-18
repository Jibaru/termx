import {
  type DragEvent,
  type KeyboardEvent,
  memo,
  type MouseEvent,
  useEffect,
  useRef,
} from "react";

import { type AgentDisplay, agentLabel } from "../agents/identity";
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
import { rowDetail, type RowDetail } from "../workspace/rowDetail";
import { rowElementId } from "./elementIds";
import { SessionGlyph } from "./SessionGlyph";
import { usePermissionPrompt } from "./usePermissionPrompt";
import { ResumeIcon } from "../icons/glyphs";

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
  /**
   * How the coding agent that runs in it is shown (`sidebar.agent`): its
   * name at the end of the title line, by default.
   */
  agentDisplay?: AgentDisplay;
  /**
   * The key that shows this session ("⌘3"), shown at the end of the row
   * while the user holds the modifier; `null` when it has none.
   */
  keyEquivalent?: string | null;
  /** What the row does, the same object for every row and every render. */
  actions: RowActions;
  /** Its place in its group, from 1, and how many rows the group shows. */
  posInSet?: number;
  setSize?: number;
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
 * One session in the sidebar, in the manner of a source list: one line,
 *
 * ```text
 * [glyph] Title                                  [accessory]
 * ```
 *
 * and a second only while the session needs the user or failed
 * (`rowDetail`):
 *
 * ```text
 * [glyph] Title
 *         Wants to run `pnpm test auth` · now
 * ```
 *
 * The glyph carries the whole state (`SessionGlyph`), and stays the only
 * thing before the title. The coding agent that runs in the session
 * ("Codex") is small tertiary text at the end of the title line; a shell
 * where none runs, and a background command, show nothing there. The
 * branch, the worktree, the project and the last activity are in the
 * tooltip and the accessible name of the row, and in the header of its
 * pane; the time takes the place of the agent on hover. While the user
 * holds Cmd (Ctrl elsewhere) the end of the row shows the key that brings
 * the session to the front instead.
 */
export const SessionRow = memo(function SessionRow(props: SessionRowProps) {
  const { session, actions } = props;
  const now = useNow();
  const status = describeState(session);
  const agentState = shownAgent(session.agent, props.agentsShown !== false);
  const agent = viewAgent(agentState);
  const prompt = usePermissionPrompt(session);
  const branch = session.git ? (session.git.branch ?? session.git.commit) : null;
  const detail = rowDetail(session, agentState, prompt);
  // The selected row says where the session is and when it last did
  // something, in sight of the keyboard: a second line of its own.
  const meta =
    detail === null && props.active && !props.renaming
      ? [branch ? `⎇ ${branch}` : null, relativeTime(now, session.lastActivityAt)]
          .filter((part) => part !== null)
          .join(" · ")
      : null;
  // A restored session termx will not resume offers nothing to resume.
  const dormant = session.state.status === "dormant" && !blocksResume(session);
  const attention = agentState !== null && isWaiting(session);
  const process = statusOf(session);
  const agentName = agentLabel(session, props.agentDisplay ?? "name");

  const label = [
    session.title,
    agentName?.name ?? null,
    attention ? "needs you" : null,
    KIND_LABELS[session.kind],
    status.label,
    detail ? detailText(detail, now, true) : null,
    branch ? `branch ${branch}` : null,
    session.git?.worktree ? `worktree ${session.git.worktree}` : null,
    props.showProject ? `project ${session.project.name}` : null,
    agent ? `agent: ${agentTooltip(agent, now)}` : null,
    `active ${relativeTimeLong(now, session.lastActivityAt)}`,
  ]
    .filter((part) => part !== null)
    .join(", ");

  const tooltip = [
    session.title,
    agentName?.name ?? null,
    props.showProject || session.kind === "background" ? session.project.name : null,
    branch ? `⎇ ${branch}` : null,
    session.git?.worktree ? `worktree ${session.git.worktree}` : null,
    process !== "running" ? status.label : null,
    `active ${relativeTimeLong(now, session.lastActivityAt)}`,
  ]
    .filter((part) => part !== null)
    .join(" · ");

  return (
    <li
      id={rowElementId(session.id)}
      role="treeitem"
      aria-level={2}
      aria-posinset={props.posInSet}
      aria-setsize={props.setSize}
      aria-selected={props.active}
      aria-label={label}
      tabIndex={props.tabbable ? 0 : -1}
      className="session-row"
      title={props.renaming ? undefined : tooltip}
      data-testid="session-row"
      data-session-id={session.id}
      data-flip-key={`s:${session.id}`}
      data-status={session.state.status}
      data-active={props.active || undefined}
      data-visible={props.visible || undefined}
      data-attention={attention || undefined}
      data-tall={detail !== null || meta !== null || undefined}
      data-dormant={dormant || undefined}
      data-detail={detail?.kind}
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
      <SessionGlyph session={session} agent={agentState} />
      <span className="row-text">
        {props.renaming ? (
          <RenameInput
            session={session}
            onCommit={(name) => {
              actions.rename(session.id, name);
            }}
            onCancel={actions.cancelRename}
          />
        ) : (
          <span
            className="row-title"
            dir="auto"
            data-mono={session.kind === "background" || undefined}
          >
            {session.title}
          </span>
        )}
        {meta !== null && (
          <span className="row-detail" data-kind="meta" data-testid="row-meta">
            {meta}
          </span>
        )}
        {detail && (
          <span
            className="row-detail"
            data-kind={detail.kind}
            data-testid={detail.kind === "failed" ? "session-status" : "row-detail"}
          >
            {detail.text}
            {detail.code !== null && (
              <>
                {" "}
                <code className="row-detail-code" dir="auto">
                  {detail.code}
                </code>
              </>
            )}
            {detail.since !== null && (
              <span className="row-detail-time"> · {relativeTime(now, detail.since)}</span>
            )}
          </span>
        )}
      </span>
      <span className="row-accessory">
        {agentName && (
          <span className="row-agent" data-testid="row-agent" aria-hidden="true">
            {agentName.mark ? (
              <img className="row-agent-mark" src={agentName.mark} alt="" title={agentName.name} />
            ) : (
              agentName.name
            )}
          </span>
        )}
        <span className="row-accessory-default">
          {dormant && (
            <button
              type="button"
              className="row-resume"
              tabIndex={-1}
              data-testid="row-resume"
              aria-label={`Resume ${session.title}`}
              onClick={(event) => {
                event.stopPropagation();
                actions.resume(session.id);
              }}
            >
              <ResumeIcon size={12} />
              Resume
            </button>
          )}
          {!dormant && (
            <time
              className="row-time"
              dateTime={new Date(session.lastActivityAt).toISOString()}
              aria-hidden="true"
            >
              {relativeTime(now, session.lastActivityAt)}
            </time>
          )}
        </span>
        {props.keyEquivalent && (
          <kbd className="row-keyeq" data-testid="row-key-equivalent" aria-hidden="true">
            {props.keyEquivalent}
          </kbd>
        )}
      </span>
    </li>
  );
});

/** The second line in words: "Wants to run pnpm test · 3m". */
function detailText(detail: RowDetail, now: number, long = false): string {
  const parts = [detail.code === null ? detail.text : `${detail.text} ${detail.code}`];
  if (detail.since !== null)
    parts.push(long ? relativeTimeLong(now, detail.since) : relativeTime(now, detail.since));
  return parts.join(" · ");
}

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

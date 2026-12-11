import { type DragEvent, useEffect, useState } from "react";

import { isWaiting, shownAgent } from "../attention/agent";
import type { PaneEdge, Session, SessionId, WorkspaceSnapshot } from "../lib/ipc";
import {
  useAgentsReported,
  useShortcut,
  useTerminalConfig,
  useUi,
  useWorkbench,
  withShortcut,
} from "../workspace/context";
import {
  describeState,
  failureLabel,
  isLive,
  resumeAlternative,
  statusOf,
} from "../workspace/describe";
import { buildSidebar } from "../workspace/grouping";
import { visibleSessions } from "../workspace/layoutTree";
import {
  BranchIcon,
  ChangesIcon,
  CloseIcon,
  ResumeIcon,
  SplitDownIcon,
  SplitRightIcon,
} from "../icons/glyphs";
import { KindIcon } from "../icons/KindIcon";
import { StatusIcon } from "../icons/StatusIcon";
import { AgentMessage } from "./AgentMessage";
import { SessionGlyph } from "./SessionGlyph";
import { TerminalView } from "./TerminalView";

interface PaneViewProps {
  pane: number;
  sessionId: SessionId | null;
  workspace: WorkspaceSnapshot;
  focused: boolean;
  /** The only pane of the window. */
  alone: boolean;
}

/**
 * One pane of the main area: a header with the session it shows and the
 * pane's own actions, and the terminal of that session, or an empty state.
 * A click anywhere in the pane gives it the focus.
 */
export function PaneView({ pane, sessionId, workspace, focused, alone }: PaneViewProps) {
  const workbench = useWorkbench();
  const ui = useUi();
  const session =
    sessionId === null ? undefined : workspace.sessions.find((each) => each.id === sessionId);
  const splitRight = useShortcut("splitRight");
  const splitDown = useShortcut("splitDown");
  const closePane = useShortcut("closePane");
  const openChanges = useShortcut("openChanges");
  const controller = session ? workbench.terminals.controllerFor(session) : undefined;
  const terminalConfig = useTerminalConfig();
  const agentsShown = useAgentsReported();
  const agent = shownAgent(session?.agent, agentsShown);
  const attention = agent !== null && session !== undefined && isWaiting(session);

  // The focused pane gives the keyboard to its terminal when it becomes so.
  useEffect(() => {
    if (focused) controller?.focus();
  }, [focused, controller]);

  return (
    <section
      className="pane"
      data-testid="pane"
      data-pane-id={pane}
      data-focused={focused || undefined}
      data-alone={alone || undefined}
      data-attention={attention || undefined}
      aria-label={
        session ? `Pane: ${session.title}${attention ? ", needs you" : ""}` : "Empty pane"
      }
      onMouseDown={() => {
        void workbench.focusPane(pane);
      }}
    >
      <header className="pane-header">
        {session ? (
          <>
            <SessionGlyph session={session} agent={agent} testId="pane-agent" />
            <span className="pane-title" dir="auto" title={session.title}>
              {session.title}
            </span>
            {session.git?.branch && (
              <span className="pane-branch">
                <BranchIcon />
                {session.git.branch}
              </span>
            )}
            {statusOf(session) !== "running" && (
              <span className="row-status" data-tone={describeState(session).tone}>
                {describeState(session).label}
              </span>
            )}
            <AgentMessage agent={agent} testId="pane-agent-message" />
          </>
        ) : (
          <span className="pane-title pane-title-empty">Empty pane</span>
        )}
        <span className="pane-actions">
          {session?.git && (
            <button
              type="button"
              className="icon-button"
              data-testid="pane-changes"
              aria-label={withShortcut("Show the changes of this repository", openChanges)}
              title={withShortcut("Show the changes of this repository", openChanges)}
              onClick={() => {
                workbench.openChanges(session.id);
              }}
            >
              <ChangesIcon />
            </button>
          )}
          <button
            type="button"
            className="icon-button"
            data-testid="pane-split-right"
            aria-label={withShortcut("Split right", splitRight)}
            title={withShortcut("Split right", splitRight)}
            onClick={() => {
              void workbench.focusPane(pane).then(() => workbench.split("row"));
            }}
          >
            <SplitRightIcon />
          </button>
          <button
            type="button"
            className="icon-button"
            data-testid="pane-split-down"
            aria-label={withShortcut("Split down", splitDown)}
            title={withShortcut("Split down", splitDown)}
            onClick={() => {
              void workbench.focusPane(pane).then(() => workbench.split("column"));
            }}
          >
            <SplitDownIcon />
          </button>
          {!alone && (
            <button
              type="button"
              className="icon-button"
              data-testid="pane-close"
              aria-label={withShortcut("Close pane", closePane)}
              title={withShortcut("Close pane (the session keeps running)", closePane)}
              onClick={(event) => {
                event.stopPropagation();
                void workbench.closePane(pane);
              }}
            >
              <CloseIcon />
            </button>
          )}
        </span>
      </header>
      <div className="pane-body">
        {session && controller ? (
          <>
            <TerminalView
              key={session.id}
              controller={controller}
              config={terminalConfig}
              autoFocus={focused}
            />
            <PaneNotice session={session} />
          </>
        ) : (
          <EmptyPane pane={pane} workspace={workspace} />
        )}
        {ui.dragging !== null && <DropZones pane={pane} dragged={ui.dragging} />}
      </div>
    </section>
  );
}

/**
 * What the pane says over the terminal while its session does not run, or
 * runs with a warning, with the button that starts it again.
 */
function PaneNotice({ session }: { session: Session }) {
  const workbench = useWorkbench();
  const state = session.state;
  const block = session.resumeBlock;
  if (
    block !== null &&
    !isLive(session) &&
    (state.status === "dormant" || block.kind !== "folderMissing")
  ) {
    return <BlockedNotice session={session} />;
  }
  if (state.status === "dormant") {
    return (
      <div className="pane-notice" data-testid="pane-notice" data-tone="neutral">
        <StatusIcon status="dormant" decorative />
        <span>
          Not running.{" "}
          {session.kind === "claude"
            ? "Resume carries on with its conversation."
            : "Resume starts it again in the same folder."}
          <ReplayedFlags session={session} />
          <ConversationId label="Earlier conversation" id={session.previousClaudeSessionId} />
        </span>
        <button
          type="button"
          className="button button-primary"
          data-testid="pane-resume"
          onClick={() => {
            workbench.resume(session.id);
          }}
        >
          <ResumeIcon size={12} />
          Resume
        </button>
        <span className="pane-notice-hint">or press Enter</span>
      </div>
    );
  }
  if (state.status === "exited") {
    const status = describeState(session);
    const claude = session.kind === "claude";
    return (
      <div className="pane-notice" data-testid="pane-notice" data-tone={status.tone}>
        <StatusIcon status={statusOf(session)} decorative />
        <span title={status.detail}>{status.label}.</span>
        <button
          type="button"
          className="button button-primary"
          data-testid="pane-restart"
          onClick={() => {
            if (claude) workbench.resume(session.id);
            else workbench.restart(session.id);
          }}
        >
          {claude ? "Resume" : "Restart"}
        </button>
      </div>
    );
  }
  if (session.warning) {
    return (
      <div className="pane-notice" data-testid="pane-notice" data-tone="warn" role="status">
        <StatusIcon status="warning" decorative />
        <span title={session.warning.message}>{failureLabel(session.warning)}.</span>
      </div>
    );
  }
  return null;
}

/**
 * What the pane says about a session termx will not start again, with why,
 * and what can be done instead: a new conversation in its folder, or a
 * shell there to run an elevated command by hand.
 */
function BlockedNotice({ session }: { session: Session }) {
  const workbench = useWorkbench();
  const block = session.resumeBlock;
  if (block === null) return null;
  const alternative = resumeAlternative(session);
  const overrulable = block.kind === "resumeFailed" || block.kind === "conversationNotFound";
  return (
    <div className="pane-notice" data-testid="pane-notice" data-tone="warn" role="status">
      <StatusIcon status="warning" decorative />
      <span data-testid="pane-resume-block" data-kind={block.kind}>
        {block.message}
        <ReplayedFlags session={session} />
        <ConversationId label="Conversation" id={session.claudeSessionId} />
      </span>
      {overrulable && (
        <button
          type="button"
          className="button"
          data-testid="pane-retry-resume"
          onClick={() => {
            void workbench.retryResume(session.id);
          }}
        >
          Try resuming anyway
        </button>
      )}
      {alternative === "fresh" && (
        <button
          type="button"
          className="button button-primary"
          data-testid="pane-start-fresh"
          onClick={() => {
            workbench.restart(session.id);
          }}
        >
          Start fresh in this folder
        </button>
      )}
      {alternative === "shell" && (
        <button
          type="button"
          className="button"
          data-testid="pane-open-shell"
          onClick={() => {
            void workbench.openShellIn(session.id);
          }}
        >
          Open a shell in this folder
        </button>
      )}
    </div>
  );
}

/**
 * The identifier of a conversation of Claude Code, which can be copied:
 * `claude --resume <id>` still finds it from a terminal.
 */
function ConversationId({ label, id }: { label: string; id: string | null }) {
  const workbench = useWorkbench();
  if (id === null) return null;
  return (
    <span className="pane-notice-flags" data-testid="pane-conversation">
      {" "}
      {label}: <code className="conversation-id">{id}</code>{" "}
      <button
        type="button"
        className="link-button"
        data-testid="pane-copy-conversation"
        onClick={() => {
          void workbench.copyText(id);
        }}
      >
        Copy
      </button>
    </span>
  );
}

/**
 * Which launch flags of Claude Code are used again, and which are not:
 * those that skip permissions or may carry a secret never are.
 */
function ReplayedFlags({ session }: { session: Session }) {
  if (session.kind !== "claude") return null;
  const { resumeArgs, droppedFlags } = session;
  if (resumeArgs.length === 0 && droppedFlags.length === 0) return null;
  return (
    <span className="pane-notice-flags" data-testid="pane-flags">
      {resumeArgs.length > 0 && <> With {resumeArgs.join(" ")}.</>}
      {droppedFlags.length > 0 && <> Not replayed: {droppedFlags.join(", ")}.</>}
    </span>
  );
}

/** An empty pane: what can go in it. */
function EmptyPane({ pane, workspace }: { pane: number; workspace: WorkspaceSnapshot }) {
  const workbench = useWorkbench();
  const newSession = useShortcut("newSession");
  const shown = visibleSessions(workspace.layout);
  const order = buildSidebar(workspace).order;
  const hidden = order
    .filter((id) => !shown.has(id))
    .map((id) => workspace.sessions.find((session) => session.id === id))
    .filter((session): session is Session => session !== undefined)
    .slice(0, 8);

  return (
    <div className="empty-pane" data-testid="empty-pane">
      <p className="empty-pane-title">This pane is empty.</p>
      <button
        type="button"
        className="button button-primary"
        data-testid="empty-pane-new-session"
        onClick={() => {
          void workbench.focusPane(pane);
          workbench.openNewSessionDialog();
        }}
      >
        {withShortcut("New session…", newSession)}
      </button>
      {hidden.length > 0 && (
        <>
          <p className="empty-pane-hint">Or show a session here:</p>
          <ul className="empty-pane-list">
            {hidden.map((session) => (
              <li key={session.id}>
                <button
                  type="button"
                  className="link-button"
                  onClick={() => {
                    void workbench.showInPane(pane, session.id);
                  }}
                >
                  <KindIcon kind={session.kind} /> {session.title}
                </button>
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}

const ZONES: { edge: PaneEdge; label: string }[] = [
  { edge: "center", label: "Show here" },
  { edge: "left", label: "Split left" },
  { edge: "right", label: "Split right" },
  { edge: "top", label: "Split up" },
  { edge: "bottom", label: "Split down" },
];

/**
 * Where a session dragged from the sidebar can be dropped on a pane: in its
 * middle to show it there, on an edge to split the pane and show it in the
 * new half.
 */
function DropZones({ pane, dragged }: { pane: number; dragged: SessionId }) {
  const workbench = useWorkbench();
  const [over, setOver] = useState<PaneEdge | null>(null);

  const drop = (event: DragEvent, edge: PaneEdge) => {
    event.preventDefault();
    workbench.setDragging(null);
    if (edge === "center") {
      void workbench.showInPane(pane, dragged);
      return;
    }
    const direction = edge === "left" || edge === "right" ? "row" : "column";
    const placement = edge === "left" || edge === "top" ? "before" : "after";
    void workbench.splitWith(pane, direction, placement, dragged);
  };

  return (
    <div className="drop-zones" data-testid="drop-zones">
      {ZONES.map(({ edge, label }) => (
        <div
          key={edge}
          className="drop-zone"
          data-edge={edge}
          data-over={over === edge || undefined}
          data-testid={`drop-zone-${edge}`}
          onDragOver={(event) => {
            event.preventDefault();
            event.dataTransfer.dropEffect = "move";
            setOver(edge);
          }}
          onDragLeave={() => {
            setOver((current) => (current === edge ? null : current));
          }}
          onDrop={(event) => {
            drop(event, edge);
          }}
        >
          {over === edge && <span className="drop-zone-label">{label}</span>}
        </div>
      ))}
    </div>
  );
}

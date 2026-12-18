import { type ReactNode, useRef, useState } from "react";

import { agentLabel } from "../agents/identity";
import { shownAgent, viewAgent } from "../attention/agent";
import {
  BranchIcon,
  ChangesIcon,
  ChevronDownIcon,
  InboxIcon,
  PlusIcon,
  PreviewPaneIcon,
  SinglePaneIcon,
  SplitDownIcon,
  SplitRightIcon,
} from "../icons/glyphs";
import { StatusIcon } from "../icons/StatusIcon";
import type { CommandId } from "../keybindings/keybindings";
import { layoutKind, panesOf, sessionOfPane } from "../workspace/layoutTree";
import {
  useAgentDisplay,
  useAgentsReported,
  useShortcut,
  useWorkbench,
  useWorkspace,
  withShortcut,
} from "../workspace/context";
import { usePreview } from "../filePreview/usePreview";
import { describeState, statusOf } from "../workspace/describe";
import { AgentMessage } from "./AgentMessage";
import { AttentionIsland } from "./AttentionIsland";
import { Menu } from "./Menu";
import { useTitleBarDoubleClick } from "./useTitleBarRegion";

interface ToolbarProps {
  /** Runs a command of the window, as its key or menu item would. */
  run: (command: CommandId) => void;
}

/**
 * The unified toolbar above the content: the title of the focused session
 * and where it is (project, branch) with what it is doing, the attention
 * island in the middle, and on the right the controls of the window, each
 * the button of a command that also has a key and a menu item:
 *
 * - "+ ▾", a pull-down of the ways to start a session;
 * - the layout, a segmented control: one pane, split right, split down;
 * - the preview pane and the activity inbox.
 *
 * Borderless buttons with a bezel on hover and while pressed, 28 points
 * high, a tooltip with their key, and the focus ring of the system.
 *
 * Its empty space drags the window (`data-tauri-drag-region`). On macOS,
 * with the title bar drawn over the page (`data-titlebar="overlay"`), it
 * stands where the title bar was, and leaves room for the traffic lights
 * when the sidebar is hidden; where the system draws the title bar, it is
 * the top of the content plane.
 */
export function Toolbar({ run }: ToolbarProps) {
  const workbench = useWorkbench();
  const workspace = useWorkspace();
  const reported = useAgentsReported();
  const agentDisplay = useAgentDisplay();
  const preview = usePreview();
  const shortcut = {
    newSession: useShortcut("newSession"),
    sibling: useShortcut("newSiblingSession"),
    reopen: useShortcut("reopenClosedSession"),
    splitRight: useShortcut("splitRight"),
    splitDown: useShortcut("splitDown"),
    preview: useShortcut("togglePreview"),
    activity: useShortcut("openActivity"),
    changes: useShortcut("openChanges"),
  };
  const doubleClick = useTitleBarDoubleClick();
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const plus = useRef<HTMLButtonElement>(null);

  const focusedId = workspace ? sessionOfPane(workspace.layout, workspace.layout.focused) : null;
  const session =
    focusedId === null ? undefined : workspace?.sessions.find((each) => each.id === focusedId);
  const agent = viewAgent(shownAgent(session?.agent, reported));
  const working = agent?.icon === "working" && !agent.stale;
  const branch = session?.git ? (session.git.branch ?? session.git.commit) : null;
  // Which coding agent runs in it, first: "Claude Code · termx · ⎇ main".
  const agentName = session ? agentLabel(session, agentDisplay) : null;
  const layout = workspace ? layoutKind(workspace.layout.root) : "single";

  /** One pane: the others close; their sessions keep running. */
  const single = async () => {
    if (!workspace) return;
    const keep = workspace.layout.focused;
    for (const pane of panesOf(workspace.layout.root)) {
      if (pane.id !== keep) await workbench.closePane(pane.id);
    }
  };

  return (
    <header className="app-toolbar" data-testid="toolbar" data-tauri-drag-region {...doubleClick}>
      <div className="toolbar-title" data-tauri-drag-region>
        <div className="toolbar-title-main" dir="auto" data-tauri-drag-region>
          {session?.title ?? "termx"}
        </div>
        <div className="toolbar-subtitle" data-tauri-drag-region>
          {working && (
            <span className="toolbar-activity" data-testid="toolbar-working">
              <StatusIcon status="working" progress={agent.progress} size={12} decorative />
              <span className="visually-hidden">Working</span>
            </span>
          )}
          {agentName && (
            <>
              <span className="toolbar-agent" data-testid="toolbar-agent">
                {agentName.mark ? (
                  <img className="toolbar-agent-mark" src={agentName.mark} alt={agentName.name} />
                ) : (
                  agentName.name
                )}
              </span>
              <span aria-hidden="true">·</span>
            </>
          )}
          <span dir="auto">{session?.project.name ?? "No session"}</span>
          {branch !== null && (
            <>
              <span aria-hidden="true">·</span>
              <BranchIcon size={12} />
              <span className="toolbar-branch" dir="auto">
                {branch}
              </span>
            </>
          )}
          {session && statusOf(session) !== "running" && (
            <>
              <span aria-hidden="true">·</span>
              <span
                className="row-status"
                data-tone={describeState(session).tone}
                data-testid="toolbar-status"
                title={describeState(session).detail ?? describeState(session).label}
              >
                {describeState(session).label}
              </span>
            </>
          )}
          <AgentMessage
            agent={shownAgent(session?.agent, reported)}
            testId="toolbar-agent-message"
          />
        </div>
      </div>
      <div className="toolbar-center" data-tauri-drag-region>
        {workspace && <AttentionIsland workspace={workspace} />}
      </div>
      <div className="toolbar-controls" data-tauri-drag-region>
        <button
          ref={plus}
          type="button"
          className="toolbar-button toolbar-pulldown"
          data-testid="toolbar-new"
          aria-haspopup="menu"
          aria-expanded={menu !== null}
          aria-label="New session"
          title={withShortcut("New Session", shortcut.newSession)}
          onClick={() => {
            if (menu) {
              setMenu(null);
              return;
            }
            const rect = plus.current?.getBoundingClientRect();
            setMenu({ x: rect?.left ?? 0, y: (rect?.bottom ?? 0) + 4 });
          }}
        >
          <PlusIcon />
          <ChevronDownIcon size={12} className="toolbar-pulldown-chevron" />
        </button>
        <div
          className="segmented"
          role="group"
          aria-label="Layout"
          data-testid="toolbar-layout"
          data-layout={layout}
        >
          <Segment
            selected={layout === "single"}
            label="One pane"
            shortcut={null}
            testId="toolbar-layout-single"
            onClick={() => void single()}
          >
            <SinglePaneIcon />
          </Segment>
          <Segment
            selected={layout === "right"}
            label="Split right"
            shortcut={shortcut.splitRight}
            testId="toolbar-layout-right"
            onClick={() => {
              run("splitRight");
            }}
          >
            <SplitRightIcon />
          </Segment>
          <Segment
            selected={layout === "down"}
            label="Split down"
            shortcut={shortcut.splitDown}
            testId="toolbar-layout-down"
            onClick={() => {
              run("splitDown");
            }}
          >
            <SplitDownIcon />
          </Segment>
        </div>
        <span className="toolbar-space" data-tauri-drag-region />
        {session?.git && (
          <button
            type="button"
            className="toolbar-button"
            data-testid="toolbar-changes"
            aria-label="Show the changes of this repository"
            title={withShortcut("Show Changes", shortcut.changes)}
            onClick={() => {
              run("openChanges");
            }}
          >
            <ChangesIcon />
          </button>
        )}
        <button
          type="button"
          className="toolbar-button"
          data-testid="toolbar-preview"
          aria-pressed={preview.visible}
          aria-label={preview.visible ? "Hide the preview" : "Show the preview"}
          title={withShortcut(preview.visible ? "Hide Preview" : "Show Preview", shortcut.preview)}
          onClick={() => {
            run("togglePreview");
          }}
        >
          <PreviewPaneIcon />
        </button>
        <button
          type="button"
          className="toolbar-button"
          data-testid="toolbar-activity"
          aria-label="Activity"
          title={withShortcut("Show All Activity", shortcut.activity)}
          onClick={() => {
            run("openActivity");
          }}
        >
          <InboxIcon />
        </button>
      </div>
      {menu && (
        <Menu
          label="New session"
          at={menu}
          anchor={plus}
          testId="toolbar-new-menu"
          items={[
            {
              label: "New Session…",
              shortcut: shortcut.newSession,
              onSelect: () => {
                run("newSession");
              },
              testId: "toolbar-new-session",
            },
            {
              label: "New Claude Session in This Project",
              shortcut: shortcut.sibling,
              disabled: session === undefined,
              onSelect: () => {
                run("newSiblingSession");
              },
              testId: "toolbar-new-sibling",
            },
            {
              label: "Reopen Closed Session",
              shortcut: shortcut.reopen,
              onSelect: () => {
                run("reopenClosedSession");
              },
              testId: "toolbar-reopen",
            },
          ]}
          onClose={(reason) => {
            setMenu(null);
            if (reason !== "outside") plus.current?.focus();
          }}
        />
      )}
    </header>
  );
}

function Segment({
  selected,
  label,
  shortcut,
  testId,
  onClick,
  children,
}: {
  selected: boolean;
  label: string;
  shortcut: string | null;
  testId: string;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      className="segment"
      data-testid={testId}
      aria-pressed={selected}
      aria-label={label}
      title={withShortcut(label, shortcut)}
      onClick={onClick}
    >
      {children}
    </button>
  );
}

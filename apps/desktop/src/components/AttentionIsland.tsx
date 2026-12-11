import { useId, useLayoutEffect, useMemo, useRef, useState } from "react";

import { attentionQueue, viewAgent } from "../attention/agent";
import { ChevronDownIcon } from "../icons/glyphs";
import { StatusIcon } from "../icons/StatusIcon";
import type { Session, WorkspaceSnapshot } from "../lib/ipc";
import { springIn } from "../theme/motion";
import { useAgentsReported } from "../workspace/context";
import { islandWhat } from "../workspace/rowDetail";
import { usePermissionPrompt } from "./usePermissionPrompt";
import { WaitingPopover } from "./WaitingPopover";

/**
 * The attention island: a bezeled split pull-down in the middle of the
 * toolbar, there only while a session needs the user. It names the
 * session that has waited longest and what it wants, counts the others
 * ("+2"), and opens the list of all of them (`WaitingPopover`), where a
 * permission can be answered.
 *
 * It springs in once when something starts to wait (never a pulse), and
 * its count cross-fades when it changes; with reduced motion, it fades.
 * Screen readers hear about a new wait from the live region of the window
 * (`AttentionMonitor`), politely.
 */
export function AttentionIsland({ workspace }: { workspace: WorkspaceSnapshot }) {
  const reported = useAgentsReported();
  const queue = useMemo(() => attentionQueue(workspace, reported), [workspace, reported]);
  const first = queue[0];
  return first ? <Island queue={queue} first={first} /> : null;
}

function Island({ queue, first }: { queue: Session[]; first: Session }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const main = useRef<HTMLButtonElement>(null);
  const popoverId = useId();
  const prompt = usePermissionPrompt(first);
  const view = viewAgent(first.agent);
  const what = islandWhat(first, prompt);
  const others = queue.length - 1;

  // Once, as it appears.
  useLayoutEffect(() => {
    if (box.current) springIn(box.current);
  }, []);

  const label = [
    `${first.title} ${what.text}${what.code === null ? "" : ` ${what.code}`}`,
    others > 0 ? `and ${String(others)} more waiting` : null,
  ]
    .filter((part) => part !== null)
    .join(", ");

  const toggle = () => {
    setOpen((value) => !value);
  };

  return (
    <div
      ref={box}
      className="island"
      data-testid="attention-island"
      data-session-id={first.id}
      data-sessions={queue.map((session) => session.id).join(" ")}
      data-open={open || undefined}
    >
      <button
        ref={main}
        type="button"
        className="island-main"
        data-testid="attention-island-button"
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-controls={open ? popoverId : undefined}
        aria-label={`Waiting for you: ${label}`}
        title={label}
        onClick={toggle}
      >
        {view && <StatusIcon status={view.icon} decorative />}
        <span className="island-who" dir="auto">
          {first.title}
        </span>
        <span className="island-what">
          {what.text}
          {what.code !== null && (
            <>
              {" "}
              <code dir="auto">{what.code}</code>
            </>
          )}
        </span>
        {others > 0 && (
          <span key={others} className="island-more" data-testid="attention-island-more">
            +{others}
          </span>
        )}
      </button>
      <span className="island-divider" aria-hidden="true" />
      <button
        type="button"
        className="island-chevron"
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-label="Show every session waiting for you"
        title="Show every session waiting for you"
        onClick={toggle}
      >
        <ChevronDownIcon size={12} />
      </button>
      {open && (
        <WaitingPopover
          id={popoverId}
          queue={queue}
          anchor={main}
          container={box}
          onClose={() => {
            setOpen(false);
          }}
        />
      )}
    </div>
  );
}

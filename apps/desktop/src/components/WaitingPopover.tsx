import {
  type KeyboardEvent,
  type RefObject,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

import { viewAgent } from "../attention/agent";
import {
  type PermissionChoice,
  type PermissionOption,
  type PermissionPrompt,
  toolName,
} from "../attention/permissionPrompt";
import { StatusIcon } from "../icons/StatusIcon";
import type { Session } from "../lib/ipc";
import { springIn } from "../theme/motion";
import { useNow } from "../workspace/clock";
import { useShortcut, useWorkbench } from "../workspace/context";
import { relativeTime } from "../workspace/describe";
import { usePermissionPrompt } from "./usePermissionPrompt";

interface WaitingPopoverProps {
  id: string;
  /** The sessions that wait, the one waiting longest first. */
  queue: Session[];
  /** The button that opened it: the focus goes back there on Escape. */
  anchor: RefObject<HTMLElement | null>;
  /** The island: a press in it is left to its buttons, which toggle. */
  container: RefObject<HTMLElement | null>;
  onClose: () => void;
}

/**
 * "Waiting for You": every session that needs the user, from the island,
 * in a popover with an arrow that springs from it. A dialog, not modal:
 * it opens with the focus on the default button of the first session,
 * closes with Escape (the focus goes back to the island), a press
 * elsewhere, or the focus leaving it.
 *
 * - A permission shows what is asked, as the session's screen shows it,
 *   with Deny, Always Allow… (when Claude Code offers "don't ask again")
 *   and Allow, the default button: Return presses it.
 * - A question offers Open Session and Reply….
 * - A sign-in offers Open Session.
 *
 * Nothing is answered without a click or Return on a button, and an answer
 * is only typed if the session still shows the prompt that was shown here
 * (`Workbench.answerPermission`).
 */
export function WaitingPopover({ id, queue, anchor, container, onClose }: WaitingPopoverProps) {
  const workbench = useWorkbench();
  const box = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);
  const activity = useShortcut("openActivity");
  const next = useShortcut("jumpToWaitingSession");

  useEffect(() => {
    close.current = onClose;
  });

  useLayoutEffect(() => {
    const element = box.current;
    if (!element) return;
    springIn(element);
    (element.querySelector<HTMLElement>("[data-default]") ?? element).focus();
  }, []);

  // The focused button went away (it was answered, or the list changed
  // under it): the popover keeps the keyboard, on no button, so that a
  // second Return never lands on a request the user did not look at.
  useEffect(() => {
    const focused = document.activeElement;
    if (focused === null || focused === document.body) box.current?.focus();
  });

  useEffect(() => {
    const onPointer = (event: PointerEvent) => {
      const target = event.target as Node;
      if (box.current?.contains(target) || container.current?.contains(target)) return;
      close.current();
    };
    window.addEventListener("pointerdown", onPointer, true);
    return () => {
      window.removeEventListener("pointerdown", onPointer, true);
    };
  }, [container]);

  const dismiss = () => {
    onClose();
    anchor.current?.focus();
  };

  // Return presses the default button because it has the focus when the
  // popover opens; Escape closes it from anywhere in it.
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    dismiss();
  };

  return (
    <div
      ref={box}
      id={id}
      role="dialog"
      aria-labelledby={`${id}-title`}
      className="waiting-popover"
      data-testid="waiting-popover"
      tabIndex={-1}
      onKeyDown={onKeyDown}
      onBlur={(event) => {
        const to = event.relatedTarget as Node | null;
        if (to === null) return;
        if (box.current?.contains(to) || container.current?.contains(to)) return;
        onClose();
      }}
    >
      <span className="waiting-popover-arrow" aria-hidden="true" />
      <header className="waiting-popover-header">
        <h2 id={`${id}-title`}>Waiting for You</h2>
        <span className="waiting-popover-count" aria-label={`${String(queue.length)} sessions`}>
          {queue.length}
        </span>
      </header>
      <ul className="waiting-list">
        {queue.map((session, index) => (
          <WaitingItem
            key={session.id}
            session={session}
            first={index === 0}
            onOpen={(reply) => {
              onClose();
              void workbench.activate(session.id).then(() => {
                if (reply) workbench.terminals.get(session.id)?.focus();
              });
            }}
          />
        ))}
      </ul>
      <footer className="waiting-popover-footer">
        <button
          type="button"
          className="link-button"
          data-testid="waiting-show-activity"
          onClick={() => {
            onClose();
            workbench.openActivity();
          }}
        >
          Show All Activity {activity && <kbd>{activity}</kbd>}
        </button>
        <button
          type="button"
          className="link-button"
          data-testid="waiting-next"
          onClick={() => {
            onClose();
            void workbench.jumpToWaiting();
          }}
        >
          Next Waiting {next && <kbd>{next}</kbd>}
        </button>
      </footer>
    </div>
  );
}

function WaitingItem({
  session,
  first,
  onOpen,
}: {
  session: Session;
  /** The session waiting longest: its default button takes Return. */
  first: boolean;
  onOpen: (reply: boolean) => void;
}) {
  const now = useNow();
  const view = viewAgent(session.agent);
  const prompt = usePermissionPrompt(session);
  if (!view) return null;
  const since = view.waitingSince ?? view.since;
  const branch = session.git ? (session.git.branch ?? session.git.commit) : null;
  const meta = [session.project.name, branch, since === null ? null : relativeTime(now, since)]
    .filter((part) => part !== null)
    .join(" · ");

  return (
    <li
      className="waiting-item"
      data-testid="waiting-item"
      data-session-id={session.id}
      data-wait={view.icon}
    >
      <StatusIcon status={view.icon} decorative />
      <div className="waiting-item-body">
        <div className="waiting-item-title" dir="auto">
          {session.title}
        </div>
        <div className="waiting-item-meta" dir="auto">
          {meta}
        </div>
        {view.icon === "waitingForPermission" && prompt ? (
          <PermissionRequest
            // Another prompt starts afresh: nothing confirmed for the old one.
            key={prompt.signature}
            session={session}
            prompt={prompt}
            first={first}
            onOpen={() => {
              onOpen(false);
            }}
          />
        ) : (
          <OtherWait view={view.icon} first={first} onOpen={onOpen} />
        )}
      </div>
    </li>
  );
}

/** A wait the window cannot answer: the user goes to the session. */
function OtherWait({
  view,
  first,
  onOpen,
}: {
  view: string;
  first: boolean;
  onOpen: (reply: boolean) => void;
}) {
  const text =
    view === "waitingForPermission"
      ? "Asks for a permission. Open the session to see what it asks."
      : view === "waitingForAuth"
        ? "Waiting for you to sign in."
        : "Waiting for your answer.";
  const question = view === "waitingForInput";
  return (
    <>
      <p className="waiting-item-text">{text}</p>
      <div className="waiting-item-buttons">
        <button
          type="button"
          className="push-button"
          data-default={(first && !question) || undefined}
          data-testid="waiting-open"
          onClick={() => {
            onOpen(false);
          }}
        >
          Open Session
        </button>
        {question && (
          <button
            type="button"
            className="push-button push-button-default"
            data-default={first || undefined}
            data-testid="waiting-reply"
            onClick={() => {
              onOpen(true);
            }}
          >
            Reply…
          </button>
        )}
      </div>
    </>
  );
}

/**
 * A permission prompt read from the screen of the session: what is asked,
 * exactly as Claude Code shows it, and the buttons that answer it.
 */
function PermissionRequest({
  session,
  prompt,
  first,
  onOpen,
}: {
  session: Session;
  prompt: PermissionPrompt;
  first: boolean;
  onOpen: () => void;
}) {
  const workbench = useWorkbench();
  const [confirmAlways, setConfirmAlways] = useState(false);
  const [sent, setSent] = useState<PermissionOption | null>(null);
  const [busy, setBusy] = useState(false);
  const optionOf = (choice: PermissionChoice) =>
    prompt.options.find((option) => option.choice === choice);
  const always = optionOf("always");
  const allow = optionOf("allow");
  const deny = optionOf("deny");

  const answer = async (choice: PermissionChoice) => {
    if (busy) return;
    setBusy(true);
    const result = await workbench.answerPermission(session.id, prompt, choice);
    setBusy(false);
    if (result === "sent") setSent(optionOf(choice) ?? null);
    else onOpen();
  };

  return (
    <>
      <div className="waiting-request" data-testid="waiting-request">
        <span className="waiting-request-tool">{toolName(prompt)}</span>
        {prompt.detail !== null && (
          <code className="waiting-request-detail" dir="auto" data-testid="waiting-request-detail">
            {prompt.detail}
          </code>
        )}
      </div>
      {sent ? (
        <p className="waiting-item-text" role="status" data-testid="waiting-sent">
          Answered “{sent.label}”.
        </p>
      ) : confirmAlways && always ? (
        <>
          <p className="waiting-item-text" data-testid="waiting-always-confirm">
            Claude Code will not ask again: “{always.label}”
          </p>
          <div className="waiting-item-buttons">
            <button
              type="button"
              className="push-button"
              onClick={() => {
                setConfirmAlways(false);
              }}
            >
              Cancel
            </button>
            <button
              type="button"
              className="push-button push-button-default"
              data-default={first || undefined}
              data-testid="waiting-always-confirm-button"
              disabled={busy}
              title={`Answers “${always.label}” in the session`}
              onClick={() => void answer("always")}
            >
              Always Allow
            </button>
          </div>
        </>
      ) : (
        <div className="waiting-item-buttons">
          {deny && (
            <button
              type="button"
              className="push-button"
              data-testid="waiting-deny"
              disabled={busy}
              title={`Answers “${deny.label}” in the session`}
              onClick={() => void answer("deny")}
            >
              Deny
            </button>
          )}
          {always && (
            <button
              type="button"
              className="push-button"
              data-testid="waiting-always"
              disabled={busy}
              title={`Shows what “${always.label}” allows, to confirm it`}
              onClick={() => {
                setConfirmAlways(true);
              }}
            >
              Always Allow…
            </button>
          )}
          {allow && (
            <button
              type="button"
              className="push-button push-button-default"
              data-default={first || undefined}
              data-testid="waiting-allow"
              disabled={busy}
              title={`Answers “${allow.label}” in the session`}
              aria-label={
                prompt.detail === null
                  ? `Allow: ${prompt.tool}`
                  : `Allow ${toolName(prompt)}: ${prompt.detail}`
              }
              onClick={() => void answer("allow")}
            >
              Allow
            </button>
          )}
        </div>
      )}
    </>
  );
}

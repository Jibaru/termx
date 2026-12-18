import {
  type KeyboardEvent,
  type RefObject,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";

import { agentLabel } from "../agents/identity";
import { viewAgent } from "../attention/agent";
import {
  type PermissionChoice,
  type PermissionOption,
  type ReadPrompt,
} from "../attention/permissionPrompt";
import { StatusIcon } from "../icons/StatusIcon";
import type { Session } from "../lib/ipc";
import { useArmed } from "../lib/useArmed";
import { springIn } from "../theme/motion";
import { useNow } from "../workspace/clock";
import { useAgentDisplay, useShortcut, useWorkbench } from "../workspace/context";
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
 * in a popover with an arrow that springs from it. A dialog, not modal: it
 * opens with the focus on itself, on no button, and closes with Escape
 * (the focus goes back to the island), a press elsewhere, or the focus
 * leaving it.
 *
 * - A permission shows the whole prompt, exactly as the session's screen
 *   shows it, with Deny, Always Allow… (when Claude Code offers "don't ask
 *   again") and Allow. Allow and Always Allow are disabled for a moment
 *   after the popover opens or the prompt changes (`PermissionRequest`).
 * - A question offers Open Session and Reply….
 * - A sign-in offers Open Session.
 *
 * Nothing is answered without a click, or Return on a button the user went
 * to, and an answer is only typed if the session still shows the prompt
 * that was shown here (`Workbench.answerPermission`).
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
    // The popover takes the keyboard, on no button: Return answers nothing
    // until the user goes to a button (Tab), and Allow, which stays disabled
    // for a moment, is never pressed by a Return meant for something else.
    element.focus();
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

  // Escape closes it from anywhere in it. A held Return (its repeats) does
  // nothing: an answer takes a press of its own.
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    dismiss();
  };
  const onKeyDownCapture = (event: KeyboardEvent) => {
    if (event.key === "Enter" && event.repeat) {
      event.preventDefault();
      event.stopPropagation();
    }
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
      onKeyDownCapture={onKeyDownCapture}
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
  const agentDisplay = useAgentDisplay();
  const view = viewAgent(session.agent);
  const prompt = usePermissionPrompt(session);
  if (!view) return null;
  const since = view.waitingSince ?? view.since;
  const branch = session.git ? (session.git.branch ?? session.git.commit) : null;
  const agent = agentLabel(session, agentDisplay);
  const meta = [
    session.project.name,
    agent?.name ?? null,
    branch,
    since === null ? null : relativeTime(now, since),
  ]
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
 * A permission prompt read from the screen of the session: the whole of it,
 * exactly as Claude Code shows it (what the answer is compared with when
 * the screen is read again), and the buttons that answer it.
 *
 * Allow, Always Allow… and its confirmation stay disabled for
 * `ARMING_DELAY_MS` after the popover opens, after the prompt changes, after
 * Always Allow… asks for its confirmation, and
 * until the screen has been still for `SETTLE_MS`, so that a click or a
 * Return meant for something else never answers it.
 */
function PermissionRequest({
  session,
  prompt,
  first,
  onOpen,
}: {
  session: Session;
  prompt: ReadPrompt;
  first: boolean;
  onOpen: () => void;
}) {
  const workbench = useWorkbench();
  const [confirmAlways, setConfirmAlways] = useState(false);
  const [sent, setSent] = useState<PermissionOption | null>(null);
  const [busy, setBusy] = useState(false);
  // Disarmed again on each step: the confirmation of Always Allow waits too.
  const armed = useArmed(
    `${confirmAlways ? "confirm" : "ask"}\u0000${prompt.settled ? "" : "unsettled\u0000"}${prompt.signature}`,
  );
  const optionOf = (choice: PermissionChoice) =>
    prompt.options.find((option) => option.choice === choice);
  const always = optionOf("always");
  const allow = optionOf("allow");
  const deny = optionOf("deny");
  const waitTitle = "Read the request first: this button is ready in a moment.";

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
      <pre
        className="waiting-request"
        data-testid="waiting-request"
        tabIndex={0}
        aria-label={`What Claude Code asks: ${prompt.text}`}
      >
        {prompt.text}
      </pre>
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
              disabled={busy || !armed}
              title={armed ? `Answers “${always.label}” in the session` : waitTitle}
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
              disabled={busy || !armed}
              title={armed ? `Shows what “${always.label}” allows, to confirm it` : waitTitle}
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
              data-armed={armed || undefined}
              disabled={busy || !armed}
              title={armed ? `Answers “${allow.label}” in the session` : waitTitle}
              aria-label={`Allow: ${prompt.summary ?? prompt.tool}`}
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

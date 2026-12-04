import { useEffect, useState, useSyncExternalStore } from "react";

import type { PendingSend } from "../claude/sendRequests";
import { useWorkbench } from "../workspace/context";

/** How keys read in the prompt. */
const KEY_LABELS: Record<string, string> = {
  enter: "Enter",
  tab: "Tab",
  "shift+tab": "Shift+Tab",
  escape: "Escape",
  backspace: "Backspace",
  up: "Up",
  down: "Down",
  right: "Right",
  left: "Left",
  "ctrl+c": "Ctrl+C",
  "ctrl+d": "Ctrl+D",
};

function keyLabel(key: string): string {
  return KEY_LABELS[key] ?? key;
}

/** Seconds left until `expiresAt`, ticking while shown. */
function useSecondsLeft(expiresAt: number): number {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const timer = setInterval(() => {
      setNow(Date.now());
    }, 1000);
    return () => {
      clearInterval(timer);
    };
  }, []);
  return Math.max(0, Math.ceil((expiresAt - now) / 1000));
}

function SendPrompt({ pending }: { pending: PendingSend }) {
  const workbench = useWorkbench();
  const { request } = pending;
  const seconds = useSecondsLeft(pending.expiresAt);
  const from = request.callerTitle ?? "A program";
  const answer = (allow: boolean) => {
    void workbench.sends.answer(request.id, allow);
  };
  return (
    <section
      className="send-request"
      role="alertdialog"
      aria-label={`Type into ${request.sessionTitle}?`}
      data-testid="send-request"
    >
      <p className="send-request-title">
        <strong>{from}</strong> wants to type into <strong>{request.sessionTitle}</strong>
      </p>
      {request.text !== "" && (
        <pre className="send-request-text" data-testid="send-request-text">
          {request.text}
        </pre>
      )}
      {request.keys.length > 0 && (
        <p className="send-request-keys" data-testid="send-request-keys">
          {request.text !== "" ? "then presses " : "presses "}
          {request.keys.map(keyLabel).join(", ")}
        </p>
      )}
      <div className="send-request-actions">
        <span className="send-request-time">Denied in {seconds} s</span>
        <button
          type="button"
          className="button button-small"
          data-testid="send-request-deny"
          onClick={() => {
            answer(false);
          }}
        >
          Deny
        </button>
        <button
          type="button"
          className="button button-primary button-small"
          data-testid="send-request-allow"
          onClick={() => {
            answer(true);
          }}
        >
          Allow
        </button>
      </div>
    </section>
  );
}

/**
 * What programs ask to type into sessions (`send_to_session`), in a corner
 * of the window: the session, the exact text and keys, Allow and Deny. It
 * blocks nothing and takes no focus, so a key typed in a terminal never
 * answers it; no answer in time is a no.
 */
export function SendRequests() {
  const workbench = useWorkbench();
  const store = workbench.sends;
  const pending = useSyncExternalStore(store.subscribe, store.getView);
  if (pending.length === 0) return null;
  return (
    <div className="send-requests" data-testid="send-requests">
      {pending.map((item) => (
        <SendPrompt key={item.request.id} pending={item} />
      ))}
    </div>
  );
}

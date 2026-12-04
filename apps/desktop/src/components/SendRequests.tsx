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

/** How long Allow does nothing once the prompts appear or move. */
export const ALLOW_DELAY_MS = 1000;

const KIND_LABELS: Record<string, string> = {
  claude: "Claude Code",
  shell: "shell",
  background: "background command",
};

function SendPrompt({ pending, armed }: { pending: PendingSend; armed: boolean }) {
  const workbench = useWorkbench();
  const { request } = pending;
  const seconds = useSecondsLeft(pending.expiresAt);
  const verified = request.callerId !== null;
  const characters = Array.from(request.text).length;
  const lines = request.text === "" ? 0 : request.text.split("\n").length;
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
        {verified ? (
          <strong data-testid="send-request-from">{request.callerTitle ?? request.callerId}</strong>
        ) : (
          <strong className="send-request-unverified" data-testid="send-request-from">
            Unverified program
          </strong>
        )}{" "}
        wants to type into <strong>{request.sessionTitle}</strong>
      </p>
      <p className="send-request-target" data-testid="send-request-target">
        {request.sessionId} · {KIND_LABELS[request.sessionKind] ?? request.sessionKind} in{" "}
        {request.sessionProject}
      </p>
      {request.text !== "" && (
        <>
          <pre className="send-request-text" data-testid="send-request-text">
            {request.text}
          </pre>
          <p className="send-request-count" data-testid="send-request-count">
            {characters} {characters === 1 ? "character" : "characters"}, {lines}{" "}
            {lines === 1 ? "line" : "lines"}
          </p>
        </>
      )}
      {request.keys.length > 0 && (
        <p className="send-request-keys" data-testid="send-request-keys">
          {request.text !== "" ? "then presses " : "presses "}
          {request.keys.map(keyLabel).join(", then ")}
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
          disabled={!armed}
          aria-disabled={!armed}
          onClick={() => {
            if (armed) answer(true);
          }}
        >
          Allow
        </button>
      </div>
    </section>
  );
}

/**
 * Whether Allow may be clicked: not until {@link ALLOW_DELAY_MS} after the
 * prompts appeared or changed, so that a click meant for what was there
 * before never allows a send.
 */
function useArmed(key: string): boolean {
  const [armedKey, setArmedKey] = useState<string | null>(null);
  useEffect(() => {
    const timer = setTimeout(() => {
      setArmedKey(key);
    }, ALLOW_DELAY_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [key]);
  return armedKey === key;
}

/**
 * What programs ask to type into sessions (`send_to_session`), in a corner
 * of the window: who asks (as termx found it, or "Unverified program"), the
 * session with its identifier, kind and project, the whole text with its
 * length, and the keys, then Allow and Deny. It blocks nothing and takes no
 * focus, so a key typed in a terminal never answers it, and Allow does
 * nothing for a moment after the prompts appear or move; no answer in time
 * is a no.
 */
export function SendRequests() {
  const workbench = useWorkbench();
  const store = workbench.sends;
  const pending = useSyncExternalStore(store.subscribe, store.getView);
  const armed = useArmed(pending.map((item) => item.request.id).join(","));
  if (pending.length === 0) return null;
  return (
    <div className="send-requests" data-testid="send-requests">
      {pending.map((item) => (
        <SendPrompt key={item.request.id} pending={item} armed={armed} />
      ))}
    </div>
  );
}

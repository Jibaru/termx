import { useEffect, useState, useSyncExternalStore } from "react";

import type { PendingSend, PendingSkillSetup } from "../claude/sendRequests";
import { ARMING_DELAY_MS, useArmed } from "../lib/useArmed";
import { useWorkbench } from "../workspace/context";
import { ClaudeChanges } from "./ClaudeIntegration";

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
export const ALLOW_DELAY_MS = ARMING_DELAY_MS;

const KIND_LABELS: Record<string, string> = {
  claude: "Claude Code",
  shell: "shell",
  background: "background command",
};

function SendPrompt({ pending, armed }: { pending: PendingSend; armed: boolean }) {
  const workbench = useWorkbench();
  const { request } = pending;
  const characters = Array.from(request.text).length;
  const lines = request.text === "" ? 0 : request.text.split("\n").length;
  return (
    <section
      className="send-request"
      role="alertdialog"
      aria-label={`Type into ${request.sessionTitle}?`}
      data-testid="send-request"
    >
      <p className="send-request-title">
        <Caller
          callerId={request.callerId}
          callerTitle={request.callerTitle}
          testId="send-request-from"
        />{" "}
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
      <Answers
        expiresAt={pending.expiresAt}
        armed={armed}
        testId="send-request"
        onAnswer={(allow) => {
          void workbench.sends.answer(request.id, allow);
        }}
      />
    </section>
  );
}

/** Who asks, as termx found it, or "Unverified program". */
function Caller({
  callerId,
  callerTitle,
  testId,
}: {
  callerId: string | null;
  callerTitle: string | null;
  testId: string;
}) {
  return callerId !== null ? (
    <strong data-testid={testId}>{callerTitle ?? callerId}</strong>
  ) : (
    <strong className="send-request-unverified" data-testid={testId}>
      Unverified program
    </strong>
  );
}

/** Deny and Allow, with the time left. */
function Answers({
  expiresAt,
  armed,
  testId,
  onAnswer,
}: {
  expiresAt: number;
  armed: boolean;
  testId: string;
  onAnswer: (allow: boolean) => void;
}) {
  const seconds = useSecondsLeft(expiresAt);
  return (
    <div className="send-request-actions">
      <span className="send-request-time">Denied in {seconds} s</span>
      <button
        type="button"
        className="push-button"
        data-testid={`${testId}-deny`}
        onClick={() => {
          onAnswer(false);
        }}
      >
        Deny
      </button>
      <button
        type="button"
        className="push-button push-button-default"
        data-testid={`${testId}-allow`}
        disabled={!armed}
        aria-disabled={!armed}
        onClick={() => {
          if (armed) onAnswer(true);
        }}
      >
        Allow
      </button>
    </div>
  );
}

/** A program asks to install or remove the plugin of termx in Claude Code. */
function SkillPrompt({ pending, armed }: { pending: PendingSkillSetup; armed: boolean }) {
  const workbench = useWorkbench();
  const { request } = pending;
  const installs = request.action === "setup";
  const what = installs
    ? "install the termx plugin for Claude Code"
    : "remove the termx plugin from Claude Code";
  return (
    <section
      className="send-request skill-request"
      role="alertdialog"
      aria-label={installs ? "Install the termx plugin?" : "Remove the termx plugin?"}
      data-testid="skill-request"
    >
      <p className="send-request-title" data-testid="skill-request-title">
        <Caller
          callerId={request.callerId}
          callerTitle={request.callerTitle}
          testId="skill-request-from"
        />{" "}
        wants to {what}
      </p>
      {request.callerId !== null && (
        <p className="send-request-target" data-testid="skill-request-caller">
          {request.callerId} ·{" "}
          {KIND_LABELS[request.callerKind ?? ""] ?? request.callerKind ?? "session"}
        </p>
      )}
      {request.changes.length > 0 ? (
        <ClaudeChanges changes={request.changes} testId="skill-request-changes" />
      ) : (
        <p className="send-request-target">Nothing would change.</p>
      )}
      <p className="send-request-target skill-request-note" data-testid="skill-request-note">
        {installs
          ? "Nothing is written, in Claude Code's settings or elsewhere, unless you choose Allow."
          : "Nothing is removed unless you choose Allow."}
      </p>
      <Answers
        expiresAt={pending.expiresAt}
        armed={armed}
        testId="skill-request"
        onAnswer={(allow) => {
          void workbench.skills.answer(request.id, allow);
        }}
      />
    </section>
  );
}

/**
 * What programs ask for and the user answers, in a corner of the window:
 * installs and removals of the plugin (the change list, file by file), and
 * text to type into sessions (`send_to_session`: the session with its
 * identifier, kind and project, the whole text with its length, and the
 * keys). Each says who asks (as termx found it, or "Unverified program"),
 * then Deny and Allow. It blocks nothing and takes no focus, so a key typed
 * in a terminal never answers it, and Allow does nothing for a moment after
 * the prompts appear or move; no answer in time is a no.
 */
export function SendRequests() {
  const workbench = useWorkbench();
  const sends = useSyncExternalStore(workbench.sends.subscribe, workbench.sends.getView);
  const skills = useSyncExternalStore(workbench.skills.subscribe, workbench.skills.getView);
  const armed = useArmed(
    [
      ...skills.map((item) => `skill-${String(item.request.id)}`),
      ...sends.map((item) => `send-${String(item.request.id)}`),
    ].join(","),
  );
  if (sends.length === 0 && skills.length === 0) return null;
  return (
    <div className="send-requests" data-testid="send-requests">
      {skills.map((item) => (
        <SkillPrompt key={`skill-${String(item.request.id)}`} pending={item} armed={armed} />
      ))}
      {sends.map((item) => (
        <SendPrompt key={`send-${String(item.request.id)}`} pending={item} armed={armed} />
      ))}
    </div>
  );
}

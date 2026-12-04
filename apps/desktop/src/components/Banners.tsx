import { useEffect, useState } from "react";

import { describeDiagnostic } from "../config/describe";
import type { ConfigChangeOp, McpApproved } from "../lib/ipc";
import { useArmed } from "../lib/useArmed";
import { useConfigView, useUi, useWorkbench, useWorkspace } from "../workspace/context";
import { persistenceMessage } from "../workspace/describe";
import { CloseIcon, InfoIcon, WarningIcon } from "../icons/glyphs";

/**
 * A strip that stays for as long as the workspace is not saved: saving
 * fails (a full disk), or another termx owns the state. It cannot be
 * dismissed, and it takes one line.
 */
export function PersistenceBanner() {
  const workspace = useWorkspace();
  if (!workspace) return null;
  const message = persistenceMessage(workspace.persistence);
  if (message === null) return null;
  return (
    <div
      className="banner"
      data-tone={workspace.persistence.mode === "failing" ? "error" : "warn"}
      data-testid="persistence-warning"
      role="status"
    >
      <WarningIcon className="banner-icon" />
      <span className="banner-text" title={message}>
        {message}
      </span>
    </div>
  );
}

/**
 * Says that `config.toml` (or its theme) has an error, and that termx keeps
 * the settings it had; or that something in it is ignored. Dismissed, it
 * stays away until the problems change. Fixing the file makes it go.
 */
export function ConfigBanner() {
  const workbench = useWorkbench();
  const view = useConfigView();
  const [dismissed, setDismissed] = useState<string | null>(null);
  if (!view) return null;
  const errors = view.errors;
  // Contrast is for the settings to say: the theme was chosen on purpose.
  const warnings = view.warnings.filter((warning) => warning.kind !== "contrast");
  const shown = errors.length > 0 ? errors : warnings;
  const first = shown[0];
  if (!first) return null;
  const key = JSON.stringify(shown);
  if (dismissed === key) return null;
  const error = errors.length > 0;
  const more = shown.length > 1 ? ` (and ${String(shown.length - 1)} more)` : "";
  const lead = error
    ? "The configuration has an error; termx keeps the previous settings."
    : "Something in the configuration is ignored.";
  const detail = `${describeDiagnostic(first)}${more}`;
  return (
    <div
      className="banner"
      data-tone={error ? "error" : "warn"}
      data-testid="config-banner"
      role={error ? "alert" : "status"}
    >
      <WarningIcon className="banner-icon" />
      <span className="banner-text" title={`${lead} ${detail}`}>
        {lead} <span className="banner-detail">{detail}</span>
      </span>
      <button
        type="button"
        className="button button-small"
        data-testid="config-banner-open"
        onClick={workbench.openConfigFile}
      >
        Open config
      </button>
      <button
        type="button"
        className="icon-button"
        aria-label="Dismiss"
        title="Dismiss"
        onClick={() => {
          setDismissed(key);
        }}
      >
        <CloseIcon />
      </button>
    </div>
  );
}

/**
 * Says that sessions were restored from the last run and do not run, with
 * a button that resumes them all. Not modal: each one can also be resumed
 * on its own, or left alone.
 */
export function RestoreBanner() {
  const workbench = useWorkbench();
  const ui = useUi();
  // Read again whenever the workspace changes.
  useWorkspace();
  const waiting = workbench.waitingRestored();
  if (ui.restoreDismissed || waiting.length === 0) return null;
  const count = waiting.length;
  return (
    <div className="banner" data-tone="info" data-testid="restore-banner" role="status">
      <InfoIcon className="banner-icon" />
      <span className="banner-text">
        {count === 1
          ? "1 session was restored from the last run and is not running."
          : `${String(count)} sessions were restored from the last run and are not running.`}
      </span>
      <button
        type="button"
        className="button button-primary button-small"
        data-testid="resume-all"
        onClick={workbench.resumeAll}
      >
        {count === 1 ? "Resume" : "Resume all"}
      </button>
      <button
        type="button"
        className="icon-button"
        aria-label="Dismiss"
        title="Dismiss"
        onClick={workbench.dismissRestore}
      >
        <CloseIcon />
      </button>
    </div>
  );
}

/**
 * `config.toml` turns on something of `mcp.*` (typing into other sessions,
 * reading every session) that the user did not set in Settings: written by
 * hand, by a program, or by Claude editing the file. It does not count
 * until the user confirms it here; Keep off sets it back.
 */
export function McpConfirmBanner() {
  const workbench = useWorkbench();
  const view = useConfigView();
  const backend = workbench.claude.backend;
  const [approved, setApproved] = useState<McpApproved | null>(null);
  const generation = view?.generation;
  useEffect(() => {
    let current = true;
    backend
      .mcpApproval()
      .then((answer) => {
        if (current) setApproved(answer);
      })
      .catch(() => {
        // No integration: nothing to confirm.
      });
    return () => {
      current = false;
    };
  }, [backend, generation]);
  const mcp = view?.effective.config.mcp;
  // What the user is shown, and confirms: nothing else.
  const shown: McpApproved = {
    allowSend: mcp?.allow_send ?? false,
    readAll: mcp?.read_scope === "all",
  };
  const armed = useArmed(`${JSON.stringify(shown)}:${String(generation)}`);
  if (!mcp || !approved) return null;
  const sends = shown.allowSend && !approved.allowSend;
  const everything = shown.readAll && !approved.readAll;
  if (!sends && !everything) return null;
  const what = [
    sends ? "type into other sessions (asking you each time)" : null,
    everything ? "read every session, not only those of its project" : null,
  ]
    .filter((part) => part !== null)
    .join(", and ");
  const keepOff = () => {
    const changes: ConfigChangeOp[] = [];
    if (sends) changes.push({ op: "unset", key: "mcp.allow_send" });
    if (everything) changes.push({ op: "unset", key: "mcp.read_scope" });
    void workbench.config.set(changes).catch(() => undefined);
  };
  return (
    <div className="banner" data-tone="warn" data-testid="mcp-confirm-banner" role="alert">
      <WarningIcon className="banner-icon" />
      <span className="banner-text">
        config.toml lets Claude {what}. It was not set in Settings: it stays off until you allow it.
      </span>
      <button
        type="button"
        className="button button-small"
        data-testid="mcp-confirm-allow"
        disabled={!armed}
        aria-disabled={!armed}
        onClick={() => {
          if (!armed) return;
          void backend
            .mcpConfirm(shown)
            .then(() => backend.mcpApproval())
            .then(setApproved)
            .catch(() => undefined);
        }}
      >
        Allow
      </button>
      <button
        type="button"
        className="button button-primary button-small"
        data-testid="mcp-confirm-keep-off"
        onClick={keepOff}
      >
        Keep off
      </button>
    </div>
  );
}

/** How long a notice stays, unless dismissed earlier. */
const NOTICE_MS = 10_000;

/** What went wrong, in a corner of the window, for a few seconds. */
export function Notices() {
  const workbench = useWorkbench();
  const { notices } = useUi();

  useEffect(() => {
    const oldest = notices[0];
    if (!oldest) return;
    const timer = setTimeout(() => {
      workbench.dismissNotice(oldest.id);
    }, NOTICE_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [notices, workbench]);

  if (notices.length === 0) return null;
  return (
    <div className="notices" data-testid="notices">
      {notices.map((notice) => (
        <div key={notice.id} className="notice" role="alert">
          <WarningIcon className="notice-icon" tone="danger" />
          <span>{notice.text}</span>
          <button
            type="button"
            className="icon-button"
            aria-label="Dismiss"
            onClick={() => {
              workbench.dismissNotice(notice.id);
            }}
          >
            <CloseIcon />
          </button>
        </div>
      ))}
    </div>
  );
}

/** How long a hint stays on screen. */
export const HINT_MS = 2_500;

/**
 * A short, quiet hint at the bottom of the main area, such as "No session
 * needs you right now". Screen readers hear it through `LiveRegion`.
 */
export function Hint() {
  const workbench = useWorkbench();
  const { hint } = useUi();

  useEffect(() => {
    if (!hint) return;
    const timer = setTimeout(() => {
      workbench.dismissHint(hint.id);
    }, HINT_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [hint, workbench]);

  if (!hint) return null;
  return (
    <div className="hint" data-testid="hint" aria-hidden="true">
      {hint.text}
    </div>
  );
}

/**
 * What screen readers are told, politely, without moving the focus: a
 * session that starts to need the user, a hint.
 */
export function LiveRegion() {
  const { announcement } = useUi();
  return (
    <div className="visually-hidden" role="status" aria-live="polite" data-testid="live-region">
      {announcement && <span key={announcement.id}>{announcement.text}</span>}
    </div>
  );
}

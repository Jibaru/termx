import type { ReactNode } from "react";

import { describeIntegrationError } from "../claude/integration";
import type { ClaudeChange } from "../lib/ipc";
import {
  useClaudeIntegration,
  useNotificationPermission,
  useAlertSettings,
  useUi,
  useWorkbench,
} from "../workspace/context";
import { Glyph } from "../icons/Glyph";
import { InfoIcon, WarningIcon } from "../icons/glyphs";
import { Modal } from "./Modal";

/**
 * The Claude Code integration, from the user's side: the question asked
 * once (a banner that opens the setup dialog), the setup dialog with the
 * exact list of what changes, and a line in the sidebar footer that says
 * where it stands and offers to enable, update or repair it (removing it
 * is in the menu of the footer).
 */

/** Why termx installs nothing, by the status of the plugin. */
const REFUSALS = {
  conflict:
    "Another “termx” plugin entry exists in your Claude Code settings; termx won’t touch it.",
  blocked:
    "Your organisation’s managed settings disable hooks, so Claude Code does not run those of termx.",
} as const;

const WHAT_IT_DOES =
  "termx shows when each Claude session is working or needs you: a mark on its row, a list of the sessions waiting for you, and a notification when you are looking elsewhere.";

/**
 * Asks, once, whether to install the plugin: on the first launch where
 * Claude Code is found and the user was never asked. Not modal.
 */
export function ClaudeConsentBanner() {
  const workbench = useWorkbench();
  const ui = useUi();
  // Renders again when the integration changes.
  useClaudeIntegration();
  if (!workbench.claude.shouldAsk || ui.dialog.kind === "claudeSetup") return null;
  return (
    <div className="banner" data-tone="info" data-testid="claude-consent-banner" role="status">
      <InfoIcon className="banner-icon" />
      <span className="banner-text" title={WHAT_IT_DOES}>
        See which Claude session needs you: termx can show when each one is working or waiting.
      </span>
      <button
        type="button"
        className="button button-primary button-small"
        data-testid="claude-consent-open"
        onClick={workbench.openClaudeSetup}
      >
        Set up…
      </button>
      <button
        type="button"
        className="button button-small"
        data-testid="claude-consent-not-now"
        onClick={() => void workbench.declineClaude()}
      >
        Not now
      </button>
    </div>
  );
}

/**
 * The changes of a preview, one entry per file, in the order the files
 * first appear: several changes can touch the same file (settings.json
 * gets the marketplace and the enabled plugin).
 */
function groupByPath(changes: readonly ClaudeChange[]) {
  const groups = new Map<string, string[]>();
  for (const { path, description } of changes) {
    const descriptions = groups.get(path);
    if (descriptions) descriptions.push(description);
    else groups.set(path, [description]);
  }
  return [...groups].map(([path, descriptions]) => ({ path, descriptions }));
}

/** Every change, one entry per file, as text (never as markup). */
export function ClaudeChanges({
  changes,
  testId,
}: {
  changes: readonly ClaudeChange[];
  testId: string;
}) {
  return (
    <ul className="claude-changes" data-testid={testId}>
      {groupByPath(changes).map(({ path, descriptions }) => (
        <li key={path} className="claude-change">
          <code className="claude-change-path">{path}</code>
          {descriptions.length === 1 ? (
            <span className="claude-change-description">{descriptions[0]}</span>
          ) : (
            <ul className="claude-change-descriptions">
              {descriptions.map((description, index) => (
                // Two changes to one file may read alike: the position tells them apart.
                <li key={index} className="claude-change-description">
                  {description}
                </li>
              ))}
            </ul>
          )}
        </li>
      ))}
    </ul>
  );
}

/** What the plugin does and changes, with Install and Not now. */
export function ClaudeSetupDialog() {
  const workbench = useWorkbench();
  const { preview, operation } = useClaudeIntegration();
  const mode = workbench.claude.setupMode;
  const installing = operation.kind === "installing";
  const failed = operation.kind === "failed" && operation.during === "install" ? operation : null;
  const title =
    mode === "update"
      ? "Update the Claude Code integration"
      : mode === "repair"
        ? "Repair the Claude Code integration"
        : "Show Claude Code status in termx";
  const action = mode === "update" ? "Update" : mode === "repair" ? "Repair" : "Install";
  const progress =
    mode === "update" ? "Updating…" : mode === "repair" ? "Repairing…" : "Installing…";
  // Nothing is installed blind: only once the user saw what changes.
  const refusal = workbench.claude.refusal;
  const canInstall = preview.status === "ready" && !installing && refusal === null;

  return (
    <Modal
      title={title}
      testId="claude-setup-dialog"
      onClose={() => {
        if (!installing) workbench.closeDialog();
      }}
      describedBy="claude-setup-text"
    >
      <p className="modal-text" id="claude-setup-text">
        {mode === "update"
          ? "A newer version of the plugin of termx for Claude Code is available. Updating it changes:"
          : `${WHAT_IT_DOES} To do that, termx adds a small plugin to Claude Code, which changes:`}
      </p>
      {refusal !== null && (
        <p className="form-error" role="alert" data-testid="claude-refusal">
          termx cannot install the plugin. {REFUSALS[refusal]}
        </p>
      )}
      {preview.status === "loading" && (
        <p className="modal-text" role="status">
          Checking what would change…
        </p>
      )}
      {preview.status === "failed" && (
        <p className="form-error" role="alert">
          termx could not tell what would change: {preview.message}{" "}
          <button
            type="button"
            className="link-button"
            onClick={() => void workbench.claude.loadPreview()}
          >
            Retry
          </button>
        </p>
      )}
      {preview.status === "ready" && (
        <ClaudeChanges changes={preview.preview.changes} testId="claude-changes" />
      )}
      {preview.status === "ready" && (
        <p className="modal-text claude-note" data-testid="claude-note">
          {preview.preview.note ??
            "Existing hooks are kept; termx only adds the entries listed above."}{" "}
          You can remove them at any time, from the bottom of the sidebar.
        </p>
      )}
      {installing && (
        <p className="modal-text" role="status" data-testid="claude-installing">
          {progress}
        </p>
      )}
      {failed && (
        <p className="form-error" role="alert" data-testid="claude-install-error">
          {action} failed. {describeIntegrationError(failed.error)}
        </p>
      )}
      {mode === "install" && (
        <p className="modal-text claude-later" id="claude-later">
          Not now? You can enable it later from the sidebar.
        </p>
      )}
      <div className="modal-actions">
        <button
          type="button"
          className="button"
          data-testid="claude-not-now"
          data-autofocus
          aria-describedby={mode === "install" ? "claude-later" : undefined}
          disabled={installing}
          onClick={() => {
            if (mode === "install") void workbench.declineClaude();
            else workbench.closeDialog();
          }}
        >
          Not now
        </button>
        {refusal === null && (
          <button
            type="button"
            className="button button-primary"
            data-testid="claude-install"
            disabled={!canInstall}
            onClick={() => void workbench.installClaude()}
          >
            {installing ? progress : failed ? "Try again" : action}
          </button>
        )}
      </div>
    </Modal>
  );
}

/** Asks before removing the plugin. */
export function ClaudeRemoveDialog() {
  const workbench = useWorkbench();
  const { operation } = useClaudeIntegration();
  const removing = operation.kind === "removing";
  const failed = operation.kind === "failed" && operation.during === "remove" ? operation : null;
  return (
    <Modal
      title="Remove the Claude Code integration?"
      role="alertdialog"
      testId="claude-remove-dialog"
      onClose={() => {
        if (!removing) workbench.closeDialog();
      }}
      describedBy="claude-remove-text"
    >
      <p className="modal-text" id="claude-remove-text">
        termx removes its plugin from Claude Code. Sessions will no longer show whether they are
        working or need you. Your own hooks and settings are not touched.
      </p>
      {failed && (
        <p className="form-error" role="alert" data-testid="claude-remove-error">
          Removing failed. {describeIntegrationError(failed.error)}
        </p>
      )}
      <div className="modal-actions">
        <button
          type="button"
          className="button"
          data-autofocus
          disabled={removing}
          onClick={workbench.closeDialog}
        >
          Cancel
        </button>
        <button
          type="button"
          className="button button-danger"
          data-testid="claude-remove-confirm"
          disabled={removing}
          onClick={() => void workbench.removeClaude()}
        >
          {removing ? "Removing…" : "Remove"}
        </button>
      </div>
    </Modal>
  );
}

/** How the line of the footer tells the state of the integration. */
type LineTone = "ok" | "warning" | "danger" | "off";

const TONE_COLOUR: Record<LineTone, string> = {
  ok: "success",
  warning: "warning",
  danger: "danger",
  off: "muted",
};

/**
 * The state of the integration as a shape, in the language of the status
 * icons of the sessions: a check in a ring, a warning triangle, an octagon,
 * or a dashed ring while it is off.
 */
function IntegrationIcon({ tone, label }: { tone: LineTone; label: string }) {
  return (
    <Glyph
      shape={`claude-${tone}`}
      className="claude-status-icon"
      tone={TONE_COLOUR[tone]}
      size={12}
      label={label}
    >
      {tone === "ok" && (
        <>
          <circle cx="8" cy="8" r="6" />
          <path d="m5.25 8.25 1.9 1.9 3.6-4" />
        </>
      )}
      {tone === "warning" && (
        <>
          <path d="M8 1.75 14.5 13.5h-13Z" />
          <path d="M8 6v3.5" />
          <path d="M8 11.75h.01" strokeWidth="2" />
        </>
      )}
      {tone === "danger" && (
        <>
          <path d="M5.5 1.75h5l3.75 3.75v5l-3.75 3.75h-5L1.75 10.5v-5Z" />
          <path d="M8 4.75v3.75" />
          <path d="M8 11.25h.01" strokeWidth="2" />
        </>
      )}
      {tone === "off" && <circle cx="8" cy="8" r="6" strokeDasharray="2.4 2.3" />}
    </Glyph>
  );
}

/**
 * The version of the plugin, short: "plugin 2" for `0.1.0+plugin.2`, the
 * whole version otherwise. The tooltip of the line has it in full.
 */
function shortPluginVersion(version: string): string {
  const revision = /\+plugin\.(\d+)$/.exec(version);
  return revision ? `plugin ${revision[1] ?? ""}` : `v${version}`;
}

interface StatusLineProps {
  state: string;
  tone: LineTone;
  /** The state, in a word or two: the name of the icon. */
  label: string;
  /** Next to the name, dim. */
  detail?: string;
  /** The whole sentence, as the tooltip. */
  title: string;
  /** A problem the user should read, under the line. */
  problem?: { text: string; tone: "error" | "warn" };
  children?: ReactNode;
}

function StatusLine({ state, tone, label, detail, title, problem, children }: StatusLineProps) {
  return (
    <div className="claude-status" data-testid="claude-status" data-state={state}>
      <div className="claude-status-line">
        <span className="claude-status-summary" title={title}>
          <span className="claude-status-name">Claude Code</span>
          <IntegrationIcon tone={tone} label={label} />
          {detail && (
            <span
              className="claude-status-detail"
              // Read once: the icon already says it.
              aria-hidden={detail === label ? true : undefined}
            >
              {detail}
            </span>
          )}
        </span>
        {children}
      </div>
      {problem && (
        <p
          className="claude-status-text"
          data-tone={problem.tone}
          data-testid="claude-status-problem"
        >
          {problem.text}
        </p>
      )}
    </div>
  );
}

/** A small action at the end of the line. */
function LineAction({
  label,
  testId,
  ariaLabel,
  title,
  onClick,
}: {
  label: string;
  testId?: string;
  ariaLabel?: string;
  title?: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      className="line-action"
      data-testid={testId}
      aria-label={ariaLabel}
      title={title ?? ariaLabel}
      onClick={onClick}
    >
      {label}
    </button>
  );
}

/**
 * The second line of the sidebar footer: where the integration stands, in
 * a few words, and the one thing to do about it. A problem adds a line
 * under it; removing the plugin is in the menu of the footer. Nothing
 * while termx cannot tell.
 */
export function ClaudeStatus() {
  const workbench = useWorkbench();
  const { state } = useClaudeIntegration();
  if (state.status !== "ready") return null;
  const info = state.info;
  const checkAgain = (
    <LineAction label="Check again" onClick={() => void workbench.claude.load()} />
  );

  if (!info.claudeInstalled && info.plugin === "notInstalled") {
    return (
      <StatusLine
        state="claude-missing"
        tone="off"
        label="off"
        detail="not found"
        title="Claude Code status is off: Claude Code was not found on this computer. Install it to see when each session needs you."
      >
        {checkAgain}
      </StatusLine>
    );
  }

  switch (info.plugin) {
    case "installed":
      return (
        <StatusLine
          state="installed"
          tone="ok"
          label="installed"
          detail={info.version ? shortPluginVersion(info.version) : undefined}
          title={`Claude Code integration: installed${info.version ? ` v${info.version}` : ""}`}
        >
          <LineAction
            label="Configure"
            testId="claude-configure"
            ariaLabel="Configure termx with Claude"
            title="Configure termx with Claude: opens a Claude Code session in the folder of the termx configuration, where you can ask Claude to change fonts, themes or keys"
            onClick={() => void workbench.claude.configureWithClaude()}
          />
        </StatusLine>
      );
    case "outdated":
      return (
        <StatusLine
          state="outdated"
          tone="warning"
          label="update available"
          detail="update available"
          title={`Claude Code integration: an update is available${info.version ? ` (installed v${info.version})` : ""}`}
        >
          <LineAction
            label="Update…"
            testId="claude-update"
            ariaLabel="Update the Claude Code integration…"
            onClick={workbench.openClaudeSetup}
          />
        </StatusLine>
      );
    case "error":
      return (
        <StatusLine
          state="error"
          tone="danger"
          label="problem"
          detail="has a problem"
          title="Claude Code integration has a problem"
          problem={{
            tone: "error",
            text: info.error
              ? describeIntegrationError(info.error)
              : "termx cannot tell what is wrong.",
          }}
        >
          <LineAction
            label="Repair…"
            testId="claude-repair"
            ariaLabel="Repair the Claude Code integration…"
            onClick={workbench.openClaudeSetup}
          />
        </StatusLine>
      );
    case "conflict":
      return (
        <StatusLine
          state="conflict"
          tone="warning"
          label="off"
          detail="status is off"
          title="Claude Code status is off"
          problem={{ tone: "warn", text: REFUSALS.conflict }}
        >
          {checkAgain}
        </StatusLine>
      );
    case "blocked":
      return (
        <StatusLine
          state="blocked"
          tone="warning"
          label="not running"
          detail="not running"
          title="Claude Code integration: installed, but not running"
          problem={{ tone: "warn", text: `Installed, but not running. ${REFUSALS.blocked}` }}
        >
          {checkAgain}
        </StatusLine>
      );
    default:
      return (
        <StatusLine
          state="not-installed"
          tone="off"
          label="off"
          detail="status is off"
          title={WHAT_IT_DOES}
        >
          <LineAction
            label="Enable…"
            testId="claude-enable"
            ariaLabel="Enable Claude Code status…"
            title={WHAT_IT_DOES}
            onClick={workbench.openClaudeSetup}
          />
        </StatusLine>
      );
  }
}

/**
 * When to send OS notifications, and a test: the content of the popover of
 * the bell in the sidebar footer.
 */
export function NotificationSettingsPanel() {
  const workbench = useWorkbench();
  const settings = useAlertSettings();
  const { permission, test, cooling } = useNotificationPermission();
  const store = workbench.notificationPermission;
  const unavailable = test === "sending" || cooling;

  return (
    <div className="notification-toggles">
      <label className="toggle">
        <input
          type="checkbox"
          data-testid="notify-waiting"
          checked={settings.waiting.notify}
          onChange={(event) => {
            workbench.alertPrefs.set("waiting", { notify: event.target.checked });
          }}
        />
        When a session needs me
      </label>
      <label className="toggle">
        <input
          type="checkbox"
          data-testid="notify-done"
          checked={settings.done.notify}
          onChange={(event) => {
            workbench.alertPrefs.set("done", { notify: event.target.checked });
          }}
        />
        When it’s done
      </label>
      <label className="toggle">
        <input
          type="checkbox"
          data-testid="notify-error"
          checked={settings.error.notify}
          onChange={(event) => {
            workbench.alertPrefs.set("error", { notify: event.target.checked });
          }}
        />
        When it fails
      </label>
      <button
        type="button"
        className="link-button notification-more"
        data-testid="notify-more"
        onClick={() => {
          workbench.openSettings("alerts");
        }}
      >
        Badge and sounds…
      </button>
      <button
        type="button"
        className="button button-small notification-test"
        data-testid="notify-test"
        // Not `disabled`: the button keeps the focus, and Escape still
        // closes the popover.
        aria-disabled={unavailable}
        onClick={() => {
          if (!unavailable) void store.sendTest();
        }}
      >
        Send test notification
      </button>
      {permission === "unbundled" && (
        <p className="claude-status-text" data-tone="warn" data-testid="notify-unbundled">
          Development build: macOS shows its notifications on behalf of Terminal, if at all. Build
          termx.app to test them (see CONTRIBUTING.md).
        </p>
      )}
      <p className="claude-status-text" role="status" data-testid="notify-test-status">
        {test === "requested" && permission !== "denied"
          ? "Test notification requested — if nothing appears, check System Settings."
          : test === "failed" && permission !== "denied"
            ? "The test notification could not be sent."
            : ""}
      </p>
    </div>
  );
}

/**
 * Notifications that the system blocks: said in the footer itself, not
 * only in the popover, since nothing reaches the user meanwhile.
 */
export function NotificationsDenied() {
  const workbench = useWorkbench();
  const { permission } = useNotificationPermission();
  if (permission !== "denied") return null;
  return (
    <p className="footer-notice" data-tone="warn" data-testid="notify-denied">
      <WarningIcon size={12} className="footer-notice-icon" />
      <span>
        Notifications are off in System Settings —{" "}
        <button
          type="button"
          className="link-button"
          data-testid="notify-open-settings"
          onClick={() => void workbench.notificationPermission.openSettings()}
        >
          Open settings
        </button>
      </span>
    </p>
  );
}

import { useId, useRef, useState, useSyncExternalStore } from "react";

import { notifiesAtAll } from "../attention/alertPrefs";
import { canRemoveIntegration, notificationsAvailable } from "../claude/integration";
import { BellIcon, BellOffIcon, MoreIcon, UpdateIcon } from "../icons/glyphs";
import { type CoreVersionState, useCoreVersion } from "../lib/useCoreVersion";
import {
  useClaudeIntegration,
  useNotificationPermission,
  useAlertSettings,
  useSidebarSort,
  useWorkbench,
} from "../workspace/context";
import { ClaudeStatus, NotificationSettingsPanel, NotificationsDenied } from "./ClaudeIntegration";
import { useDiagnostics } from "../lib/useDiagnostics";
import { DiagnosticsMessage } from "./DiagnosticsActions";
import { Menu, type MenuItem } from "./Menu";
import { Popover } from "./Popover";

function describeCoreVersion(state: CoreVersionState): string {
  switch (state.status) {
    case "loading":
      return "core …";
    case "ready":
      return `core v${state.version}`;
    case "error":
      return "core version unavailable";
  }
}

/** The width the menu of the footer takes at least (`.menu` in styles.css). */
const MENU_WIDTH = 240;

/** Checks for a new version of termx; marked while one is waiting. */
function UpdateButton() {
  const workbench = useWorkbench();
  const store = workbench.updates;
  const { status } = useSyncExternalStore(store.subscribe, store.getView);
  const waiting = status.state === "ready" || status.state === "available" ? status : null;
  const label = waiting
    ? `Check for updates (termx ${waiting.version} is available)`
    : "Check for updates";
  return (
    <button
      type="button"
      className="icon-button footer-button"
      data-testid="check-for-updates"
      aria-label={label}
      title={label}
      data-badge={waiting ? "update" : undefined}
      onClick={() => void store.check()}
    >
      <UpdateIcon />
    </button>
  );
}

/** The bell: whether notifications are on, and the popover that sets them. */
function NotificationsButton() {
  const settings = useAlertSettings();
  const { permission } = useNotificationPermission();
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const popoverId = useId();
  const on = notifiesAtAll(settings);
  const blocked = permission === "denied";
  const label = `Notifications: ${on ? "on" : "off"}${blocked ? ", blocked in System Settings" : ""}`;

  return (
    <>
      <button
        ref={button}
        type="button"
        className="icon-button footer-button"
        data-testid="notifications-button"
        data-state={on ? "on" : "off"}
        aria-label={label}
        title={label}
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-controls={open ? popoverId : undefined}
        data-badge={blocked ? "warn" : undefined}
        onClick={() => {
          setOpen((value) => !value);
        }}
      >
        {on ? <BellIcon /> : <BellOffIcon />}
      </button>
      {open && (
        <Popover
          id={popoverId}
          label="Notifications"
          testId="notifications-popover"
          anchor={button}
          onClose={() => {
            setOpen(false);
          }}
        >
          <NotificationSettingsPanel />
        </Popover>
      )}
    </>
  );
}

/**
 * Where the Claude Code integration stands and a few buttons, on one
 * compact line under New Session (the name and version of termx are in the
 * tooltip of the menu and for screen readers), with a line more only for
 * what needs the user (notifications blocked, a problem with the integration, the
 * outcome of the diagnostics). The rest is behind the bell and the menu.
 */
export function SidebarFooter() {
  const coreVersion = useCoreVersion();
  const workbench = useWorkbench();
  const { state } = useClaudeIntegration();
  const diagnostics = useDiagnostics();
  const [menuAt, setMenuAt] = useState<{ x: number; y: number } | null>(null);
  const moreButton = useRef<HTMLButtonElement>(null);
  const info = state.status === "ready" ? state.info : null;
  const busy = diagnostics.status.kind === "busy";
  const sort = useSidebarSort();

  const items: MenuItem[] = [
    {
      label: "Sort: Manual",
      checked: sort === "manual",
      onSelect: () => void workbench.setSidebarSort("manual"),
      testId: "sort-manual",
    },
    {
      label: "Sort: Recently Used",
      checked: sort === "recent",
      onSelect: () => void workbench.setSidebarSort("recent"),
      testId: "sort-recent",
    },
    { label: "Open log folder", onSelect: diagnostics.openLogs, disabled: busy, separator: true },
    { label: "Export diagnostics", onSelect: diagnostics.exportBundle, disabled: busy },
  ];
  if (info && canRemoveIntegration(info)) {
    items.push({
      label: "Remove Claude Code integration…",
      onSelect: workbench.openClaudeRemove,
      danger: true,
      testId: "claude-remove",
    });
  }

  return (
    <footer className="sidebar-footer">
      <div className="footer-bar">
        {/* The name and version, for screen readers and the tooltip of the
            menu: the line itself is for the integration and the buttons. */}
        <h1 className="app-name visually-hidden">termx</h1>
        <p className="core-version visually-hidden" data-status={coreVersion.status}>
          {describeCoreVersion(coreVersion)}
        </p>
        <ClaudeStatus />
        <div className="footer-actions">
          <UpdateButton />
          {info && notificationsAvailable(info) && <NotificationsButton />}
          <button
            ref={moreButton}
            type="button"
            className="icon-button footer-button"
            data-testid="footer-more"
            aria-label="More actions"
            title={`More actions · termx ${describeCoreVersion(coreVersion)}`}
            aria-haspopup="menu"
            aria-expanded={menuAt !== null}
            onClick={() => {
              if (menuAt) {
                setMenuAt(null);
                return;
              }
              const rect = moreButton.current?.getBoundingClientRect();
              if (!rect) return;
              setMenuAt({ x: Math.max(8, rect.right - MENU_WIDTH), y: rect.top - 4 });
            }}
          >
            <MoreIcon />
          </button>
        </div>
      </div>
      {info && notificationsAvailable(info) && <NotificationsDenied />}
      <DiagnosticsMessage status={diagnostics.status} />
      {menuAt && (
        <Menu
          label="More actions"
          testId="footer-menu"
          items={items}
          at={menuAt}
          placement="above"
          anchor={moreButton}
          onClose={(reason) => {
            setMenuAt(null);
            if (reason !== "outside") moreButton.current?.focus();
          }}
        />
      )}
    </footer>
  );
}

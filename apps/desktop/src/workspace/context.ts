import { createContext, useContext, useSyncExternalStore } from "react";

import type { AgentDisplay } from "../agents/identity";
import type { PermissionSnapshot } from "../attention/notificationPermission";
import type { AlertSettings } from "../attention/alertPrefs";
import type { IntegrationSnapshot } from "../claude/integration";
import { agentDisplayOf } from "../config/apply";
import type { Binding, CommandId } from "../keybindings/keybindings";
import { shortcutOf } from "../keybindings/keybindings";
import type { ConfigView, SidebarSort, WorkspaceSnapshot } from "../lib/ipc";
import type { Platform } from "../lib/platform";
import type { TerminalConfig } from "../terminal/config";
import type { UiState, Workbench } from "./workbench";
import type { WorkspaceState } from "./workspaceStore";

/** What every component of the window reaches through React context. */
export interface WorkbenchContextValue {
  workbench: Workbench;
  platform: Platform;
  bindings: readonly Binding[];
}

export const WorkbenchContext = createContext<WorkbenchContextValue | null>(null);

export function useWorkbenchContext(): WorkbenchContextValue {
  const value = useContext(WorkbenchContext);
  if (!value) throw new Error("useWorkbenchContext needs a WorkbenchContext provider");
  return value;
}

export function useWorkbench(): Workbench {
  return useWorkbenchContext().workbench;
}

export function useWorkspaceState(): WorkspaceState {
  const { workspace } = useWorkbench();
  return useSyncExternalStore(workspace.subscribe, workspace.getState);
}

/** The workspace, once it is known. */
export function useWorkspace(): WorkspaceSnapshot | null {
  const state = useWorkspaceState();
  return state.status === "ready" ? state.workspace : null;
}

export function useUi(): UiState {
  const workbench = useWorkbench();
  return useSyncExternalStore(workbench.subscribe, workbench.getUi);
}

/** Where the Claude Code integration stands, and its install or removal. */
export function useClaudeIntegration(): IntegrationSnapshot {
  const { claude } = useWorkbench();
  return useSyncExternalStore(claude.subscribe, claude.getSnapshot);
}

/** Whether the plugin of Claude Code reports: agent states can be shown. */
export function useAgentsReported(): boolean {
  const workbench = useWorkbench();
  // Renders again when the integration changes.
  useClaudeIntegration();
  return workbench.claude.reporting;
}

/** What each status of a session sets off: notifications, the badge, sounds. */
export function useAlertSettings(): AlertSettings {
  const { alertPrefs } = useWorkbench();
  return useSyncExternalStore(alertPrefs.subscribe, alertPrefs.get);
}

/** Whether the system shows the notifications of termx, and the test one. */
export function useNotificationPermission(): PermissionSnapshot {
  const { notificationPermission } = useWorkbench();
  return useSyncExternalStore(notificationPermission.subscribe, notificationPermission.getSnapshot);
}

/** `config.toml` as the Rust side read it, once it has arrived. */
export function useConfigView(): ConfigView | null {
  const { config } = useWorkbench();
  return useSyncExternalStore(config.subscribe, config.getView);
}

/** How the coding agent of a session is shown (`sidebar.agent`), "name" until the file is read. */
export function useAgentDisplay(): AgentDisplay {
  const view = useConfigView();
  return view ? agentDisplayOf(view.effective.config) : "name";
}

/**
 * The look of the terminals, from `config.toml` and the active theme: kept
 * current when the theme changes or the file is edited.
 */
export function useTerminalConfig(): TerminalConfig {
  const { terminals } = useWorkbench();
  return useSyncExternalStore(terminals.subscribeConfig, terminals.getConfig);
}

/** The shortcut of a command as the user types it, or `null`. */
export function useShortcut(command: CommandId): string | null {
  const { bindings, platform } = useWorkbenchContext();
  return shortcutOf(bindings, command, platform);
}

/** `label`, followed by its shortcut in parentheses when it has one. */
export function withShortcut(label: string, shortcut: string | null): string {
  return shortcut ? `${label} (${shortcut})` : label;
}

/**
 * `workspace` in the order the sidebar shows it (see `SidebarOrder`): what
 * counts the rows as the user sees them uses it, so that Cmd+3 is the third
 * row on screen. Renders again when that order changes.
 */
export function useShownWorkspace(workspace: WorkspaceSnapshot): WorkspaceSnapshot;
export function useShownWorkspace(workspace: WorkspaceSnapshot | null): WorkspaceSnapshot | null;
export function useShownWorkspace(workspace: WorkspaceSnapshot | null): WorkspaceSnapshot | null {
  const { sidebarOrder } = useWorkbench();
  useSyncExternalStore(sidebarOrder.subscribe, sidebarOrder.getVersion);
  return workspace ? sidebarOrder.arrange(workspace) : null;
}

/** How the sidebar sorts the sessions: `sidebar.sort`. */
export function useSidebarSort(): SidebarSort {
  const { sidebarOrder } = useWorkbench();
  useSyncExternalStore(sidebarOrder.subscribe, sidebarOrder.getVersion);
  return sidebarOrder.getMode();
}

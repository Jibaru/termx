import * as ipc from "../lib/ipc";

/**
 * The commands of the Claude Code integration the interface uses, in one
 * place: the window goes through this object, never through `ipc.ts`
 * directly, so that tests (and, until the Rust side has them, a build
 * without them) swap every command at once.
 */
export interface ClaudeBackend {
  getClaudeIntegration: typeof ipc.getClaudeIntegration;
  previewClaudeIntegration: typeof ipc.previewClaudeIntegration;
  installClaudeIntegration: typeof ipc.installClaudeIntegration;
  uninstallClaudeIntegration: typeof ipc.uninstallClaudeIntegration;
  setClaudeConsent: typeof ipc.setClaudeConsent;
  configureWithClaude: typeof ipc.configureWithClaude;
  notify: typeof ipc.notify;
  setAttentionBadge: typeof ipc.setAttentionBadge;
  notificationPermission: typeof ipc.notificationPermission;
  requestNotificationPermission: typeof ipc.requestNotificationPermission;
  openNotificationSettings: typeof ipc.openNotificationSettings;
  onNotificationClicked: typeof ipc.onNotificationClicked;
  onClaudeIntegrationChanged: typeof ipc.onClaudeIntegrationChanged;
  onSessionSendRequested: typeof ipc.onSessionSendRequested;
  onSessionSendEnded: typeof ipc.onSessionSendEnded;
  answerSessionSend: typeof ipc.answerSessionSend;
  onSkillSetupRequested: typeof ipc.onSkillSetupRequested;
  onSkillSetupEnded: typeof ipc.onSkillSetupEnded;
  answerSkillSetup: typeof ipc.answerSkillSetup;
  mcpApproval: typeof ipc.mcpApproval;
  mcpConfirm: typeof ipc.mcpConfirm;
}

/**
 * No integration: every command rejects, so the window shows nothing about
 * agents and sends no notification. The default where no backend is given.
 */
export const NO_CLAUDE: ClaudeBackend = {
  getClaudeIntegration: unavailable,
  previewClaudeIntegration: unavailable,
  installClaudeIntegration: unavailable,
  uninstallClaudeIntegration: unavailable,
  setClaudeConsent: unavailable,
  configureWithClaude: unavailable,
  notify: unavailable,
  setAttentionBadge: unavailable,
  notificationPermission: unavailable,
  requestNotificationPermission: unavailable,
  openNotificationSettings: unavailable,
  onNotificationClicked: () => Promise.resolve(() => undefined),
  onClaudeIntegrationChanged: () => Promise.resolve(() => undefined),
  onSessionSendRequested: () => Promise.resolve(() => undefined),
  onSessionSendEnded: () => Promise.resolve(() => undefined),
  answerSessionSend: () => Promise.resolve(false),
  onSkillSetupRequested: () => Promise.resolve(() => undefined),
  onSkillSetupEnded: () => Promise.resolve(() => undefined),
  answerSkillSetup: () => Promise.resolve(false),
  mcpApproval: () => Promise.resolve({ allowSend: false, readAll: false }),
  mcpConfirm: () => Promise.resolve(false),
};

/** What `NO_CLAUDE` rejects with: there is no integration to ask. */
export class IntegrationUnavailableError extends Error {
  constructor() {
    super("this window has no Claude Code integration");
    this.name = "IntegrationUnavailableError";
  }
}

function unavailable(): Promise<never> {
  return Promise.reject(new IntegrationUnavailableError());
}

/** The real commands, on the Rust side. */
export const TAURI_CLAUDE: ClaudeBackend = {
  getClaudeIntegration: ipc.getClaudeIntegration,
  previewClaudeIntegration: ipc.previewClaudeIntegration,
  installClaudeIntegration: ipc.installClaudeIntegration,
  uninstallClaudeIntegration: ipc.uninstallClaudeIntegration,
  setClaudeConsent: ipc.setClaudeConsent,
  configureWithClaude: ipc.configureWithClaude,
  notify: ipc.notify,
  setAttentionBadge: ipc.setAttentionBadge,
  notificationPermission: ipc.notificationPermission,
  requestNotificationPermission: ipc.requestNotificationPermission,
  openNotificationSettings: ipc.openNotificationSettings,
  onNotificationClicked: ipc.onNotificationClicked,
  onClaudeIntegrationChanged: ipc.onClaudeIntegrationChanged,
  onSessionSendRequested: ipc.onSessionSendRequested,
  onSessionSendEnded: ipc.onSessionSendEnded,
  answerSessionSend: ipc.answerSessionSend,
  onSkillSetupRequested: ipc.onSkillSetupRequested,
  onSkillSetupEnded: ipc.onSkillSetupEnded,
  answerSkillSetup: ipc.answerSkillSetup,
  mcpApproval: ipc.mcpApproval,
  mcpConfirm: ipc.mcpConfirm,
};

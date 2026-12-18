import type { ClaudeBackend } from "../claude/backend";
import { session } from "./workspaceFixtures";
import type {
  ClaudeIntegration,
  ClaudeIntegrationPreview,
  NotificationPermission,
  SessionId,
  SessionSendRequested,
  SkillSetupRequested,
} from "../lib/ipc";

/**
 * The Claude Code integration on the Rust side, as far as the interface can
 * tell: it records every command, keeps the state the commands change, and
 * lets a test click a notification. Responders replace what a command does
 * (throw a `CommandError` from one to make it fail).
 */

export interface ClaudeCall {
  command: keyof ClaudeBackend;
  args: unknown[];
}

type Responders = Partial<{
  [K in keyof ClaudeBackend]: (...args: Parameters<ClaudeBackend[K]>) => unknown;
}>;

export const INSTALLED: ClaudeIntegration = {
  claudeInstalled: true,
  plugin: "installed",
  version: "1.0.0",
  consent: "accepted",
};

export const PREVIEW: ClaudeIntegrationPreview = {
  changes: [
    {
      path: "~/.claude/plugins/termx",
      description: "The plugin of termx: hooks that report what each session does.",
    },
    {
      path: "~/.claude/settings.json",
      description: "Enables the plugin. Nothing else in the file changes.",
    },
  ],
};

export function fakeClaude(
  initial: ClaudeIntegration = INSTALLED,
  responders: Responders = {},
  options: {
    /** What the system says about notifications; `granted` when omitted. */
    permission?: NotificationPermission;
    /** What the user answers when asked; `granted` when omitted. */
    answer?: "granted" | "denied";
  } = {},
) {
  const calls: ClaudeCall[] = [];
  let state: ClaudeIntegration = { ...initial };
  let permission: NotificationPermission = options.permission ?? "granted";
  let clicked: ((id: SessionId) => void) | null = null;
  let changed: (() => void) | null = null;
  let sendRequested: ((request: SessionSendRequested) => void) | null = null;
  let sendEnded: ((id: number) => void) | null = null;
  let skillRequested: ((request: SkillSetupRequested) => void) | null = null;
  let skillEnded: ((id: number) => void) | null = null;
  let approved = { allowSend: false, readAll: false };

  const answer = (command: keyof ClaudeBackend, args: unknown[], fallback: () => unknown) => {
    calls.push({ command, args });
    const responder = responders[command] as ((...a: unknown[]) => unknown) | undefined;
    try {
      return Promise.resolve((responder ? responder(...args) : fallback()) as never);
    } catch (error) {
      // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors
      return Promise.reject(error);
    }
  };

  const backend: ClaudeBackend = {
    getClaudeIntegration: () => answer("getClaudeIntegration", [], () => ({ ...state })),
    previewClaudeIntegration: () => answer("previewClaudeIntegration", [], () => PREVIEW),
    installClaudeIntegration: () =>
      answer("installClaudeIntegration", [], () => {
        state = { ...state, plugin: "installed", version: "1.1.0" };
        delete state.error;
      }),
    uninstallClaudeIntegration: () =>
      answer("uninstallClaudeIntegration", [], () => {
        state = { ...state, plugin: "notInstalled" };
        delete state.version;
      }),
    setClaudeConsent: (consent) =>
      answer("setClaudeConsent", [consent], () => {
        state = { ...state, consent };
      }),
    configureWithClaude: () =>
      answer("configureWithClaude", [], () => session("s-configure", { kind: "claude" })),
    notify: (notification) => answer("notify", [notification], () => undefined),
    // Whether the platform shows a badge.
    setAttentionBadge: (count) => answer("setAttentionBadge", [count], () => true),
    notificationPermission: () => answer("notificationPermission", [], () => permission),
    requestNotificationPermission: () =>
      answer("requestNotificationPermission", [], () => {
        if (permission === "prompt") permission = options.answer ?? "granted";
        return permission;
      }),
    openNotificationSettings: () => answer("openNotificationSettings", [], () => true),
    onClaudeIntegrationChanged: (handler) => {
      changed = handler;
      return Promise.resolve(() => {
        changed = null;
      });
    },
    onNotificationClicked: (handler) => {
      clicked = handler;
      return Promise.resolve(() => {
        clicked = null;
      });
    },
    onSessionSendRequested: (handler) => {
      sendRequested = handler;
      return Promise.resolve(() => {
        sendRequested = null;
      });
    },
    onSessionSendEnded: (handler) => {
      sendEnded = handler;
      return Promise.resolve(() => {
        sendEnded = null;
      });
    },
    answerSessionSend: (id, allow) => answer("answerSessionSend", [id, allow], () => true),
    onSkillSetupRequested: (handler) => {
      skillRequested = handler;
      return Promise.resolve(() => {
        skillRequested = null;
      });
    },
    onSkillSetupEnded: (handler) => {
      skillEnded = handler;
      return Promise.resolve(() => {
        skillEnded = null;
      });
    },
    answerSkillSetup: (id, allow) => answer("answerSkillSetup", [id, allow], () => true),
    mcpApproval: () => answer("mcpApproval", [], () => ({ ...approved })),
    mcpConfirm: (shown) =>
      answer("mcpConfirm", [shown], () => {
        approved = { ...shown };
        return true;
      }),
  };

  const callsOf = (command: keyof ClaudeBackend) =>
    calls.filter((call) => call.command === command).map((call) => call.args);

  /** The user clicks a notification about `id`. */
  const click = (id: SessionId) => {
    if (!clicked) throw new Error("nobody listens to notification clicks");
    clicked(id);
  };

  /** The Rust side says the integration changed. */
  const announceChange = () => {
    if (!changed) throw new Error("nobody listens to changes of the integration");
    changed();
  };

  /** A program asks to type into a session. */
  const requestSend = (request: SessionSendRequested) => {
    if (!sendRequested) throw new Error("nobody listens to sends");
    sendRequested(request);
  };

  /** A send no longer waits. */
  const endSend = (id: number) => {
    if (!sendEnded) throw new Error("nobody listens to the end of sends");
    sendEnded(id);
  };

  /** A program asks to install or remove the plugin. */
  const requestSkillSetup = (request: SkillSetupRequested) => {
    if (!skillRequested) throw new Error("nobody listens to setups");
    skillRequested(request);
  };

  /** A setup no longer waits. */
  const endSkillSetup = (id: number) => {
    if (!skillEnded) throw new Error("nobody listens to the end of setups");
    skillEnded(id);
  };

  return {
    backend,
    announceChange,
    requestSend,
    endSend,
    requestSkillSetup,
    endSkillSetup,
    calls,
    callsOf,
    click,
    /** Changes what the system says, as if the user changed System Settings. */
    setPermission: (value: NotificationPermission) => {
      permission = value;
    },
    /** Changes what the Rust side says, as if Claude Code had changed. */
    setState: (change: Partial<ClaudeIntegration>) => {
      state = { ...state, ...change };
    },
  };
}

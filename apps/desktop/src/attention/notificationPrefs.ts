import { NO_CONFIG } from "../config/backend";
import { ConfigStore } from "../config/configStore";
import { reportError } from "../lib/errorReporting";
import type { ConfigChangeOp } from "../lib/ipc";

/**
 * When termx sends an OS notification about a session: when it needs the
 * user (on by default), and when it is done (off by default). They are
 * `notifications.enabled` and `notifications.on_done` of `config.toml`.
 */
export interface NotificationSettings {
  /** "Notify me when a session needs me". */
  waiting: boolean;
  /** Also when a session is done. */
  done: boolean;
}

const DEFAULTS: NotificationSettings = { waiting: true, done: false };

export class NotificationPrefs {
  private settings: NotificationSettings = DEFAULTS;
  private readonly listeners = new Set<() => void>();

  /** Without a configuration, the settings live as long as the window. */
  constructor(private readonly config: ConfigStore = new ConfigStore(NO_CONFIG)) {
    config.subscribe(this.follow);
    this.follow();
  }

  private readonly follow = (): void => {
    const view = this.config.getView();
    if (!view) return;
    const { enabled, on_done } = view.effective.config.notifications;
    this.update({ waiting: enabled, done: on_done });
  };

  private update(settings: NotificationSettings): void {
    if (settings.waiting === this.settings.waiting && settings.done === this.settings.done) return;
    this.settings = settings;
    for (const listener of this.listeners) listener();
  }

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  get = (): NotificationSettings => this.settings;

  /** Changes them at once, and in `config.toml`. */
  set = (change: Partial<NotificationSettings>): void => {
    this.update({ ...this.settings, ...change });
    if (!this.config.getView()?.available) return;
    const changes: ConfigChangeOp[] = [];
    if (change.waiting !== undefined) {
      changes.push({ op: "set", key: "notifications.enabled", value: change.waiting });
    }
    if (change.done !== undefined) {
      changes.push({ op: "set", key: "notifications.on_done", value: change.done });
    }
    if (changes.length === 0) return;
    this.config
      .set(changes)
      .then((result) => {
        // Refused (the file has an error): what is in effect again.
        if (!result.applied) this.follow();
      })
      .catch((error: unknown) => {
        reportError("notification-prefs", error);
        this.follow();
      });
  };
}

import { NO_CONFIG } from "../config/backend";
import { ConfigStore } from "../config/configStore";
import { reportError } from "../lib/errorReporting";
import type { AlertsConfig, ConfigChangeOp } from "../lib/ipc";

/**
 * What each status of a session sets off, from `[alerts]` of `config.toml`:
 * a notification of the system, a count on the badge of the app icon, a
 * short sound. `notifications.enabled` and `notifications.on_done` of
 * termx 0.1 are read by the Rust side as the keys that replaced them.
 */

/** The statuses that alert: waiting for the user, done, failed. */
export type AlertKind = "waiting" | "done" | "error";

export const ALERT_KINDS: readonly AlertKind[] = ["waiting", "done", "error"];

/** What a status sets off. */
export interface AlertRule {
  /** A notification of the system. */
  notify: boolean;
  /** A count on the badge of the app icon. */
  badge: boolean;
  /** A short sound. */
  sound: boolean;
}

export interface AlertSettings {
  waiting: AlertRule;
  done: AlertRule;
  error: AlertRule;
  /** 0 (silent) to 100. */
  soundVolume: number;
}

/** The defaults of `config.toml`. */
export const DEFAULT_ALERTS: AlertSettings = {
  waiting: { notify: true, badge: true, sound: false },
  done: { notify: false, badge: true, sound: false },
  error: { notify: true, badge: true, sound: false },
  soundVolume: 60,
};

/** The settings `[alerts]` says. */
export function alertSettingsOf(alerts: AlertsConfig | undefined): AlertSettings {
  if (!alerts) return DEFAULT_ALERTS;
  const rule = (kind: AlertKind): AlertRule => ({
    notify: alerts[`${kind}_notify`],
    badge: alerts[`${kind}_badge`],
    sound: alerts[`${kind}_sound`],
  });
  const volume = Number.isFinite(alerts.sound_volume) ? alerts.sound_volume : 60;
  return {
    waiting: rule("waiting"),
    done: rule("done"),
    error: rule("error"),
    soundVolume: Math.min(100, Math.max(0, volume)),
  };
}

function sameRule(a: AlertRule, b: AlertRule): boolean {
  return a.notify === b.notify && a.badge === b.badge && a.sound === b.sound;
}

function sameSettings(a: AlertSettings, b: AlertSettings): boolean {
  return ALERT_KINDS.every((kind) => sameRule(a[kind], b[kind])) && a.soundVolume === b.soundVolume;
}

/** Whether any status sends a notification of the system. */
export function notifiesAtAll(settings: AlertSettings): boolean {
  return ALERT_KINDS.some((kind) => settings[kind].notify);
}

export class AlertPrefs {
  private settings: AlertSettings = DEFAULT_ALERTS;
  private readonly listeners = new Set<() => void>();

  /** Without a configuration, the settings live as long as the window. */
  constructor(private readonly config: ConfigStore = new ConfigStore(NO_CONFIG)) {
    config.subscribe(this.follow);
    this.follow();
  }

  private readonly follow = (): void => {
    const view = this.config.getView();
    if (!view) return;
    this.update(alertSettingsOf(view.effective.config.alerts));
  };

  private update(settings: AlertSettings): void {
    if (sameSettings(settings, this.settings)) return;
    this.settings = settings;
    for (const listener of this.listeners) listener();
  }

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  get = (): AlertSettings => this.settings;

  /** Changes what `kind` sets off, at once and in `config.toml`. */
  set = (kind: AlertKind, change: Partial<AlertRule>): void => {
    this.update({ ...this.settings, [kind]: { ...this.settings[kind], ...change } });
    if (!this.config.getView()?.available) return;
    const changes: ConfigChangeOp[] = Object.entries(change).map(([field, value]) => ({
      op: "set",
      key: `alerts.${kind}_${field}`,
      value,
    }));
    if (changes.length === 0) return;
    this.config
      .set(changes)
      .then((result) => {
        // Refused (the file has an error): what is in effect again.
        if (!result.applied) this.follow();
      })
      .catch((error: unknown) => {
        reportError("alert-prefs", error);
        this.follow();
      });
  };
}

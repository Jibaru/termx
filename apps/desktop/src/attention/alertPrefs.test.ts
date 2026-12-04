import { describe, expect, it } from "vitest";

import type { AlertsConfig } from "../lib/ipc";
import { alertSettingsOf, AlertPrefs, DEFAULT_ALERTS, notifiesAtAll } from "./alertPrefs";
import contract from "../lib/ipc.contract.json";

describe("alert settings", () => {
  it("are the defaults of config.toml", () => {
    const fromFile = (contract.config as { effective: { config: { alerts: AlertsConfig } } })
      .effective.config.alerts;
    expect(alertSettingsOf(fromFile)).toEqual(DEFAULT_ALERTS);
    expect(DEFAULT_ALERTS).toEqual({
      waiting: { notify: true, badge: true, sound: false },
      done: { notify: false, badge: true, sound: false },
      error: { notify: true, badge: true, sound: false },
      soundVolume: 60,
    });
  });

  it("read every key of [alerts], and keep the volume in range", () => {
    const alerts: AlertsConfig = {
      waiting_notify: false,
      waiting_badge: false,
      waiting_sound: true,
      done_notify: true,
      done_badge: false,
      done_sound: true,
      error_notify: false,
      error_badge: false,
      error_sound: false,
      sound_volume: 250,
    };
    expect(alertSettingsOf(alerts)).toEqual({
      waiting: { notify: false, badge: false, sound: true },
      done: { notify: true, badge: false, sound: true },
      error: { notify: false, badge: false, sound: false },
      soundVolume: 100,
    });
    expect(notifiesAtAll(alertSettingsOf(alerts))).toBe(true);
    expect(
      notifiesAtAll(alertSettingsOf({ ...alerts, done_notify: false, waiting_notify: false })),
    ).toBe(false);
  });

  it("change at once without a configuration", () => {
    const prefs = new AlertPrefs();
    let changes = 0;
    prefs.subscribe(() => (changes += 1));
    prefs.set("done", { sound: true });
    expect(prefs.get().done).toEqual({ notify: false, badge: true, sound: true });
    prefs.set("done", { sound: true });
    expect(changes).toBe(1);
  });
});

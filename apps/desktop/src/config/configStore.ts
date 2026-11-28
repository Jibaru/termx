import { reportError } from "../lib/errorReporting";
import type { ConfigChange, ConfigChangeOp, ConfigView, ImportedPrefs } from "../lib/ipc";
import type { ConfigBackend } from "./backend";

/**
 * The configuration as the window knows it: `config.toml` read by the
 * Rust side, which sends it again after every change of its files.
 *
 * Until it has arrived, `getView` is `null` and every module keeps its own
 * defaults, which are the same (a test keeps them equal), so the window
 * does not change when it arrives with no file.
 */
export class ConfigStore {
  private view: ConfigView | null = null;
  private readonly listeners = new Set<() => void>();
  private started: Promise<void> | null = null;

  constructor(readonly backend: ConfigBackend) {}

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getView = (): ConfigView | null => this.view;

  /** Listens to the changes, then reads the configuration. Runs once. */
  start(): Promise<void> {
    this.started ??= this.startOnce();
    return this.started;
  }

  private async startOnce(): Promise<void> {
    await this.backend.onConfigChanged(this.accept).catch((error: unknown) => {
      reportError("config-listen", error);
    });
    try {
      this.accept(await this.backend.getConfig());
    } catch {
      // No configuration (tests, or a failed call, which was logged): the
      // defaults stay.
      return;
    }
    await migrateLocalPrefs(this);
  }

  /** Takes a configuration, unless it is older than the one known. */
  accept = (view: ConfigView): void => {
    if (this.view && view.generation < this.view.generation) return;
    this.view = view;
    for (const listener of this.listeners) listener();
  };

  /**
   * Changes keys of the file. Resolves with what the Rust side said: a
   * change it refused comes with its problems, and changes nothing.
   */
  set = async (changes: ConfigChangeOp[]): Promise<ConfigChange> => {
    const change = await this.backend.setConfig(changes);
    this.accept(change.config);
    return change;
  };

  /** Moves preferences the window kept itself into the file. */
  importPrefs = async (prefs: ImportedPrefs): Promise<void> => {
    this.accept(await this.backend.importConfigPrefs(prefs));
  };
}

/** The keys of local storage the configuration replaced. */
export const LEGACY_PREFS = {
  sidebarWidth: "termx.sidebarWidth",
  sidebarVisible: "termx.sidebarVisible",
  notifyWhenWaiting: "termx.notifyWhenWaiting",
  notifyWhenDone: "termx.notifyWhenDone",
} as const;

/** Set once the preferences of local storage are in the file. */
export const MIGRATED_FLAG = "termx.configMigrated";

function storage(): Storage | null {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

function legacy(store: Storage, key: string, kind: "number" | "boolean"): unknown {
  try {
    const raw = store.getItem(key);
    if (raw === null) return undefined;
    const value: unknown = JSON.parse(raw);
    return typeof value === kind ? value : undefined;
  } catch {
    return undefined;
  }
}

/**
 * Before `config.toml`, the window kept the width of the sidebar, whether
 * it was shown, and when to notify in its local storage. They are moved
 * into the file once (only what differs from the defaults, and what the
 * file does not set), and taken out of local storage.
 */
export async function migrateLocalPrefs(config: ConfigStore): Promise<void> {
  const store = storage();
  const view = config.getView();
  // A file with an error is not changed: moved at a start when it is good.
  if (!store || !view?.available || view.errors.length > 0) return;
  try {
    if (store.getItem(MIGRATED_FLAG) !== null) return;
  } catch {
    return;
  }
  const prefs: ImportedPrefs = {};
  const width = legacy(store, LEGACY_PREFS.sidebarWidth, "number");
  if (typeof width === "number") prefs.sidebarWidth = Math.round(width);
  const visible = legacy(store, LEGACY_PREFS.sidebarVisible, "boolean");
  if (typeof visible === "boolean") prefs.sidebarVisible = visible;
  const waiting = legacy(store, LEGACY_PREFS.notifyWhenWaiting, "boolean");
  if (typeof waiting === "boolean") prefs.notifyWhenWaiting = waiting;
  const done = legacy(store, LEGACY_PREFS.notifyWhenDone, "boolean");
  if (typeof done === "boolean") prefs.notifyWhenDone = done;
  try {
    if (Object.keys(prefs).length > 0) await config.importPrefs(prefs);
    store.setItem(MIGRATED_FLAG, "true");
    for (const key of Object.values(LEGACY_PREFS)) store.removeItem(key);
  } catch (error) {
    // Tried again at the next start.
    reportError("config-migrate-prefs", error);
  }
}

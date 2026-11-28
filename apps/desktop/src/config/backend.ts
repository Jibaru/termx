import * as ipc from "../lib/ipc";

/**
 * The commands of the configuration the window uses, in one place, so that
 * tests swap them all at once.
 */
export interface ConfigBackend {
  getConfig: typeof ipc.getConfig;
  setConfig: typeof ipc.setConfig;
  importConfigPrefs: typeof ipc.importConfigPrefs;
  openConfigFile: typeof ipc.openConfigFile;
  revealThemesFolder: typeof ipc.revealThemesFolder;
  listThemes: typeof ipc.listThemes;
  onConfigChanged: typeof ipc.onConfigChanged;
}

/** What `NO_CONFIG` rejects with: there is no configuration to ask. */
export class ConfigUnavailableError extends Error {
  constructor() {
    super("this window has no configuration");
    this.name = "ConfigUnavailableError";
  }
}

function unavailable(): Promise<never> {
  return Promise.reject(new ConfigUnavailableError());
}

/**
 * No configuration: the window keeps the defaults of its modules. The
 * default where no backend is given, as in most tests.
 */
export const NO_CONFIG: ConfigBackend = {
  getConfig: unavailable,
  setConfig: unavailable,
  importConfigPrefs: unavailable,
  openConfigFile: unavailable,
  revealThemesFolder: unavailable,
  listThemes: unavailable,
  onConfigChanged: () => Promise.resolve(() => undefined),
};

/** The real commands, on the Rust side. */
export const TAURI_CONFIG: ConfigBackend = {
  getConfig: ipc.getConfig,
  setConfig: ipc.setConfig,
  importConfigPrefs: ipc.importConfigPrefs,
  openConfigFile: ipc.openConfigFile,
  revealThemesFolder: ipc.revealThemesFolder,
  listThemes: ipc.listThemes,
  onConfigChanged: ipc.onConfigChanged,
};

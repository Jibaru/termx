import * as ipc from "../lib/ipc";

/**
 * The commands about updates the window uses, in one place, so that tests
 * swap them all at once (see `claude/backend.ts`).
 */
export interface UpdatesBackend {
  getUpdateStatus: typeof ipc.getUpdateStatus;
  checkForUpdates: typeof ipc.checkForUpdates;
  restartToUpdate: typeof ipc.restartToUpdate;
  installUpdateOnQuit: typeof ipc.installUpdateOnQuit;
  openUpdatePage: typeof ipc.openUpdatePage;
  onUpdateStatus: typeof ipc.onUpdateStatus;
}

/** No updates: what a window without a Rust side (tests) gets. */
export const NO_UPDATES: UpdatesBackend = {
  getUpdateStatus: () => Promise.resolve({ state: "unavailable", reason: "no updates here" }),
  checkForUpdates: () => Promise.resolve(),
  restartToUpdate: () => Promise.reject(new Error("no updates here")),
  installUpdateOnQuit: () => Promise.resolve(),
  openUpdatePage: () => Promise.resolve(),
  onUpdateStatus: () => Promise.resolve(() => undefined),
};

/** The commands of the Rust side. */
export const TAURI_UPDATES: UpdatesBackend = {
  getUpdateStatus: ipc.getUpdateStatus,
  checkForUpdates: ipc.checkForUpdates,
  restartToUpdate: ipc.restartToUpdate,
  installUpdateOnQuit: ipc.installUpdateOnQuit,
  openUpdatePage: ipc.openUpdatePage,
  onUpdateStatus: ipc.onUpdateStatus,
};

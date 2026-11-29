import { reportError } from "../lib/errorReporting";
import { describeError, type UpdateStatus } from "../lib/ipc";
import type { UpdatesBackend } from "./backend";

/** What the window shows about updates. */
export interface UpdateView {
  status: UpdateStatus;
  /** The user asked (Check for Updates): progress and "up to date" are shown. */
  asked: boolean;
  /** The status the user dismissed, as `statusKey` says it. */
  dismissed: string | null;
  /** Restarting would stop this many running sessions: the user is asked. */
  confirm: { running: number } | null;
  /** What went wrong with the last action, for the user. */
  error: string | null;
}

const INITIAL: UpdateView = {
  status: { state: "idle" },
  asked: false,
  dismissed: null,
  confirm: null,
  error: null,
};

/** Identifies a status the user can dismiss: a new one shows again. */
export function statusKey(status: UpdateStatus): string {
  return "version" in status ? `${status.state}:${status.version}` : status.state;
}

/**
 * Updates as the Rust side reports them (`src-tauri/src/updates.rs`), and
 * what the user chooses about them. termx never restarts by itself: with
 * sessions running, a restart asks first, and offers to update on quit.
 */
export class UpdateStore {
  private view: UpdateView = INITIAL;
  private readonly listeners = new Set<() => void>();
  private started: Promise<void> | null = null;

  constructor(readonly backend: UpdatesBackend) {}

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getView = (): UpdateView => this.view;

  private set(change: Partial<UpdateView>): void {
    this.view = { ...this.view, ...change };
    for (const listener of this.listeners) listener();
  }

  /** Listens to the changes, then reads the status. Runs once. */
  start(): Promise<void> {
    this.started ??= this.startOnce();
    return this.started;
  }

  private async startOnce(): Promise<void> {
    await this.backend.onUpdateStatus(this.accept).catch((error: unknown) => {
      reportError("updates-listen", error);
    });
    try {
      this.accept(await this.backend.getUpdateStatus());
    } catch {
      // Logged by the call; nothing to show.
    }
  }

  /**
   * Takes a status from the Rust side. A check the user asked for (here,
   * or from the menu bar, which goes straight to the Rust side) shows its
   * progress and its answer, also when it was dismissed before.
   */
  accept = (status: UpdateStatus): void => {
    const asked = status.state === "checking" && status.manual;
    this.set({
      status,
      asked: this.view.asked || asked,
      dismissed: asked ? null : this.view.dismissed,
    });
  };

  /** Check for Updates: looks now, and shows the answer, whatever it is. */
  check = async (): Promise<void> => {
    this.set({ asked: true, dismissed: null, error: null });
    try {
      await this.backend.checkForUpdates();
    } catch (error) {
      this.set({ error: describeError(error) });
    }
  };

  /**
   * Restart to update. With sessions running and without `force`, nothing
   * happens yet: `confirm` says how many run, for the user to decide.
   */
  restart = async (force = false): Promise<void> => {
    this.set({ error: null });
    try {
      const answer = await this.backend.restartToUpdate(force);
      if (answer.outcome === "sessionsRunning") {
        this.set({ confirm: { running: answer.running } });
        return;
      }
      this.set({ confirm: null });
    } catch (error) {
      this.set({ confirm: null, error: describeError(error) });
    }
  };

  /** Install the downloaded update when termx quits (or not any more). */
  updateOnQuit = async (enabled: boolean): Promise<void> => {
    this.set({ confirm: null, error: null });
    try {
      await this.backend.installUpdateOnQuit(enabled);
    } catch (error) {
      this.set({ error: describeError(error) });
    }
  };

  /** Opens the page of the release found. */
  openPage = async (): Promise<void> => {
    try {
      await this.backend.openUpdatePage();
    } catch (error) {
      this.set({ error: describeError(error) });
    }
  };

  /** Hides what is shown until the status changes. */
  dismiss = (): void => {
    this.set({ dismissed: statusKey(this.view.status), asked: false, error: null });
  };

  cancelConfirm = (): void => {
    this.set({ confirm: null });
  };
}

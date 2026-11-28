import type { ClaudeBackend } from "../claude/backend";
import { NO_SESSION, type AttentionNotification, type NotificationPermission } from "../lib/ipc";

/**
 * Whether the system shows the notifications of termx, as the window
 * knows it, and what the user can do about it: be asked (when they accept
 * the Claude Code integration, or before the first notification), open
 * the settings of the system, send a test notification.
 *
 * The Rust side checks again before each notification and logs one it
 * holds back; this store is what the sidebar footer shows.
 */

/** Where the test notification stands. */
export type TestNotificationState = "idle" | "sending" | "sent" | "failed";

export interface PermissionSnapshot {
  /** `null` until the system answered, and when it cannot be asked. */
  permission: NotificationPermission | null;
  test: TestNotificationState;
}

/** What the test notification says. */
export const TEST_NOTIFICATION: AttentionNotification = {
  title: "termx",
  body: "Notifications work. termx shows one like this when a session needs you.",
  sessionId: NO_SESSION,
};

export class NotificationPermissionStore {
  private snapshot: PermissionSnapshot = { permission: null, test: "idle" };
  private readonly listeners = new Set<() => void>();
  private asking: Promise<NotificationPermission | null> | null = null;

  constructor(private readonly backend: ClaudeBackend) {}

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  getSnapshot = (): PermissionSnapshot => this.snapshot;

  private set(change: Partial<PermissionSnapshot>): void {
    this.snapshot = { ...this.snapshot, ...change };
    for (const listener of this.listeners) listener();
  }

  /** Reads what the system says now; never asks. */
  refresh = async (): Promise<NotificationPermission | null> => {
    try {
      const permission = await this.backend.notificationPermission();
      this.set({ permission });
      return permission;
    } catch {
      // Logged where it failed; what was known stays.
      return this.snapshot.permission;
    }
  };

  /**
   * Asks the user, if they were never asked (the system shows its
   * prompt). One question at a time.
   */
  request = (): Promise<NotificationPermission | null> => {
    this.asking ??= this.backend
      .requestNotificationPermission()
      .then(
        (permission) => {
          this.set({ permission });
          return permission;
        },
        () => this.snapshot.permission,
      )
      .finally(() => {
        this.asking = null;
      });
    return this.asking;
  };

  /**
   * Before an OS notification: asks the first time. Resolves with whether
   * to send it: not when the user turned notifications off.
   */
  ensure = async (): Promise<boolean> => {
    let permission = this.snapshot.permission ?? (await this.refresh());
    if (permission === "prompt") permission = await this.request();
    return permission !== "denied";
  };

  /** Opens the settings of the system where notifications are turned on. */
  openSettings = async (): Promise<void> => {
    try {
      await this.backend.openNotificationSettings();
    } catch {
      // Logged where it failed.
    }
  };

  /** Sends a notification about nothing, so the user sees whether they work. */
  sendTest = async (): Promise<void> => {
    if (this.snapshot.test === "sending") return;
    this.set({ test: "sending" });
    if (!(await this.ensure())) {
      this.set({ test: "failed" });
      return;
    }
    try {
      await this.backend.notify(TEST_NOTIFICATION);
      this.set({ test: "sent" });
    } catch {
      this.set({ test: "failed" });
    }
    // Asking may have changed it.
    await this.refresh();
  };
}

import type { ClaudeBackend } from "../claude/backend";
import { NO_SESSION, type AttentionNotification, type NotificationPermission } from "../lib/ipc";
import type { FocusSource } from "../lib/windowFocus";

/**
 * Whether the system shows the notifications of termx, as the window
 * knows it, and what the user can do about it: be asked (when they accept
 * the Claude Code integration, or before the first notification), open
 * the settings of the system, send a test notification.
 *
 * The Rust side checks the system before each notification, and is the
 * only one that decides whether it is shown: what this store remembers
 * only feeds the sidebar footer, and is read again whenever the window
 * gets the focus back, whether the sidebar is shown or not.
 */

/** How long after a test notification the next one can be sent. */
export const TEST_COOLDOWN_MS = 5_000;

/** Where the test notification stands. */
export type TestNotificationState = "idle" | "sending" | "requested" | "failed";

export interface PermissionSnapshot {
  /** `null` until the system answered, and when it cannot be asked. */
  permission: NotificationPermission | null;
  test: TestNotificationState;
  /** A test notification was just sent: the next one waits. */
  cooling: boolean;
}

/** What the test notification says. */
export const TEST_NOTIFICATION: AttentionNotification = {
  title: "termx",
  body: "Notifications work. termx shows one like this when a session needs you.",
  sessionId: NO_SESSION,
};

export class NotificationPermissionStore {
  private snapshot: PermissionSnapshot = { permission: null, test: "idle", cooling: false };
  private cooldown: ReturnType<typeof setTimeout> | null = null;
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

  /**
   * Reads what the system says now, and again whenever the window gets the
   * focus back (the user may have changed the settings of the system
   * meanwhile). Returns how to stop.
   */
  start = (focus: FocusSource): (() => void) => {
    void this.refresh();
    const stop = focus.subscribe(() => {
      if (focus.focused()) void this.refresh();
    });
    return () => {
      stop();
      if (this.cooldown !== null) clearTimeout(this.cooldown);
      this.cooldown = null;
    };
  };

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

  /** Opens the settings of the system where notifications are turned on. */
  openSettings = async (): Promise<void> => {
    try {
      await this.backend.openNotificationSettings();
    } catch {
      // Logged where it failed.
    }
  };

  /**
   * Sends a notification about nothing, so the user sees whether they
   * work: asks the system first if the user was never asked. Not again
   * for `TEST_COOLDOWN_MS`.
   */
  sendTest = async (): Promise<void> => {
    if (this.snapshot.test === "sending" || this.snapshot.cooling) return;
    this.set({ test: "sending", cooling: true });
    this.cooldown = setTimeout(() => {
      this.cooldown = null;
      this.set({ cooling: false });
    }, TEST_COOLDOWN_MS);
    // What the system says now, not what was last heard.
    const permission = await this.request();
    if (permission === "denied") {
      this.set({ test: "failed" });
      return;
    }
    try {
      await this.backend.notify(TEST_NOTIFICATION);
      this.set({ test: "requested" });
    } catch {
      this.set({ test: "failed" });
    }
  };
}

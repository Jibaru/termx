import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { NO_SESSION } from "../lib/ipc";
import { manualFocusSource } from "../lib/windowFocus";
import { fakeClaude, INSTALLED } from "../test/fakeClaude";
import {
  NotificationPermissionStore,
  TEST_COOLDOWN_MS,
  TEST_NOTIFICATION,
} from "./notificationPermission";

function store(options: Parameters<typeof fakeClaude>[2] = {}) {
  const claude = fakeClaude(INSTALLED, {}, options);
  return { claude, permission: new NotificationPermissionStore(claude.backend) };
}

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

describe("the notification permission", () => {
  it("is read without asking", async () => {
    const { claude, permission } = store({ permission: "denied" });

    expect(permission.getSnapshot().permission).toBeNull();
    await permission.refresh();

    expect(permission.getSnapshot().permission).toBe("denied");
    expect(claude.callsOf("requestNotificationPermission")).toEqual([]);
  });

  it("is read again whenever the window gets the focus back, on its own", async () => {
    const { claude, permission } = store({ permission: "denied" });
    const focus = manualFocusSource();
    const stop = permission.start(focus);
    await vi.advanceTimersByTimeAsync(0);
    expect(permission.getSnapshot().permission).toBe("denied");

    // Turned on in System Settings while termx was in the background.
    focus.set(false);
    claude.setPermission("granted");
    focus.set(true);
    await vi.advanceTimersByTimeAsync(0);

    expect(permission.getSnapshot().permission).toBe("granted");
    stop();
  });

  it("is asked for once, even when asked twice at the same time", async () => {
    const { claude, permission } = store({ permission: "prompt", answer: "granted" });

    const answers = await Promise.all([permission.request(), permission.request()]);

    expect(answers).toEqual(["granted", "granted"]);
    expect(claude.callsOf("requestNotificationPermission")).toHaveLength(1);
  });
});

describe("the test notification", () => {
  it("asks first, then requests a notification about no session", async () => {
    const { claude, permission } = store({ permission: "prompt", answer: "granted" });

    await permission.sendTest();

    expect(claude.callsOf("requestNotificationPermission")).toHaveLength(1);
    expect(claude.callsOf("notify")).toEqual([[TEST_NOTIFICATION]]);
    expect(TEST_NOTIFICATION.sessionId).toBe(NO_SESSION);
    expect(permission.getSnapshot()).toMatchObject({ permission: "granted", test: "requested" });
  });

  it("goes by what the system says now, not by what it said before", async () => {
    const { claude, permission } = store({ permission: "denied" });
    await permission.refresh();
    claude.setPermission("granted");

    await permission.sendTest();

    expect(claude.callsOf("notify")).toEqual([[TEST_NOTIFICATION]]);
  });

  it("sends nothing when notifications are off", async () => {
    const { claude, permission } = store({ permission: "denied" });

    await permission.sendTest();

    expect(claude.callsOf("notify")).toEqual([]);
    expect(permission.getSnapshot()).toMatchObject({ permission: "denied", test: "failed" });
  });

  it("can be sent again only after a few seconds", async () => {
    const { claude, permission } = store();

    await permission.sendTest();
    await permission.sendTest();
    expect(claude.callsOf("notify")).toHaveLength(1);
    expect(permission.getSnapshot().cooling).toBe(true);

    await vi.advanceTimersByTimeAsync(TEST_COOLDOWN_MS);
    expect(permission.getSnapshot().cooling).toBe(false);
    await permission.sendTest();
    expect(claude.callsOf("notify")).toHaveLength(2);
  });

  it("says when it could not be requested", async () => {
    const claude = fakeClaude(INSTALLED, {
      notify: () => {
        throw new Error("no");
      },
    });
    const permission = new NotificationPermissionStore(claude.backend);

    await permission.sendTest();

    expect(permission.getSnapshot().test).toBe("failed");
  });
});

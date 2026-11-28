import { describe, expect, it } from "vitest";

import { NO_SESSION } from "../lib/ipc";
import { fakeClaude, INSTALLED } from "../test/fakeClaude";
import { NotificationPermissionStore, TEST_NOTIFICATION } from "./notificationPermission";

function store(options: Parameters<typeof fakeClaude>[2] = {}) {
  const claude = fakeClaude(INSTALLED, {}, options);
  return { claude, permission: new NotificationPermissionStore(claude.backend) };
}

describe("the notification permission", () => {
  it("is read without asking", async () => {
    const { claude, permission } = store({ permission: "denied" });

    expect(permission.getSnapshot().permission).toBeNull();
    await permission.refresh();

    expect(permission.getSnapshot().permission).toBe("denied");
    expect(claude.callsOf("requestNotificationPermission")).toEqual([]);
  });

  it("is asked for once, even when two notifications want it at the same time", async () => {
    const { claude, permission } = store({ permission: "prompt", answer: "granted" });

    const answers = await Promise.all([permission.ensure(), permission.ensure()]);

    expect(answers).toEqual([true, true]);
    expect(claude.callsOf("requestNotificationPermission")).toHaveLength(1);
    expect(permission.getSnapshot().permission).toBe("granted");
  });

  it("holds notifications back once the user said no", async () => {
    const { permission } = store({ permission: "prompt", answer: "denied" });

    expect(await permission.ensure()).toBe(false);
    expect(permission.getSnapshot().permission).toBe("denied");
  });

  it("lets a development build try: macOS may still show it, as Terminal", async () => {
    const { claude, permission } = store({ permission: "unbundled" });

    expect(await permission.ensure()).toBe(true);
    expect(claude.callsOf("requestNotificationPermission")).toEqual([]);
  });

  it("does not silence notifications when the system cannot be asked", async () => {
    const claude = fakeClaude(INSTALLED, {
      notificationPermission: () => {
        throw new Error("no answer");
      },
    });
    const permission = new NotificationPermissionStore(claude.backend);

    expect(await permission.ensure()).toBe(true);
  });
});

describe("the test notification", () => {
  it("asks first, then sends a notification about no session", async () => {
    const { claude, permission } = store({ permission: "prompt", answer: "granted" });

    await permission.sendTest();

    expect(claude.callsOf("requestNotificationPermission")).toHaveLength(1);
    expect(claude.callsOf("notify")).toEqual([[TEST_NOTIFICATION]]);
    expect(TEST_NOTIFICATION.sessionId).toBe(NO_SESSION);
    expect(permission.getSnapshot()).toEqual({ permission: "granted", test: "sent" });
  });

  it("sends nothing when notifications are off", async () => {
    const { claude, permission } = store({ permission: "denied" });

    await permission.sendTest();

    expect(claude.callsOf("notify")).toEqual([]);
    expect(permission.getSnapshot()).toEqual({ permission: "denied", test: "failed" });
  });

  it("says when it could not be sent", async () => {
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

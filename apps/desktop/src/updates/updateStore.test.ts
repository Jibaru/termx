import { describe, expect, it } from "vitest";

import { fakeUpdates } from "../test/fakeUpdates";
import { statusKey, UpdateStore } from "./updateStore";

async function started(fake: ReturnType<typeof fakeUpdates>) {
  const store = new UpdateStore(fake.backend);
  await store.start();
  return store;
}

describe("UpdateStore", () => {
  it("reads the status, then follows what the Rust side sends", async () => {
    const fake = fakeUpdates({ state: "idle" });
    const store = await started(fake);
    expect(store.getView().status).toEqual({ state: "idle" });

    fake.send({ state: "ready", version: "0.2.0", installOnQuit: false });
    expect(store.getView().status).toEqual({
      state: "ready",
      version: "0.2.0",
      installOnQuit: false,
    });
    expect(store.getView().asked).toBe(false);
  });

  it("marks a check the user asked for, also one from the menu bar", async () => {
    const fake = fakeUpdates();
    const store = await started(fake);
    fake.send({ state: "checking", manual: false });
    expect(store.getView().asked).toBe(false);

    fake.send({ state: "checking", manual: true });
    expect(store.getView().asked).toBe(true);
    fake.send({ state: "upToDate", version: "0.1.0" });
    expect(store.getView().asked).toBe(true);

    store.dismiss();
    expect(store.getView().asked).toBe(false);
    expect(store.getView().dismissed).toBe("upToDate:0.1.0");

    await store.check();
    expect(fake.callsOf("checkForUpdates")).toHaveLength(1);
    expect(store.getView()).toMatchObject({ asked: true, dismissed: null });
  });

  it("never restarts over running sessions without asking", async () => {
    const fake = fakeUpdates(
      { state: "ready", version: "0.2.0", installOnQuit: false },
      {
        running: 2,
      },
    );
    const store = await started(fake);

    await store.restart();
    expect(fake.callsOf("restartToUpdate")).toEqual([[false]]);
    expect(store.getView().confirm).toEqual({ running: 2 });

    // "Update on quit" instead.
    await store.updateOnQuit(true);
    expect(store.getView().confirm).toBeNull();
    expect(fake.callsOf("installUpdateOnQuit")).toEqual([[true]]);
    expect(store.getView().status).toMatchObject({ state: "ready", installOnQuit: true });

    // Or the user says restart anyway.
    await store.restart();
    await store.restart(true);
    expect(fake.callsOf("restartToUpdate")).toEqual([[false], [false], [true]]);
    expect(store.getView().confirm).toBeNull();
  });

  it("keys what is dismissed by state and version, so a new version shows again", () => {
    expect(statusKey({ state: "ready", version: "0.2.0", installOnQuit: false })).toBe(
      "ready:0.2.0",
    );
    expect(statusKey({ state: "available", version: "0.3.0", url: "x" })).toBe("available:0.3.0");
    expect(statusKey({ state: "idle" })).toBe("idle");
  });
});

import { describe, expect, it } from "vitest";

import { fakeTerminals } from "../test/fakeWorkspace";
import { session, singlePane, workspace } from "../test/workspaceFixtures";
import { DEFAULT_TERMINAL_CONFIG } from "./config";
import { autoStartFor, sessionToRestore } from "./sessionStore";

describe("SessionStore", () => {
  it("tells those who listen when the look of the terminals changes", () => {
    const { store, controllers } = fakeTerminals();
    store.controllerFor(session("s-1"));
    const seen: string[] = [];
    const stop = store.subscribeConfig(() => {
      seen.push(store.getConfig().theme.background);
    });
    const light = {
      ...DEFAULT_TERMINAL_CONFIG,
      theme: { ...DEFAULT_TERMINAL_CONFIG.theme, background: "#ffffff" },
    };

    store.setConfig(light);
    store.setConfig(light);
    expect(seen).toEqual(["#ffffff"]);
    expect(controllers[0]?.setConfig).toHaveBeenCalledWith(light);

    stop();
    store.setConfig(DEFAULT_TERMINAL_CONFIG);
    expect(seen).toEqual(["#ffffff"]);
  });

  it("resumes at once a reopened session it was told to expect, once", () => {
    const { store, of } = fakeTerminals();
    const dormant = { status: "dormant" } as const;
    store.expectResume("s-1");
    store.expectResume("s-2");
    store.expectResume("s-3");
    store.expectResume("s-3", false);
    store.controllerFor(session("s-1", { state: dormant }));
    store.controllerFor(
      session("s-2", { state: dormant, resumeBlock: { kind: "elevated", message: "sudo" } }),
    );
    store.controllerFor(session("s-3", { state: dormant }));

    expect(of("s-1")?.autoStart).toBe("resume");
    // One termx does not resume says why instead.
    expect(of("s-2")?.autoStart).toBe("dormant");
    expect(of("s-3")?.autoStart).toBe("dormant");
  });

  it("starts empty", () => {
    const { store } = fakeTerminals();

    expect(store.getSnapshot()).toEqual({ keys: [], activeKey: null });
  });

  it("makes the terminal of a session once, the first time it is asked for", () => {
    const { store, controllers } = fakeTerminals();
    const shell = session("s-1");

    const first = store.controllerFor(shell);
    const again = store.controllerFor(shell);

    expect(first).toBe(again);
    expect(controllers).toHaveLength(1);
    expect(store.get("s-1")).toBe(first);
    expect(store.getSnapshot().keys).toEqual(["s-1"]);
  });

  it("starts a new session at once and leaves a restored one waiting for the user", () => {
    expect(autoStartFor(session("s", { state: { status: "starting" } }))).toBe("fresh");
    expect(autoStartFor(session("s", { state: { status: "dormant" } }))).toBe("dormant");
    // A session that runs in a terminal this page did not start (the page
    // was reloaded) is attached to: never shown dormant, never restarted.
    expect(autoStartFor(session("s", { state: { status: "running" }, terminalId: 4 }))).toBe(
      "reattach",
    );
    expect(autoStartFor(session("s", { state: { status: "starting" }, terminalId: 4 }))).toBe(
      "reattach",
    );
    expect(autoStartFor(session("s", { state: { status: "hibernating" } as never }))).toBe(
      "reattach",
    );
    // One that ended says how, and waits for Enter.
    expect(
      autoStartFor(
        session("s", { state: { status: "exited", code: 2, signal: null, failure: null } }),
      ),
    ).toEqual({ exited: { code: 2, signal: null, failure: null } });
  });

  it("resumes a session that is not on screen, at the size of the focused terminal", () => {
    const { store, of } = fakeTerminals();
    const shown = session("s-shown", { state: { status: "running" } });
    store.controllerFor(shown);
    store.setActive("s-shown");

    store.resume(session("s-hidden", { state: { status: "dormant" } }));

    expect(of("s-hidden")?.startDetached).toHaveBeenCalledExactlyOnceWith("resume");
    // Resuming again while it starts does nothing.
    store.resume(session("s-hidden", { state: { status: "dormant" } }));
    expect(of("s-hidden")?.startDetached).toHaveBeenCalledTimes(1);
  });

  it("attaches to a running session that is not on screen, once", () => {
    const { store, of } = fakeTerminals();
    const live = session("s-live", { state: { status: "running" }, terminalId: 3 });

    store.reattach(live);
    store.reattach(live);

    expect(of("s-live")?.autoStart).toBe("reattach");
    expect(of("s-live")?.reattach).toHaveBeenCalledTimes(1);
    expect(of("s-live")?.startDetached).not.toHaveBeenCalled();
  });

  it("lets go of the terminals of sessions that left the workspace", () => {
    const { store, of } = fakeTerminals();
    store.controllerFor(session("s-1"));
    store.controllerFor(session("s-2"));
    store.setActive("s-2");

    store.retain(new Set(["s-1"]));

    expect(of("s-2")?.dispose).toHaveBeenCalledTimes(1);
    expect(of("s-1")?.dispose).not.toHaveBeenCalled();
    expect(store.getSnapshot()).toEqual({ keys: ["s-1"], activeKey: null });
  });

  it("names the session of the focused pane as the active one, for the end-to-end hook", () => {
    const { store } = fakeTerminals();
    store.controllerFor(session("s-1"));

    store.setActive("s-1");

    expect(store.getSnapshot().activeKey).toBe("s-1");
  });
});

describe("sessionToRestore", () => {
  it("is the session of the focused pane, else the first one", () => {
    const sessions = [session("s-first"), session("s-shown")];
    expect(sessionToRestore(workspace(sessions, { layout: singlePane("s-shown") }))?.id).toBe(
      "s-shown",
    );
    expect(sessionToRestore(workspace(sessions, { layout: singlePane(null) }))?.id).toBe("s-first");
    expect(sessionToRestore(workspace([]))).toBeUndefined();
  });
});

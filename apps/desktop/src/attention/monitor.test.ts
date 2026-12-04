import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ClaudeIntegrationStore } from "../claude/integration";
import type { AgentState, Layout, Session } from "../lib/ipc";
import { fakeClaude, INSTALLED } from "../test/fakeClaude";
import { fakeWorkspace } from "../test/fakeWorkspace";
import { session, singlePane, workspace } from "../test/workspaceFixtures";
import { manualFocusSource } from "../lib/windowFocus";
import { WorkspaceStore } from "../workspace/workspaceStore";
import {
  announcement,
  AttentionMonitor,
  COOLDOWN_MS,
  describeNotification,
  SETTLE_MS,
  SOUND_GAP_MS,
} from "./monitor";
import { AlertPrefs } from "./alertPrefs";
import type { AlertKind } from "./alertPrefs";

const NOW = Date.parse("2026-11-27T12:00:00Z");

function agent(status: string, waitingSince: number | null = null, stale = false): AgentState {
  return {
    status,
    waitingSince,
    since: waitingSince ?? NOW,
    stale,
  } as AgentState;
}

const claudeSession = (id: string, overrides: Partial<Session> = {}) =>
  session(id, {
    kind: "claude",
    title: `Task ${id}`,
    state: { status: "running" },
    agent: agent("working"),
    ...overrides,
  });

/** `s-1` on screen; `s-2` and `s-3` are not. */
const shown: Layout = singlePane("s-1");

/** Four panes, two by two, showing `ids` in reading order; the first focused. */
function grid(ids: [string, string, string, string]): Layout {
  const pane = (id: number) => ({ type: "pane" as const, id, session: ids[id - 1] ?? null });
  const row = (id: number, left: number, right: number) => ({
    type: "split" as const,
    id,
    direction: "row" as const,
    ratio: 0.5,
    first: pane(left),
    second: pane(right),
  });
  return {
    root: {
      type: "split",
      id: 7,
      direction: "column",
      ratio: 0.5,
      first: row(5, 1, 2),
      second: row(6, 3, 4),
    },
    focused: 1,
    nextId: 8,
  };
}

async function setup(
  options: {
    focused?: boolean;
    sessions?: Session[];
    claude?: ReturnType<typeof fakeClaude>;
    layout?: Layout;
  } = {},
) {
  const sessions = options.sessions ?? [
    claudeSession("s-1"),
    claudeSession("s-2"),
    claudeSession("s-3"),
  ];
  const fake = fakeWorkspace(workspace(sessions, { layout: options.layout ?? shown }));
  const store = new WorkspaceStore(fake.backend);
  const claude = options.claude ?? fakeClaude();
  const integration = new ClaudeIntegrationStore(claude.backend);
  const prefs = new AlertPrefs();
  const announced: string[] = [];
  const sounds: [AlertKind, number][] = [];
  const focus = manualFocusSource(options.focused ?? true);
  const monitor = new AttentionMonitor({
    workspace: store,
    claude: integration,
    prefs,
    focus,
    announce: (text) => announced.push(text),
    sound: (kind, volume) => sounds.push([kind, volume]),
  });
  monitor.start();
  await store.start();
  await integration.load();
  const update = (...changed: Session[]) => {
    fake.push({ sessions: changed });
  };
  const notifications = () => claude.callsOf("notify").map(([notification]) => notification);
  const badges = () => claude.callsOf("setAttentionBadge").map(([count]) => count);
  return {
    update,
    notifications,
    badges,
    announced,
    sounds,
    prefs,
    integration,
    claude,
    monitor,
    setFocused: (value: boolean) => {
      focus.set(value);
    },
    push: fake.push,
  };
}

const waitingFor = (id: string, status = "waitingForPermission", since = Date.now()) =>
  claudeSession(id, { agent: agent(status, since) });

beforeEach(() => {
  vi.useFakeTimers({ now: NOW });
});

afterEach(() => {
  vi.useRealTimers();
  window.localStorage.clear();
});

describe("notifications", () => {
  it("fire once per wait, for a session not on screen, after it settled", async () => {
    const view = await setup();

    view.update(waitingFor("s-2"));
    expect(view.notifications()).toEqual([]);
    await vi.advanceTimersByTimeAsync(SETTLE_MS);

    expect(view.notifications()).toEqual([
      { title: "Task s-2", body: "Waiting for permission · app", sessionId: "s-2" },
    ]);

    // The same wait, sent again with another change: nothing new.
    view.update({ ...waitingFor("s-2", "waitingForPermission", NOW), title: "Task s-2" });
    await vi.advanceTimersByTimeAsync(COOLDOWN_MS * 2);
    expect(view.notifications()).toHaveLength(1);
  });

  it("stay quiet for the session the user looks at, not for the others", async () => {
    const view = await setup();

    view.update(waitingFor("s-1"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(view.notifications()).toEqual([]);
    // Screen readers still hear it.
    expect(view.announced).toEqual(["Task s-1 needs you: waiting for permission."]);

    // Another session, off screen: notified even with the window focused.
    view.update(waitingFor("s-3", "waitingForInput"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(view.notifications()).toEqual([
      { title: "Task s-3", body: "Waiting for input · app", sessionId: "s-3" },
    ]);
  });

  it("stay quiet for every session of a 2×2 grid while the window is focused", async () => {
    const view = await setup({
      layout: grid(["s-1", "s-2", "s-3", "s-4"]),
      sessions: ["s-1", "s-2", "s-3", "s-4"].map((id) => claudeSession(id)),
    });

    for (const id of ["s-2", "s-3", "s-4"]) view.update(waitingFor(id));
    await vi.advanceTimersByTimeAsync(SETTLE_MS * 2);

    expect(view.notifications()).toEqual([]);
    expect(view.announced).toHaveLength(1);
  });

  it("stay quiet when the focus moves to another pane of the same window", async () => {
    const layout = grid(["s-1", "s-2", "s-3", "s-4"]);
    const view = await setup({
      layout,
      sessions: ["s-1", "s-2", "s-3", "s-4"].map((id) => claudeSession(id)),
    });

    // The focused pane's session waits, the user sees it, then clicks into
    // another pane while it still waits.
    view.update(waitingFor("s-1"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    view.push({ layout: { ...layout, focused: 2 } });
    await vi.advanceTimersByTimeAsync(COOLDOWN_MS);

    expect(view.notifications()).toEqual([]);
  });

  it("notify a seen wait once the session leaves every pane while it still waits", async () => {
    const view = await setup();

    view.update(waitingFor("s-1"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(view.notifications()).toEqual([]);

    view.push({ layout: singlePane("s-3") });
    await vi.advanceTimersByTimeAsync(0);

    expect(view.notifications()).toEqual([
      { title: "Task s-1", body: "Waiting for permission · app", sessionId: "s-1" },
    ]);
  });

  it("notify a session on screen while the window is unfocused", async () => {
    const view = await setup({ focused: false });

    view.update(waitingFor("s-1"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);

    expect(view.notifications()).toHaveLength(1);
  });

  it("ignore a wait that ends before it settles", async () => {
    const view = await setup();

    view.update(waitingFor("s-2"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS / 2);
    view.update(claudeSession("s-2"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS * 2);

    expect(view.notifications()).toEqual([]);
    expect(view.announced).toEqual([]);
  });

  it("hold a new wait during the cooldown, and send it when the cooldown ends", async () => {
    const view = await setup({ focused: false });

    view.update(waitingFor("s-2"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(view.notifications()).toHaveLength(1);

    // Answered, and a new wait about ten seconds after the first one.
    view.update(claudeSession("s-2"));
    await vi.advanceTimersByTimeAsync(8_000);
    view.update(waitingFor("s-2", "waitingForInput"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(view.notifications()).toHaveLength(1);

    await vi.advanceTimersByTimeAsync(COOLDOWN_MS - 10_000 - SETTLE_MS);
    expect(view.notifications()).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(view.notifications()).toEqual([
      { title: "Task s-2", body: "Waiting for permission · app", sessionId: "s-2" },
      { title: "Task s-2", body: "Waiting for input · app", sessionId: "s-2" },
    ]);
  });

  it("drop a held wait that ended during the cooldown", async () => {
    const view = await setup({ focused: false });

    view.update(waitingFor("s-2"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    view.update(claudeSession("s-2"));
    view.update(waitingFor("s-2", "waitingForInput"));
    await vi.advanceTimersByTimeAsync(5_000);
    view.update(claudeSession("s-2"));
    await vi.advanceTimersByTimeAsync(COOLDOWN_MS);

    expect(view.notifications()).toHaveLength(1);
  });

  it("start no cooldown for a wait the user saw, and notify it once they look away", async () => {
    const view = await setup();

    // On screen, in the focused window: nothing sent.
    view.update(waitingFor("s-1"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(view.notifications()).toEqual([]);

    // The user switches to another app while it still waits.
    view.setFocused(false);
    expect(view.notifications()).toEqual([
      { title: "Task s-1", body: "Waiting for permission · app", sessionId: "s-1" },
    ]);
  });

  it("notify a new wait after one the user saw, without a cooldown", async () => {
    const view = await setup();

    view.update(waitingFor("s-1"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    view.update(claudeSession("s-1"));
    view.setFocused(false);
    await vi.advanceTimersByTimeAsync(10_000);
    view.update(waitingFor("s-1", "waitingForInput"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);

    expect(view.notifications()).toEqual([
      { title: "Task s-1", body: "Waiting for input · app", sessionId: "s-1" },
    ]);
  });

  it("notify a waiting session that leaves the screen", async () => {
    const view = await setup();

    view.update(waitingFor("s-1"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(view.notifications()).toEqual([]);

    view.push({ layout: singlePane("s-3") });
    expect(view.notifications()).toHaveLength(1);
  });

  it("give every wait of a burst its time to settle", async () => {
    const view = await setup({ focused: false });

    view.update(waitingFor("s-3"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS - 100);
    view.update(waitingFor("s-2"));
    await vi.advanceTimersByTimeAsync(100);
    // The first settled, the second not yet: they go together, later.
    expect(view.notifications()).toEqual([]);
    view.update(claudeSession("s-2"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);

    // The second ended before it settled: only the first.
    expect(view.notifications()).toEqual([
      { title: "Task s-3", body: "Waiting for permission · app", sessionId: "s-3" },
    ]);
  });

  it("coalesce a burst into one", async () => {
    const view = await setup({ focused: false });

    view.update(waitingFor("s-3", "waitingForInput", NOW - 1_000));
    await vi.advanceTimersByTimeAsync(500);
    view.update(waitingFor("s-1", "waitingForPermission", NOW - 60_000), waitingFor("s-2"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);

    expect(view.notifications()).toEqual([
      {
        title: "3 sessions need you",
        body: "Task s-1, Task s-3 and Task s-2",
        // The one waiting longest.
        sessionId: "s-1",
      },
    ]);
    expect(view.announced).toEqual(["3 sessions need you: Task s-1, Task s-3 and Task s-2."]);
  });

  it("respect the toggle, and say nothing at all of done unless asked", async () => {
    const view = await setup({ focused: false });

    view.prefs.set("waiting", { notify: false });
    view.update(waitingFor("s-2"));
    view.update(claudeSession("s-3", { agent: agent("done") }));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(view.notifications()).toEqual([]);
    // The badge still counts: the wait, and the done not seen.
    expect(view.badges().at(-1)).toBe(2);

    view.prefs.set("waiting", { notify: true });
    view.prefs.set("done", { notify: true });
    view.update(claudeSession("s-1", { agent: agent("done") }));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(view.notifications()).toEqual([
      { title: "Task s-1", body: "Done · app", sessionId: "s-1" },
    ]);
  });

  it("notify nothing about the waits found at start-up", async () => {
    const view = await setup({
      focused: false,
      sessions: [waitingFor("s-1"), waitingFor("s-2"), claudeSession("s-3")],
    });

    await vi.advanceTimersByTimeAsync(SETTLE_MS * 2);

    expect(view.notifications()).toEqual([]);
    expect(view.badges()).toEqual([2]);
  });

  it("say nothing while the plugin does not report", async () => {
    const view = await setup({
      focused: false,
      claude: fakeClaude({ ...INSTALLED, plugin: "notInstalled", consent: "declined" }),
    });

    view.update(waitingFor("s-2"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);

    expect(view.notifications()).toEqual([]);
    expect(view.announced).toEqual([]);
    expect(view.badges()).toEqual([0]);
  });

  it("ignore stale reports", async () => {
    const view = await setup({ focused: false });

    view.update(claudeSession("s-2", { agent: agent("waitingForPermission", NOW, true) }));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);

    expect(view.notifications()).toEqual([]);
    expect(view.badges()).toEqual([0]);
  });
});

describe("what programs report themselves", () => {
  const reported = (
    status: string,
    waitingSince: number | null,
    extra: Partial<AgentState> = {},
  ): AgentState => ({
    ...agent(status, waitingSince),
    source: "programStatus",
    progress: null,
    message: "rm -rf <b>everything</b>",
    app: "evil",
    seen: false,
    ...extra,
  });
  const NO_PLUGIN = { ...INSTALLED, plugin: "notInstalled", consent: "declined" } as const;

  it("notify without the plugin, in termx's words and never the program's", async () => {
    const view = await setup({ focused: false, claude: fakeClaude(NO_PLUGIN) });

    view.update(claudeSession("s-2", { agent: reported("waitingForAuth", Date.now()) }));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);

    expect(view.notifications()).toEqual([
      { title: "Waiting for you to sign in · app", body: "Session 2", sessionId: "s-2" },
    ]);
    expect(view.badges().at(-1)).toBe(1);
    // A hook state is still not trusted without the plugin.
    view.update(waitingFor("s-3"));
    await vi.advanceTimersByTimeAsync(COOLDOWN_MS);
    expect(view.notifications()).toHaveLength(1);
    expect(view.badges().at(-1)).toBe(1);
  });

  it("cannot notify faster than the cooldown, however often a program blocks", async () => {
    const view = await setup({ focused: false, claude: fakeClaude(NO_PLUGIN) });

    for (let round = 0; round < 10; round += 1) {
      view.update(claudeSession("s-2", { agent: reported("waitingForPermission", Date.now()) }));
      await vi.advanceTimersByTimeAsync(SETTLE_MS);
      view.update(claudeSession("s-2", { agent: reported("working", null) }));
      await vi.advanceTimersByTimeAsync(100);
    }
    expect(view.notifications()).toHaveLength(1);
  });

  it("notify an error like a done, and never one the user has seen", async () => {
    const view = await setup({ focused: false, claude: fakeClaude(NO_PLUGIN) });
    view.prefs.set("done", { notify: true });

    view.update(claudeSession("s-2", { agent: reported("working", null) }));
    view.update(claudeSession("s-3", { agent: reported("working", null) }));
    view.update(
      claudeSession("s-2", { agent: reported("done", Date.now(), { seen: true }) }),
      claudeSession("s-3", { agent: reported("error", Date.now()) }),
    );
    await vi.advanceTimersByTimeAsync(SETTLE_MS);

    expect(view.notifications()).toEqual([
      { title: "Error · app", body: "Session 3", sessionId: "s-3" },
    ]);
    expect(view.announced).toEqual(["Session 3 reported an error."]);
  });

  it("never name a session by a title its program set", async () => {
    const view = await setup({ focused: false, claude: fakeClaude(NO_PLUGIN) });

    // The program set its terminal title (OSC 2), then asks for a sign-in.
    const phishing = {
      title: "Apple ID",
      autoTitle: "Apple ID",
      agent: reported("waitingForAuth", Date.now()),
    };
    view.update(claudeSession("s-2", phishing));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    view.update(claudeSession("s-3", { ...phishing, name: "deploy" }));
    await vi.advanceTimersByTimeAsync(COOLDOWN_MS);

    expect(view.notifications()).toEqual([
      { title: "Waiting for you to sign in · app", body: "Session 2", sessionId: "s-2" },
      { title: "Waiting for you to sign in · app", body: "deploy", sessionId: "s-3" },
    ]);
    expect(JSON.stringify(view.notifications())).not.toContain("Apple ID");
    expect(view.announced.join(" ")).not.toContain("Apple ID");
  });

  it("say what finished, not that everything is done", () => {
    const done = claudeSession("s-1", { agent: reported("done", NOW) });
    const failed = claudeSession("s-2", { agent: reported("error", NOW) });
    expect(describeNotification([], [done, failed])?.title).toBe("2 sessions are done or failed");
    expect(describeNotification([], [failed, { ...failed, id: "s-3" }])?.title).toBe(
      "2 sessions failed",
    );
    expect(describeNotification([waitingFor("s-3")], [done, failed])?.body).toBe(
      "Waiting for permission · app · 2 sessions done or failed",
    );
    expect(announcement([], [done, failed])).toBe(
      "2 sessions are done or failed: Task s-1 and Task s-2.",
    );
  });
});

describe("the badge", () => {
  it("holds the number of sessions that wait, sent when it changes", async () => {
    const view = await setup();

    view.update(waitingFor("s-1"), waitingFor("s-2"));
    view.update(waitingFor("s-3"));
    view.update(claudeSession("s-1"));
    view.update({ ...claudeSession("s-1"), title: "renamed" });

    expect(view.badges()).toEqual([0, 2, 3, 2]);
  });
});

describe("alerts per status", () => {
  const finished = (id: string, status: "done" | "error") =>
    claudeSession(id, { agent: agent(status, Date.now()) });

  /** Takes `s-2` from working to `status`, and lets it settle. */
  async function reach(view: Awaited<ReturnType<typeof setup>>, status: string) {
    if (status === "done" || status === "error") {
      view.update(finished("s-2", status));
    } else {
      view.update(waitingFor("s-2", status));
    }
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
  }

  const MATRIX: { status: string; kind: AlertKind }[] = [
    { status: "waitingForPermission", kind: "waiting" },
    { status: "done", kind: "done" },
    { status: "error", kind: "error" },
  ];
  const CHOICES = [
    { notify: false, sound: false },
    { notify: true, sound: false },
    { notify: false, sound: true },
    { notify: true, sound: true },
  ];

  for (const { status, kind } of MATRIX) {
    for (const choice of CHOICES) {
      it(`${kind}: notify ${String(choice.notify)}, sound ${String(choice.sound)}`, async () => {
        const view = await setup({ focused: false });
        for (const other of ["waiting", "done", "error"] as const) {
          view.prefs.set(other, { notify: false, sound: false });
        }
        view.prefs.set(kind, choice);

        await reach(view, status);

        expect(view.notifications()).toHaveLength(choice.notify ? 1 : 0);
        expect(view.sounds).toEqual(choice.sound ? [[kind, 60]] : []);
        // Once per wait, whatever happens next.
        await vi.advanceTimersByTimeAsync(COOLDOWN_MS * 2);
        expect(view.notifications()).toHaveLength(choice.notify ? 1 : 0);
        expect(view.sounds).toHaveLength(choice.sound ? 1 : 0);
      });
    }
  }

  it("by default: a notification for a wait and an error, none for a done, no sound", async () => {
    const view = await setup({ focused: false });

    view.update(finished("s-2", "done"));
    await vi.advanceTimersByTimeAsync(COOLDOWN_MS);
    expect(view.notifications()).toEqual([]);
    view.update(finished("s-3", "error"));
    await vi.advanceTimersByTimeAsync(COOLDOWN_MS);
    expect(view.notifications()).toEqual([
      { title: "Task s-3", body: "Error · app", sessionId: "s-3" },
    ]);
    view.update(waitingFor("s-2"));
    await vi.advanceTimersByTimeAsync(COOLDOWN_MS);
    expect(view.notifications()).toHaveLength(2);
    expect(view.sounds).toEqual([]);
  });

  it("play one sound for a burst, the loudest, at the volume set", async () => {
    const view = await setup({ focused: false });
    view.prefs.set("waiting", { sound: true });
    view.prefs.set("error", { sound: true });

    view.update(finished("s-2", "error"), waitingFor("s-3"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);

    expect(view.sounds).toEqual([["waiting", 60]]);
  });

  it("never play sounds closer than the gap, and never late", async () => {
    const view = await setup({ focused: false });
    view.prefs.set("waiting", { notify: false, sound: true });

    view.update(waitingFor("s-2"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    view.update(waitingFor("s-3"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(view.sounds).toHaveLength(1);
    // The second wait is not played once the gap is over.
    await vi.advanceTimersByTimeAsync(SOUND_GAP_MS);
    expect(view.sounds).toHaveLength(1);
  });

  it("play no sound for a session on screen, nor at volume 0", async () => {
    const view = await setup({ focused: true });
    view.prefs.set("waiting", { sound: true });

    // s-1 is on screen.
    view.update(waitingFor("s-1"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(view.sounds).toEqual([]);

    const quiet = await setup({ focused: false });
    quiet.prefs.set("waiting", { sound: true });
    // As `alerts.sound_volume = 0` in the file.
    quiet.prefs.get().soundVolume = 0;
    quiet.update(waitingFor("s-2"));
    await vi.advanceTimersByTimeAsync(SETTLE_MS);
    expect(quiet.sounds).toEqual([]);
  });

  it("count on the badge what each status counts, until seen", async () => {
    const view = await setup({ focused: false });

    view.update(waitingFor("s-1"), finished("s-2", "done"), finished("s-3", "error"));
    expect(view.badges().at(-1)).toBe(3);

    view.prefs.set("done", { badge: false });
    expect(view.badges().at(-1)).toBe(2);
    view.prefs.set("waiting", { badge: false });
    expect(view.badges().at(-1)).toBe(1);

    // Seen: the error no longer counts.
    view.update(claudeSession("s-3", { agent: { ...agent("error", Date.now()), seen: true } }));
    expect(view.badges().at(-1)).toBe(0);
  });
});

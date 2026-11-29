import { describe, expect, it, vi } from "vitest";

import { PathResolver } from "../links/pathResolver";
import type { FilePreview } from "../lib/ipc";
import { changedFile, commandError, content, fakePreview, resolved } from "../test/fakePreview";
import { settle } from "../test/terminalHarness";
import { HISTORY_LIMIT, joinPath, normalise, parentOf, PreviewStore } from "./previewStore";

function setup(options: Parameters<typeof fakePreview>[0] = {}) {
  const preview = fakePreview(options);
  const resolver = new PathResolver(preview.backend.resolvePaths, { batchDelayMs: 0 });
  const hints: string[] = [];
  const store = new PreviewStore(preview.backend, resolver, {
    hint: (text) => {
      hints.push(text);
    },
  });
  return { store, preview, hints };
}

async function idle(): Promise<void> {
  await settle();
  await new Promise((resolve) => setTimeout(resolve, 1));
  await settle();
}

describe("the preview store", () => {
  it("shows the pane with the file opened, and reads it", async () => {
    const { store, preview } = setup({ contents: { "t:a.ts": content("a.ts") } });

    store.open("s1", resolved("a.ts", { line: 3 }));
    expect(store.getState()).toMatchObject({
      visible: true,
      index: 0,
      content: { status: "loading" },
    });
    await idle();

    expect(store.getState().content).toEqual({ status: "ready", value: content("a.ts") });
    expect(preview.callsOf("readPreview")).toEqual([{ token: "t:a.ts", sessionId: "s1" }]);
    expect(preview.callsOf("watchPreview")).toEqual([{ token: "t:a.ts", sessionId: "s1" }]);
  });

  it("goes back and forward, and drops what was ahead when opening something new", async () => {
    const { store } = setup({
      contents: { "t:a.ts": content("a.ts"), "t:b.ts": content("b.ts"), "t:c.ts": content("c.ts") },
    });

    store.open("s1", resolved("a.ts"));
    store.open("s1", resolved("b.ts"));
    expect(store.canGoBack).toBe(true);
    store.back();
    expect(store.current).toMatchObject({ file: { displayPath: "a.ts" } });
    expect(store.canGoForward).toBe(true);
    store.forward();
    expect(store.current).toMatchObject({ file: { displayPath: "b.ts" } });
    store.back();
    store.open("s1", resolved("c.ts"));
    expect(
      store.getState().history.map((each) => each.kind === "file" && each.file.displayPath),
    ).toEqual(["a.ts", "c.ts"]);
    expect(store.canGoForward).toBe(false);
    await idle();
    expect(store.getState().content).toMatchObject({
      status: "ready",
      value: { displayPath: "c.ts" },
    });
  });

  it("keeps a short history, and opening the same file again only moves to its line", () => {
    const { store } = setup();

    for (let index = 0; index < HISTORY_LIMIT + 10; index++)
      store.open("s1", resolved(`f${String(index)}.ts`));
    expect(store.getState().history).toHaveLength(HISTORY_LIMIT);

    store.open("s1", resolved("same.ts", { line: 1 }));
    store.open("s1", resolved("same.ts", { line: 9 }));
    expect(store.getState().history).toHaveLength(HISTORY_LIMIT);
    expect(store.current).toMatchObject({ file: { line: 9 } });
  });

  it("drops the answer of a read that was overtaken", async () => {
    let finish: (value: ReturnType<typeof content>) => void = () => undefined;
    const { store, preview } = setup({ contents: { "t:b.ts": content("b.ts") } });
    preview.backend.readPreview = vi.fn((request: { token: string }) =>
      request.token === "t:a.ts"
        ? new Promise<FilePreview>((resolve) => {
            finish = resolve;
          })
        : Promise.resolve(content("b.ts")),
    );

    store.open("s1", resolved("a.ts"));
    store.open("s1", resolved("b.ts"));
    await idle();
    finish(content("a.ts"));
    await idle();

    expect(store.getState().content).toMatchObject({ value: { displayPath: "b.ts" } });
  });

  it.each([
    ["notFound", "This file no longer exists."],
    ["tooLarge", "This file is too large to preview."],
    ["notPermitted", "termx may not show this file: it belongs to another session, or is no link."],
    ["permissionDenied", "You are not allowed to read this file."],
    ["internal", "it broke"],
  ])("says why a file cannot be shown (%s)", async (kind, message) => {
    const { store } = setup({ contents: { "t:a.ts": commandError(kind, "it broke") } });

    store.open("s1", resolved("a.ts"));
    await idle();

    expect(store.getState().content).toMatchObject({ status: "error", error: { message } });
  });

  it("resolves the path again, once, when its token expired", async () => {
    const { store, preview } = setup({
      files: { "/repo/a.ts": resolved("a.ts", { token: "fresh" }) },
      contents: { old: commandError("tokenExpired"), fresh: content("a.ts") },
    });

    store.open("s1", resolved("a.ts", { token: "old", line: 4 }));
    await idle();

    expect(store.getState().content).toMatchObject({ status: "ready" });
    expect(store.current).toMatchObject({ file: { token: "fresh", line: 4 } });
    expect(preview.callsOf("readPreview")).toEqual([
      { token: "old", sessionId: "s1" },
      { token: "fresh", sessionId: "s1" },
    ]);
  });

  it("reads the file again when it changes on disk, keeping what is shown meanwhile", async () => {
    const { store, preview } = setup({ contents: { "t:a.ts": content("a.ts") } });
    store.open("s1", resolved("a.ts"));
    await idle();

    preview.state.contents["t:a.ts"] = content("a.ts", { text: "const a = 2;\n" });
    preview.fireChanged("t:other.ts");
    preview.fireChanged("t:a.ts");
    expect(store.getState().content).toMatchObject({
      status: "ready",
      value: { text: "const a = 1;\n" },
    });
    await idle();

    expect(store.getState().content).toMatchObject({ value: { text: "const a = 2;\n" } });
    expect(store.getState().revision).toBe(1);
    expect(preview.callsOf("readPreview")).toHaveLength(2);
  });

  it("watches only the file on screen", async () => {
    const { store, preview } = setup({
      contents: { "t:a.ts": content("a.ts"), "t:b.ts": content("b.ts") },
      changes: { available: true, root: "/repo", truncated: false, files: [] },
    });

    store.open("s1", resolved("a.ts"));
    store.open("s1", resolved("b.ts"));
    store.openChanges("s1");
    await idle();

    expect(preview.calls.filter((call) => call.command.endsWith("atchPreview"))).toEqual([
      { command: "watchPreview", args: { token: "t:a.ts", sessionId: "s1" } },
      { command: "unwatchPreview", args: { token: "t:a.ts" } },
      { command: "watchPreview", args: { token: "t:b.ts", sessionId: "s1" } },
      { command: "unwatchPreview", args: { token: "t:b.ts" } },
    ]);
  });

  it("shows the diff of the file on request, and the changes of the repository", async () => {
    const diff = { available: true, hunks: [], truncated: false, binary: false };
    const { store, preview } = setup({
      contents: { "t:a.ts": content("a.ts") },
      diffs: { "t:a.ts": diff },
      changes: {
        available: true,
        root: "/repo",
        truncated: false,
        files: [changedFile("a.ts", "modified")],
      },
    });

    store.open("s1", resolved("a.ts"));
    store.setMode("diff");
    await idle();
    expect(store.getState().diff).toEqual({ status: "ready", value: diff });

    store.openChanges("s1");
    await idle();
    expect(store.getState().changes).toMatchObject({
      status: "ready",
      value: { files: [{ path: "a.ts" }] },
    });
    expect(preview.callsOf("gitRepoChanges")).toEqual([{ sessionId: "s1" }]);
  });

  it("opens the entries of a folder and the relative links of a file", async () => {
    const { store, hints } = setup({
      files: {
        "/repo/src/a.ts": resolved("src/a.ts"),
        "/repo/docs/b.md": resolved("docs/b.md"),
      },
    });

    store.open("s1", resolved("src", { path: "/repo/src", kind: "directory" }));
    await store.openEntry("a.ts");
    expect(store.current).toMatchObject({ file: { displayPath: "src/a.ts" } });

    await store.openRelative("../docs/b.md#L5");
    expect(store.current).toMatchObject({ file: { displayPath: "docs/b.md", line: 5 } });

    await store.openRelative("nowhere.md");
    expect(hints).toEqual(["Nothing to preview at /repo/docs/nowhere.md."]);
  });

  it("opens a file in the editor at its line, and copies its path", async () => {
    const { store, preview, hints } = setup();

    await store.openExternally(resolved("a.ts", { line: 3, column: 2 }));
    await store.copyPath(resolved("a.ts"));

    expect(preview.callsOf("openExternal")).toEqual([{ token: "t:a.ts", line: 3, column: 2 }]);
    expect(preview.callsOf("writeClipboardText")).toEqual(["/repo/a.ts"]);
    expect(hints).toEqual(["Opened in VS Code.", "Path copied."]);
  });
});

describe("a Markdown file that points at another machine", () => {
  it.each([
    "/\\attacker\\share\\x.png",
    "/%5Cattacker%5Cshare%5Cx.png",
    "\\\\attacker\\share\\x.png",
    "//attacker/share/x.png",
    "../../\\attacker\\share\\x.png",
  ])("has no image or link of %s looked up", async (src) => {
    const { store, preview } = setup({ contents: { "t:README.md": content("README.md") } });
    store.open("s1", resolved("README.md"));
    await idle();

    expect(await store.imageFor(src)).toEqual({ kind: "none" });
    await store.openRelative(src);

    expect(preview.callsOf("resolvePaths")).toEqual([]);
  });
});

describe("what the backend that landed says", () => {
  it("names the session of every read, diff, opening and watch", async () => {
    const { store, preview } = setup({
      contents: { "t:a.ts": content("a.ts") },
      diffs: { "t:a.ts": { available: true, hunks: [], truncated: false, binary: false } },
    });

    store.open("s1", resolved("a.ts", { line: 2 }), "diff");
    await idle();
    await store.openExternally(resolved("a.ts", { line: 2 }), "s1");

    expect(preview.callsOf("readPreview")).toEqual([{ token: "t:a.ts", sessionId: "s1" }]);
    expect(preview.callsOf("gitFileDiff")).toEqual([{ token: "t:a.ts", sessionId: "s1" }]);
    expect(preview.callsOf("watchPreview")).toEqual([{ token: "t:a.ts", sessionId: "s1" }]);
    expect(preview.callsOf("openExternal")).toEqual([
      { token: "t:a.ts", line: 2, sessionId: "s1" },
    ]);
  });

  it.each([
    ["macos", "Shown in Finder instead of opened: opening run.sh would run it."],
    ["windows", "Shown in Explorer instead of opened: opening run.sh would run it."],
    ["linux", "Shown in the file manager instead of opened: opening run.sh would run it."],
  ] as const)(
    "says on %s when a file was shown in the file manager instead",
    async (platform, text) => {
      const preview = fakePreview();
      preview.backend.openExternal = () => Promise.resolve({ opened: "revealed" as const });
      const hints: string[] = [];
      const store = new PreviewStore(
        preview.backend,
        new PathResolver(preview.backend.resolvePaths),
        {
          hint: (hint) => hints.push(hint),
          platform,
        },
      );

      await store.openExternally(resolved("run.sh"));

      expect(hints).toEqual([text]);
    },
  );

  it("says when the editor of config.toml opened a file", async () => {
    const preview = fakePreview();
    preview.backend.openExternal = () => Promise.resolve({ opened: "editor" as const });
    const hints: string[] = [];
    const store = new PreviewStore(
      preview.backend,
      new PathResolver(preview.backend.resolvePaths),
      {
        hint: (hint) => hints.push(hint),
      },
    );

    await store.openExternally(resolved("a.ts", { line: 3 }), "s1");

    expect(hints).toEqual(["Opened in your editor."]);
  });

  it("says when live refresh stopped, and watches again on refresh", async () => {
    const { store, preview } = setup({ contents: { "t:a.ts": content("a.ts") } });
    store.open("s1", resolved("a.ts"));
    await idle();

    preview.fireUnwatched("t:other");
    expect(store.getState().liveStopped).toBe(false);
    preview.fireUnwatched("t:a.ts");
    expect(store.getState().liveStopped).toBe(true);

    store.refresh();
    await idle();
    expect(store.getState().liveStopped).toBe(false);
    expect(preview.callsOf("watchPreview")).toHaveLength(2);
  });

  it("says when a link expired and could not be renewed", async () => {
    const { store } = setup({ contents: { "t:a.ts": commandError("tokenExpired") } });

    store.open("s1", resolved("a.ts"));
    await idle();

    // Resolved again (nothing there now): it is gone.
    expect(store.getState().content).toMatchObject({
      status: "error",
      error: { kind: "notFound" },
    });
  });

  it("keeps an image outside the project until it is asked for", async () => {
    const { store, preview } = setup({
      files: {
        "/etc/logo.png": resolved("logo.png", {
          path: "/etc/logo.png",
          outside: true,
          token: "t:etc",
        }),
      },
      contents: {
        "t:README.md": content("README.md"),
        "t:etc": content("logo.png", {
          kind: "image",
          imageUrl: "termx-preview://localhost/t-etc",
        }),
      },
    });
    store.open("s1", resolved("README.md"));
    await idle();

    expect(await store.imageFor("/etc/logo.png")).toEqual({
      kind: "outside",
      path: "/etc/logo.png",
    });
    expect(preview.callsOf("readPreview")).toHaveLength(1);
    expect(await store.imageFor("/etc/logo.png", true)).toEqual({
      kind: "url",
      url: "termx-preview://localhost/t-etc",
    });
  });
});

describe("paths", () => {
  it("are joined and walked with the separator they use", () => {
    expect(joinPath("/repo/src", "a.ts")).toBe("/repo/src/a.ts");
    expect(joinPath("C:\\repo", "a.ts")).toBe("C:\\repo\\a.ts");
    expect(parentOf("/repo/a.md")).toBe("/repo");
    expect(parentOf("/a.md")).toBe("/");
    expect(normalise("/repo/docs/../src/./a.ts")).toBe("/repo/src/a.ts");
    expect(normalise("C:\\repo\\docs\\..\\a.ts")).toBe("C:\\repo\\a.ts");
    // Never above the root, never a `//` that would name another machine.
    expect(normalise("/repo/../../a.png")).toBe("/a.png");
    expect(normalise("/repo/..//attacker/share")).toBe("/attacker/share");
    expect(normalise("/")).toBe("/");
  });
});

import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, beforeEach, describe, expect, it } from "vitest";

import type { ResolvedPath } from "../lib/ipc";
import type { Platform } from "../lib/platform";
import { flush, renderApp } from "../test/fakeWorkspace";
import { highlightLines } from "./highlight";
import {
  changedFile,
  commandError,
  content,
  fakePreview,
  type FakePreviewOptions,
  resolved,
} from "../test/fakePreview";
import { session, workspace } from "../test/workspaceFixtures";

const running = session("s-1", { state: { status: "running" }, terminalId: 1 });

async function open(
  options: FakePreviewOptions,
  target: ResolvedPath,
  { platform = "linux" }: { platform?: Platform } = {},
) {
  const preview = fakePreview(options);
  const app = await renderApp(workspace([running]), { preview, platform });
  act(() => {
    app.workbench.openPath("s-1", target, "preview");
  });
  await flush();
  return app;
}

function pane(): HTMLElement {
  return screen.getByTestId("preview-pane");
}

function key(target: EventTarget, init: KeyboardEventInit) {
  const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  act(() => {
    target.dispatchEvent(event);
  });
  return event;
}

// highlight.js and the languages of this file load on first use. Cold, on a
// busy machine, that takes longer than a test waits for its colours, so they
// are loaded once for the whole file. What a test starts loading anyway is
// waited for after it (see `test/setup.ts`).
beforeAll(async () => {
  await Promise.all([
    highlightLines("const a = 1;", "typescript"),
    highlightLines("# a", "markdown"),
  ]);
}, 60_000);

const scrolled: Element[] = [];

beforeEach(() => {
  scrolled.length = 0;
  Element.prototype.scrollIntoView = function (this: Element) {
    scrolled.push(this);
  };
});

afterEach(() => {
  window.localStorage.clear();
});

describe("a file a program in a session asks to show", () => {
  it("opens in the pane at its line, read with the token of the backend", async () => {
    const preview = fakePreview({
      contents: { "t:notes.md": content("notes.md", { text: "a\nb\nc\n" }) },
    });
    await renderApp(workspace([running]), { preview });

    act(() => {
      preview.requestOpen({
        sessionId: "s-1",
        token: "t:notes.md",
        path: "/repo/notes.md",
        displayPath: "notes.md",
        kind: "file",
        line: 3,
        outside: false,
      });
    });
    await flush();

    expect(within(pane()).getByText("notes.md")).toBeInTheDocument();
    expect(within(pane()).getByText(":3")).toBeInTheDocument();
    expect(preview.callsOf("readPreview")).toContainEqual({
      token: "t:notes.md",
      sessionId: "s-1",
    });
  });

  it("is not shown when it is outside the project: only a click shows such a file", async () => {
    const preview = fakePreview({ contents: { "t:/etc/hosts": content("/etc/hosts") } });
    await renderApp(workspace([running]), { preview });

    act(() => {
      preview.requestOpen({
        sessionId: "s-1",
        token: "t:/etc/hosts",
        path: "/etc/hosts",
        displayPath: "/etc/hosts",
        kind: "file",
        outside: true,
      });
    });
    await flush();

    expect(screen.queryByTestId("preview-pane")).toBeNull();
    expect(preview.callsOf("readPreview")).toEqual([]);
    expect(screen.getByTestId("hint")).toHaveTextContent("only when you click it");
  });
});

describe("the preview pane", () => {
  it("opens on a file path clicked in a terminal, at its line", async () => {
    const text = Array.from(
      { length: 40 },
      (_, index) => `const line${String(index + 1)} = ${String(index)};`,
    ).join("\n");
    await open(
      { contents: { "t:src/a.ts": content("src/a.ts", { text }) } },
      resolved("src/a.ts", { line: 30 }),
    );

    expect(within(pane()).getByText("src/a.ts")).toBeInTheDocument();
    expect(within(pane()).getByText(":30")).toBeInTheDocument();
    const target = pane().querySelector('[data-line="30"]');
    expect(target).toHaveAttribute("data-target");
    expect(target?.textContent).toContain("const line30 = 29;");
    // Line 30 of 18-pixel rows, in the middle of a view of 720.
    expect(screen.getByTestId("code-view").scrollTop).toBe(29.5 * 18 - 360);
    expect(pane().querySelectorAll("[data-target]")).toHaveLength(1);
  });

  it("colours code once highlight.js and its language are loaded", async () => {
    await open(
      { contents: { "t:a.ts": content("a.ts", { text: "const a = 'x'; // note\n" }) } },
      resolved("a.ts"),
    );

    await waitFor(() => {
      expect(pane().querySelector(".hljs-keyword")?.textContent).toBe("const");
    });
    expect(pane().querySelector(".hljs-string")?.textContent).toBe("'x'");
    expect(pane().querySelector(".hljs-comment")?.textContent).toBe("// note");
  });

  it("shows text without a language as it is", async () => {
    await open(
      {
        contents: {
          "t:notes.txt": content("notes.txt", {
            kind: "text",
            language: undefined,
            text: "<b>not html</b>",
          }),
        },
      },
      resolved("notes.txt"),
    );

    expect(within(pane()).getByText("<b>not html</b>")).toBeInTheDocument();
    expect(pane().querySelector("b")).toBeNull();
  });

  it("wraps long lines on request, and remembers it", async () => {
    await open({ contents: { "t:a.ts": content("a.ts") } }, resolved("a.ts"));
    const toggle = within(pane()).getByRole("button", { name: "Wrap long lines" });

    fireEvent.click(toggle);

    expect(screen.getByTestId("code-view")).toHaveAttribute("data-wrap");
    expect(toggle).toHaveAttribute("aria-pressed", "true");
    expect(window.localStorage.getItem("termx.previewWrap")).toBe("true");
  });

  it("renders Markdown, opens its relative links in the preview, and shows its source", async () => {
    const app = await open(
      {
        files: { "/repo/docs/b.md": resolved("docs/b.md") },
        contents: {
          "t:README.md": content("README.md", {
            kind: "markdown",
            language: "markdown",
            text: "# Hello\n\nSee [the guide](docs/b.md).\n",
          }),
          "t:docs/b.md": content("docs/b.md", { kind: "markdown", text: "# Guide\n" }),
        },
      },
      resolved("README.md"),
    );

    expect(await within(pane()).findByRole("heading", { name: "Hello" })).toBeInTheDocument();
    fireEvent.click(within(pane()).getByRole("button", { name: "Show the source" }));
    expect(screen.getByTestId("code-view")).toHaveTextContent("# Hello");
    fireEvent.click(within(pane()).getByRole("button", { name: "Show it rendered" }));

    fireEvent.click(await within(pane()).findByText("the guide"));
    await flush();
    await new Promise((resolve) => setTimeout(resolve, 50));
    await flush();
    expect(await within(pane()).findByRole("heading", { name: "Guide" })).toBeInTheDocument();
    expect(app.preview.callsOf("resolvePaths").at(-1)).toEqual({
      sessionId: "s-1",
      candidates: ["/repo/docs/b.md"],
    });
  });

  it("shows an image fitted, or at its size, on a checkerboard", async () => {
    await open(
      {
        contents: {
          "t:logo.png": content("logo.png", {
            kind: "image",
            imageUrl: "termx-preview://localhost/tok-logo?v=1",
          }),
        },
      },
      resolved("logo.png"),
    );

    const image = within(pane()).getByRole("img", { name: "logo.png" });
    expect(image).toHaveAttribute("src", "termx-preview://localhost/tok-logo?v=1");
    expect(image).toHaveClass("image-checkerboard");
    fireEvent.click(within(pane()).getByRole("button", { name: "Actual size" }));
    expect(pane().querySelector(".image-frame")).toHaveAttribute("data-size", "actual");
  });

  it("never loads an image from anywhere but the termx-preview protocol", async () => {
    await open(
      {
        contents: {
          "t:x.png": content("x.png", { kind: "image", imageUrl: "https://evil.example/x.png" }),
        },
      },
      resolved("x.png"),
    );

    expect(pane().querySelector("img")).toBeNull();
    expect(within(pane()).getByText("This image cannot be shown here.")).toBeInTheDocument();
  });

  it("lists a folder, folders first, and opens an entry", async () => {
    const folder = resolved("src", { path: "/repo/src", kind: "directory" });
    const app = await open(
      {
        files: { "/repo/src/a.ts": resolved("src/a.ts") },
        contents: {
          "t:src": content("src", {
            kind: "directory",
            entries: [
              { name: "lib", kind: "directory" },
              { name: "a.ts", kind: "file" },
            ],
          }),
          "t:src/a.ts": content("src/a.ts"),
        },
      },
      folder,
    );

    const entries = within(pane()).getAllByRole("button", { name: /a\.ts|lib/ });
    expect(entries.map((entry) => entry.textContent)).toEqual(["lib/", "a.ts"]);
    fireEvent.click(within(pane()).getByRole("button", { name: "a.ts" }));
    await flush();
    await new Promise((resolve) => setTimeout(resolve, 50));
    await flush();

    expect(app.preview.callsOf("resolvePaths").at(-1)).toEqual({
      sessionId: "s-1",
      candidates: ["/repo/src/a.ts"],
    });
    expect(within(pane()).getByText("src/a.ts")).toBeInTheDocument();
  });

  it.each([
    [
      "binary",
      { kind: "binary" as const },
      "This file is not text, and termx cannot show it.",
      true,
    ],
  ])(
    "says when a file is %s, with a way to open it elsewhere",
    async (_name, extra, message, external) => {
      await open({ contents: { "t:a.bin": content("a.bin", extra) } }, resolved("a.bin"));

      expect(within(pane()).getByText(message)).toBeInTheDocument();
      expect(
        within(pane()).queryAllByRole("button", { name: "Open in the editor" }).length > 0,
      ).toBe(external);
    },
  );

  it.each([
    ["tooLarge", "This file is too large to preview.", true],
    ["notPermitted", "termx may not show this file", true],
    ["notFound", "This file no longer exists.", false],
  ])("says why a file cannot be read (%s)", async (kind, message, external) => {
    await open({ contents: { "t:a.ts": commandError(kind) } }, resolved("a.ts"));

    const error = screen.getByTestId("preview-error");
    expect(error).toHaveTextContent(message);
    expect(within(error).queryByRole("button", { name: "Open in the editor" }) !== null).toBe(
      external,
    );
  });

  it("says when only the beginning of a file is shown", async () => {
    await open(
      {
        contents: {
          "t:big.log": content("big.log", {
            kind: "text",
            truncated: true,
            sizeBytes: 5 * 1024 * 1024,
          }),
        },
      },
      resolved("big.log"),
    );

    expect(within(pane()).getByRole("status")).toHaveTextContent(
      "Only the beginning of this file is shown (5.0 MB in all).",
    );
  });

  it("opens the file in the editor at its line, and copies its path", async () => {
    const app = await open(
      { contents: { "t:a.ts": content("a.ts") } },
      resolved("a.ts", { line: 7 }),
    );

    fireEvent.click(within(pane()).getByRole("button", { name: "Open in the editor at line 7" }));
    fireEvent.click(within(pane()).getByRole("button", { name: "Copy the path" }));
    await flush();

    expect(app.preview.callsOf("openExternal")).toEqual([
      { token: "t:a.ts", line: 7, sessionId: "s-1" },
    ]);
    expect(app.preview.callsOf("writeClipboardText")).toEqual(["/repo/a.ts"]);
  });

  it("goes back to what it showed before", async () => {
    const app = await open(
      { contents: { "t:a.ts": content("a.ts"), "t:b.ts": content("b.ts") } },
      resolved("a.ts"),
    );
    act(() => {
      app.workbench.openPath("s-1", resolved("b.ts"), "preview");
    });
    await flush();

    fireEvent.click(within(pane()).getByRole("button", { name: "Back" }));
    await flush();
    expect(within(pane()).getByText("a.ts")).toBeInTheDocument();
    expect(within(pane()).getByRole("button", { name: "Back" })).toBeDisabled();
    fireEvent.click(within(pane()).getByRole("button", { name: "Forward" }));
    await flush();
    expect(within(pane()).getByText("b.ts")).toBeInTheDocument();
  });

  it("reads the file again when it changes on disk, in place, and marks what changed", async () => {
    const app = await open(
      { contents: { "t:a.ts": content("a.ts", { text: "one\ntwo\nthree\n" }) } },
      resolved("a.ts"),
    );
    const view = screen.getByTestId("code-view");
    view.scrollTop = 120;

    app.preview.state.contents["t:a.ts"] = content("a.ts", { text: "one\nTWO\nthree\n" });
    act(() => {
      app.preview.fireChanged("t:a.ts");
    });
    await flush();

    expect(screen.getByTestId("code-view")).toBe(view);
    expect(view.scrollTop).toBe(120);
    expect(pane().querySelector('[data-line="2"]')).toHaveTextContent("TWO");
    expect(pane().querySelector('[data-line="2"]')).toHaveAttribute("data-flash");
    expect(pane().querySelector('[data-line="1"]')).not.toHaveAttribute("data-flash");
  });

  it("shows the diff of the file, coloured, with its line numbers", async () => {
    await open(
      {
        contents: { "t:a.ts": content("a.ts") },
        diffs: {
          "t:a.ts": {
            available: true,
            truncated: false,
            binary: false,
            hunks: [
              {
                header: "@@ -1,2 +1,2 @@",
                lines: [
                  { kind: "context", oldLine: 1, newLine: 1, text: "same" },
                  { kind: "del", oldLine: 2, text: "old" },
                  { kind: "add", newLine: 2, text: "new" },
                ],
              },
            ],
          },
        },
      },
      resolved("a.ts"),
    );

    fireEvent.click(screen.getByTestId("preview-diff"));
    await flush();

    const diff = screen.getByTestId("diff-view");
    expect(within(diff).getByText("@@ -1,2 +1,2 @@")).toBeInTheDocument();
    const lines = [...diff.querySelectorAll(".diff-line")];
    expect(lines.map((line) => line.getAttribute("data-kind"))).toEqual(["context", "del", "add"]);
    expect(lines[1]?.textContent).toBe("2−Removed: old");
    expect(lines[2]?.textContent).toBe("2+Added: new");
    expect(screen.getByTestId("preview-diff")).toHaveAttribute("aria-pressed", "true");
  });

  it("says when there is no diff to show", async () => {
    await open(
      {
        contents: { "t:a.ts": content("a.ts") },
        diffs: {
          "t:a.ts": {
            available: false,
            reason: "Not in a Git repository.",
            hunks: [],
            truncated: false,
            binary: false,
          },
        },
      },
      resolved("a.ts"),
    );

    fireEvent.click(screen.getByTestId("preview-diff"));
    await flush();

    expect(within(pane()).getByText("Not in a Git repository.")).toBeInTheDocument();
  });
});

describe("the changes view", () => {
  const changes = {
    available: true,
    root: "/work/app",
    truncated: false,
    files: [
      changedFile("src/a.ts", "modified"),
      changedFile("src/new.ts", "added"),
      changedFile("old.md", "deleted"),
      changedFile("b.ts", "renamed", { oldPath: "a.ts" }),
      changedFile("notes.txt", "untracked"),
    ],
  };

  it("lists the changed files of the session's repository, from the header of its pane", async () => {
    const preview = fakePreview({ changes });
    const app = await renderApp(workspace([running]), { preview });

    fireEvent.click(screen.getByTestId("pane-changes"));
    await flush();

    expect(app.preview.callsOf("gitRepoChanges")).toEqual([{ sessionId: "s-1" }]);
    const items = within(screen.getByTestId("changes-view")).getAllByRole("button");
    expect(items.map((item) => item.getAttribute("aria-label"))).toEqual([
      "Modified: src/a.ts",
      "Added: src/new.ts",
      "Deleted: old.md",
      "Renamed: b.ts, from a.ts",
      "Untracked: notes.txt",
    ]);
    expect(items.map((item) => item.querySelector("svg")?.getAttribute("data-shape"))).toEqual([
      "change-modified",
      "change-added",
      "change-deleted",
      "change-renamed",
      "change-untracked",
    ]);
  });

  it("moves through the list with the arrow keys and shows the diff of a file", async () => {
    const preview = fakePreview({
      changes,
      contents: { "c:src/new.ts": content("src/new.ts") },
      diffs: { "c:src/new.ts": { available: true, hunks: [], truncated: false, binary: false } },
    });
    const app = await renderApp(workspace([running]), { preview, platform: "linux" });
    act(() => {
      app.workbench.openChanges();
    });
    await flush();

    const items = within(screen.getByTestId("changes-view")).getAllByRole("button");
    items[0]?.focus();
    key(items[0] ?? document.body, { key: "ArrowDown" });
    expect(document.activeElement).toBe(items[1]);
    key(items[1] ?? document.body, { key: "End" });
    expect(document.activeElement).toBe(items[4]);
    key(items[4] ?? document.body, { key: "Home" });
    expect(document.activeElement).toBe(items[0]);

    fireEvent.click(items[1] ?? document.body);
    await flush();

    expect(app.preview.callsOf("gitFileDiff")).toEqual([
      { token: "c:src/new.ts", sessionId: "s-1" },
    ]);
    expect(within(pane()).getByText("No changes: the file is as Git has it.")).toBeInTheDocument();
    expect(within(pane()).getByText("src/new.ts")).toBeInTheDocument();
  });

  it.each(["copied", "toString"])(
    "lists a file of a status it does not know (%s)",
    async (status) => {
      const preview = fakePreview({
        changes: {
          available: true,
          root: "/work/app",
          truncated: false,
          files: [changedFile("x.ts", status as "modified")],
        },
      });
      const app = await renderApp(workspace([running]), { preview });
      act(() => {
        app.workbench.openChanges();
      });
      await flush();

      expect(within(screen.getByTestId("changes-view")).getByRole("button")).toHaveAttribute(
        "aria-label",
        "Changed: x.ts",
      );
    },
  );

  it("says when the session is not in a repository, or nothing changed", async () => {
    const preview = fakePreview({
      changes: {
        available: false,
        reason: "Not a Git repository.",
        root: "",
        truncated: false,
        files: [],
      },
    });
    const app = await renderApp(workspace([running]), { preview });
    act(() => {
      app.workbench.openChanges();
    });
    await flush();
    expect(within(pane()).getByText("Not a Git repository.")).toBeInTheDocument();

    preview.state.changes = { available: true, root: "/work/app", truncated: false, files: [] };
    fireEvent.click(within(pane()).getByRole("button", { name: "Refresh" }));
    await flush();
    expect(
      within(pane()).getByText("Nothing changed: the working tree is clean."),
    ).toBeInTheDocument();
  });

  it("is in the menu of a session row", async () => {
    await renderApp(workspace([running]), { preview: fakePreview({ changes }) });

    fireEvent.contextMenu(screen.getByTestId("session-row"));
    fireEvent.click(screen.getByTestId("menu-show-changes"));
    await flush();

    expect(screen.getByTestId("changes-view")).toBeInTheDocument();
  });
});

describe("the keys of the preview", () => {
  it("toggle the pane, and give the keyboard back to the terminal when it closes", async () => {
    const app = await renderApp(workspace([running]), { platform: "linux" });
    expect(screen.queryByTestId("preview-pane")).toBeNull();

    key(document.body, { code: "KeyP", key: "P", ctrlKey: true, shiftKey: true });
    expect(screen.getByTestId("preview-pane")).toBeInTheDocument();
    expect(screen.getByTestId("preview-empty")).toHaveTextContent("Ctrl+click a file path");

    const focusesBefore = app.of("s-1")?.focus.mock.calls.length ?? 0;
    key(document.body, { code: "KeyP", key: "P", ctrlKey: true, shiftKey: true });
    expect(screen.queryByTestId("preview-pane")).toBeNull();
    expect(app.of("s-1")?.focus.mock.calls.length).toBeGreaterThan(focusesBefore);
  });

  it("open the changes view and preview the last path printed", async () => {
    const app = await renderApp(workspace([running]), {
      platform: "macos",
      preview: fakePreview({
        changes: { available: true, root: "/work/app", truncated: false, files: [] },
        contents: { "t:src/a.ts": content("src/a.ts") },
      }),
    });

    key(document.body, { code: "KeyG", key: "g", metaKey: true, shiftKey: true });
    await flush();
    expect(app.preview.callsOf("gitRepoChanges")).toHaveLength(1);

    app.of("s-1")?.lastPrintedPath.mockResolvedValue(resolved("src/a.ts", { line: 2 }));
    key(document.body, { code: "KeyO", key: "o", metaKey: true, shiftKey: true });
    await flush();
    expect(within(pane()).getByText("src/a.ts")).toBeInTheDocument();
    expect(within(pane()).getByText(":2")).toBeInTheDocument();
  });

  it("say so when no path was printed", async () => {
    await renderApp(workspace([running]), { platform: "linux" });

    key(document.body, { code: "KeyO", key: "O", ctrlKey: true, shiftKey: true });
    await flush();

    expect(screen.getAllByText("No file path was printed in this session.").length).toBeGreaterThan(
      0,
    );
  });

  it("search the file with Cmd+F only while the pane has the focus", async () => {
    const app = await open(
      { contents: { "t:a.ts": content("a.ts", { text: "alpha\nbeta\nalphabet\n" }) } },
      resolved("a.ts"),
      { platform: "macos" },
    );

    // In the terminal, the key is the program's.
    const terminal = document.createElement("div");
    terminal.className = "xterm";
    const textarea = document.createElement("textarea");
    terminal.appendChild(textarea);
    document.body.appendChild(terminal);
    const fromTerminal = key(textarea, { code: "KeyF", key: "f", metaKey: true });
    expect(fromTerminal.defaultPrevented).toBe(false);
    expect(screen.queryByTestId("find-input")).toBeNull();

    const view = screen.getByTestId("code-view");
    view.focus();
    const fromPane = key(view, { code: "KeyF", key: "f", metaKey: true });
    expect(fromPane.defaultPrevented).toBe(true);
    const input = await screen.findByTestId("find-input");

    fireEvent.change(input, { target: { value: "ALPHA" } });
    expect(screen.getByTestId("find-count")).toHaveTextContent("1 of 2");
    expect(pane().querySelectorAll("mark.find-match")).toHaveLength(2);
    expect(pane().querySelector("mark[data-active]")?.closest("[data-line]")).toHaveAttribute(
      "data-line",
      "1",
    );

    fireEvent.keyDown(input, { key: "Enter" });
    expect(screen.getByTestId("find-count")).toHaveTextContent("2 of 2");
    expect(pane().querySelector("mark[data-active]")?.closest("[data-line]")).toHaveAttribute(
      "data-line",
      "3",
    );
    fireEvent.keyDown(input, { key: "Enter", shiftKey: true });
    expect(screen.getByTestId("find-count")).toHaveTextContent("1 of 2");

    fireEvent.change(input, { target: { value: "nothing" } });
    expect(screen.getByTestId("find-count")).toHaveTextContent("No results");

    fireEvent.keyDown(input, { key: "Escape" });
    expect(screen.queryByTestId("find-input")).toBeNull();
    expect(pane().querySelectorAll("mark")).toHaveLength(0);
    expect(app.preview.calls).toBeDefined();
  });

  it("resize the pane, and remember its width", async () => {
    await open({ contents: { "t:a.ts": content("a.ts") } }, resolved("a.ts"));
    const resizer = screen.getByTestId("preview-resizer");
    const before = Number(resizer.getAttribute("aria-valuenow"));

    // The pane is on the right: the left arrow makes it wider.
    key(resizer, { key: "ArrowLeft" });

    expect(Number(resizer.getAttribute("aria-valuenow"))).toBe(before + 16);
    expect(window.localStorage.getItem("termx.previewWidth")).toBe(String(before + 16));
  });
});

describe("what the backend that landed tells the pane", () => {
  it("warns, naming the location, when a file is outside the session's folders", async () => {
    await open(
      { contents: { "t:hosts": content("hosts", { kind: "text", path: "/etc/hosts" }) } },
      resolved("hosts", { path: "/etc/hosts", displayPath: "/etc/hosts", outside: true }),
    );

    expect(screen.getByTestId("preview-outside")).toHaveTextContent(
      "Outside the folders of this session and its project: /etc/hosts",
    );
    expect(screen.getByTestId("preview-outside")).toHaveAttribute("role", "alert");
  });

  it("has no warning for a file of the project", async () => {
    await open({ contents: { "t:a.ts": content("a.ts") } }, resolved("a.ts"));

    expect(screen.queryByTestId("preview-outside")).toBeNull();
  });

  it("says when live refresh stopped, and follows the file again on Refresh", async () => {
    const app = await open({ contents: { "t:a.ts": content("a.ts") } }, resolved("a.ts"));

    act(() => {
      app.preview.fireUnwatched("t:a.ts");
    });
    expect(screen.getByTestId("preview-live-stopped")).toHaveTextContent("Live refresh stopped");

    fireEvent.click(
      within(screen.getByTestId("preview-live-stopped")).getByRole("button", { name: "Refresh" }),
    );
    await flush();
    expect(screen.queryByTestId("preview-live-stopped")).toBeNull();
    expect(app.preview.callsOf("watchPreview")).toHaveLength(2);
  });

  it("says when bytes were not text, and how the text was read", async () => {
    await open(
      {
        contents: {
          "t:a.txt": content("a.txt", { kind: "text", lossy: true, encoding: "utf16le" }),
        },
      },
      resolved("a.txt"),
    );

    expect(screen.getByTestId("preview-lossy")).toHaveTextContent("shown as �");
    expect(screen.getByTestId("preview-encoding")).toHaveTextContent("Read as UTF-16 LE.");
  });

  it("says nothing about the text of a file read as plain UTF-8", async () => {
    await open({ contents: { "t:a.ts": content("a.ts", { encoding: "utf8" }) } }, resolved("a.ts"));

    expect(screen.queryByTestId("preview-lossy")).toBeNull();
    expect(screen.queryByTestId("preview-encoding")).toBeNull();
  });

  it("lists links and special files in a folder, and opens only what can be opened", async () => {
    await open(
      {
        contents: {
          "t:src": content("src", {
            kind: "directory",
            truncated: true,
            entries: [
              { name: "lib", kind: "directory" },
              { name: "current", kind: "symlink" },
              { name: "a.ts", kind: "file" },
              { name: "fifo", kind: "other" },
            ],
          }),
        },
      },
      resolved("src", { path: "/repo/src", kind: "directory" }),
    );

    expect(within(pane()).getByRole("button", { name: "current, a link" })).toBeInTheDocument();
    expect(within(pane()).queryByRole("button", { name: /fifo/ })).toBeNull();
    expect(within(pane()).getByText("fifo").closest("[data-kind]")).toHaveAttribute(
      "aria-disabled",
      "true",
    );
    expect(within(pane()).getByText("Only the first 2000 entries are listed.")).toBeInTheDocument();
  });

  it("says when an image is too large to show", async () => {
    await open(
      { contents: { "t:big.png": content("big.png", { kind: "image", truncated: true }) } },
      resolved("big.png"),
    );

    expect(
      within(pane()).getByText("This image is larger than 20 MiB: termx does not show it."),
    ).toBeInTheDocument();
  });

  it("shows how a file changed above its diff", async () => {
    await open(
      {
        contents: { "t:a.ts": content("a.ts") },
        diffs: {
          "t:a.ts": {
            available: true,
            truncated: false,
            binary: false,
            status: "added",
            hunks: [{ header: "@@ -0,0 +1 @@", lines: [{ kind: "add", newLine: 1, text: "x" }] }],
          },
        },
      },
      resolved("a.ts"),
    );
    fireEvent.click(screen.getByTestId("preview-diff"));
    await flush();

    expect(screen.getByTestId("diff-status")).toHaveTextContent("Added");
  });

  it("warns with the backend's words when termx will not run git in a repository", async () => {
    const reason =
      "termx won't run git in this repository because it points outside to a network location.";
    const preview = fakePreview({
      changes: {
        available: false,
        reason,
        reasonKind: "unsafeRepository",
        root: "",
        truncated: false,
        files: [],
      },
    });
    const app = await renderApp(workspace([running]), { preview });
    act(() => {
      app.workbench.openChanges();
    });
    await flush();

    const message = screen.getByTestId("git-unavailable");
    expect(message).toHaveTextContent(reason);
    expect(message).toHaveAttribute("role", "alert");
    expect(message).toHaveAttribute("data-reason-kind", "unsafeRepository");
  });

  it("says when more files changed than are listed", async () => {
    const preview = fakePreview({
      changes: {
        available: true,
        root: "/work/app",
        truncated: true,
        files: [changedFile("a.ts", "modified")],
      },
    });
    const app = await renderApp(workspace([running]), { preview });
    act(() => {
      app.workbench.openChanges();
    });
    await flush();

    expect(screen.getByTestId("changes-truncated")).toHaveTextContent(
      "More than 5000 files changed",
    );
  });
});

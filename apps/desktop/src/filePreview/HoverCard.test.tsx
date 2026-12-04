import { act, fireEvent, screen, within } from "@testing-library/react";
import { beforeAll, describe, expect, it } from "vitest";

import type { FilePreview, ResolvedPath } from "../lib/ipc";
import type { Platform } from "../lib/platform";
import { commandError, content, fakePreview, resolved } from "../test/fakePreview";
import { flush, renderApp } from "../test/fakeWorkspace";
import { session, workspace } from "../test/workspaceFixtures";
import { highlightLines } from "./highlight";

const running = session("s-1", { state: { status: "running" }, terminalId: 1 });
const URL = "termx-preview://localhost/6f1c0d2e9a4b47c8b3e5f60718293a4b?v=1";

beforeAll(async () => {
  await highlightLines("const a = 1;", "typescript");
}, 60_000);

/** The window, with the pointer resting on the link of `target` (no delay). */
async function hover(
  target: ResolvedPath,
  contents: Record<string, FilePreview | ReturnType<typeof commandError>>,
  { platform = "linux" }: { platform?: Platform } = {},
) {
  const preview = fakePreview({ contents });
  const app = await renderApp(workspace([running]), { preview, platform });
  app.workbench.hover.configure({ enabled: true, delayMs: 100 });
  act(() => {
    app.workbench.links.hover?.enter("s-1", target, { x: 40, y: 50 });
  });
  await rest();
  return app;
}

/** Lets the wait of the card (no delay here) and the reads in flight end. */
async function rest(): Promise<void> {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 130));
  });
  await flush();
}

function card(): HTMLElement {
  return screen.getByTestId("hover-card");
}

function key(init: KeyboardEventInit): KeyboardEvent {
  const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  act(() => {
    (document.activeElement ?? document.body).dispatchEvent(event);
  });
  return event;
}

describe("the card shown on hover", () => {
  it("is a non-modal dialog next to the pointer, and takes no focus", async () => {
    const before = document.activeElement;
    const target = resolved("src/app.ts", { line: 2 });
    await hover(target, {
      [target.token]: content("src/app.ts", { text: "const a = 1;\nconst b = 2;\n" }),
    });
    const dialog = screen.getByRole("dialog", { name: "Quick preview of src/app.ts" });
    expect(dialog).toHaveAttribute("aria-modal", "false");
    expect(dialog.dataset.kind).toBe("code");
    expect(document.activeElement).toBe(before);
    // Pressing it moves no focus.
    const press = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    act(() => {
      dialog.dispatchEvent(press);
    });
    expect(press.defaultPrevented).toBe(true);
    expect(within(dialog).getByTestId("hover-card-open")).toHaveAttribute("tabindex", "-1");
  });

  it("shows the first lines of code, the line pointed at marked", async () => {
    const target = resolved("src/app.ts", { line: 2 });
    await hover(target, {
      [target.token]: content("src/app.ts", { text: "const a = 1;\nconst b = 2;\n" }),
    });
    const code = within(card()).getByTestId("hover-card-code");
    expect(code.textContent).toContain("const a = 1;");
    expect(code.querySelector("[data-marked]")?.textContent).toContain("const b = 2;");
  });

  it("shows an image from the termx-preview protocol, with its size", async () => {
    const target = resolved("logo.png");
    await hover(target, {
      [target.token]: content("logo.png", {
        kind: "image",
        text: undefined,
        imageUrl: URL,
        mediaType: "image/png",
        dimensions: { width: 1280, height: 640 },
        sizeBytes: 4096,
      }),
    });
    const image = card().querySelector("img");
    expect(image?.getAttribute("src")).toBe(URL);
    expect(card().textContent).toContain("PNG image · 1280 × 640 · 4 KB");
  });

  it("is quiet when the file cannot be read", async () => {
    const target = resolved("gone.md");
    await hover(target, { [target.token]: commandError("notFound") });
    const error = within(card()).getByTestId("hover-card-error");
    expect(error).toHaveTextContent("This file no longer exists.");
    expect(error).not.toHaveAttribute("role", "alert");
  });

  it("says that a path outside the session opens on a click, and reads nothing", async () => {
    const target = resolved("etc/hosts", { outside: true });
    const app = await hover(target, {}, { platform: "macos" });
    expect(within(card()).getByTestId("hover-card-outside")).toHaveTextContent(
      "termx shows it only when you ⌘-click it",
    );
    expect(app.preview.callsOf("peekPreview")).toEqual([]);
  });

  it("closes on Escape, which the terminal never sees", async () => {
    const target = resolved("a.txt");
    await hover(target, { [target.token]: content("a.txt") });
    const escape = key({ key: "Escape" });
    expect(escape.defaultPrevented).toBe(true);
    expect(screen.queryByTestId("hover-card")).toBeNull();
  });

  it("stays while a modifier is held, and closes when the user types", async () => {
    const target = resolved("a.txt");
    await hover(target, { [target.token]: content("a.txt") });
    key({ key: "Meta", metaKey: true });
    key({ key: "Shift", shiftKey: true });
    expect(screen.getByTestId("hover-card")).toBeInTheDocument();
    const typed = key({ key: "x" });
    // The key still reaches the terminal.
    expect(typed.defaultPrevented).toBe(false);
    expect(screen.queryByTestId("hover-card")).toBeNull();
  });

  it("closes when the window loses the focus, or on a scroll", async () => {
    const target = resolved("a.txt");
    const app = await hover(target, { [target.token]: content("a.txt") });
    act(() => {
      window.dispatchEvent(new Event("blur"));
    });
    expect(screen.queryByTestId("hover-card")).toBeNull();

    act(() => {
      app.workbench.links.hover?.enter("s-1", target, { x: 1, y: 1 });
    });
    await rest();
    expect(screen.getByTestId("hover-card")).toBeInTheDocument();
    act(() => {
      document.body.dispatchEvent(new WheelEvent("wheel", { bubbles: true }));
    });
    expect(screen.queryByTestId("hover-card")).toBeNull();
  });

  it("closes once the pointer moves off the link, even after the card appeared under it", async () => {
    const target = resolved("a.txt");
    await hover(target, { [target.token]: content("a.txt") });
    // A pointer that did not move when the card appeared under it: an
    // enter, and no leave will come.
    act(() => {
      card().dispatchEvent(new PointerEvent("pointerenter"));
    });
    // On the row of the link: it stays.
    act(() => {
      document.body.dispatchEvent(
        new MouseEvent("mousemove", { bubbles: true, clientX: 40, clientY: 60 }),
      );
    });
    await rest();
    expect(screen.getByTestId("hover-card")).toBeInTheDocument();
    // Rows away, on the terminal: as on Windows, where xterm.js says nothing.
    act(() => {
      document.body.dispatchEvent(
        new PointerEvent("pointermove", { bubbles: true, clientX: 40, clientY: 200 }),
      );
    });
    await rest();
    await rest();
    expect(screen.queryByTestId("hover-card")).toBeNull();
  });

  it("opens the file in the preview pane", async () => {
    const target = resolved("a.txt");
    const app = await hover(target, { [target.token]: content("a.txt") });
    fireEvent.click(within(card()).getByTestId("hover-card-open"));
    await flush();
    expect(screen.queryByTestId("hover-card")).toBeNull();
    expect(app.workbench.preview.current).toMatchObject({ kind: "file", file: target });
    expect(screen.getByTestId("preview-pane")).toBeInTheDocument();
  });

  it("closes when the link is clicked open", async () => {
    const target = resolved("a.txt");
    const app = await hover(target, { [target.token]: content("a.txt") });
    act(() => {
      app.workbench.openPath("s-1", target, "preview");
    });
    expect(screen.queryByTestId("hover-card")).toBeNull();
  });

  it("is never shown when turned off in config.toml", async () => {
    const target = resolved("a.txt");
    const preview = fakePreview({ contents: { [target.token]: content("a.txt") } });
    const app = await renderApp(workspace([running]), { preview });
    app.editConfig((view) => {
      view.effective.config.preview = { hover: false, hover_delay_ms: 350 };
      return view;
    });
    expect(app.workbench.hover.getSettings().enabled).toBe(false);
    act(() => {
      app.workbench.links.hover?.enter("s-1", target, { x: 1, y: 1 });
    });
    await rest();
    expect(screen.queryByTestId("hover-card")).toBeNull();
  });
});

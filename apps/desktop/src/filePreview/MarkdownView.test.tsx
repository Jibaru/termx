import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import MarkdownView, { type ResolveImage } from "./MarkdownView";
import { classifyUrl, isLocalImageUrl, safeUrl } from "./urls";

function show(text: string, resolveImage: ResolveImage = () => Promise.resolve({ kind: "none" })) {
  const onOpenRelative = vi.fn();
  const onOpenExternal = vi.fn();
  const view = render(
    <MarkdownView
      text={text}
      onOpenRelative={onOpenRelative}
      onOpenExternal={onOpenExternal}
      resolveImage={resolveImage}
    />,
  );
  return { ...view, onOpenRelative, onOpenExternal };
}

describe("Markdown in the preview", () => {
  it("is rendered, with GitHub's tables and task lists", () => {
    const { container } = show(
      "# Title\n\nSome **bold** text.\n\n| a | b |\n| - | - |\n| 1 | 2 |\n\n- [x] done\n",
    );

    expect(screen.getByRole("heading", { level: 1, name: "Title" })).toBeInTheDocument();
    expect(container.querySelector("strong")?.textContent).toBe("bold");
    expect(screen.getByRole("table")).toBeInTheDocument();
    expect(container.querySelector('input[type="checkbox"]')).toBeChecked();
  });

  it("never runs what the file holds: raw HTML is dropped", () => {
    const { container } = show(
      [
        "<script>window.hacked = true</script>",
        '<iframe src="https://evil.example"></iframe>',
        '<img src="x" onerror="window.hacked = true">',
        '<a href="#" onclick="window.hacked = true">click</a>',
        "<style>body { display: none }</style>",
        "",
        "text after",
      ].join("\n"),
    );

    expect(container.querySelector("script, iframe, style, [onerror], [onclick]")).toBeNull();
    expect(container.querySelector("img")).toBeNull();
    expect((window as unknown as { hacked?: boolean }).hacked).toBeUndefined();
    expect(screen.getByText("text after")).toBeInTheDocument();
  });

  it.each([
    "javascript:alert(1)",
    "JaVaScRiPt:alert(1)",
    "vbscript:msgbox",
    "data:text/html,<script>alert(1)</script>",
    "file:///etc/passwd",
  ])("turns a link to %s into plain text", (href) => {
    const { container } = show(`[click me](${href})`);

    expect(container.querySelector("a")).toBeNull();
    expect(screen.getByText("click me")).toHaveClass("md-link-blocked");
  });

  it("opens links to the web in the browser, and relative links in the preview", () => {
    const { onOpenExternal, onOpenRelative } = show(
      "[site](https://example.com/a) and [doc](../docs/b.md#L3) and [top](#title)",
    );

    fireEvent.click(screen.getByText("site"));
    fireEvent.click(screen.getByText("doc"));
    fireEvent.click(screen.getByText("top"));

    expect(onOpenExternal).toHaveBeenCalledWith("https://example.com/a");
    expect(onOpenRelative).toHaveBeenCalledWith("../docs/b.md#L3");
    expect(onOpenExternal).toHaveBeenCalledTimes(1);
    expect(onOpenRelative).toHaveBeenCalledTimes(1);
  });

  it("scrolls to anchors and footnotes inside the preview, never changing the window's location", () => {
    const scrolled: Element[] = [];
    Element.prototype.scrollIntoView = function (this: Element) {
      scrolled.push(this);
    };
    const hash = window.location.hash;
    const { container, onOpenExternal, onOpenRelative } = show(
      "See [the setup](#getting-started) and a note[^1].\n\n## Getting Started\n\nText.\n\n[^1]: The note.\n",
    );

    const toHeading = screen.getByText("the setup");
    expect(toHeading).not.toHaveAttribute("title");
    const event = new MouseEvent("click", { bubbles: true, cancelable: true });
    toHeading.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(true);
    expect(scrolled.at(-1)).toBe(screen.getByRole("heading", { name: "Getting Started" }));

    const footnote = container.querySelector("a[data-footnote-ref]");
    expect(footnote).not.toBeNull();
    expect(footnote).not.toHaveAttribute("title");
    fireEvent.click(footnote ?? document.body);
    expect(scrolled.at(-1)?.textContent).toContain("The note.");

    expect(window.location.hash).toBe(hash);
    expect(onOpenExternal).not.toHaveBeenCalled();
    expect(onOpenRelative).not.toHaveBeenCalled();
  });

  it("fetches no image from the network: a remote image is a placeholder", () => {
    const resolveImage = vi.fn(() =>
      Promise.resolve({ kind: "url" as const, url: "termx-preview://localhost/tok-x" }),
    );
    const { container } = show(
      "![logo](https://example.com/logo.png) ![p](//cdn.example/p.png) ![d](data:image/png;base64,AAAA)",
      resolveImage,
    );

    expect(container.querySelector("img")).toBeNull();
    expect(screen.getByText("Remote image not loaded: logo")).toBeInTheDocument();
    expect(resolveImage).not.toHaveBeenCalled();
  });

  it("shows a relative image from the termx-preview protocol once it is found", async () => {
    const resolveImage = vi.fn((src: string) =>
      Promise.resolve(
        src === "img/a.png"
          ? { kind: "url" as const, url: "termx-preview://localhost/tok-img" }
          : { kind: "none" as const },
      ),
    );
    const { container } = show("![a](img/a.png) ![b](img/missing.png)", resolveImage);

    await waitFor(() => {
      expect(container.querySelector("img")).toHaveAttribute(
        "src",
        "termx-preview://localhost/tok-img",
      );
    });
    expect(screen.getByText("Image: b")).toBeInTheDocument();
  });

  it("shows an image outside the project only once the user asks, naming where it is", async () => {
    const resolveImage = vi.fn((_src: string, allowOutside?: boolean) =>
      Promise.resolve(
        allowOutside
          ? { kind: "url" as const, url: "termx-preview://localhost/tok-etc" }
          : { kind: "outside" as const, path: "/etc/logo.png" },
      ),
    );
    const { container } = show("![logo](../../etc/logo.png)", resolveImage);

    const placeholder = await screen.findByTestId("md-image-outside");
    expect(placeholder).toHaveTextContent("Image outside the project, at /etc/logo.png.");
    expect(container.querySelector("img")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "Show it" }));
    await waitFor(() => {
      expect(container.querySelector("img")).toHaveAttribute(
        "src",
        "termx-preview://localhost/tok-etc",
      );
    });
    expect(resolveImage).toHaveBeenLastCalledWith("../../etc/logo.png", true);
  });

  it("colours code blocks with a language", async () => {
    const { container } = show("```ts\nconst x = 1;\n```\n\nand `inline` code");

    await waitFor(() => {
      expect(container.querySelector("pre .hljs-keyword")?.textContent).toBe("const");
    });
    expect(screen.getByText("inline").tagName).toBe("CODE");
  });
});

describe("the URLs of the preview", () => {
  it("are sorted by what may be done with them", () => {
    expect(classifyUrl("https://a.b")).toBe("web");
    expect(classifyUrl("mailto:x@y.z")).toBe("mail");
    expect(classifyUrl("#top")).toBe("anchor");
    expect(classifyUrl("docs/a.md")).toBe("relative");
    expect(classifyUrl("C:\\docs\\a.md")).toBe("relative");
    expect(classifyUrl("//cdn.example/x")).toBe("blocked");
    expect(classifyUrl(" javascript:x")).toBe("blocked");
    expect(classifyUrl("")).toBe("blocked");
    expect(safeUrl("javascript:x")).toBe("");
    expect(safeUrl("docs/a.md")).toBe("docs/a.md");
  });

  it("load images from the termx-preview protocol only", () => {
    expect(isLocalImageUrl("termx-preview://localhost/6f1c0d2e?v=1795716005000")).toBe(true);
    expect(isLocalImageUrl("http://termx-preview.localhost/6f1c0d2e")).toBe(true);
    // The asset protocol serves paths: never.
    expect(isLocalImageUrl("http://asset.localhost/repo/a.png")).toBe(false);
    expect(isLocalImageUrl("asset://localhost/repo/a.png")).toBe(false);
    expect(isLocalImageUrl("https://termx-preview.localhost/x")).toBe(false);
    expect(isLocalImageUrl("http://termx-preview.localhost.evil.example/x")).toBe(false);
    expect(isLocalImageUrl("termx-preview://evil.example/x")).toBe(false);
    expect(isLocalImageUrl("termx-preview://localhost//x")).toBe(false);
    expect(isLocalImageUrl("https://example.com/a.png")).toBe(false);
    expect(isLocalImageUrl("data:image/png;base64,AAAA")).toBe(false);
  });
});

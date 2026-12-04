import { describe, expect, it } from "vitest";

import type { FilePreview } from "../lib/ipc";
import { content } from "../test/fakePreview";
import {
  excerptLines,
  HOVER_ENTRIES,
  HOVER_LINES,
  HOVER_PDF_MAX_BYTES,
  hoverViewOf,
  markdownExcerpt,
  typeLabel,
} from "./hoverContent";

const URL = "termx-preview://localhost/6f1c0d2e9a4b47c8b3e5f60718293a4b?v=1";

function binary(path: string, extra: Partial<FilePreview> = {}): FilePreview {
  return content(path, { kind: "binary", language: undefined, text: undefined, ...extra });
}

describe("what the card shown on hover shows, by the kind of file", () => {
  it("an image: from the termx-preview protocol only, with its size", () => {
    const image = content("logo.png", {
      kind: "image",
      imageUrl: URL,
      mediaType: "image/png",
      dimensions: { width: 1280, height: 640 },
      sizeBytes: 2048,
    });
    expect(hoverViewOf(image)).toEqual({
      kind: "image",
      url: URL,
      dimensions: { width: 1280, height: 640 },
      sizeBytes: 2048,
      typeLabel: "PNG image",
    });
    // Too large to load in the card: its size only.
    expect(hoverViewOf({ ...image, imageUrl: undefined, truncated: true })).not.toHaveProperty(
      "url",
    );
    // Never from anywhere else.
    for (const elsewhere of ["https://example.com/a.png", "file:///etc/a.png", "data:image/png,"]) {
      expect(hoverViewOf({ ...image, imageUrl: elsewhere })).not.toHaveProperty("url");
    }
    // An SVG is an image like the others: drawn by an <img>, never put in the page.
    expect(hoverViewOf({ ...image, mediaType: "image/svg+xml" })).toMatchObject({
      kind: "image",
      url: URL,
      typeLabel: "SVG image",
    });
  });

  it("a PDF: its first page once drawn, or why not", () => {
    const pdf = content("design.pdf", { kind: "pdf", mediaType: "application/pdf", sizeBytes: 10 });
    const thumbnail = { pages: 3, url: "data:image/png;base64,AA", width: 10, height: 12 };
    expect(hoverViewOf(pdf, undefined, { thumbnail })).toEqual({
      kind: "pdf",
      sizeBytes: 10,
      tooLarge: false,
      thumbnail,
    });
    expect(hoverViewOf({ ...pdf, sizeBytes: HOVER_PDF_MAX_BYTES + 1 })).toMatchObject({
      tooLarge: true,
    });
    expect(hoverViewOf({ ...pdf, truncated: true })).toMatchObject({ tooLarge: true });
    expect(hoverViewOf(pdf, undefined, { problem: "Locked." })).toMatchObject({
      problem: "Locked.",
    });
  });

  it("code and text: the first lines, with the language to highlight", () => {
    const lines = Array.from({ length: 50 }, (_, index) => `line ${String(index + 1)}`);
    const code = content("src/main.rs", { language: "rust", text: `${lines.join("\n")}\n` });
    const view = hoverViewOf(code);
    expect(view).toMatchObject({ kind: "code", language: "rust", firstLine: 1, more: true });
    expect(view.kind === "code" && view.lines).toEqual(lines.slice(0, HOVER_LINES));

    const text = content("notes.txt", { kind: "text", language: undefined, text: "a\nb\n" });
    expect(hoverViewOf(text)).toMatchObject({ kind: "code", lines: ["a", "b"], more: false });
    expect(hoverViewOf(text)).not.toHaveProperty("language");
    // Cut by the Rust side: there is more, whatever the lines say.
    expect(hoverViewOf({ ...text, truncated: true })).toMatchObject({ more: true });
  });

  it("code at a line: the lines around it, that line marked", () => {
    const lines = Array.from({ length: 100 }, (_, index) => `line ${String(index + 1)}`);
    const code = content("src/main.rs", { language: "rust", text: lines.join("\n") });
    expect(hoverViewOf(code, 42)).toMatchObject({ firstLine: 38, markedLine: 42, more: true });
    // Near the end, the last lines.
    expect(hoverViewOf(code, 99)).toMatchObject({ firstLine: 81, markedLine: 99, more: false });
    // A line past what was read: the start.
    expect(hoverViewOf(code, 5000)).toMatchObject({ firstLine: 1 });
    expect(hoverViewOf(code, 5000)).not.toHaveProperty("markedLine");
  });

  it("Markdown: a short excerpt to render", () => {
    const markdown = content("README.md", {
      kind: "markdown",
      language: "markdown",
      text: "# Title\n\nShort.\n",
    });
    expect(hoverViewOf(markdown)).toEqual({
      kind: "markdown",
      text: "# Title\n\nShort.\n",
      more: false,
    });
  });

  it("a folder: its first entries", () => {
    const entries = Array.from({ length: 20 }, (_, index) => ({
      name: `f${String(index)}`,
      kind: "file" as const,
    }));
    const folder = content("src", { kind: "directory", text: undefined, entries });
    expect(hoverViewOf(folder)).toEqual({
      kind: "directory",
      entries: entries.slice(0, HOVER_ENTRIES),
      more: true,
    });
    expect(hoverViewOf({ ...folder, entries: [] })).toEqual({
      kind: "directory",
      entries: [],
      more: false,
    });
  });

  it("a video or a sound: what it is, never played", () => {
    const video = binary("clip.mp4", { mediaType: "video/mp4", sizeBytes: 99, modifiedAt: 7 });
    expect(hoverViewOf(video)).toEqual({
      kind: "media",
      media: "video",
      typeLabel: "MP4 video",
      sizeBytes: 99,
      modifiedAt: 7,
    });
    expect(hoverViewOf(binary("a.mp3", { mediaType: "audio/mpeg" }))).toMatchObject({
      kind: "media",
      media: "audio",
      typeLabel: "MP3 audio",
    });
    expect(hoverViewOf(binary("a.webm", { mediaType: "video/webm" }))).toMatchObject({
      media: "video",
    });
  });

  it("anything else: its type, size and when it changed", () => {
    expect(hoverViewOf(binary("app.db", { mediaType: "application/vnd.sqlite3" }))).toEqual({
      kind: "file",
      typeLabel: "SQLite database",
      sizeBytes: 13,
      modifiedAt: 0,
    });
    expect(hoverViewOf(binary("termx.dmg"))).toMatchObject({ kind: "file", typeLabel: "DMG file" });
    expect(hoverViewOf(binary("blob"))).toMatchObject({ typeLabel: "Binary file" });
    // A kind this version does not know.
    expect(hoverViewOf(binary("x.new", { kind: "hologram" as FilePreview["kind"] }))).toMatchObject(
      { kind: "file" },
    );
  });
});

describe("the type of a file, in words", () => {
  it("comes from its media type, else from what it is", () => {
    expect(typeLabel(content("a.ts"))).toBe("TypeScript source");
    expect(typeLabel(content("a.rs", { language: "rust" }))).toBe("Rust source");
    expect(typeLabel(content("a.md", { kind: "markdown" }))).toBe("Markdown");
    expect(typeLabel(content("a", { kind: "directory" }))).toBe("Folder");
    expect(typeLabel(content("a.txt", { kind: "text" }))).toBe("Text");
    expect(typeLabel(binary("a.zip", { mediaType: "application/zip" }))).toBe("ZIP archive");
  });
});

describe("excerpts", () => {
  it("of lines, without a last empty line for the final line break", () => {
    expect(excerptLines("a\r\nb\r\n")).toEqual({ lines: ["a", "b"], firstLine: 1, more: false });
    expect(excerptLines("")).toEqual({ lines: [""], firstLine: 1, more: false });
    expect(excerptLines("a\nb\nc", undefined, 2)).toMatchObject({ lines: ["a", "b"], more: true });
  });

  it("of Markdown, cut after a paragraph and never inside a code fence", () => {
    const text = [
      "# Title",
      "",
      "First paragraph.",
      "",
      "```",
      "code",
      "```",
      "",
      "x".repeat(50),
    ].join("\n");
    expect(markdownExcerpt(text, 30)).toEqual({ text: "# Title\n\nFirst paragraph.", more: true });
    const fenced = ["```", "a", "b", "c", "d", "```", "after"].join("\n");
    expect(markdownExcerpt(fenced, 1000, 3)).toEqual({ text: "```\na\nb\n```", more: true });
    expect(markdownExcerpt("short")).toEqual({ text: "short", more: false });
  });
});

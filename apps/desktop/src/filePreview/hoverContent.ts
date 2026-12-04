import type { DirEntry, FilePreview, ImageDimensions } from "../lib/ipc";
import { isLocalImageUrl } from "./urls";

/**
 * What the card shown on hover shows for a file, from what `peekPreview`
 * answered: plain data, decided here so that it can be tested without
 * drawing anything.
 */

/** Lines of a file the card shows. */
export const HOVER_LINES = 20;
/** Entries of a folder the card lists. */
export const HOVER_ENTRIES = 12;
/** Characters of a Markdown file the card renders, at most. */
export const HOVER_MARKDOWN_CHARS = 1200;
/** Lines of a Markdown file the card renders, at most. */
export const HOVER_MARKDOWN_LINES = 24;
/**
 * Largest PDF the card draws the first page of. A larger one shows its
 * size: the preview pane draws it (up to 64 MiB).
 */
export const HOVER_PDF_MAX_BYTES = 16 * 1024 * 1024;

/** The first page of a PDF, as the card shows it. */
export interface PdfPeek {
  pages: number;
  url: string;
  width: number;
  height: number;
}

export type HoverView =
  | {
      kind: "image";
      /** Absent when the image is too large to load in the card. */
      url?: string;
      dimensions?: ImageDimensions;
      sizeBytes: number;
      typeLabel: string;
    }
  | {
      kind: "pdf";
      sizeBytes: number;
      /** The first page, once drawn. */
      thumbnail?: PdfPeek;
      /** Too large to draw in the card. */
      tooLarge: boolean;
      /** Why the first page could not be drawn. */
      problem?: string;
    }
  | {
      kind: "code";
      /** The lines shown, from `firstLine` (counted from 1). */
      lines: string[];
      firstLine: number;
      /** The line the path pointed at, when it is among them. */
      markedLine?: number;
      language?: string;
      /** The text highlighted, for its lines: what `highlightLines` is given. */
      text: string;
      more: boolean;
    }
  | { kind: "markdown"; text: string; more: boolean }
  | {
      kind: "media";
      media: "video" | "audio";
      typeLabel: string;
      sizeBytes: number;
      modifiedAt: number;
    }
  | { kind: "directory"; entries: DirEntry[]; more: boolean }
  | { kind: "file"; typeLabel: string; sizeBytes: number; modifiedAt: number };

/**
 * What the card shows for `preview`, the answer of `peekPreview` for a path
 * the terminal printed (at `line`, if it said one). `pdf` is the first page
 * of a PDF, once drawn.
 */
export function hoverViewOf(
  preview: FilePreview,
  line?: number,
  pdf?: { thumbnail?: PdfPeek; problem?: string },
): HoverView {
  switch (preview.kind) {
    case "image":
      return {
        kind: "image",
        ...(preview.imageUrl && isLocalImageUrl(preview.imageUrl) ? { url: preview.imageUrl } : {}),
        ...(preview.dimensions ? { dimensions: preview.dimensions } : {}),
        sizeBytes: preview.sizeBytes,
        typeLabel: typeLabel(preview),
      };
    case "pdf":
      return {
        kind: "pdf",
        sizeBytes: preview.sizeBytes,
        tooLarge: preview.truncated || preview.sizeBytes > HOVER_PDF_MAX_BYTES,
        ...(pdf?.thumbnail ? { thumbnail: pdf.thumbnail } : {}),
        ...(pdf?.problem ? { problem: pdf.problem } : {}),
      };
    case "markdown": {
      const excerpt = markdownExcerpt(preview.text ?? "");
      return { kind: "markdown", text: excerpt.text, more: excerpt.more || preview.truncated };
    }
    case "code":
    case "text": {
      const text = preview.text ?? "";
      const excerpt = excerptLines(text, line);
      return {
        kind: "code",
        ...excerpt,
        more: excerpt.more || preview.truncated,
        text,
        ...(preview.kind === "code" && preview.language ? { language: preview.language } : {}),
      };
    }
    case "directory": {
      const entries = preview.entries ?? [];
      return {
        kind: "directory",
        entries: entries.slice(0, HOVER_ENTRIES),
        more: preview.truncated || entries.length > HOVER_ENTRIES,
      };
    }
    default: {
      // `binary`, and any kind this version does not know.
      const media = mediaOf(preview.mediaType);
      if (media) {
        return {
          kind: "media",
          media,
          typeLabel: typeLabel(preview),
          sizeBytes: preview.sizeBytes,
          modifiedAt: preview.modifiedAt,
        };
      }
      return {
        kind: "file",
        typeLabel: typeLabel(preview),
        sizeBytes: preview.sizeBytes,
        modifiedAt: preview.modifiedAt,
      };
    }
  }
}

function mediaOf(mediaType: string | undefined): "video" | "audio" | null {
  if (mediaType?.startsWith("video/")) return "video";
  if (mediaType?.startsWith("audio/")) return "audio";
  return null;
}

/**
 * `HOVER_LINES` lines of `text`: from the start, or around `line` (counted
 * from 1) when the path pointed at one that was read.
 */
export function excerptLines(
  text: string,
  line?: number,
  count = HOVER_LINES,
): { lines: string[]; firstLine: number; markedLine?: number; more: boolean } {
  const all = text.split(/\r?\n/);
  // A final line break ends the last line; it starts no new one.
  if (all.length > 1 && all.at(-1) === "") all.pop();
  let start = 0;
  if (line !== undefined && line >= 1 && line <= all.length) {
    // A few lines of context above the line it pointed at.
    start = Math.max(0, Math.min(line - 1 - 4, all.length - count));
  }
  const lines = all.slice(start, start + count);
  return {
    lines,
    firstLine: start + 1,
    ...(line !== undefined && line >= 1 && line <= all.length ? { markedLine: line } : {}),
    more: start + count < all.length,
  };
}

/**
 * The start of a Markdown file, cut at the end of a paragraph (or a line)
 * near `HOVER_MARKDOWN_CHARS`, outside a code fence, so that what is
 * rendered still reads as the file.
 */
export function markdownExcerpt(
  text: string,
  maxChars = HOVER_MARKDOWN_CHARS,
  maxLines = HOVER_MARKDOWN_LINES,
): { text: string; more: boolean } {
  const lines = text.split(/\r?\n/);
  const kept: string[] = [];
  let length = 0;
  let fenced = false;
  let lastBreak = 0;
  for (const line of lines) {
    if (kept.length >= maxLines || length + line.length > maxChars) break;
    kept.push(line);
    length += line.length + 1;
    if (/^\s*(```|~~~)/.test(line)) fenced = !fenced;
    if (!fenced && line.trim() === "") lastBreak = kept.length;
  }
  const more = kept.length < lines.length && lines.slice(kept.length).some((l) => l.trim() !== "");
  if (!more) return { text: kept.join("\n"), more: false };
  // Cut at the last blank line outside a fence; else close an open fence.
  let cut = lastBreak > 0 ? kept.slice(0, lastBreak) : kept;
  if (lastBreak === 0 && fenced) cut = [...cut, "```"];
  return { text: cut.join("\n").trimEnd(), more: true };
}

const TYPE_LABELS: Record<string, string> = {
  "application/pdf": "PDF document",
  "application/zip": "ZIP archive",
  "application/gzip": "Gzip archive",
  "application/zstd": "Zstandard archive",
  "application/x-7z-compressed": "7-Zip archive",
  "application/x-tar": "Tar archive",
  "application/wasm": "WebAssembly module",
  "application/vnd.sqlite3": "SQLite database",
  "image/png": "PNG image",
  "image/jpeg": "JPEG image",
  "image/gif": "GIF image",
  "image/webp": "WebP image",
  "image/bmp": "BMP image",
  "image/x-icon": "Icon",
  "image/avif": "AVIF image",
  "image/heic": "HEIC image",
  "image/svg+xml": "SVG image",
  "video/mp4": "MP4 video",
  "video/quicktime": "QuickTime video",
  "video/webm": "WebM video",
  "video/x-matroska": "Matroska video",
  "video/x-msvideo": "AVI video",
  "video/ogg": "Ogg video",
  "audio/mpeg": "MP3 audio",
  "audio/aac": "AAC audio",
  "audio/mp4": "MPEG-4 audio",
  "audio/wav": "WAV audio",
  "audio/ogg": "Ogg audio",
  "audio/flac": "FLAC audio",
  "audio/x-matroska": "Matroska audio",
};

/** What a file is, in a few words: `PNG image`, `MP4 video`, `Rust source`, `DMG file`. */
export function typeLabel(preview: FilePreview): string {
  const known = preview.mediaType === undefined ? undefined : TYPE_LABELS[preview.mediaType];
  if (known) return known;
  switch (preview.kind) {
    case "directory":
      return "Folder";
    case "markdown":
      return "Markdown";
    case "pdf":
      return "PDF document";
    case "code":
      return preview.language ? `${languageName(preview.language)} source` : "Source code";
    case "text":
      return "Text";
    default: {
      const name = preview.path.split(/[/\\]/).pop() ?? "";
      const dot = name.lastIndexOf(".");
      const extension = dot > 0 ? name.slice(dot + 1) : "";
      return /^[a-z0-9]{1,8}$/i.test(extension) ? `${extension.toUpperCase()} file` : "Binary file";
    }
  }
}

const LANGUAGE_NAMES: Record<string, string> = {
  javascript: "JavaScript",
  typescript: "TypeScript",
  tsx: "TSX",
  jsx: "JSX",
  csharp: "C#",
  cpp: "C++",
  fsharp: "F#",
  "objective-c": "Objective-C",
  php: "PHP",
  html: "HTML",
  css: "CSS",
  scss: "SCSS",
  sql: "SQL",
  json: "JSON",
  yaml: "YAML",
  toml: "TOML",
  xml: "XML",
  ini: "INI",
  hcl: "HCL",
  graphql: "GraphQL",
  powershell: "PowerShell",
  bash: "Shell",
};

function languageName(language: string): string {
  return LANGUAGE_NAMES[language] ?? `${language.charAt(0).toUpperCase()}${language.slice(1)}`;
}

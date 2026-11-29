import { type KeyboardEvent, useRef, useState } from "react";

import { ChangeIcon } from "../icons/ChangeIcon";
import { changeText } from "../icons/changeText";
import { ActualSizeIcon, FileIcon, FolderIcon, SymlinkIcon, WarningIcon } from "../icons/glyphs";
import type {
  DiffLine,
  FilePreview,
  GitChangedFile,
  GitFileDiff,
  GitRepoChanges,
  GitUnavailable,
} from "../lib/ipc";
import { isLocalImageUrl } from "./urls";

/** The views of the preview pane besides code and Markdown. */

export function ImageView({ content }: { content: FilePreview }) {
  const [actualSize, setActualSize] = useState(false);
  const url = content.imageUrl;
  if (!url && content.truncated) {
    return (
      <p className="preview-message">This image is larger than 20 MiB: termx does not show it.</p>
    );
  }
  if (!url || !isLocalImageUrl(url)) {
    return <p className="preview-message">This image cannot be shown here.</p>;
  }
  return (
    <div className="image-view" data-testid="image-view">
      <div className="image-toolbar">
        <button
          type="button"
          className="icon-button"
          aria-pressed={actualSize}
          aria-label={actualSize ? "Fit to the pane" : "Actual size"}
          title={actualSize ? "Fit to the pane" : "Actual size"}
          onClick={() => {
            setActualSize((value) => !value);
          }}
        >
          <ActualSizeIcon />
        </button>
      </div>
      <div className="image-frame" data-size={actualSize ? "actual" : "fit"}>
        <img className="image-checkerboard" src={url} alt={content.displayPath} />
      </div>
    </div>
  );
}

export function DirectoryView({
  content,
  onOpen,
}: {
  content: FilePreview;
  onOpen: (name: string) => void;
}) {
  // In the order the Rust side gives: folders first, then by name.
  const entries = content.entries ?? [];
  if (entries.length === 0) return <p className="preview-message">This folder is empty.</p>;
  return (
    <>
      {content.truncated && (
        <p className="preview-note" role="status">
          Only the first 2000 entries are listed.
        </p>
      )}
      <ul className="directory-view" aria-label={`Contents of ${content.displayPath}`}>
        {entries.map((entry) => (
          <li key={entry.name}>
            {entry.kind === "file" || entry.kind === "directory" || entry.kind === "symlink" ? (
              <button
                type="button"
                className="directory-entry"
                data-kind={entry.kind}
                aria-label={entry.kind === "symlink" ? `${entry.name}, a link` : undefined}
                onClick={() => {
                  onOpen(entry.name);
                }}
              >
                {entry.kind === "directory" ? (
                  <FolderIcon />
                ) : entry.kind === "symlink" ? (
                  <SymlinkIcon />
                ) : (
                  <FileIcon />
                )}
                <span dir="auto">
                  {entry.name}
                  {entry.kind === "directory" ? "/" : ""}
                </span>
              </button>
            ) : (
              // A device, a pipe, a socket, or a kind this version does not
              // know: listed, never opened.
              <span className="directory-entry" data-kind="other" aria-disabled="true">
                <FileIcon />
                <span dir="auto">{entry.name}</span>
                <span className="directory-other">not a file or folder</span>
              </span>
            )}
          </li>
        ))}
      </ul>
    </>
  );
}

/**
 * Why Git said nothing, as the Rust side words it. A repository termx will
 * not run git in (it points to a network location) is a warning, not a
 * plain message.
 */
export function GitUnavailableMessage({
  reason,
  reasonKind,
  fallback,
}: {
  reason: string | undefined;
  reasonKind: GitUnavailable | undefined;
  fallback: string;
}) {
  const unsafe = reasonKind === "unsafeRepository";
  return (
    <p
      className="preview-message"
      data-reason-kind={reasonKind}
      data-testid="git-unavailable"
      {...(unsafe ? { role: "alert" } : {})}
    >
      {unsafe && <WarningIcon tone="warning" />} {reason ?? fallback}
    </p>
  );
}

export function DiffView({ diff }: { diff: GitFileDiff }) {
  if (!diff.available) {
    return (
      <GitUnavailableMessage
        reason={diff.reason}
        reasonKind={diff.reasonKind}
        fallback="There is no diff to show."
      />
    );
  }
  if (diff.binary)
    return <p className="preview-message">This file is binary: it has no text diff.</p>;
  if (diff.hunks.length === 0) {
    return <p className="preview-message">No changes: the file is as Git has it.</p>;
  }
  return (
    <div
      className="diff-view"
      role="region"
      aria-label="Changes to the file"
      tabIndex={0}
      data-testid="diff-view"
    >
      {diff.status && (
        <p className="diff-status" data-testid="diff-status">
          <ChangeIcon status={diff.status} decorative /> {changeText(diff.status).label}
        </p>
      )}
      {diff.hunks.map((hunk, index) => (
        <section key={index} className="diff-hunk">
          <div className="diff-hunk-header">{hunk.header}</div>
          {hunk.lines.map((line, lineIndex) => (
            <div key={lineIndex} className="diff-line" data-kind={line.kind}>
              <span className="diff-number" aria-hidden="true">
                {line.oldLine ?? ""}
              </span>
              <span className="diff-number" aria-hidden="true">
                {line.newLine ?? ""}
              </span>
              <span className="diff-sign" aria-hidden="true">
                {SIGNS[line.kind]}
              </span>
              <code className="diff-text">
                <span className="visually-hidden">{SPOKEN[line.kind]}</span>
                {line.text}
              </code>
            </div>
          ))}
        </section>
      ))}
      {diff.truncated && (
        <p className="preview-message">The diff is too long: only its beginning is shown.</p>
      )}
    </div>
  );
}

const SIGNS: Record<DiffLine["kind"], string> = { add: "+", del: "−", context: " " };
const SPOKEN: Record<DiffLine["kind"], string> = { add: "Added: ", del: "Removed: ", context: "" };

/**
 * The changed files of a repository: the arrow keys move between them,
 * Enter shows the diff of one.
 */
export function ChangesView({
  changes,
  onOpen,
}: {
  changes: GitRepoChanges;
  onOpen: (file: GitChangedFile) => void;
}) {
  const list = useRef<HTMLUListElement>(null);
  if (!changes.available) {
    return (
      <GitUnavailableMessage
        reason={changes.reason}
        reasonKind={changes.reasonKind}
        fallback="This session is not in a Git repository."
      />
    );
  }
  if (changes.files.length === 0) {
    return <p className="preview-message">Nothing changed: the working tree is clean.</p>;
  }

  const onKeyDown = (event: KeyboardEvent<HTMLUListElement>) => {
    const items = [...(list.current?.querySelectorAll<HTMLElement>(".change-item") ?? [])];
    const index = items.indexOf(document.activeElement as HTMLElement);
    let next: number | null = null;
    if (event.key === "ArrowDown") next = Math.min(items.length - 1, index + 1);
    else if (event.key === "ArrowUp") next = Math.max(0, index - 1);
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = items.length - 1;
    if (next === null) return;
    event.preventDefault();
    items[next]?.focus();
  };

  return (
    <>
      {changes.truncated && (
        <p className="preview-note" role="status" data-testid="changes-truncated">
          More than 5000 files changed: only the first 5000 are listed.
        </p>
      )}
      <ul
        ref={list}
        className="changes-view"
        aria-label={`${String(changes.files.length)} changed files`}
        data-testid="changes-view"
        onKeyDown={onKeyDown}
      >
        {changes.files.map((file) => (
          <li key={`${file.status}:${file.path}`}>
            <button
              type="button"
              className="change-item"
              data-status={file.status}
              aria-label={`${changeText(file.status).label}: ${file.path}${file.oldPath ? `, from ${file.oldPath}` : ""}`}
              onClick={() => {
                onOpen(file);
              }}
            >
              <ChangeIcon status={file.status} decorative />
              <span className="change-path" dir="auto">
                {file.path}
              </span>
              {file.oldPath && (
                <span className="change-old-path" dir="auto">
                  from {file.oldPath}
                </span>
              )}
            </button>
          </li>
        ))}
      </ul>
    </>
  );
}

import type { GitChangeStatus } from "../lib/ipc";

/** What each status of a changed file is called, and its colour. */
export const CHANGE_TEXT: Record<GitChangeStatus, { label: string; letter: string; tone: string }> = {
  modified: { label: "Modified", letter: "M", tone: "warning" },
  added: { label: "Added", letter: "A", tone: "success" },
  deleted: { label: "Deleted", letter: "D", tone: "danger" },
  renamed: { label: "Renamed", letter: "R", tone: "info" },
  untracked: { label: "Untracked", letter: "U", tone: "muted" },
};

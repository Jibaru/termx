import type { GitChangeStatus } from "../lib/ipc";

/** What each status of a changed file is called, and its colour. */
export interface ChangeText {
  label: string;
  letter: string;
  tone: string;
}

export const CHANGE_TEXT: Record<GitChangeStatus, ChangeText> = {
  modified: { label: "Modified", letter: "M", tone: "warning" },
  added: { label: "Added", letter: "A", tone: "success" },
  deleted: { label: "Deleted", letter: "D", tone: "danger" },
  renamed: { label: "Renamed", letter: "R", tone: "info" },
  untracked: { label: "Untracked", letter: "U", tone: "muted" },
};

/** A status this version does not know: neutral, neither good nor bad. */
export const UNKNOWN_CHANGE: ChangeText = { label: "Changed", letter: "?", tone: "muted" };

/** Whether `status` is one this version knows (and not a name of `Object.prototype`). */
export function isKnownChange(status: string): status is GitChangeStatus {
  return Object.hasOwn(CHANGE_TEXT, status);
}

/** What the status of a changed file is called, a status this version does not know included. */
export function changeText(status: string): ChangeText {
  return isKnownChange(status) ? CHANGE_TEXT[status] : UNKNOWN_CHANGE;
}

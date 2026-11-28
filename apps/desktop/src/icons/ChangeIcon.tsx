import type { ReactNode } from "react";

import type { GitChangeStatus } from "../lib/ipc";
import { changeText, isKnownChange } from "./changeText";
import { Glyph, type IconSize } from "./Glyph";

/**
 * How a file changed, as a shape in a rounded square, readable without its
 * colour:
 *
 * | Status | Shape |
 * | --- | --- |
 * | modified | a filled dot |
 * | added | a plus |
 * | deleted | a minus |
 * | renamed | an arrow |
 * | untracked | a dashed square with a question mark |
 * | a status this version does not know | an empty square, muted |
 */
export function ChangeIcon({
  status,
  size = 16,
  decorative = false,
}: {
  status: GitChangeStatus;
  size?: IconSize;
  decorative?: boolean;
}) {
  // A status this version does not know is a plain square, in a neutral colour.
  const known = isKnownChange(status) ? status : "unknown";
  const text = changeText(status);
  return (
    <Glyph
      shape={`change-${known}`}
      className="change-icon"
      tone={text.tone}
      size={size}
      label={decorative ? undefined : text.label}
    >
      {SHAPES[known]}
    </Glyph>
  );
}

const SQUARE = <rect x="2" y="2" width="12" height="12" rx="2.5" />;

const SHAPES: Record<GitChangeStatus | "unknown", ReactNode> = {
  unknown: SQUARE,
  modified: (
    <>
      {SQUARE}
      <circle cx="8" cy="8" r="2" fill="currentColor" stroke="none" />
    </>
  ),
  added: (
    <>
      {SQUARE}
      <path d="M8 5v6M5 8h6" />
    </>
  ),
  deleted: (
    <>
      {SQUARE}
      <path d="M5 8h6" />
    </>
  ),
  renamed: (
    <>
      {SQUARE}
      <path d="M5 8h6M8.75 5.75 11 8l-2.25 2.25" />
    </>
  ),
  untracked: (
    <>
      <rect x="2" y="2" width="12" height="12" rx="2.5" strokeDasharray="2.2 2" />
      <path d="M6.5 6.5a1.5 1.5 0 1 1 2.1 1.4c-.4.2-.6.5-.6.95" />
      <path d="M8 10.75h.01" strokeWidth="2" />
    </>
  ),
};

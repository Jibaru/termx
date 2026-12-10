import { type ReactNode, useId } from "react";

import { Glyph, type IconSize } from "./Glyph";
import { type IconStatus, STATUS_TEXT } from "./statusText";

interface StatusIconProps {
  status: IconStatus;
  /**
   * How far along the work is, 0 to 100. A `working` icon becomes a
   * determinate progress ring; other states keep their shape.
   */
  progress?: number | null;
  /**
   * A `done` the user has seen: a grey check instead of the filled one. An
   * `error` keeps its shape, and is dimmed by the CSS of its container.
   */
  seen?: boolean;
  size?: IconSize;
  /** A tooltip more specific than the default, such as the failure message. */
  title?: string;
  /** Leave it out of the accessibility tree, when the words are next to it. */
  decorative?: boolean;
}

/**
 * The state of a session or of its agent, as a glyph drawn in the manner of
 * SF Symbols (our own drawings): readable by its shape alone, and coloured
 * by its tone.
 *
 * | State | Shape |
 * | --- | --- |
 * | working | a dotted circle with an accent sweep, turning once in 1.2 s |
 * | working, with a progress | a determinate progress ring |
 * | done | a filled circle with a knocked-out check |
 * | done, seen; exited cleanly | a grey check |
 * | waiting for permission | a filled triangle with a knocked-out "!" |
 * | waiting for input | a speech bubble with a "?" |
 * | waiting for a sign-in | a filled padlock with a knocked-out keyhole |
 * | error; failed; exited with an error | a filled octagon with a knocked-out × |
 * | warning | an outlined triangle with a "!" |
 * | starting | a dotted circle |
 * | running | a circle with a play mark |
 * | dormant | a crescent |
 * | idle | an empty circle |
 * | unknown | a circle with a "?" |
 *
 * The three waits share the attention tone, the loudest; working and done
 * the accent. Motion stops with `prefers-reduced-motion` (`glyphs.css`).
 */
export function StatusIcon({
  status,
  progress,
  size = 16,
  title,
  seen = false,
  decorative = false,
}: StatusIconProps) {
  // A mask needs an id of its own in the document; React's has colons.
  const mask = `glyph-${useId().replace(/[^a-zA-Z0-9_-]/g, "")}`;
  const text = STATUS_TEXT[status];
  const percent = status === "working" ? clampProgress(progress) : null;
  const seenDone = seen && status === "done";
  const shape =
    percent !== null
      ? "status-working-progress"
      : seenDone
        ? "status-done-seen"
        : `status-${status}`;
  const body =
    percent !== null ? <ProgressRing percent={percent} /> : seenDone ? CHECK : SHAPES[status](mask);
  return (
    <Glyph
      shape={shape}
      className="status-icon"
      tone={seenDone ? "muted" : text.tone}
      size={size}
      label={decorative ? undefined : text.label}
      title={title ?? (seenDone ? SEEN_DONE : text.description)}
    >
      {body}
    </Glyph>
  );
}

const SEEN_DONE = "The agent finished, and you have seen it.";

/** `progress` as a whole percentage, or `null` when it is not one. */
function clampProgress(progress: number | null | undefined): number | null {
  if (typeof progress !== "number" || !Number.isFinite(progress)) return null;
  return Math.round(Math.min(100, Math.max(0, progress)));
}

/** A track, filled clockwise from the top as far as `percent`. */
function ProgressRing({ percent }: { percent: number }) {
  return (
    <>
      <circle className="glyph-ring-track" cx="8" cy="8" r="6" strokeWidth="2.2" />
      {percent > 0 && (
        <circle
          className="icon-progress"
          cx="8"
          cy="8"
          r="6"
          strokeWidth="2.2"
          pathLength={100}
          strokeDasharray={`${String(percent)} 100`}
          transform="rotate(-90 8 8)"
        />
      )}
    </>
  );
}

/**
 * A filled shape with `mark` cut out of it: the mark shows what is behind
 * the icon (the row, its selection), as a filled SF Symbol does.
 */
function knockout(id: string, fill: ReactNode, mark: ReactNode): ReactNode {
  return (
    <>
      <mask id={id} maskUnits="userSpaceOnUse" x="0" y="0" width="16" height="16">
        <rect width="16" height="16" fill="#fff" stroke="none" />
        <g stroke="#000" fill="none" strokeWidth="1.6">
          {mark}
        </g>
      </mask>
      <g mask={`url(#${id})`} fill="currentColor" stroke="none">
        {fill}
      </g>
    </>
  );
}

/** A dot of a mark, for `knockout`: filled black, so cut out. */
const dot = (cx: number, cy: number, r: number) => (
  <circle cx={cx} cy={cy} r={r} fill="#000" stroke="none" />
);

const CHECK = <path d="m3.6 8.4 2.9 2.9 5.9-6.4" strokeWidth="1.6" />;

/** The dotted circle of `starting` and `working`, in the track colour. */
const DOTTED = (
  <circle
    className="glyph-track"
    cx="8"
    cy="8"
    r="6.25"
    strokeWidth="1.7"
    strokeDasharray="0.01 2.454"
  />
);

const RING = <circle cx="8" cy="8" r="6.35" />;

const TRIANGLE =
  "M6.73 2.2a1.46 1.46 0 0 1 2.54 0l5.4 9.6A1.46 1.46 0 0 1 13.4 14H2.6a1.46 1.46 0 0 1-1.27-2.2Z";

const OCTAGON = "M5.4 1.25h5.2l3.65 3.65v5.2l-3.65 3.65H5.4L1.75 10.1V4.9Z";

function octagon(id: string): ReactNode {
  return knockout(
    id,
    <path d={OCTAGON} stroke="currentColor" strokeWidth="1" strokeLinejoin="round" />,
    <path d="m5.75 5.75 4.5 4.5m0-4.5-4.5 4.5" />,
  );
}

const SHAPES: Record<IconStatus, (mask: string) => ReactNode> = {
  working: () => (
    <g className="glyph-spin">
      {DOTTED}
      <path d="M8 1.75a6.25 6.25 0 0 1 6.25 6.25" strokeWidth="1.7" />
    </g>
  ),
  starting: () => DOTTED,
  running: () => (
    <>
      {RING}
      <path d="M6.6 5.4v5.2L10.7 8Z" fill="currentColor" strokeWidth="1" />
    </>
  ),
  dormant: () => <path d="M10.25 2.4A5.85 5.85 0 1 0 13.6 10 4.6 4.6 0 0 1 10.25 2.4Z" />,
  exitedOk: () => CHECK,
  exitedError: octagon,
  failed: octagon,
  error: octagon,
  warning: () => (
    <>
      <path d={TRIANGLE} />
      <path d="M8 5.9v3.3" />
      <circle cx="8" cy="11.35" r=".75" fill="currentColor" stroke="none" />
    </>
  ),
  done: (id) =>
    knockout(id, <circle cx="8" cy="8" r="7" />, <path d="m4.9 8.15 2.05 2.05 4.15-4.4" />),
  waitingForPermission: (id) =>
    knockout(
      id,
      <path d={TRIANGLE} />,
      <>
        <path d="M8 5.6v3.9" />
        {dot(8, 11.6, 0.95)}
      </>,
    ),
  waitingForAuth: (id) => (
    <>
      <path d="M5.2 7V5.3a2.8 2.8 0 0 1 5.6 0V7" strokeWidth="1.5" />
      {knockout(
        id,
        <rect x="2.9" y="6.6" width="10.2" height="7.75" rx="2" />,
        <>
          {dot(8, 9.85, 1.15)}
          <path d="M8 10.4v1.85" strokeWidth="1.3" />
        </>,
      )}
    </>
  ),
  waitingForInput: () => (
    <>
      <path d="M3.5 2.25h9a2 2 0 0 1 2 2v5.5a2 2 0 0 1-2 2H8.6l-3.1 2.4v-2.4h-2a2 2 0 0 1-2-2v-5.5a2 2 0 0 1 2-2Z" />
      <path d="M6.6 5.55a1.45 1.45 0 1 1 2.05 1.32c-.42.2-.65.5-.65.95v.2" />
      <circle cx="8" cy="9.75" r=".8" fill="currentColor" stroke="none" />
    </>
  ),
  idle: () => RING,
  unknown: () => (
    <>
      {RING}
      <path d="M6.5 6.3a1.55 1.55 0 1 1 2.2 1.4c-.45.22-.7.55-.7 1.05v.15" />
      <circle cx="8" cy="10.95" r=".75" fill="currentColor" stroke="none" />
    </>
  ),
};

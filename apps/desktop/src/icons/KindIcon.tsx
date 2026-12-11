import type { SessionKind } from "../lib/ipc";
import { Glyph, type IconSize } from "./Glyph";

const KIND_LABELS: Record<SessionKind, string> = {
  claude: "Claude Code",
  shell: "Shell",
  background: "Background command",
};

interface KindIconProps {
  kind: SessionKind;
  size?: IconSize;
  /** Leave it out of the accessibility tree, when the words are next to it. */
  decorative?: boolean;
}

/**
 * What a session runs, all in the same neutral grey: the kind is context,
 * never news, and the state glyph is what draws the eye.
 *
 * - Claude Code: a window with a prompt and a four-pointed sparkle where a
 *   shell has its cursor. Our own glyph for an agent session, not a brand
 *   mark, and no speech bubble, which is the "waiting for input" state.
 * - Shell: a prompt, `>_`, in a window.
 * - Background command: a cycle, the arrows of something that keeps going.
 */
export function KindIcon({ kind, size = 16, decorative = true }: KindIconProps) {
  const known: SessionKind = kind === "claude" || kind === "background" ? kind : "shell";
  return (
    <Glyph
      shape={`kind-${known}`}
      className={`kind-icon kind-${known}`}
      tone="muted"
      size={size}
      label={decorative ? undefined : KIND_LABELS[known]}
    >
      {known === "claude" ? (
        <>
          <rect x="1.65" y="2.65" width="12.7" height="10.7" rx="2.4" />
          <path d="m4.6 6.1 2 1.9-2 1.9" />
          <path
            d="M10.9 6.1 11.5 8l1.9.6-1.9.6-.6 1.9-.6-1.9-1.9-.6 1.9-.6Z"
            fill="currentColor"
            strokeWidth="0.6"
          />
        </>
      ) : known === "background" ? (
        <>
          <path d="M13.35 7A5.35 5.35 0 0 0 3.55 4.5" />
          <path d="M3.3 1.65v3h3" />
          <path d="M2.65 9a5.35 5.35 0 0 0 9.8 2.5" />
          <path d="M12.7 14.35v-3h-3" />
        </>
      ) : (
        <>
          <rect x="1.65" y="2.65" width="12.7" height="10.7" rx="2.4" />
          <path d="m4.6 6.1 2 1.9-2 1.9M8.2 10h3" />
        </>
      )}
    </Glyph>
  );
}

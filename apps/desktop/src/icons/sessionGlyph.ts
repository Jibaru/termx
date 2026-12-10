import type { AgentView } from "../attention/agent";
import type { SessionKind } from "../lib/ipc";
import type { IconStatus, ProcessStatus } from "./statusText";

/**
 * Which one glyph leads a session, wherever the session is listed (the row
 * of the sidebar, the header of its pane). It carries the whole state:
 *
 * 1. A process that does not run, or is starting, says so: a crescent for a
 *    dormant session, a grey check for a clean exit, a red octagon for an
 *    error exit or a failure, a dotted circle while it starts.
 * 2. A fresh wait for the user: the permission triangle, the question
 *    bubble, the padlock of a sign-in. The loudest, so it comes first.
 * 3. A process that runs with a warning.
 * 4. Anything else the agent reports: working (or its progress ring), done
 *    (grey once seen), error, unknown, or a stale wait (shown neutral).
 * 5. Otherwise the session is idle: nothing for Claude Code, whose rows are
 *    agents by default, and the kind glyph for a shell or a background
 *    command.
 */
export type GlyphChoice =
  | {
      type: "status";
      status: IconStatus;
      progress: number | null;
      /** A done or an error the user has seen. */
      seen: boolean;
      /** A report that is no longer fresh: neutral and still. */
      stale: boolean;
    }
  | { type: "kind"; kind: SessionKind }
  | { type: "none" };

export interface SessionGlyph {
  choice: GlyphChoice;
  /**
   * Names what is drawn: when it changes, the old glyph cross-fades into
   * the new one. A progress that moves is the same glyph, not a new one.
   */
  key: string;
  /** What it means, in words: its accessible name and its tooltip. */
  text: string;
}

export interface SessionGlyphInput {
  kind: SessionKind;
  process: ProcessStatus;
  /** "Exited with code 1", "Not running", "Running"… (`describeState`). */
  processLabel: string;
  /** A longer explanation of the process state, when there is one. */
  processDetail?: string;
  /** What the agent does, when it may be shown (`viewAgent`). */
  agent: AgentView | null;
  /** The tooltip of `agent` (`agentTooltip`). */
  agentText: string | null;
}

const NOT_LIVE: ReadonlySet<ProcessStatus> = new Set([
  "dormant",
  "exitedOk",
  "exitedError",
  "failed",
  "starting",
]);

function status(
  icon: IconStatus,
  extra: Partial<Omit<Extract<GlyphChoice, { type: "status" }>, "type" | "status">> = {},
): GlyphChoice {
  return { type: "status", status: icon, progress: null, seen: false, stale: false, ...extra };
}

function keyOf(choice: GlyphChoice): string {
  switch (choice.type) {
    case "none":
      return "none";
    case "kind":
      return `kind-${choice.kind}`;
    case "status": {
      const variant =
        choice.status === "working" && choice.progress !== null
          ? "-progress"
          : choice.seen && choice.status === "done"
            ? "-seen"
            : "";
      return `${choice.status}${variant}${choice.stale ? "-stale" : ""}`;
    }
  }
}

/** The glyph that leads a session; see `GlyphChoice` for the order. */
export function chooseSessionGlyph(input: SessionGlyphInput): SessionGlyph {
  const { agent } = input;
  const processText = input.processDetail
    ? `${input.processLabel} · ${input.processDetail}`
    : input.processLabel;
  const agentText = input.agentText ?? agent?.longLabel ?? processText;

  let choice: GlyphChoice;
  let text: string;
  if (NOT_LIVE.has(input.process)) {
    choice = status(input.process);
    text = processText;
  } else if (agent?.waiting) {
    choice = status(agent.icon);
    text = agentText;
  } else if (input.process === "warning") {
    choice = status("warning");
    text = processText;
  } else if (agent && agent.icon !== "idle") {
    choice = status(agent.icon, {
      progress: agent.icon === "working" ? agent.progress : null,
      seen: agent.seen,
      stale: agent.stale,
    });
    text = agentText;
  } else {
    choice = input.kind === "claude" ? { type: "none" } : { type: "kind", kind: input.kind };
    text = agent ? agentText : processText;
  }
  return { choice, key: keyOf(choice), text };
}

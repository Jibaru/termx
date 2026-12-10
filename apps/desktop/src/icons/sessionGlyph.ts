import type { AgentView } from "../attention/agent";
import type { SessionKind } from "../lib/ipc";
import type { Tone } from "../workspace/describe";
import type { IconStatus, ProcessStatus } from "./statusText";

/**
 * Which one glyph leads a session, wherever the session is listed (the row
 * of the sidebar, the header of its pane). It carries the whole state, the
 * most informative one first:
 *
 * 1. A process that does not run, or is starting: a crescent for a dormant
 *    session, a grey check for a clean exit, a red octagon for an error
 *    exit or a failure, a dotted circle while it starts. A session termx
 *    will not resume shows the tone of its words: the octagon for one that
 *    exited, the warning triangle for one that is dormant. A done or an
 *    error the user has not seen yet still shows over a clean exit, and an
 *    unseen error over an error exit: the agent said more.
 * 2. News for the user, fresh: a wait (the permission triangle, the
 *    question bubble, the padlock of a sign-in), or an unseen done or error.
 * 3. A process that runs with a warning.
 * 4. Anything else the agent reports: working (or its progress ring), a
 *    seen done (a grey check) or error, unknown, or a stale report (shown
 *    in its shape, but grey and still).
 * 5. Otherwise the session is idle: nothing for Claude Code, whose rows are
 *    agents by default, and the kind glyph for a shell or a background
 *    command.
 */
export type GlyphChoice =
  | {
      type: "status";
      status: IconStatus;
      /** Whose state it is: the agent's report, or the process's. */
      source: "agent" | "process";
      progress: number | null;
      /** A done or an error of the agent the user has seen. */
      seen: boolean;
      /** A report of the agent that is no longer fresh: neutral and still. */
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
  /** The tone of those words: a resume-blocked exit is an error. */
  processTone?: Tone;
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

function fromProcess(status: IconStatus): GlyphChoice {
  return { type: "status", status, source: "process", progress: null, seen: false, stale: false };
}

function fromAgent(agent: AgentView): GlyphChoice {
  return {
    type: "status",
    status: agent.icon,
    source: "agent",
    progress: agent.icon === "working" ? agent.progress : null,
    seen: agent.seen,
    stale: agent.stale,
  };
}

/** The glyph of a process that does not run, in the tone of its words. */
function processStatus(process: ProcessStatus, tone: Tone | undefined): IconStatus {
  if (process !== "exitedOk" && process !== "dormant") return process;
  if (tone === "error") return "failed";
  if (tone === "warn") return "warning";
  return process;
}

/** A fresh done or error the user has not seen yet. */
function unseenFinish(agent: AgentView | null): boolean {
  return (
    agent !== null &&
    (agent.icon === "done" || agent.icon === "error") &&
    !agent.seen &&
    !agent.stale
  );
}

/** What the user should hear about first: a fresh wait, or an unseen finish. */
function isNews(agent: AgentView | null): boolean {
  return agent !== null && (agent.waiting || unseenFinish(agent));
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
  const { agent, process } = input;
  const processText = input.processDetail
    ? `${input.processLabel} · ${input.processDetail}`
    : input.processLabel;
  const agentText = input.agentText ?? agent?.longLabel ?? processText;

  let choice: GlyphChoice;
  let text: string;
  if (NOT_LIVE.has(process)) {
    const drawn = processStatus(process, input.processTone);
    const agentSaysMore =
      unseenFinish(agent) &&
      (drawn === "exitedOk" || (agent?.icon === "error" && drawn === "exitedError"));
    if (agentSaysMore && agent) {
      choice = fromAgent(agent);
      text = `${agentText} · ${processText}`;
    } else {
      choice = fromProcess(drawn);
      text = processText;
    }
  } else if (agent && isNews(agent)) {
    choice = fromAgent(agent);
    text = process === "warning" ? `${agentText} · ${processText}` : agentText;
  } else if (process === "warning") {
    choice = fromProcess("warning");
    text = processText;
  } else if (agent && agent.icon !== "idle") {
    choice = fromAgent(agent);
    text = agentText;
  } else {
    choice = input.kind === "claude" ? { type: "none" } : { type: "kind", kind: input.kind };
    text = agent ? agentText : processText;
  }
  return { choice, key: keyOf(choice), text };
}

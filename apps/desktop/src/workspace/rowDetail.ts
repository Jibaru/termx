import { isWaiting, viewAgent } from "../attention/agent";
import { type PermissionPrompt, toolName } from "../attention/permissionPrompt";
import type { AgentState, Session } from "../lib/ipc";
import { describeState } from "./describe";

/**
 * The second line of a row of the sidebar, which only a session that needs
 * the user, or that failed, has: every other row is a single line.
 *
 * The words are termx's own ("Wants to run", "Exited with code 1"). The
 * only text from elsewhere is the command of a permission prompt, read
 * from the screen of the session (`permissionPrompt.ts`), cleaned and
 * shown as code: never words of a program that could pass for termx's.
 */
export interface RowDetail {
  /** Why the row has a second line. */
  kind: "permission" | "input" | "auth" | "failed";
  /** termx's words: "Wants to run", "Exited with code 1". */
  text: string;
  /** The command or file of a permission prompt, shown as code after `text`. */
  code: string | null;
  /** Since when, for the "· 3m" at the end; `null` to leave it out. */
  since: number | null;
}

/** What a session that waits for a permission wants, in a few words. */
export function permissionVerb(prompt: PermissionPrompt): string {
  if (/^bash\b/i.test(prompt.tool)) return "Wants to run";
  if (/\b(edit|write|create)\b/i.test(prompt.tool)) return "Wants to edit";
  return `Wants to use ${toolName(prompt)}`;
}

/**
 * The second line of the row of `session`, or `null` for a single line.
 * `agent` is its agent state when it may be shown (`shownAgent`), and
 * `prompt` the permission prompt on its screen, when there is one.
 */
export function rowDetail(
  session: Session,
  agent: AgentState | null,
  prompt: PermissionPrompt | null = null,
): RowDetail | null {
  const view = viewAgent(agent);
  if (view && isWaiting(session)) {
    const since = view.waitingSince ?? view.since;
    switch (view.icon) {
      case "waitingForPermission":
        return prompt?.summary
          ? { kind: "permission", text: permissionVerb(prompt), code: prompt.summary, since }
          : { kind: "permission", text: "Needs your permission", code: null, since };
      case "waitingForAuth":
        return { kind: "auth", text: "Waiting for you to sign in", code: null, since };
      default:
        return { kind: "input", text: "Waiting for your answer", code: null, since };
    }
  }
  const state = describeState(session);
  if (state.tone === "error" || state.tone === "warn") {
    return { kind: "failed", text: state.label, code: null, since: session.lastActivityAt };
  }
  if (view?.icon === "error" && !view.seen && !view.stale) {
    return { kind: "failed", text: "Stopped with an error", code: null, since: view.since };
  }
  return null;
}

/**
 * What the island says a waiting session wants, after its title:
 * "wants to run `pnpm test auth`", or termx's own words when the prompt
 * cannot be read.
 */
export function islandWhat(
  session: Session,
  prompt: PermissionPrompt | null,
): { text: string; code: string | null } {
  const view = viewAgent(session.agent);
  switch (view?.icon) {
    case "waitingForPermission":
      return prompt?.summary
        ? { text: permissionVerb(prompt).replace(/^Wants/, "wants"), code: prompt.summary }
        : { text: "needs your permission", code: null };
    case "waitingForAuth":
      return { text: "wants you to sign in", code: null };
    default:
      return { text: "is waiting for your answer", code: null };
  }
}

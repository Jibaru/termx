import type { AgentId, Session } from "../lib/ipc";

/**
 * Which coding agent runs in a session, as the user reads it: its name, as
 * text ("Claude Code", "Codex", "Gemini CLI").
 *
 * The Rust side only ever sends an id (`Session.agentId`); the names live
 * here. An id this version does not know shows nothing.
 *
 * # Marks
 *
 * termx bundles no logo of any vendor: their rules ask for written
 * permission. A one-colour mark whose owner allowed it may be added later
 * from `assets/third-party-marks/` (its own licence, its own README and an
 * entry in THIRD_PARTY_NOTICES.md), by adding it to `MARKS`. Until then
 * `sidebar.agent = "logo"` shows the name, as "name" does.
 */

/**
 * What termx says of the products it names, in Settings › About and in the
 * README (`README.md` must hold the same text: a test checks it).
 */
export const TRADEMARK_NOTICE =
  "termx is an independent project and is not affiliated with or endorsed by Anthropic, OpenAI, Google, GitHub, Microsoft, Anomaly, Charm, Earendil, Amp Inc., Anysphere, Block or the Linux Foundation. Product names are used only to identify compatible software. All trademarks belong to their owners.";

/** How `sidebar.agent` shows the agent of a session. */
export type AgentDisplay = "off" | "name" | "logo";

export const AGENT_NAMES: Readonly<Record<AgentId, string>> = {
  "claude-code": "Claude Code",
  codex: "Codex",
  "gemini-cli": "Gemini CLI",
  copilot: "Copilot",
  opencode: "OpenCode",
  crush: "Crush",
  pi: "Pi",
  amp: "Amp",
  aider: "Aider",
  goose: "Goose",
  cursor: "Cursor",
};

/**
 * The approved one-colour mark of each agent, as the URL of an asset from
 * `assets/third-party-marks/`. Empty: no owner has allowed one yet.
 */
export const MARKS: Readonly<Partial<Record<AgentId, string>>> = {};

/** The name of the agent `id`, or `null` for none or an id this version does not know. */
export function agentName(id: string | null | undefined): string | null {
  if (id == null || !Object.hasOwn(AGENT_NAMES, id)) return null;
  return AGENT_NAMES[id as AgentId];
}

/** The agent of a session, as `display` wants it shown. */
export interface AgentLabel {
  /** The name: the text, or the accessible name of the mark. */
  name: string;
  /** The URL of its approved mark, when `display` is "logo" and it has one. */
  mark: string | null;
}

/**
 * What to show of the agent of `session`, or `null` for nothing: the
 * setting is off, termx does not know the agent, or the session is a
 * background command (those rows get nothing).
 */
export function agentLabel(
  session: Pick<Session, "kind" | "agentId">,
  display: AgentDisplay,
): AgentLabel | null {
  if (display === "off" || session.kind === "background") return null;
  const id = session.agentId;
  const name = agentName(id);
  if (id === null || name === null) return null;
  const mark = display === "logo" ? (MARKS[id] ?? null) : null;
  return { name, mark };
}

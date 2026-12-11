import type { PermissionTarget } from "../attention/permissionPrompt";
import type { SessionId } from "../lib/ipc";

/**
 * The screens of the sessions, as permission prompts are read from them,
 * and the keys typed to answer: set a screen with `show` (it changed `ago`
 * milliseconds before, a second by default: still, and after the wait),
 * read what was typed in `typed`. A session without a screen shows nothing.
 */
export function fakePermissions() {
  const screens = new Map<SessionId, { rows: string[]; at: number }>();
  const cols = 80;
  const typed: { session: SessionId; keys: string }[] = [];
  const target: PermissionTarget = {
    screen: (session) => {
      const rows = screens.get(session.id)?.rows;
      return rows ? { rows, cols } : null;
    },
    changedAt: (session) => screens.get(session.id)?.at ?? null,
    type: (session, keys) => {
      typed.push({ session: session.id, keys });
      return true;
    },
  };
  return {
    target,
    typed,
    show(session: SessionId, rows: string[] | null, ago = 1000) {
      if (rows === null) screens.delete(session);
      else screens.set(session, { rows, at: Date.now() - ago });
    },
  };
}

/** `rows` in a box with sides, as Claude Code draws its prompts. */
export function boxed(rows: string[], width = 72): string[] {
  return [
    `╭${"─".repeat(width)}╮`,
    ...rows.map((row) => `│ ${row.padEnd(width - 2)} │`),
    `╰${"─".repeat(width)}╯`,
  ];
}

/** The permission prompt of Claude Code for `command` (one row per line), as its screen shows it. */
export function bashPrompt(command: string, always = true): string[] {
  const first = command.split("\n")[0] ?? "";
  return [
    `● Bash(${first})`,
    "",
    ...boxed([
      "Bash command",
      "",
      ...command.split("\n").map((line) => `  ${line}`),
      "  Run the tests",
      "",
      "Do you want to proceed?",
      "❯ 1. Yes",
      ...(always
        ? [`  2. Yes, and don't ask again for ${first.split(" ")[0] ?? ""} commands`]
        : []),
      `  ${always ? "3" : "2"}. No, and tell Claude what to do differently (esc)`,
    ]),
  ];
}

import type { PermissionTarget } from "../attention/permissionPrompt";
import type { SessionId } from "../lib/ipc";

/**
 * The screens of the sessions, as permission prompts are read from them,
 * and the keys typed to answer: set a screen with `show`, read what was
 * typed in `typed`. A session without a screen shows nothing.
 */
export function fakePermissions() {
  const screens = new Map<SessionId, string[]>();
  const typed: { session: SessionId; keys: string }[] = [];
  const target: PermissionTarget = {
    screen: (session) => screens.get(session.id) ?? null,
    type: (session, keys) => {
      typed.push({ session: session.id, keys });
      return true;
    },
  };
  return {
    target,
    typed,
    show(session: SessionId, rows: string[] | null) {
      if (rows === null) screens.delete(session);
      else screens.set(session, rows);
    },
  };
}

/** The permission prompt of Claude Code for `command`, as its screen shows it. */
export function bashPrompt(command: string, always = true): string[] {
  return [
    "● Bash(" + command + ")",
    "",
    "╭──────────────────────────────────────────────────────────╮",
    "│ Bash command                                             │",
    "│                                                          │",
    `│   ${command}`,
    "│   Run the tests                                          │",
    "│                                                          │",
    "│ Do you want to proceed?                                  │",
    "│ ❯ 1. Yes                                                 │",
    ...(always
      ? [`│   2. Yes, and don't ask again for ${command.split(" ")[0] ?? ""} commands │`]
      : []),
    `│   ${always ? "3" : "2"}. No, and tell Claude what to do differently (esc) │`,
    "╰──────────────────────────────────────────────────────────╯",
  ];
}

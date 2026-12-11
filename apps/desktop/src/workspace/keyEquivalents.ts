import { type Binding, type CommandId, shortcutOf } from "../keybindings/keybindings";
import type { SessionId, WorkspaceSnapshot } from "../lib/ipc";
import type { Platform } from "../lib/platform";
import { buildSidebar } from "./grouping";

/**
 * The key of each of the first nine sessions, in the order the "go to
 * session n" bindings count them (the whole sidebar, whatever is collapsed
 * or filtered out), written for the user: the sidebar shows them while the
 * modifier is held, and the palette and the inbox at the end of a row.
 */
export function sessionKeyEquivalents(
  workspace: WorkspaceSnapshot,
  bindings: readonly Binding[],
  platform: Platform,
): Map<SessionId, string> {
  const keys = new Map<SessionId, string>();
  buildSidebar(workspace)
    .order.slice(0, 9)
    .forEach((id, index) => {
      const key = shortcutOf(bindings, `jumpToSession${String(index + 1)}` as CommandId, platform);
      if (key !== null) keys.set(id, key);
    });
  return keys;
}

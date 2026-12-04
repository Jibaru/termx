import type { Session } from "../lib/ipc";
import { agentShown, isUnseenFinish, isWaiting, viewAgent } from "./agent";
import type { AlertSettings } from "./alertPrefs";

/**
 * The count on the badge of the app icon: the sessions that wait for the
 * user, the ones that failed and the ones done that the user has not seen,
 * each as far as `settings` counts it. A state of the hooks only counts
 * while the plugin of Claude Code reports (`reporting`).
 */
export function badgeCount(
  sessions: readonly Session[],
  reporting: boolean,
  settings: AlertSettings,
): number {
  let count = 0;
  for (const session of sessions) {
    if (!agentShown(session.agent, reporting)) continue;
    if (isWaiting(session)) {
      if (settings.waiting.badge) count += 1;
    } else if (isUnseenFinish(session)) {
      const kind = viewAgent(session.agent)?.icon === "error" ? "error" : "done";
      if (settings[kind].badge) count += 1;
    }
  }
  return count;
}

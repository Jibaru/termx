import type { Config, Project, SessionId, SidebarSort, WorkspaceSnapshot } from "../lib/ipc";

/**
 * How the sidebar sorts the sessions (`sidebar.sort`): as the user gave
 * them, or by when the user last used each one (`Session.lastUsedAt`, which
 * only what the user does moves). The same rules as
 * `termx_core::workspace::order` on the Rust side:
 *
 * - the sessions of each project are sorted, the most recently used first;
 * - the projects are sorted by their most recently used session;
 * - the background commands stay last, in their section, sorted the same
 *   way within it;
 * - ties keep the order the user gave.
 *
 * Sorting never changes the order the user gave: it is kept, and comes back
 * with "manual". Plain functions; `SidebarOrder` decides when the sidebar
 * shows a new order.
 */

/**
 * The projects of `workspace`, then those of its sessions it does not name
 * (a delta in between), as `buildSidebar` shows them.
 */
function allProjects(workspace: Pick<WorkspaceSnapshot, "sessions" | "projects">): Project[] {
  const projects = [...workspace.projects];
  const known = new Set(projects.map((project) => project.key));
  for (const session of workspace.sessions) {
    if (session.kind === "background" || known.has(session.project.key)) continue;
    known.add(session.project.key);
    projects.push(session.project);
  }
  return projects;
}

/** The sort `config` asks for; "manual" when it says nothing (an older Rust side). */
export function sortModeOf(config: Config | null | undefined): SidebarSort {
  return (config?.sidebar as Partial<Config["sidebar"]> | undefined)?.sort === "recent"
    ? "recent"
    : "manual";
}

/** Places in an order, the first at 0: of the sessions, and of the projects by key. */
export interface Ranking {
  sessions: ReadonlyMap<SessionId, number>;
  projects: ReadonlyMap<string, number>;
}

/** The ranking of recent use of `workspace`. */
export function recentRanking(
  workspace: Pick<WorkspaceSnapshot, "sessions" | "projects">,
): Ranking {
  // `Array.prototype.sort` is stable: ties keep the order of the user.
  const sessions = [...workspace.sessions].sort((a, b) => b.lastUsedAt - a.lastUsedAt);
  const latest = new Map<string, number>();
  for (const session of workspace.sessions) {
    // A background command is shown in its own section, not with its project.
    if (session.kind === "background") continue;
    const key = session.project.key;
    latest.set(key, Math.max(latest.get(key) ?? 0, session.lastUsedAt));
  }
  const projects = allProjects(workspace).sort(
    (a, b) => (latest.get(b.key) ?? 0) - (latest.get(a.key) ?? 0),
  );
  return {
    sessions: new Map(sessions.map((session, index) => [session.id, index])),
    projects: new Map(projects.map((project, index) => [project.key, index])),
  };
}

/**
 * `workspace` with its sessions and projects in the order of `ranking`. A
 * session or a project the ranking does not know (created or reopened since
 * it was made) comes first: it was just used, or it is new.
 */
export function arrange(workspace: WorkspaceSnapshot, ranking: Ranking): WorkspaceSnapshot {
  const sessions = [...workspace.sessions].sort(
    (a, b) => (ranking.sessions.get(a.id) ?? -1) - (ranking.sessions.get(b.id) ?? -1),
  );
  const projects = allProjects(workspace).sort(
    (a, b) => (ranking.projects.get(a.key) ?? -1) - (ranking.projects.get(b.key) ?? -1),
  );
  const same =
    sessions.every((session, index) => session === workspace.sessions[index]) &&
    projects.length === workspace.projects.length &&
    projects.every((project, index) => project === workspace.projects[index]);
  return same ? workspace : { ...workspace, sessions, projects };
}

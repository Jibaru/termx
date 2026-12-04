import { useMemo } from "react";

import { FILTER_LABELS, filterCount } from "../attention/activity";
import type { WorkspaceSnapshot } from "../lib/ipc";
import { useAgentsReported, useShortcut, useUi, useWorkbench } from "../workspace/context";

/**
 * The filter of the sidebar, while one is on: what it shows and how many,
 * at the top of the sidebar. A click shows every session again; the
 * shortcut goes on to the next filter.
 */
export function ActivityFilterChip({ workspace }: { workspace: WorkspaceSnapshot }) {
  const workbench = useWorkbench();
  const { activityFilter: filter } = useUi();
  const reported = useAgentsReported();
  const shortcut = useShortcut("cycleActivityFilter");
  const count = useMemo(
    () => filterCount(workspace, filter, reported),
    [workspace, filter, reported],
  );
  if (filter === "all") return null;
  const label = FILTER_LABELS[filter];
  const hint = `Showing ${label.toLowerCase()} sessions only. Click to show all${
    shortcut ? `; ${shortcut} for the next filter` : ""
  }.`;
  return (
    <div className="activity-filter" data-testid="activity-filter">
      <button
        type="button"
        className="activity-filter-chip"
        data-testid="activity-filter-chip"
        data-filter={filter}
        aria-label={`Filter: ${label}, ${String(count)} session${count === 1 ? "" : "s"}. Show all sessions`}
        title={hint}
        onClick={workbench.clearActivityFilter}
      >
        <span className="activity-filter-label">{label}</span>
        <span className="activity-filter-count">{count}</span>
        <span className="activity-filter-clear" aria-hidden="true">
          ×
        </span>
      </button>
    </div>
  );
}

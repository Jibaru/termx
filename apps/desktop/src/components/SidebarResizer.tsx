import { SIDEBAR_MAX_WIDTH, SIDEBAR_MIN_WIDTH } from "../lib/sidebarWidth";
import { EdgeResizer } from "./EdgeResizer";

interface SidebarResizerProps {
  width: number;
  /** While dragging. */
  onResize: (width: number) => void;
  /** Once the width is settled, to remember it. */
  onCommit: (width: number) => void;
}

/** The edge of the sidebar: drag it, or use the arrow keys, to resize. */
export function SidebarResizer({ width, onResize, onCommit }: SidebarResizerProps) {
  return (
    <EdgeResizer
      width={width}
      min={SIDEBAR_MIN_WIDTH}
      max={SIDEBAR_MAX_WIDTH}
      side="left"
      label="Resize the sidebar"
      className="sidebar-resizer"
      testId="sidebar-resizer"
      onResize={onResize}
      onCommit={onCommit}
    />
  );
}

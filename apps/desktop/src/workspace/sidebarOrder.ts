import type { SidebarSort, WorkspaceSnapshot } from "../lib/ipc";
import { arrange, type Ranking, recentRanking } from "./sorting";

/**
 * Why the order of the sidebar is held still for now:
 *
 * - `pointer`: the pointer is over the sidebar, where a row that moves
 *   would move under it (and the row just clicked is, by definition, the
 *   most recent one);
 * - `keyboard`: the focus is in the list of sessions, moving through it;
 * - `modifier`: Cmd (Ctrl elsewhere) is held, as it is while the hints of
 *   Cmd+1 to Cmd+9 show and while those shortcuts are pressed one after the
 *   other.
 */
export type HoldReason = "pointer" | "keyboard" | "modifier";

/**
 * The order the sidebar shows, and when it changes. In "manual" it is the
 * order of the user, at once. In "recent" it is the order of recent use,
 * but held still while the user is in the sidebar or going through it with
 * the keyboard: a new order is shown once they leave, rows moving to their
 * places. Everything that counts the rows as the user sees them (the hints
 * and shortcuts Cmd+1 to Cmd+9, next and previous session, the palette)
 * uses `arrange`, so it counts the same rows.
 */
export class SidebarOrder {
  private mode: SidebarSort = "manual";
  private readonly holds = new Set<HoldReason>();
  /** The order shown while held, in "recent"; `null` otherwise. */
  private frozen: Ranking | null = null;
  private version = 0;
  private readonly listeners = new Set<() => void>();
  private memo: {
    workspace: WorkspaceSnapshot;
    mode: SidebarSort;
    frozen: Ranking | null;
    arranged: WorkspaceSnapshot;
  } | null = null;

  /** `current` is the workspace as the window knows it, to hold its order. */
  constructor(private readonly current: () => WorkspaceSnapshot | null) {}

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  /** Changes whenever what `arrange` returns may change for the same workspace. */
  getVersion = (): number => this.version;

  getMode = (): SidebarSort => this.mode;

  /** Whether a new order waits for the user to leave the sidebar. */
  isHeld = (): boolean => this.holds.size > 0;

  /**
   * Sorts as `mode` says from now on. Asked for on purpose, the new order is
   * shown at once, held there if the user is in the sidebar.
   */
  setMode(mode: SidebarSort): void {
    if (mode === this.mode) return;
    this.mode = mode;
    this.frozen = null;
    if (this.isHeld()) this.freeze();
    this.changed();
  }

  /** Holds the order still for `reason`, until `release`. */
  hold(reason: HoldReason): void {
    if (this.holds.has(reason)) return;
    if (this.holds.size === 0) this.freeze();
    this.holds.add(reason);
  }

  /** Ends a hold: with none left, the order of recent use shows. */
  release(reason: HoldReason): void {
    if (!this.holds.delete(reason) || this.holds.size > 0) return;
    const was = this.frozen;
    this.frozen = null;
    if (was) this.changed();
  }

  /** `workspace` in the order the sidebar shows. The same object for the same inputs. */
  arrange(workspace: WorkspaceSnapshot): WorkspaceSnapshot {
    const memo = this.memo;
    if (memo?.workspace === workspace && memo.mode === this.mode && memo.frozen === this.frozen) {
      return memo.arranged;
    }
    const arranged =
      this.mode === "manual"
        ? workspace
        : arrange(workspace, this.frozen ?? recentRanking(workspace));
    this.memo = { workspace, mode: this.mode, frozen: this.frozen, arranged };
    return arranged;
  }

  /** Keeps the order shown now: that of the workspace the window drew last. */
  private freeze(): void {
    if (this.mode !== "recent") return;
    const workspace = this.current();
    this.frozen = workspace ? recentRanking(workspace) : null;
  }

  private changed(): void {
    this.version += 1;
    for (const listener of this.listeners) listener();
  }
}

import type { SessionId } from "../lib/ipc";

/** How many sessions the history remembers, the oldest forgotten first. */
export const FOCUS_HISTORY_LIMIT = 50;

/**
 * The sessions the user focused, in order, to go back and forward through
 * them as in a browser.
 *
 * Focusing a session adds it after the current one and drops what was
 * ahead; focusing the current one again changes nothing. Going back or
 * forward skips the sessions that no longer exist (`exists`), without
 * forgetting them: a session reopened later is found again. The history
 * moves before the focus does, so the focus that follows a move is the
 * current entry already, and adds nothing.
 */
export class FocusHistory {
  private entries: SessionId[] = [];
  private index = -1;

  constructor(private readonly limit = FOCUS_HISTORY_LIMIT) {}

  /** The session the history is at, if any. */
  current(): SessionId | null {
    return this.entries[this.index] ?? null;
  }

  /** The sessions remembered, oldest first. */
  list(): readonly SessionId[] {
    return this.entries;
  }

  /** Records that `id` got the focus. */
  visit(id: SessionId): void {
    if (this.current() === id) return;
    this.entries = [...this.entries.slice(0, this.index + 1), id];
    if (this.entries.length > this.limit) {
      this.entries = this.entries.slice(this.entries.length - this.limit);
    }
    this.index = this.entries.length - 1;
  }

  /**
   * The closest earlier session that `exists` and is not the current one,
   * with where it is, without moving: move there with `moveTo` once it is
   * on screen. `null` when there is none.
   */
  peekBack(exists: (id: SessionId) => boolean): { id: SessionId; at: number } | null {
    return this.peek(-1, exists);
  }

  /** Like `peekBack`, towards the sessions focused later. */
  peekForward(exists: (id: SessionId) => boolean): { id: SessionId; at: number } | null {
    return this.peek(1, exists);
  }

  /** Moves to the entry `at`, found by `peekBack` or `peekForward`. */
  moveTo(at: number): void {
    if (at >= 0 && at < this.entries.length) this.index = at;
  }

  /**
   * Moves to the closest earlier session that `exists` and is not the
   * current one, and returns it; `null`, without moving, when there is none.
   */
  back(exists: (id: SessionId) => boolean): SessionId | null {
    return this.move(-1, exists);
  }

  /** Like `back`, towards the sessions focused later. */
  forward(exists: (id: SessionId) => boolean): SessionId | null {
    return this.move(1, exists);
  }

  private move(step: 1 | -1, exists: (id: SessionId) => boolean): SessionId | null {
    const found = this.peek(step, exists);
    if (found) this.index = found.at;
    return found?.id ?? null;
  }

  private peek(
    step: 1 | -1,
    exists: (id: SessionId) => boolean,
  ): { id: SessionId; at: number } | null {
    const from = this.current();
    for (let at = this.index + step; at >= 0 && at < this.entries.length; at += step) {
      const id = this.entries[at];
      if (id !== undefined && id !== from && exists(id)) return { id, at };
    }
    return null;
  }
}

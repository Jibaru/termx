import type { SessionSendRequested } from "../lib/ipc";
import type { ClaudeBackend } from "./backend";

/** A send the user is asked about, and until when. */
export interface PendingSend {
  request: SessionSendRequested;
  /** `Date.now()` when it stops waiting: no answer by then is a no. */
  expiresAt: number;
}

/**
 * The sends programs asked for (`send_to_session`) that wait for the user:
 * each is shown until the user allows or denies it, or its time runs out.
 * Nothing is typed unless the user chooses Allow.
 */
export class SendRequestStore {
  private pending: readonly PendingSend[] = [];
  private readonly listeners = new Set<() => void>();
  private readonly timers = new Map<number, ReturnType<typeof setTimeout>>();
  private started = false;

  constructor(
    readonly backend: ClaudeBackend,
    private readonly now: () => number = Date.now,
  ) {}

  /** Starts listening to the Rust side. Runs once. */
  start(): void {
    if (this.started) return;
    this.started = true;
    void this.backend.onSessionSendRequested(this.add);
    void this.backend.onSessionSendEnded(this.remove);
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  readonly getView = (): readonly PendingSend[] => this.pending;

  /** Answers the send `id`; it is no longer shown. */
  answer(id: number, allow: boolean): Promise<boolean> {
    this.remove(id);
    return this.backend.answerSessionSend(id, allow).catch(() => false);
  }

  private readonly add = (request: SessionSendRequested): void => {
    if (this.pending.some((pending) => pending.request.id === request.id)) return;
    this.pending = [...this.pending, { request, expiresAt: this.now() + request.timeoutMs }];
    // The Rust side says when it stops waiting; this is in case it cannot.
    this.timers.set(
      request.id,
      setTimeout(() => {
        this.remove(request.id);
      }, request.timeoutMs + 1000),
    );
    this.emit();
  };

  private readonly remove = (id: number): void => {
    const timer = this.timers.get(id);
    if (timer !== undefined) clearTimeout(timer);
    this.timers.delete(id);
    if (!this.pending.some((pending) => pending.request.id === id)) return;
    this.pending = this.pending.filter((pending) => pending.request.id !== id);
    this.emit();
  };

  private emit(): void {
    for (const listener of this.listeners) listener();
  }
}

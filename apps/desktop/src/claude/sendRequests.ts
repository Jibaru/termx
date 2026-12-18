import type { SessionSendRequested, SkillSetupRequested } from "../lib/ipc";
import type { ClaudeBackend } from "./backend";

/** What every request a program makes and the user answers has. */
export interface ApprovalRequest {
  id: number;
  /** How long the user has to answer; no answer is a no. */
  timeoutMs: number;
}

/** A request the user is asked about, and until when. */
export interface PendingRequest<R extends ApprovalRequest> {
  request: R;
  /** `Date.now()` when it stops waiting: no answer by then is a no. */
  expiresAt: number;
}

/** A send the user is asked about, and until when. */
export type PendingSend = PendingRequest<SessionSendRequested>;

/** An install or removal of the plugin the user is asked about, and until when. */
export type PendingSkillSetup = PendingRequest<SkillSetupRequested>;

/** Where requests of one kind come from, and where their answers go. */
export interface ApprovalSource<R extends ApprovalRequest> {
  onRequested(handler: (request: R) => void): Promise<() => void>;
  onEnded(handler: (id: number) => void): Promise<() => void>;
  answer(id: number, allow: boolean): Promise<boolean>;
}

/**
 * Requests programs make that wait for the user: each is shown until the
 * user allows or denies it, or its time runs out. Nothing happens unless the
 * user chooses Allow.
 */
export class ApprovalStore<R extends ApprovalRequest> {
  private pending: readonly PendingRequest<R>[] = [];
  private readonly listeners = new Set<() => void>();
  private readonly timers = new Map<number, ReturnType<typeof setTimeout>>();
  private started = false;

  constructor(
    private readonly source: ApprovalSource<R>,
    private readonly now: () => number = Date.now,
  ) {}

  /** Starts listening to the Rust side. Runs once. */
  start(): void {
    if (this.started) return;
    this.started = true;
    void this.source.onRequested(this.add);
    void this.source.onEnded(this.remove);
  }

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  readonly getView = (): readonly PendingRequest<R>[] => this.pending;

  /** Answers the request `id`; it is no longer shown. */
  answer(id: number, allow: boolean): Promise<boolean> {
    this.remove(id);
    return this.source.answer(id, allow).catch(() => false);
  }

  private readonly add = (request: R): void => {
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

/**
 * The sends programs asked for (`send_to_session`) that wait for the user.
 * Nothing is typed unless the user chooses Allow.
 */
export class SendRequestStore extends ApprovalStore<SessionSendRequested> {
  constructor(backend: ClaudeBackend, now?: () => number) {
    super(
      {
        onRequested: (handler) => backend.onSessionSendRequested(handler),
        onEnded: (handler) => backend.onSessionSendEnded(handler),
        answer: (id, allow) => backend.answerSessionSend(id, allow),
      },
      now,
    );
  }
}

/**
 * The installs and removals of the plugin programs asked for (the `termx`
 * command line) that wait for the user. Nothing changes unless the user
 * chooses Allow.
 */
export class SkillSetupStore extends ApprovalStore<SkillSetupRequested> {
  constructor(backend: ClaudeBackend, now?: () => number) {
    super(
      {
        onRequested: (handler) => backend.onSkillSetupRequested(handler),
        onEnded: (handler) => backend.onSkillSetupEnded(handler),
        answer: (id, allow) => backend.answerSkillSetup(id, allow),
      },
      now,
    );
  }
}

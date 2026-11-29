import { isCommandError, type PathResolution, type ResolvedPath, type SessionId } from "../lib/ipc";
import { isNetworkPath, isRemoteFileUri } from "./networkPaths";

/**
 * Asks the Rust side which candidate paths exist, few times and in batches.
 *
 * - Requests that come close together (`batchDelayMs`) go out as one call
 *   per session, each candidate once, at most `MAX_BATCH` (64) per call:
 *   the Rust side looks at no more.
 * - Answers are kept for a short time per session: `ttlMs` for a path that
 *   exists, `missingTtlMs` for one that does not, so that hovering a line
 *   again asks nothing while a file that appears is found soon after. The
 *   folder of a session can change, which is why it is short.
 * - A path on another machine or a device is never sent, whoever asks
 *   (`networkPaths.ts`): it is answered as missing at once.
 * - A call that fails for any reason but a `CommandError` (the command does
 *   not exist in this build, the IPC is broken) stops all asking for
 *   `backoffMs`: links are a convenience and must never flood the log.
 */

/** The Rust side looks at most at this many candidates per call (`resolvePaths`). */
export const MAX_BATCH = 64;

export interface PathResolverOptions {
  batchDelayMs?: number;
  ttlMs?: number;
  missingTtlMs?: number;
  backoffMs?: number;
  maxBatch?: number;
  /** At most this many answers are kept. */
  maxEntries?: number;
  now?: () => number;
}

export type ResolvePaths = (request: {
  sessionId: SessionId;
  candidates: string[];
}) => Promise<PathResolution[]>;

interface Entry {
  resolved: ResolvedPath | null;
  expires: number;
}

interface Waiter {
  resolve: (result: ResolvedPath | null) => void;
}

export class PathResolver {
  readonly batchDelayMs: number;
  private readonly ttlMs: number;
  private readonly missingTtlMs: number;
  private readonly backoffMs: number;
  private readonly maxBatch: number;
  private readonly maxEntries: number;
  private readonly now: () => number;

  private readonly cache = new Map<string, Entry>();
  /** Per session, the candidates waiting for the next call and who waits for them. */
  private readonly pending = new Map<SessionId, Map<string, Waiter[]>>();
  private timer: ReturnType<typeof setTimeout> | null = null;
  private pausedUntil = 0;
  /** How many calls were made: for tests and for the numbers of the pull request. */
  calls = 0;

  constructor(
    private readonly resolvePaths: ResolvePaths,
    options: PathResolverOptions = {},
  ) {
    this.batchDelayMs = options.batchDelayMs ?? 30;
    this.ttlMs = options.ttlMs ?? 10_000;
    this.missingTtlMs = options.missingTtlMs ?? 5_000;
    this.backoffMs = options.backoffMs ?? 60_000;
    this.maxBatch = options.maxBatch ?? MAX_BATCH;
    this.maxEntries = options.maxEntries ?? 2_000;
    this.now = options.now ?? Date.now;
  }

  /** The answer kept for `path`: `undefined` when there is none, or it is too old. */
  peek(sessionId: SessionId, path: string): ResolvedPath | null | undefined {
    const key = cacheKey(sessionId, path);
    const entry = this.cache.get(key);
    if (!entry) return undefined;
    if (entry.expires <= this.now()) {
      this.cache.delete(key);
      return undefined;
    }
    return entry.resolved;
  }

  /** What each of `paths` is: from what is kept, else from the next batch. */
  resolve(
    sessionId: SessionId,
    paths: readonly string[],
  ): Promise<Map<string, ResolvedPath | null>> {
    const result = new Map<string, ResolvedPath | null>();
    const waits: Promise<void>[] = [];
    for (const path of new Set(paths)) {
      if (isNetworkPath(path) || isRemoteFileUri(path)) {
        result.set(path, null);
        continue;
      }
      const known = this.peek(sessionId, path);
      if (known !== undefined) {
        result.set(path, known);
        continue;
      }
      if (this.now() < this.pausedUntil) {
        result.set(path, null);
        continue;
      }
      waits.push(
        this.enqueue(sessionId, path).then((resolved) => {
          result.set(path, resolved);
        }),
      );
    }
    if (waits.length === 0) return Promise.resolve(result);
    return Promise.all(waits).then(() => result);
  }

  /** The first of `paths` that exists, if any. */
  async first(sessionId: SessionId, paths: readonly string[]): Promise<ResolvedPath | null> {
    const answers = await this.resolve(sessionId, paths);
    for (const path of paths) {
      const resolved = answers.get(path);
      if (resolved) return resolved;
    }
    return null;
  }

  /** Forgets what was kept: for a session, or for all. */
  invalidate(sessionId?: SessionId): void {
    if (sessionId === undefined) {
      this.cache.clear();
      return;
    }
    const prefix = `${sessionId}\u0000`;
    for (const key of [...this.cache.keys()]) if (key.startsWith(prefix)) this.cache.delete(key);
  }

  private enqueue(sessionId: SessionId, path: string): Promise<ResolvedPath | null> {
    return new Promise((resolve) => {
      let session = this.pending.get(sessionId);
      if (!session) {
        session = new Map();
        this.pending.set(sessionId, session);
      }
      const waiters = session.get(path);
      if (waiters) waiters.push({ resolve });
      else session.set(path, [{ resolve }]);
      this.timer ??= setTimeout(() => {
        this.timer = null;
        this.flush();
      }, this.batchDelayMs);
    });
  }

  private flush(): void {
    const pending = [...this.pending];
    this.pending.clear();
    for (const [sessionId, waiting] of pending) {
      const candidates = [...waiting.keys()];
      for (let start = 0; start < candidates.length; start += this.maxBatch) {
        this.send(sessionId, candidates.slice(start, start + this.maxBatch), waiting);
      }
    }
  }

  private send(sessionId: SessionId, candidates: string[], waiting: Map<string, Waiter[]>): void {
    const settle = (candidate: string, resolved: ResolvedPath | null) => {
      for (const waiter of waiting.get(candidate) ?? []) waiter.resolve(resolved);
    };
    this.calls += 1;
    this.resolvePaths({ sessionId, candidates }).then(
      (answers) => {
        const byCandidate = new Map(answers.map((answer) => [answer.candidate, answer.resolved]));
        for (const candidate of candidates) {
          const resolved = byCandidate.get(candidate) ?? null;
          this.store(sessionId, candidate, resolved);
          settle(candidate, resolved);
        }
      },
      (error: unknown) => {
        if (!isCommandError(error)) this.pausedUntil = this.now() + this.backoffMs;
        for (const candidate of candidates) settle(candidate, null);
      },
    );
  }

  private store(sessionId: SessionId, path: string, resolved: ResolvedPath | null): void {
    if (this.cache.size >= this.maxEntries) {
      // The oldest first: a Map keeps the order things were put in.
      const oldest = this.cache.keys().next().value;
      if (oldest !== undefined) this.cache.delete(oldest);
    }
    this.cache.set(cacheKey(sessionId, path), {
      resolved,
      expires: this.now() + (resolved ? this.ttlMs : this.missingTtlMs),
    });
  }
}

function cacheKey(sessionId: SessionId, path: string): string {
  return `${sessionId}\u0000${path}`;
}

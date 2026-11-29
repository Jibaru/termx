import type { RestartAnswer, UpdateStatus } from "../lib/ipc";
import type { UpdatesBackend } from "../updates/backend";

/**
 * The updater on the Rust side, mocked: it records every command, answers
 * a restart as told, and lets a test send the statuses the Rust side would.
 */
export function fakeUpdates(
  initial: UpdateStatus = { state: "idle" },
  options: { running?: number } = {},
) {
  const calls: { command: keyof UpdatesBackend; args: unknown[] }[] = [];
  let status = initial;
  let listener: ((status: UpdateStatus) => void) | null = null;
  let running = options.running ?? 0;

  const backend: UpdatesBackend = {
    getUpdateStatus: () => {
      calls.push({ command: "getUpdateStatus", args: [] });
      return Promise.resolve(status);
    },
    checkForUpdates: () => {
      calls.push({ command: "checkForUpdates", args: [] });
      return Promise.resolve();
    },
    restartToUpdate: (force) => {
      calls.push({ command: "restartToUpdate", args: [force] });
      const answer: RestartAnswer =
        running > 0 && !force ? { outcome: "sessionsRunning", running } : { outcome: "restarting" };
      return Promise.resolve(answer);
    },
    installUpdateOnQuit: (enabled) => {
      calls.push({ command: "installUpdateOnQuit", args: [enabled] });
      if (status.state === "ready") send({ ...status, installOnQuit: enabled });
      return Promise.resolve();
    },
    openUpdatePage: () => {
      calls.push({ command: "openUpdatePage", args: [] });
      return Promise.resolve();
    },
    onUpdateStatus: (handler) => {
      listener = handler;
      return Promise.resolve(() => {
        listener = null;
      });
    },
  };

  /** What the Rust side emits with `updates-changed`. */
  function send(next: UpdateStatus): void {
    status = next;
    listener?.(next);
  }

  return {
    backend,
    calls,
    send,
    callsOf: (command: keyof UpdatesBackend) =>
      calls.filter((call) => call.command === command).map((call) => call.args),
    setRunning: (count: number) => {
      running = count;
    },
  };
}

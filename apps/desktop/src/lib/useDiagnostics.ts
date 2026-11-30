import { useState } from "react";

import { describeError, exportDiagnostics, openLogFolder } from "./ipc";

export type DiagnosticsStatus =
  { kind: "idle" } | { kind: "busy" } | { kind: "done" | "failed"; text: string };

export interface Diagnostics {
  status: DiagnosticsStatus;
  openLogs: () => void;
  exportBundle: () => void;
}

/**
 * Getting the logs out of the app: open the log folder, or export a
 * diagnostics bundle, and what came of the last attempt.
 */
export function useDiagnostics(): Diagnostics {
  const [status, setStatus] = useState<DiagnosticsStatus>({ kind: "idle" });

  const run = (action: () => Promise<string | null>) => {
    setStatus({ kind: "busy" });
    action()
      .then((text) => {
        setStatus(text === null ? { kind: "idle" } : { kind: "done", text });
      })
      .catch((error: unknown) => {
        setStatus({ kind: "failed", text: describeError(error) });
      });
  };

  return {
    status,
    openLogs: () => {
      run(() => openLogFolder().then(() => null));
    },
    exportBundle: () => {
      run(() => exportDiagnostics().then((bundle) => `Saved ${bundle.path}`));
    },
  };
}

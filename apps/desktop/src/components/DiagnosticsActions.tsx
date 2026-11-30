import { type DiagnosticsStatus, useDiagnostics } from "../lib/useDiagnostics";

/** Where the bundle was saved, or why the last action failed. */
export function DiagnosticsMessage({ status }: { status: DiagnosticsStatus }) {
  if (status.kind !== "done" && status.kind !== "failed") return null;
  return (
    <p
      className="diagnostics-status"
      data-kind={status.kind}
      data-testid="diagnostics-status"
      role={status.kind === "failed" ? "alert" : "status"}
    >
      {status.text}
    </p>
  );
}

/**
 * The two actions as buttons, for the error fallback, where the sidebar
 * and its menu are gone.
 */
export function DiagnosticsActions() {
  const { status, openLogs, exportBundle } = useDiagnostics();

  return (
    <div className="diagnostics-actions">
      <div className="diagnostics-buttons">
        <button
          type="button"
          className="link-button"
          disabled={status.kind === "busy"}
          onClick={openLogs}
        >
          Open log folder
        </button>
        <button
          type="button"
          className="link-button"
          disabled={status.kind === "busy"}
          onClick={exportBundle}
        >
          Export diagnostics
        </button>
      </div>
      <DiagnosticsMessage status={status} />
    </div>
  );
}

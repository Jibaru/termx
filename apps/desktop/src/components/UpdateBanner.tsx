import { useSyncExternalStore } from "react";

import { CloseIcon, InfoIcon, WarningIcon } from "../icons/glyphs";
import { describeUpdate } from "../updates/describe";
import { statusKey, type UpdateStore, type UpdateView } from "../updates/updateStore";
import { useWorkbench } from "../workspace/context";
import { Modal } from "./Modal";

function useUpdates(store: UpdateStore): UpdateView {
  return useSyncExternalStore(store.subscribe, store.getView);
}

/**
 * The strip that says a new version of termx is ready ("Restart to
 * update", or "Update on quit"), or where to download it where termx
 * cannot install it itself; and the answer to Check for Updates. It never
 * restarts termx by itself, and asks first when sessions run.
 */
export function UpdateBanner() {
  const workbench = useWorkbench();
  const store = workbench.updates;
  const view = useUpdates(store);
  const { status } = view;
  const text = describeUpdate(status, view.asked);
  const dismissed = view.dismissed === statusKey(status);

  return (
    <>
      {text !== null && !dismissed && (
        <div
          className="banner"
          data-tone={status.state === "failed" ? "warn" : "info"}
          data-testid="update-banner"
          data-state={status.state}
          role="status"
        >
          {status.state === "failed" ? (
            <WarningIcon className="banner-icon" />
          ) : (
            <InfoIcon className="banner-icon" />
          )}
          <span className="banner-text" title={text}>
            {text}
            {view.error !== null && <span className="banner-detail"> {view.error}</span>}
          </span>
          {status.state === "ready" && (
            <>
              <button
                type="button"
                className="button button-primary button-small"
                data-testid="update-restart"
                onClick={() => void store.restart()}
              >
                Restart to update
              </button>
              <button
                type="button"
                className="button button-small"
                data-testid="update-on-quit"
                aria-pressed={status.installOnQuit}
                onClick={() => void store.updateOnQuit(!status.installOnQuit)}
              >
                {status.installOnQuit ? "Don’t update on quit" : "Update on quit"}
              </button>
            </>
          )}
          {(status.state === "available" || status.state === "unavailable") && (
            <button
              type="button"
              className="button button-small"
              data-testid="update-open-page"
              onClick={() => void store.openPage()}
            >
              {status.state === "available" ? "Download" : "Releases"}
            </button>
          )}
          <button
            type="button"
            className="icon-button"
            aria-label="Dismiss"
            title="Dismiss"
            onClick={store.dismiss}
          >
            <CloseIcon />
          </button>
        </div>
      )}
      {view.confirm && status.state === "ready" && (
        <ConfirmUpdateRestartDialog
          running={view.confirm.running}
          version={status.version}
          store={store}
        />
      )}
    </>
  );
}

/** Asks before a restart to update stops running sessions. */
function ConfirmUpdateRestartDialog({
  running,
  version,
  store,
}: {
  running: number;
  version: string;
  store: UpdateStore;
}) {
  const sessions = running === 1 ? "1 session is" : `${String(running)} sessions are`;
  return (
    <Modal
      title={`Restart to install termx ${version}?`}
      role="alertdialog"
      testId="confirm-update-restart-dialog"
      onClose={store.cancelConfirm}
      describedBy="confirm-update-restart-text"
    >
      <p className="modal-text" id="confirm-update-restart-text">
        {sessions} running. Restarting stops {running === 1 ? "it" : "them"}, and anything{" "}
        {running === 1 ? "it is" : "they are"} in the middle of;{" "}
        {running === 1 ? "it comes" : "they come"} back, not running, after the update. Or install
        the update the next time you quit termx.
      </p>
      <div className="modal-actions">
        <button type="button" className="button" onClick={store.cancelConfirm}>
          Cancel
        </button>
        <button
          type="button"
          className="button"
          data-autofocus
          data-testid="confirm-update-on-quit"
          onClick={() => void store.updateOnQuit(true)}
        >
          Update on quit
        </button>
        <button
          type="button"
          className="button button-danger"
          data-testid="confirm-update-restart"
          onClick={() => void store.restart(true)}
        >
          Restart now
        </button>
      </div>
    </Modal>
  );
}

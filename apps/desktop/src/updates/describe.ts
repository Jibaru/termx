import type { UpdateStatus } from "../lib/ipc";

function percent(received: number, total: number | null): string {
  if (total === null || total <= 0) return "";
  return ` ${String(Math.min(100, Math.floor((received / total) * 100)))}%`;
}

/** What the banner says about `status`, or `null` for nothing. */
export function describeUpdate(status: UpdateStatus, asked: boolean): string | null {
  switch (status.state) {
    case "ready":
      return status.installOnQuit
        ? `termx ${status.version} will be installed when you quit termx.`
        : `Update available: termx ${status.version} is ready to install.`;
    case "available":
      return `termx ${status.version} is available. Download it from its release page to install it.`;
    case "checking":
      return asked ? "Checking for updates…" : null;
    case "downloading":
      return asked
        ? `Downloading termx ${status.version}…${percent(status.received, status.total)}`
        : null;
    case "upToDate":
      return asked ? `termx is up to date (${status.version}).` : null;
    case "failed":
      return asked || status.manual ? `Could not check for updates: ${status.message}` : null;
    case "unavailable":
      return asked ? `This build of termx does not update itself: ${status.reason}.` : null;
    case "idle":
      return null;
  }
}

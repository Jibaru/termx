import { act, fireEvent, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { fakeUpdates } from "./test/fakeUpdates";
import { flush, renderApp } from "./test/fakeWorkspace";
import { workspace } from "./test/workspaceFixtures";

/**
 * The updates of termx as the window shows them, with the updater of the
 * Rust side mocked (`fakeUpdates`).
 */

const READY = { state: "ready", version: "0.2.0", installOnQuit: false } as const;

function banner() {
  return screen.queryByTestId("update-banner");
}

describe("updates", () => {
  it("shows nothing until there is something to say", async () => {
    const updates = fakeUpdates({ state: "idle" });
    await renderApp(workspace(), { updates: updates.backend });
    expect(banner()).toBeNull();

    // An automatic check says nothing, and neither does being up to date.
    act(() => {
      updates.send({ state: "checking", manual: false });
    });
    expect(banner()).toBeNull();
    act(() => {
      updates.send({ state: "idle" });
    });
    expect(banner()).toBeNull();
  });

  it("offers to restart once an update is downloaded, and restarts when nothing runs", async () => {
    const updates = fakeUpdates({ state: "idle" });
    await renderApp(workspace(), { updates: updates.backend });
    act(() => {
      updates.send(READY);
    });

    expect(banner()?.textContent).toContain("Update available: termx 0.2.0 is ready to install.");
    fireEvent.click(screen.getByTestId("update-restart"));
    await flush();
    expect(updates.callsOf("restartToUpdate")).toEqual([[false]]);
    expect(screen.queryByTestId("confirm-update-restart-dialog")).toBeNull();
  });

  it("asks before a restart stops running sessions, and can update on quit instead", async () => {
    const updates = fakeUpdates(READY, { running: 1 });
    // The Rust side counts the running sessions; the fake says one runs.
    await renderApp(workspace(), { updates: updates.backend });

    fireEvent.click(screen.getByTestId("update-restart"));
    await flush();
    const dialog = screen.getByTestId("confirm-update-restart-dialog");
    expect(dialog.textContent).toContain("1 session is running");

    fireEvent.click(screen.getByTestId("confirm-update-on-quit"));
    await flush();
    expect(screen.queryByTestId("confirm-update-restart-dialog")).toBeNull();
    expect(updates.callsOf("installUpdateOnQuit")).toEqual([[true]]);
    expect(banner()?.textContent).toContain("will be installed when you quit termx");
    // Never restarted without the user.
    expect(updates.callsOf("restartToUpdate")).toEqual([[false]]);

    fireEvent.click(screen.getByTestId("update-restart"));
    await flush();
    fireEvent.click(screen.getByTestId("confirm-update-restart"));
    await flush();
    expect(updates.callsOf("restartToUpdate")).toEqual([[false], [false], [true]]);
  });

  it("links to the release where termx cannot install it itself", async () => {
    const updates = fakeUpdates({
      state: "available",
      version: "0.2.0",
      url: "https://github.com/Jibaru/termx/releases/tag/v0.2.0",
    });
    await renderApp(workspace(), { updates: updates.backend });

    expect(banner()?.textContent).toContain("termx 0.2.0 is available");
    expect(screen.queryByTestId("update-restart")).toBeNull();
    fireEvent.click(screen.getByTestId("update-open-page"));
    await flush();
    expect(updates.callsOf("openUpdatePage")).toHaveLength(1);
  });

  it("answers Check for updates, whatever the answer, until dismissed", async () => {
    const updates = fakeUpdates({ state: "idle" });
    await renderApp(workspace(), { updates: updates.backend });

    fireEvent.click(screen.getByTestId("check-for-updates"));
    await flush();
    expect(updates.callsOf("checkForUpdates")).toHaveLength(1);
    act(() => {
      updates.send({ state: "checking", manual: true });
    });
    expect(banner()?.textContent).toContain("Checking for updates");
    act(() => {
      updates.send({ state: "upToDate", version: "0.1.0" });
    });
    expect(banner()?.textContent).toContain("termx is up to date (0.1.0).");

    fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    expect(banner()).toBeNull();

    act(() => {
      updates.send({ state: "checking", manual: true });
      updates.send({ state: "failed", message: "error sending request", manual: true });
    });
    expect(banner()?.textContent).toContain("Could not check for updates: error sending request");
  });

  it("says why a build does not update itself, only when asked", async () => {
    const updates = fakeUpdates({
      state: "unavailable",
      reason: "development builds do not update themselves",
    });
    await renderApp(workspace(), { updates: updates.backend });
    expect(banner()).toBeNull();

    fireEvent.click(screen.getByTestId("check-for-updates"));
    await flush();
    act(() => {
      updates.send({ state: "unavailable", reason: "development builds do not update themselves" });
    });
    expect(banner()?.textContent).toContain("development builds do not update themselves");
  });
});

//! Commands about updates of termx: see [`crate::updates`].
//!
//! The window never names what to download, install or open: it asks for
//! the update termx found itself, and for the page of that release.

use tauri::{AppHandle, Manager, Runtime};

use super::error::{CommandResult, logged};
use crate::updates::{RestartAnswer, Status, UpdatesState};

/// The status now; later changes come with `updates-changed`.
#[tauri::command]
#[must_use]
pub fn updates_status<R: Runtime>(app: AppHandle<R>) -> Status {
    app.try_state::<UpdatesState>().map_or_else(
        || Status::Unavailable {
            reason: "updates are not set up".to_owned(),
        },
        |state| state.0.status(),
    )
}

/// Looks for a new version now, because the user asked: the answer comes
/// with `updates-changed`, also when this build does not update itself.
#[tauri::command]
pub fn updates_check<R: Runtime>(app: AppHandle<R>) {
    if let Some(state) = app.try_state::<UpdatesState>() {
        state.check_now();
    }
}

/// Installs the downloaded update and restarts termx, unless sessions run
/// and `force` is not set: then nothing is done and the window is told how
/// many run, to ask the user.
#[tauri::command]
pub fn updates_restart<R: Runtime>(app: AppHandle<R>, force: bool) -> CommandResult<RestartAnswer> {
    logged("updates_restart", || crate::updates::restart(&app, force))
}

/// Whether to install the downloaded update when termx quits.
#[tauri::command]
pub fn updates_install_on_quit<R: Runtime>(app: AppHandle<R>, enabled: bool) {
    if let Some(state) = app.try_state::<UpdatesState>() {
        state.0.set_install_on_quit(enabled);
    }
}

/// Opens the page of the release found in the browser.
#[tauri::command]
pub fn updates_open_page<R: Runtime>(app: AppHandle<R>) -> CommandResult<()> {
    logged("updates_open_page", || crate::updates::open_page(&app))
}

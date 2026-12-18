//! Where termx keeps its state: the workspace, and the plugin of Claude
//! Code with what termx recorded about it. Shared by the application and
//! by `termx skill setup`, which must find the same folder.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Environment variable that overrides the directory of the state file.
/// Useful for development and for tests that launch the real application,
/// which must not touch the state of the person running them.
pub const STATE_DIR_ENV_VAR: &str = "TERMX_STATE_DIR";

/// Name of the application directory inside the platform locations.
const APP_DIR: &str = "termx";

/// Returns the directory of the state file for the operating system `os`
/// (a value of [`std::env::consts::OS`]).
///
/// | Platform | Directory                                          |
/// | -------- | -------------------------------------------------- |
/// | macOS    | `~/Library/Application Support/termx`              |
/// | Windows  | `%LOCALAPPDATA%\termx`                             |
/// | Linux    | `$XDG_STATE_HOME/termx`, or `~/.local/state/termx` |
///
/// The state names folders of this machine, so it is kept in the locations
/// that are not synchronised to other machines.
///
/// Returns `None` when the base directory it needs is unknown.
#[must_use]
pub fn state_dir_for(
    os: &str,
    home: Option<&Path>,
    local_data: Option<&Path>,
    xdg_state_home: Option<&Path>,
) -> Option<PathBuf> {
    match os {
        "macos" => Some(
            home?
                .join("Library")
                .join("Application Support")
                .join(APP_DIR),
        ),
        "windows" => Some(local_data?.join(APP_DIR)),
        _ => {
            // The XDG specification says to ignore relative paths.
            let state = match xdg_state_home.filter(|path| path.is_absolute()) {
                Some(state) => state.to_owned(),
                None => home?.join(".local").join("state"),
            };
            Some(state.join(APP_DIR))
        }
    }
}

/// Resolves the directory of the state file from the environment of the
/// process. [`STATE_DIR_ENV_VAR`] wins over the platform location.
#[must_use]
pub fn state_dir_from_env(
    os: &str,
    variable: impl Fn(&str) -> Option<OsString>,
    home: Option<&Path>,
) -> Option<PathBuf> {
    let directory = |name: &str| {
        variable(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    if let Some(dir) = directory(STATE_DIR_ENV_VAR) {
        return Some(dir);
    }
    // What `%LOCALAPPDATA%` is on a default Windows installation.
    let local_data =
        directory("LOCALAPPDATA").or_else(|| Some(home?.join("AppData").join("Local")));
    let xdg_state_home = directory("XDG_STATE_HOME");
    state_dir_for(os, home, local_data.as_deref(), xdg_state_home.as_deref())
}

/// The state directory of this run: [`state_dir_from_env`] for this
/// process.
#[must_use]
pub fn state_dir() -> Option<PathBuf> {
    state_dir_from_env(
        std::env::consts::OS,
        |name| std::env::var_os(name),
        std::env::home_dir().as_deref(),
    )
}

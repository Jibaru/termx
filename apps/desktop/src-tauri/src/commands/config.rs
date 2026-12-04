//! Commands of the configuration: reading it, changing it from the
//! settings screen, and opening its files.
//!
//! All of them run off the main thread (`async`): they read and write
//! files, and the main thread draws the window. The settings screen is the
//! user, so its changes are [`Caller::User`]'s.

use serde::{Deserialize, Serialize};
use tauri::State;
use termx_core::config::{
    Caller, Diagnostic, PatchError, PatchOp, ThemeListing, list_themes, schema::Config, schema_json,
};
use termx_core::diagnostics::tracing::info;

use super::error::{CommandResult, ErrorKind, Failure, logged};
use crate::config::{ConfigState, ConfigView, view_of};

/// The configuration in effect, its problems and where its file is.
#[tauri::command(async)]
#[must_use]
pub fn config_get(state: State<'_, ConfigState>) -> ConfigView {
    state.view()
}

/// The JSON Schema of `config.toml`, which the settings screen is drawn from.
#[tauri::command(async)]
#[must_use]
pub fn config_schema() -> serde_json::Value {
    schema_json()
}

/// The answer to a change: whether it was written, and if not why.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigChange {
    /// Whether the change was written.
    pub applied: bool,
    /// Why it was refused: what the file would be wrong with.
    pub problems: Vec<Diagnostic>,
    /// The configuration after the change (the same when refused).
    pub config: ConfigView,
}

fn unavailable() -> Failure {
    Failure::new(
        ErrorKind::NotFound,
        "termx has no configuration folder: the HOME (or APPDATA) folder is unknown",
    )
}

/// Changes keys of `config.toml`, and only them. A change the file cannot
/// take (a value out of range, a key that is not an option, a chord the
/// terminal needs) is refused with its problems, and changes nothing.
///
/// # Errors
///
/// Without a configuration folder, or when the file cannot be written.
#[tauri::command(async)]
pub fn config_set<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
    state: State<'_, ConfigState>,
    changes: Vec<PatchOp>,
) -> CommandResult<ConfigChange> {
    logged("config_set", || {
        let service = state.service().ok_or_else(unavailable)?;
        match service.apply(&changes, Caller::User) {
            Ok((_, snapshot)) => {
                // What the user sets in the settings counts at once: only a
                // change made to the file elsewhere waits for a confirmation.
                if let Some(claude) = tauri::Manager::try_state::<crate::claude::ClaudeState>(&app)
                {
                    for change in &changes {
                        match change {
                            PatchOp::Set { key, value } => claude.mcp_user_set(key, Some(value)),
                            PatchOp::Unset { key } => claude.mcp_user_set(key, None),
                        }
                    }
                }
                Ok(ConfigChange {
                    applied: true,
                    problems: Vec::new(),
                    config: view_of(service, snapshot),
                })
            }
            Err(PatchError::Invalid(problems)) => Ok(ConfigChange {
                applied: false,
                problems,
                config: state.view(),
            }),
            Err(PatchError::Io(error)) => Err(Failure::from(error)),
        }
    })
}

/// Preferences the window kept before `config.toml` held them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportedPrefs {
    /// The width of the sidebar.
    pub sidebar_width: Option<u32>,
    /// Whether the sidebar was shown.
    pub sidebar_visible: Option<bool>,
    /// "Notify me when a session needs me".
    pub notify_when_waiting: Option<bool>,
    /// "Also when a session is done".
    pub notify_when_done: Option<bool>,
}

/// The changes that carry `prefs` into a file that sets `set_keys`: a
/// preference that is the default, or that the file already sets, is left
/// out.
#[must_use]
pub fn import_changes(prefs: &ImportedPrefs, set_keys: &[String]) -> Vec<PatchOp> {
    let defaults = Config::default();
    let mut changes = Vec::new();
    let mut add = |key: &str, value: serde_json::Value, default: serde_json::Value| {
        if value != default && !set_keys.iter().any(|set| set == key) {
            changes.push(PatchOp::Set {
                key: key.to_owned(),
                value,
            });
        }
    };
    if let Some(width) = prefs.sidebar_width {
        add(
            "sidebar.width",
            width.clamp(200, 520).into(),
            defaults.sidebar.width.into(),
        );
    }
    if let Some(visible) = prefs.sidebar_visible {
        add(
            "sidebar.visible",
            visible.into(),
            defaults.sidebar.visible.into(),
        );
    }
    if let Some(waiting) = prefs.notify_when_waiting {
        add(
            "alerts.waiting_notify",
            waiting.into(),
            defaults.alerts.waiting_notify.into(),
        );
    }
    if let Some(done) = prefs.notify_when_done {
        // "Also when a session is done" covered the sessions that failed.
        add(
            "alerts.done_notify",
            done.into(),
            defaults.alerts.done_notify.into(),
        );
        add(
            "alerts.error_notify",
            done.into(),
            defaults.alerts.error_notify.into(),
        );
    }
    changes
}

/// Moves the preferences the window kept in its own storage into
/// `config.toml`, once. Only what differs from the defaults, and what the
/// file does not set already, is written.
///
/// # Errors
///
/// `invalidSettings` when the file cannot take them (it has an error), so
/// that the window keeps them for its next start; when it cannot be
/// written; without a configuration folder.
#[tauri::command(async)]
pub fn config_import_prefs(
    state: State<'_, ConfigState>,
    prefs: ImportedPrefs,
) -> CommandResult<ConfigView> {
    logged("config_import_prefs", || {
        let Some(service) = state.service() else {
            return Err(unavailable());
        };
        let changes = import_changes(&prefs, &service.snapshot().set_keys);
        info!(
            changes = changes.len(),
            "preferences of the window moved to the configuration"
        );
        if changes.is_empty() {
            return Ok(state.view());
        }
        match service.apply(&changes, Caller::User) {
            Ok((_, snapshot)) => Ok(view_of(service, snapshot)),
            // Refused (the file has an error): the window keeps them, and
            // tries again at its next start.
            Err(PatchError::Invalid(problems)) => Err(Failure::new(
                ErrorKind::InvalidSettings,
                format!(
                    "the preferences could not be moved into the configuration: {}",
                    problems
                        .first()
                        .map_or_else(String::new, ToString::to_string)
                ),
            )),
            Err(PatchError::Io(error)) => Err(Failure::from(error)),
        }
    })
}

/// Opens `config.toml` in the text editor of the system, writing the
/// commented default first if there is no file yet.
///
/// # Errors
///
/// Without a configuration folder, or when the file cannot be written or
/// opened.
#[tauri::command(async)]
pub fn config_open_file(state: State<'_, ConfigState>) -> CommandResult<()> {
    logged("config_open_file", || {
        let service = state.service().ok_or_else(unavailable)?;
        let path = service.ensure_file()?;
        open_text_file(&path).or_else(|_| {
            // No application for `.toml`: show it in the file manager.
            open::that_detached(service.paths().dir()).map_err(Failure::from)
        })
    })
}

/// Opens `path` as text: TextEdit or the default text editor on macOS,
/// the application of `.toml` files elsewhere.
fn open_text_file(path: &std::path::Path) -> Result<(), Failure> {
    if cfg!(target_os = "macos") {
        let status = std::process::Command::new("/usr/bin/open")
            .arg("-t")
            .arg(path)
            .status()?;
        return if status.success() {
            Ok(())
        } else {
            Err(Failure::new(
                ErrorKind::Internal,
                "the file could not be opened",
            ))
        };
    }
    open::that_detached(path).map_err(Failure::from)
}

/// Shows the folder of the themes in the file manager, creating it if
/// needed.
///
/// # Errors
///
/// Without a configuration folder, or when it cannot be created or shown.
#[tauri::command(async)]
pub fn config_reveal_themes(state: State<'_, ConfigState>) -> CommandResult<()> {
    logged("config_reveal_themes", || {
        let service = state.service().ok_or_else(unavailable)?;
        let dir = service.paths().themes_dir();
        std::fs::create_dir_all(&dir)?;
        open::that_detached(&dir).map_err(Failure::from)
    })
}

/// The themes that can be chosen: the built-in ones, then those of the
/// themes folder, each with its colours or why it cannot be used.
#[tauri::command(async)]
#[must_use]
pub fn config_list_themes(state: State<'_, ConfigState>) -> Vec<ThemeListing> {
    match state.service() {
        Some(service) => list_themes(service.paths()),
        None => list_themes(&termx_core::config::ConfigPaths::new("")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_preferences_that_differ_and_are_not_set_are_imported() {
        let prefs = ImportedPrefs {
            sidebar_width: Some(900),
            sidebar_visible: Some(true),
            notify_when_waiting: Some(false),
            notify_when_done: Some(true),
        };
        let changes = import_changes(&prefs, &["alerts.done_notify".to_owned()]);
        assert_eq!(
            changes,
            vec![
                PatchOp::Set {
                    key: "sidebar.width".into(),
                    value: 520.into()
                },
                PatchOp::Set {
                    key: "alerts.waiting_notify".into(),
                    value: false.into()
                },
            ]
        );
        assert!(import_changes(&ImportedPrefs::default(), &[]).is_empty());
    }
}

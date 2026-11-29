//! The configuration of the application: where `config.toml` is, and what
//! a change of it does on the Rust side.
//!
//! The configuration is read before the window exists, so that the log
//! level, the shell and the grace period of the first sessions are right.
//! Every change of the files, from an editor, from the settings screen or
//! from another program, then reaches the window as a `config-changed`
//! event carrying the whole configuration, and is applied here to the log
//! and to the launch of the next sessions.

use std::path::Path;
use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};
use termx_core::config::{
    ConfigPaths, ConfigService, Platform, Snapshot,
    paths::config_dir,
    schema::Config,
    service::{DEBOUNCE, POLL_INTERVAL},
};
use termx_core::diagnostics::tracing::{info, warn};
use termx_core::diagnostics::{LogLevel, redact};
use termx_core::workspace::Workspace;
use termx_core::workspace::launch::{Launcher, Shell};

/// The event that carries the configuration after a change.
pub const CHANGED_EVENT: &str = "config-changed";

/// What the window is told: the configuration and where its files are.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigView {
    #[serde(flatten)]
    pub snapshot: Snapshot,
    /// `config.toml`, with the home folder as `~`, to show.
    pub path: String,
    /// Whether there is a configuration folder at all. Without one,
    /// nothing can be changed and the defaults are used.
    pub available: bool,
}

/// Application state for the configuration, managed by Tauri.
pub struct ConfigState {
    service: Option<ConfigService>,
}

impl ConfigState {
    /// Reads the configuration of the user, in the folder of
    /// [`config_dir`]. Never fails: without a folder, the defaults.
    ///
    /// Called on the main thread before the window exists, and bounded: it
    /// reads `config.toml` and the theme it names, only if they are regular
    /// files of at most 1 MiB (`termx_config::files`), and never lists the
    /// themes folder.
    #[must_use]
    pub fn start() -> Self {
        match config_dir() {
            Some(dir) => Self::in_dir(&dir),
            None => {
                warn!("no configuration folder could be determined; the defaults are used");
                Self { service: None }
            }
        }
    }

    /// The configuration in `dir`.
    #[must_use]
    pub fn in_dir(dir: &Path) -> Self {
        let service = ConfigService::open(ConfigPaths::new(dir), Platform::current());
        let snapshot = service.snapshot();
        info!(
            file_exists = snapshot.file_exists,
            errors = snapshot.errors.len(),
            warnings = snapshot.warnings.len(),
            "configuration loaded"
        );
        Self {
            service: Some(service),
        }
    }

    /// The service, when there is a configuration folder.
    #[must_use]
    pub fn service(&self) -> Option<&ConfigService> {
        self.service.as_ref()
    }

    /// The configuration now, as the window gets it.
    #[must_use]
    pub fn view(&self) -> ConfigView {
        match &self.service {
            Some(service) => view_of(service, service.snapshot()),
            None => ConfigView {
                snapshot: Snapshot {
                    effective: Arc::new(termx_core::config::Effective::defaults(
                        Platform::current(),
                    )),
                    errors: Vec::new(),
                    warnings: Vec::new(),
                    set_keys: Vec::new(),
                    file_exists: false,
                    generation: 0,
                    previewing: false,
                },
                path: String::new(),
                available: false,
            },
        }
    }

    /// Applies the configuration now, then every change of it, and starts
    /// watching its files.
    pub fn watch<R: Runtime>(app: &AppHandle<R>) {
        let Some(state) = app.try_state::<Self>() else {
            return;
        };
        let Some(service) = state.service.clone() else {
            return;
        };
        apply_to_backend(app, &service.snapshot().effective.config);
        let handle = app.clone();
        let subscribed = service.clone();
        service.subscribe(move |snapshot| {
            apply_to_backend(&handle, &snapshot.effective.config);
            if let Err(error) = handle.emit(CHANGED_EVENT, view_of(&subscribed, snapshot.clone())) {
                warn!(error = %error, "could not send the configuration to the window");
            }
        });
        if let Err(error) = service.watch(POLL_INTERVAL, DEBOUNCE) {
            warn!(error = %error, "could not watch the configuration; changes need a restart");
        }
    }

    /// Stops watching the files.
    pub fn shutdown(&self) {
        if let Some(service) = &self.service {
            service.shutdown();
        }
    }
}

/// `snapshot` with where its files are.
#[must_use]
pub fn view_of(service: &ConfigService, snapshot: Snapshot) -> ConfigView {
    ConfigView {
        snapshot,
        path: redact::path(service.paths().file()),
        available: true,
    }
}

/// The launcher of the sessions for `config`, keeping the program of Claude
/// Code of `current`.
///
/// `shell.args` are only used with the `shell.program` they were written
/// for: given to the login shell, which may be another shell than the one
/// the user had in mind (zsh here, PowerShell there), arguments can mean
/// something else entirely, so without an explicit program, or with one
/// that does not exist, the login shell starts without them.
#[must_use]
pub fn launcher_for(config: &Config, current: &Launcher) -> Launcher {
    let program = config.shell.program.trim();
    // A shell that does not exist is a warning of the file: the login
    // shell then.
    let explicit = !program.is_empty() && Path::new(program).is_file();
    let (shell, args) = if explicit {
        (Shell::new(program), config.shell.args.clone())
    } else {
        (Shell::of_user(), Vec::new())
    };
    Launcher::new(shell)
        .claude_program(current.claude_program_name())
        .shell_args(args)
        .kill_grace(std::time::Duration::from_millis(u64::from(
            config.sessions.kill_grace_ms,
        )))
}

/// Applies to `workspace` what the configuration says about launching
/// sessions.
pub fn apply_to_workspace(workspace: &Workspace, config: &Config) {
    let next = launcher_for(config, &workspace.launcher());
    if next != workspace.launcher() {
        workspace.set_launcher(next);
    }
}

/// Whether the environment chooses the level of the log: it then wins
/// over the file.
fn level_from_environment() -> bool {
    std::env::var_os(LogLevel::ENV_VAR).is_some_and(|value| !value.is_empty())
}

fn apply_to_backend<R: Runtime>(app: &AppHandle<R>, config: &Config) {
    if let Some(workspace) = app.try_state::<crate::workspace::WorkspaceState>() {
        apply_to_workspace(workspace.workspace(), config);
    }
    // The editor of the links to files (Cmd+Shift+click): read here, set
    // only by the user (`editor` is kept from tools, see `TOOL_DENIED`).
    if let Some(previews) = app.try_state::<crate::preview::PreviewState>() {
        previews
            .previews()
            .set_editor_command(config.editor.command.clone());
    }
    if !level_from_environment()
        && let Some(logging) = app.try_state::<crate::logging::DiagnosticsState>()
        && let Some(diagnostics) = logging.diagnostics()
    {
        diagnostics.set_level(LogLevel::from(config.log.level));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use termx_core::workspace::WorkspaceConfig;

    #[test]
    fn the_shell_and_the_grace_period_of_the_file_reach_the_workspace() {
        let workspace = Workspace::open(WorkspaceConfig::in_memory());
        let mut config = Config::default();
        let shell = std::env::current_exe().unwrap();
        config.shell.program = shell.display().to_string();
        config.shell.args = vec!["-x".to_owned()];
        config.sessions.kill_grace_ms = 250;
        apply_to_workspace(&workspace, &config);
        assert_eq!(workspace.launcher().shell().program(), shell);

        assert_eq!(
            workspace.launcher(),
            Launcher::new(Shell::new(&shell))
                .claude_program(workspace.launcher().claude_program_name())
                .shell_args(vec!["-x".to_owned()])
                .kill_grace(std::time::Duration::from_millis(250))
        );

        // A shell that is not there is the login shell, without the
        // arguments written for the other one; so is no shell at all.
        for program in ["/nowhere/sh", ""] {
            config.shell.program = program.to_owned();
            apply_to_workspace(&workspace, &config);
            assert_eq!(
                workspace.launcher(),
                Launcher::new(Shell::of_user())
                    .claude_program(workspace.launcher().claude_program_name())
                    .kill_grace(std::time::Duration::from_millis(250)),
                "{program:?}"
            );
        }
    }

    #[test]
    fn without_a_folder_the_window_gets_the_defaults() {
        let view = ConfigState { service: None }.view();
        assert!(!view.available);
        assert_eq!(view.snapshot.effective.config, Config::default());
    }
}

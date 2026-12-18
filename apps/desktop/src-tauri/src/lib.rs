//! The termx desktop application: a thin Tauri shell around `termx-core`.
//!
//! This crate only wires the core library to the webview. Application logic
//! belongs in `termx-core`; the commands exposed to the frontend live in the
//! [`commands`] module, one file per feature area.

use tauri::webview::PageLoadEvent;
use tauri::{Manager, WindowEvent};
use termx_core::diagnostics::tracing;

// The hooks of the end-to-end suite must never ship: see the `e2e` module.
// Two independent guards, both checked in CI (`.github/workflows/e2e.yml`).
#[cfg(all(feature = "e2e", not(debug_assertions)))]
compile_error!(
    "the `e2e` feature adds test-only automation and cannot be enabled in a release build"
);
// Set by `build.rs` only when `TERMX_ALLOW_E2E=1` and the profile does not
// inherit from `release`, which also covers a release profile with debug
// assertions forced on and `tauri build --debug --features e2e`.
#[cfg(all(feature = "e2e", not(termx_e2e_allowed)))]
compile_error!(
    "the `e2e` feature is only for the builds of the end-to-end suite: build it with `pnpm e2e:build`, which sets TERMX_ALLOW_E2E=1"
);

/// The commands exposed to the frontend. Register every command here.
///
/// A macro, so that the tests which call the commands as the webview does
/// (`ipc_tests`) register exactly the same list as the application.
macro_rules! command_handlers {
    () => {
        tauri::generate_handler![
            crate::commands::app::core_version,
            crate::commands::app::app_quit,
            crate::commands::app::app_quit_cancel,
            crate::commands::app::app_quit_shown,
            crate::commands::app::menu_set_shortcuts,
            crate::commands::claude::get_claude_integration,
            crate::commands::claude::preview_claude_integration,
            crate::commands::claude::install_claude_integration,
            crate::commands::claude::uninstall_claude_integration,
            crate::commands::claude::set_claude_consent,
            crate::commands::claude::configure_with_claude,
            crate::commands::claude::notify,
            crate::commands::claude::set_attention_badge,
            crate::commands::claude::notification_permission,
            crate::commands::claude::request_notification_permission,
            crate::commands::claude::open_notification_settings,
            crate::commands::claude::session_send_answer,
            crate::commands::claude::skill_setup_answer,
            crate::commands::claude::mcp_approval,
            crate::commands::claude::mcp_confirm,
            crate::commands::config::config_get,
            crate::commands::config::config_schema,
            crate::commands::config::config_set,
            crate::commands::config::config_import_prefs,
            crate::commands::config::config_open_file,
            crate::commands::config::config_reveal_themes,
            crate::commands::config::config_list_themes,
            crate::commands::diagnostics::log_frontend_event,
            crate::commands::diagnostics::open_log_folder,
            crate::commands::diagnostics::export_diagnostics,
            crate::commands::updates::updates_status,
            crate::commands::updates::updates_check,
            crate::commands::updates::updates_restart,
            crate::commands::updates::updates_install_on_quit,
            crate::commands::updates::updates_open_page,
            crate::commands::window::window_appearance,
            crate::commands::window::window_title_bar_double_click,
            crate::commands::window::window_ready,
            crate::commands::window::window_set_page_opaque,
            crate::commands::window::window_set_glass_frame,
            crate::commands::workspace::workspace_subscribe,
            crate::commands::workspace::workspace_snapshot,
            crate::commands::workspace::workspace_refresh_git,
            crate::commands::workspace::folder_pick,
            crate::commands::workspace::recent_folder_forget,
            crate::commands::session::session_create,
            crate::commands::session::session_create_sibling,
            crate::commands::session::session_retry_resume,
            crate::commands::session::session_rename,
            crate::commands::session::session_reorder,
            crate::commands::session::project_reorder,
            crate::commands::session::sessions_set_order,
            crate::commands::session::session_start,
            crate::commands::session::session_attach,
            crate::commands::session::session_close,
            crate::commands::session::session_reopen_closed,
            crate::commands::session::session_stop,
            crate::commands::session::session_remove,
            crate::commands::session::session_report_title,
            crate::commands::session::session_report_cwd,
            crate::commands::session::session_write,
            crate::commands::session::session_resize,
            crate::commands::session::session_ack,
            crate::commands::layout::layout_split,
            crate::commands::layout::layout_close_pane,
            crate::commands::layout::layout_move_pane,
            crate::commands::layout::layout_resize_split,
            crate::commands::layout::layout_focus_pane,
            crate::commands::layout::layout_show_session,
            crate::commands::preview::preview_resolve_paths,
            crate::commands::preview::preview_read,
            crate::commands::preview::preview_peek,
            crate::commands::preview::preview_pdf,
            crate::commands::preview::git_file_diff,
            crate::commands::preview::git_repo_changes,
            crate::commands::preview::preview_open_external,
            crate::commands::preview::preview_watch,
            crate::commands::preview::preview_unwatch,
        ]
    };
}

pub mod appearance;
pub mod claude;
pub mod commands;
pub mod config;
#[cfg(test)]
mod contract;
#[cfg(feature = "e2e")]
mod e2e;
pub mod glass;
#[cfg(test)]
mod ipc_tests;
pub mod logging;
pub mod notify;
pub mod preview;
pub mod quit;
pub mod shutdown;
pub mod terminal;
#[cfg(test)]
mod test_support;
pub mod updates;
pub mod workspace;

/// Written to the log by builds with debug assertions only: see `run`.
#[cfg(debug_assertions)]
const DEBUG_ASSERTIONS_MARKER: &str = "termx was built with debug assertions";

/// Builds and runs the Tauri application. Blocks until the app exits.
///
/// # Panics
///
/// Panics if the Tauri runtime fails to start.
pub fn run() {
    // Logging comes first, before anything that can fail, so that a failure
    // to build the application or to create its window is recorded.
    let state = logging::start();
    let diagnostics = state.diagnostics().cloned();
    // In every build with debug assertions, and in no other: the release
    // workflow fails when a binary it built contains this text.
    #[cfg(debug_assertions)]
    tracing::debug!("{}", DEBUG_ASSERTIONS_MARKER);

    raise_open_file_limit();

    // Before the workspace, so that its first sessions start the way the
    // configuration says (see `config::ConfigState::watch`).
    let config_state = config::ConfigState::start();
    let workspace_state = workspace::WorkspaceState::start();
    let (preview_state, preview_events) = preview::PreviewState::start(workspace_state.workspace());
    let claude_state = claude::ClaudeState::start(
        workspace_state.workspace(),
        workspace::state_dir().as_deref(),
        config_state.service().cloned(),
        std::sync::Arc::clone(preview_state.previews()),
    );

    let terminal_state = terminal::TerminalState::start();
    // Which agent runs in a shell session, from the foreground process of
    // its terminal (macOS and Linux). Weak: the terminals report to the
    // workspace, which must not keep them alive in turn.
    if let Ok(manager) = terminal_state.manager() {
        let manager = std::sync::Arc::downgrade(manager);
        workspace_state
            .workspace()
            .set_foreground_probe(Some(std::sync::Arc::new(move |terminal| {
                manager
                    .upgrade()?
                    .foreground(termx_core::session::SessionId::from_raw(terminal))
            })));
    }

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        // Only used from Rust, for the folder picker: the webview is given
        // no permission to open dialogs itself.
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        // Used from Rust only (`updates`): the webview has no permission
        // to check, download or install anything itself.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(state)
        .manage(terminal_state)
        .manage(quit::QuitState::default())
        .manage(std::sync::Arc::new(shutdown::Shutdown::default()))
        .manage(workspace_state)
        .manage(claude_state)
        .manage(preview_state)
        // The images of previews, behind their tokens: see `preview`.
        .register_asynchronous_uri_scheme_protocol(preview::PROTOCOL, preview::serve)
        .manage(config_state)
        .manage(appearance::AppearanceState::start())
        .invoke_handler(command_handlers!())
        .setup(move |app| {
            create_main_window(app)?;
            preview::attach(app.handle(), &preview_events);
            // Before the window shows anything, so that it does not jump.
            if let (Some(window), Some(state)) = (
                app.get_webview_window(MAIN_WINDOW),
                app.try_state::<workspace::WorkspaceState>(),
            ) {
                workspace::restore_window(&window, state.workspace());
            }
            config::ConfigState::watch(app.handle());
            claude::ClaudeState::watch(app.handle());
            app.manage(updates::UpdatesState::start(app.handle()));
            updates::UpdatesState::watch(app.handle());
            // The menu bar of a Mac application, without the Close Window
            // item that would bind Cmd+W to ending every session.
            #[cfg(target_os = "macos")]
            {
                app.set_menu(quit::build_menu(app.handle())?)?;
                quit::watch_power_off(app.handle());
                appearance::watch_accessibility(app.handle());
            }
            Ok(())
        })
        .on_menu_event(|app, event| quit::on_menu_event(app, event.id().as_ref()))
        // A page that loads has no terminal yet: terminals that are still
        // running for this window belong to a page that was reloaded (or a
        // webview that crashed). They keep running, and the new page
        // attaches to them again (`session_attach`). Only closing the
        // window ends them.
        .on_page_load(|webview, payload| {
            if payload.event() == PageLoadEvent::Started {
                release_page(webview.app_handle(), webview.label());
            }
        })
        .on_window_event(|window, event| match event {
            // Closing the window ends every session: asked first when some
            // run (see `quit`).
            WindowEvent::CloseRequested { api, .. } => {
                if quit::ask_before_quitting(window.app_handle()) {
                    api.prevent_close();
                }
            }
            WindowEvent::Destroyed => release_window(window.app_handle(), window.label()),
            WindowEvent::Moved(_) | WindowEvent::Resized(_) if window.label() == MAIN_WINDOW => {
                if let Some(state) = window.try_state::<workspace::WorkspaceState>() {
                    workspace::remember_window(window, state.workspace());
                }
                // Entering and leaving full screen resize the window.
                #[cfg(target_os = "macos")]
                if matches!(event, WindowEvent::Resized(_)) {
                    appearance::refresh_fullscreen(window);
                }
            }
            _ => {}
        });
    #[cfg(feature = "e2e")]
    let builder = e2e::install(builder);
    let built = builder.build(tauri::generate_context!());

    let app = match built {
        Ok(app) => app,
        Err(error) => {
            tracing::error!(error = %error, "the application could not be started");
            if let Some(diagnostics) = diagnostics {
                diagnostics.shutdown();
            }
            panic!("failed to build the termx application: {error}");
        }
    };

    app.run(|app, event| match &event {
        tauri::RunEvent::ExitRequested { code, api, .. } => {
            // Quitting from the Dock, or with the last window gone: asked
            // first when sessions run. An exit termx asked for itself has a
            // code. Then the windows go away at once, and the sessions end,
            // the workspace is saved and the log written out on another
            // thread, which exits when it is done (see `shutdown`).
            let ask = code.is_none() && !shutdown::has_begun(app) && quit::ask_before_quitting(app);
            if ask || shutdown::exit_requested(app) {
                api.prevent_exit();
            }
        }
        // The process ends when this returns: an exit that did not ask
        // first (macOS on logout) does the same work here, bounded.
        // An update the user chose to install on quit is the final step of
        // that work, once the state is saved.
        tauri::RunEvent::Exit => shutdown::exited(app),
        // The icon in the Dock clicked while termx quits, its window gone:
        // it starts again once it has quit.
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { .. } => shutdown::reopened(app),
        _ => {}
    });
}

/// Ends the sessions and saves what is to be restored, once, through the
/// same work as quitting (see `shutdown`): before the installer of an
/// update ends termx on Windows. Returns whether the workspace was saved:
/// when it was not, the save may still be under way.
#[must_use]
pub(crate) fn shutdown<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> bool {
    shutdown::finish_now(app)
}

/// Raises the limit on open files, which caps the number of terminals: each
/// one needs several descriptors, and macOS only allows 256 by default.
fn raise_open_file_limit() {
    match termx_core::pty::raise_open_file_limit() {
        Ok(Some(limit)) => tracing::info!(limit, "open file limit"),
        // Windows has no such limit.
        Ok(None) => {}
        Err(error) => {
            tracing::warn!(error = %error, "could not raise the open file limit");
        }
    }
}

/// Label of the window of the application, as in `tauri.conf.json`.
pub(crate) const MAIN_WINDOW: &str = "main";

/// Creates the window of the application, hidden, from its entry in
/// `tauri.conf.json` (`"create": false`), with the title bar and the
/// material of the platform and the appearance of the configured theme (see
/// `appearance`): whether it is transparent depends on the build of
/// Windows, which a configuration file cannot say. The page shows it once
/// its colours are applied (`window_ready`), or a fallback after 500 ms.
fn create_main_window(app: &tauri::App) -> tauri::Result<()> {
    let Some(base) = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == MAIN_WINDOW)
        .cloned()
    else {
        tracing::error!("tauri.conf.json has no main window");
        return Ok(());
    };
    let state = app.state::<appearance::AppearanceState>();
    let plan = state.plan();
    let material = state.appearance().material;
    let theme = app
        .try_state::<config::ConfigState>()
        .and_then(|config| appearance::window_theme(&config.view().snapshot.effective.themes));
    tracing::info!(
        platform = ?plan.platform,
        transparent = plan.transparent,
        title_bar = ?plan.title_bar,
        backdrop = ?plan.backdrop,
        material = ?material,
        theme = ?theme,
        "creating the window"
    );
    let config = appearance::window_config(&base, &plan, material, theme);
    appearance::build_main_window(app, &config)?;
    appearance::show_main_window_later(app.handle());
    Ok(())
}

/// Lets go of the page of the window `label`, which is loading again: its
/// subscription to the workspace ends, its terminals keep running.
fn release_page(app: &tauri::AppHandle, label: &str) {
    if let Some(workspace) = app.try_state::<workspace::WorkspaceState>() {
        workspace.unsubscribe(label);
    }
    if let Some(terminal) = app.try_state::<terminal::TerminalState>() {
        terminal.release_page(label);
    }
    // A question about quitting died with the page: the next close asks.
    if let Some(quit) = app.try_state::<quit::QuitState>() {
        quit.forget();
    }
}

/// Ends what the window `label` was shown: its subscription to the
/// workspace and its terminals.
///
/// The terminals are taken away at once, so that those a reloaded page
/// starts next are not mistaken for the old ones, and their sessions become
/// dormant. Their processes are then killed without blocking the event
/// loop: one that resists is waited for on another thread. If the
/// application exits in the meantime, shutting the sessions down waits for
/// that thread to be done with its processes, and kills those it had not
/// reached yet.
fn release_window(app: &tauri::AppHandle, label: &str) {
    if let Some(workspace) = app.try_state::<workspace::WorkspaceState>() {
        workspace.unsubscribe(label);
    }
    let Some(terminal) = app.try_state::<terminal::TerminalState>() else {
        return;
    };
    let terminals = terminal.detach_owned_by(label);
    if terminals.is_empty() {
        return;
    }
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("termx-close-sessions".to_owned())
        .spawn(move || {
            if let Some(terminal) = app.try_state::<terminal::TerminalState>() {
                terminal.close_detached(&terminals);
            }
        });
    if let Err(error) = spawned {
        // They are killed when the application exits at the latest.
        tracing::warn!(error = %error, "could not start the thread that closes sessions");
    }
}

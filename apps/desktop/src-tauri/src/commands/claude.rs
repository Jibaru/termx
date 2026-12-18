//! Commands about the Claude Code integration: the plugin that reports
//! what each Claude Code session does, the consent of the user to install
//! it (with the event `claude-integration-changed` when any of that
//! changes), and the notifications and badge that call the user back.
//!
//! See [`termx_core::claude`] for what installing changes, and
//! [`crate::notify`] for notifications.

use serde::Deserialize;
use tauri::{AppHandle, Runtime, State};
use termx_core::claude::{
    Change, Consent, IntegrationError, IntegrationErrorKind, IntegrationStatus,
};

use termx_core::control::ConfigureError;
use termx_core::workspace::Session;

use super::error::{CommandResult, ErrorKind, Failure, logged, logged_async};
use crate::claude::ClaudeState;
use crate::notify::permission::{self, NotificationPermission};

impl From<IntegrationError> for Failure {
    fn from(error: IntegrationError) -> Self {
        let kind = match error.kind {
            IntegrationErrorKind::InvalidSettings => ErrorKind::InvalidSettings,
            IntegrationErrorKind::Conflict | IntegrationErrorKind::Blocked => ErrorKind::Conflict,
            IntegrationErrorKind::SenderMissing => ErrorKind::SenderMissing,
            IntegrationErrorKind::PermissionDenied => ErrorKind::PermissionDenied,
            IntegrationErrorKind::StorageFull => ErrorKind::StorageFull,
            IntegrationErrorKind::NotFound => ErrorKind::NotFound,
            _ => ErrorKind::Internal,
        };
        Self::new(kind, error.message)
    }
}

/// What installing would change, for the user to read before saying yes.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClaudePreview {
    /// One entry per change, the paths with the home directory as `~`.
    /// Empty when the plugin is installed as this termx would install it.
    pub changes: Vec<Change>,
    /// One sentence on what installing does to the configuration already
    /// there, shown as it is. Absent when nothing would change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// What the user answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConsentAnswer {
    /// Install the plugin.
    Accepted,
    /// Do not.
    Declined,
}

/// Whether Claude Code is installed, whether the plugin is, and what the
/// user answered. Reads a few files: run off the main thread.
#[tauri::command(async)]
#[must_use]
pub fn get_claude_integration<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, ClaudeState>,
) -> IntegrationStatus {
    state.check(&app)
}

/// What installing would change.
///
/// # Errors
///
/// `invalidSettings` when the settings of Claude Code are not valid JSON,
/// `conflict` when they declare another marketplace named termx or the
/// user turned the plugin off, `permissionDenied` for a read-only file,
/// `senderMissing` in a build without the hook sender.
#[tauri::command(async)]
pub fn preview_claude_integration(state: State<'_, ClaudeState>) -> CommandResult<ClaudePreview> {
    logged("preview_claude_integration", || {
        Ok::<_, IntegrationError>(ClaudePreview {
            changes: state.integration().preview()?,
            note: state.integration().note()?,
        })
    })
}

/// Installs the plugin, or brings it up to date. Records the consent of the
/// user as well: installing is saying yes.
///
/// # Errors
///
/// Those of [`preview_claude_integration`]; nothing is changed then.
#[tauri::command(async)]
pub fn install_claude_integration<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, ClaudeState>,
) -> CommandResult<()> {
    let result = logged("install_claude_integration", || {
        state.integration().install()?;
        state.integration().set_consent(Consent::Accepted)
    });
    // Also after a failure: half of it may have been done.
    state.check(&app);
    result
}

/// Removes the plugin. Records that the user does not want it any more,
/// so that it is not offered again on its own.
///
/// # Errors
///
/// `invalidSettings` when the settings of Claude Code are not valid JSON.
#[tauri::command(async)]
pub fn uninstall_claude_integration<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, ClaudeState>,
) -> CommandResult<()> {
    let result = logged("uninstall_claude_integration", || {
        state.integration().uninstall()?;
        state.integration().set_consent(Consent::Declined)
    });
    state.check(&app);
    result
}

/// Opens the Claude Code session that configures termx, in the folder of
/// its configuration, and shows it; shows the one already open instead.
///
/// # Errors
///
/// `folderMissing` when the folder of the configuration cannot be
/// created, and those of `session_create`.
#[tauri::command(async)]
pub fn configure_with_claude(state: State<'_, ClaudeState>) -> CommandResult<Session> {
    logged("configure_with_claude", || {
        state
            .controller()
            .configure_with_claude()
            .map_err(|error| match error {
                ConfigureError::Workspace(error) => Failure::from(error),
                ConfigureError::Folder(message) => Failure::new(ErrorKind::FolderMissing, message),
                ConfigureError::Quitting => Failure::new(ErrorKind::Internal, "termx is quitting"),
            })
    })
}

/// Remembers what the user answered when asked. Installs nothing.
///
/// # Errors
///
/// When the answer cannot be written.
#[tauri::command(async)]
pub fn set_claude_consent<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, ClaudeState>,
    consent: ConsentAnswer,
) -> CommandResult<()> {
    let result = logged("set_claude_consent", || {
        state.integration().set_consent(match consent {
            ConsentAnswer::Accepted => Consent::Accepted,
            ConsentAnswer::Declined => Consent::Declined,
        })
    });
    state.check(&app);
    result
}

/// Shows a notification of the system about the session `session_id`.
/// Clicking it brings the window to the front and sends it the event
/// `notification-clicked` with `{ sessionId }`.
#[tauri::command]
pub fn notify<R: Runtime>(app: AppHandle<R>, title: String, body: String, session_id: String) {
    crate::notify::show(&app, &title, &body, session_id);
}

/// Gives the answer of the user to the send `id` a program asked for
/// (`session-send-requested`): `allow` types it into the session, else
/// nothing is typed. Resolves with whether it was still waiting: an answer
/// after the time ran out does nothing.
#[tauri::command]
pub fn session_send_answer(state: State<'_, ClaudeState>, id: u64, allow: bool) -> bool {
    state.answer_send(id, allow)
}

/// Gives the answer of the user to the setup `id` a program asked for
/// (`skill-setup-requested`, from `termx skill setup` or `termx skill
/// remove`): `allow` installs or removes the plugin as Install and Remove
/// do, else nothing changes. Resolves with whether it was still waiting.
#[tauri::command]
pub fn skill_setup_answer(state: State<'_, ClaudeState>, id: u64, allow: bool) -> bool {
    state.answer_skill(id, allow)
}

/// What the user confirmed of `mcp.*` in the window: a value `config.toml`
/// has that is not confirmed does not count, and the window asks.
#[tauri::command]
pub fn mcp_approval(state: State<'_, ClaudeState>) -> termx_core::control::McpApproved {
    state.mcp_approved()
}

/// The user confirmed `shown`, the values of `mcp.*` the window showed
/// them. Recorded only if `config.toml` still has them; resolves with
/// whether it was.
#[tauri::command]
pub fn mcp_confirm(state: State<'_, ClaudeState>, shown: termx_core::control::McpApproved) -> bool {
    state.confirm_mcp(shown)
}

/// Whether the system shows the notifications of termx. Never asks.
#[tauri::command]
pub async fn notification_permission() -> CommandResult<NotificationPermission> {
    logged_async("notification_permission", blocking(permission::state)).await
}

/// Asks the user whether termx may show notifications, if they were never
/// asked, and resolves with the answer; otherwise with what the system
/// says. On macOS the system shows its prompt.
#[tauri::command]
pub async fn request_notification_permission() -> CommandResult<NotificationPermission> {
    logged_async(
        "request_notification_permission",
        blocking(permission::request),
    )
    .await
}

/// Opens the page of the system settings where the notifications of termx
/// are turned on and off. Resolves with whether the platform has one.
#[tauri::command]
pub fn open_notification_settings<R: Runtime>(app: AppHandle<R>) -> CommandResult<bool> {
    logged("open_notification_settings", || {
        let Some(url) = permission::settings_url(&app.config().identifier) else {
            return Ok(false);
        };
        open_url(&app, &url).map(|()| true)
    })
}

#[cfg(not(test))]
fn open_url<R: Runtime>(app: &AppHandle<R>, url: &str) -> Result<(), Failure> {
    use tauri_plugin_opener::OpenerExt;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|error| Failure::new(ErrorKind::Internal, error.to_string()))
}

/// The tests call the command as the webview does, without opening System
/// Settings on the machine that runs them.
#[cfg(test)]
#[expect(
    clippy::unnecessary_wraps,
    reason = "the same signature as the real one"
)]
fn open_url<R: Runtime>(_app: &AppHandle<R>, _url: &str) -> Result<(), Failure> {
    Ok(())
}

/// Runs `body`, which blocks, off the threads of the async runtime.
async fn blocking<T: Send + 'static>(body: fn() -> T) -> Result<T, Failure> {
    tauri::async_runtime::spawn_blocking(body)
        .await
        .map_err(|error| Failure::new(ErrorKind::Internal, error.to_string()))
}

/// Shows `count` (the sessions waiting) on the icon of the application, or
/// nothing for 0. Returns whether the platform shows such a badge: the
/// Dock on macOS, some launchers on Linux; never Windows.
#[tauri::command]
pub fn set_attention_badge<R: Runtime>(app: AppHandle<R>, count: u32) -> bool {
    crate::notify::set_badge(&app, count)
}

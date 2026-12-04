//! Commands about the links to files in the output of a session and their
//! read-only preview. See [`termx_core::preview`] for what protects the
//! files: the webview names tokens, never paths.
//!
//! Every command runs on a thread of the blocking pool, never on the
//! thread of the window: they ask the disk, and `git`.
//!
//! Nothing here logs the content of a file or what `git` printed.

use std::sync::Arc;

use serde::Serialize;
use tauri::{AppHandle, Runtime, State};
use tauri_plugin_opener::OpenerExt;
use termx_core::preview::{
    Opened, Preview, PreviewError, Previews, RepoChanges, Resolution, SystemOpen, git::FileDiff,
};
use termx_core::workspace::SessionKey;

use super::error::{CommandResult, ErrorKind, Failure, logged_async};
use crate::preview::{PreviewState, places};

impl From<PreviewError> for Failure {
    fn from(error: PreviewError) -> Self {
        let kind = match &error {
            PreviewError::TokenExpired => ErrorKind::TokenExpired,
            PreviewError::NotPermitted(_) => ErrorKind::NotPermitted,
            PreviewError::NotFound => ErrorKind::NotFound,
            PreviewError::TooLarge { .. } => ErrorKind::TooLarge,
            PreviewError::Io(io) if io.kind() == std::io::ErrorKind::PermissionDenied => {
                ErrorKind::PermissionDenied
            }
            _ => ErrorKind::Internal,
        };
        Self::new(kind, error.to_string())
    }
}

fn no_session(session: &SessionKey) -> Failure {
    Failure::new(
        ErrorKind::NotFound,
        format!("There is no session {session}."),
    )
}

/// Runs `body` with the previews on the blocking pool.
async fn blocking<T: Send + 'static>(
    previews: Arc<Previews>,
    body: impl FnOnce(&Previews) -> Result<T, Failure> + Send + 'static,
) -> Result<T, Failure> {
    tauri::async_runtime::spawn_blocking(move || body(&previews))
        .await
        .map_err(|error| Failure::from(format!("the preview task failed: {error}")))?
}

/// Which of `candidates`, texts the frontend found in the output of the
/// session `session_id`, name a file or folder that exists, with a token
/// for each. One answer per text, in order; at most 64 are looked at, for
/// at most 250 ms, and answers are remembered for 3 seconds.
///
/// # Errors
///
/// Fails when there is no such session.
#[tauri::command]
pub async fn preview_resolve_paths(
    state: State<'_, PreviewState>,
    session_id: SessionKey,
    candidates: Vec<String>,
) -> CommandResult<Vec<Resolution>> {
    let previews = Arc::clone(state.previews());
    let workspace = Arc::clone(state.workspace());
    logged_async("preview_resolve_paths", async move {
        blocking(previews, move |previews| {
            let places = places(&workspace, &session_id).ok_or_else(|| no_session(&session_id))?;
            Ok(previews.resolve(&session_id, &places, &candidates))
        })
        .await
    })
    .await
}

/// The preview of the file or folder behind `token`.
///
/// # Errors
///
/// `tokenExpired`, `notPermitted` (another session's token, or not a
/// token), `notFound`, or the file cannot be read.
#[tauri::command]
pub async fn preview_read(
    state: State<'_, PreviewState>,
    token: String,
    session_id: Option<SessionKey>,
) -> CommandResult<Preview> {
    let previews = Arc::clone(state.previews());
    logged_async("preview_read", async move {
        blocking(previews, move |previews| {
            Ok(previews.read(&token, session_id.as_ref())?)
        })
        .await
    })
    .await
}

/// What the card shown on hover says about the file or folder behind
/// `token`: its preview, cut short (the first 32 KiB of text, the first 50
/// entries of a folder), and an image only when it is small.
///
/// # Errors
///
/// As `preview_read`, and `notPermitted` for a path outside the folders of
/// the session, which is shown only on a click.
#[tauri::command]
pub async fn preview_peek(
    state: State<'_, PreviewState>,
    token: String,
    session_id: Option<SessionKey>,
) -> CommandResult<Preview> {
    let previews = Arc::clone(state.previews());
    logged_async("preview_peek", async move {
        blocking(previews, move |previews| {
            Ok(previews.peek(&token, session_id.as_ref())?)
        })
        .await
    })
    .await
}

/// The bytes of the PDF document behind `token`, for the webview to draw
/// with pdf.js: an `ArrayBuffer` on the side of the webview, not JSON.
///
/// A path outside the folders of the session (or a secret) is served only
/// with `allow_outside`, which the preview pane sets for a file the user
/// clicked; the card shown on hover never does.
///
/// # Errors
///
/// When the token is not valid, the path is outside without
/// `allow_outside` (`notPermitted`), the file is not a PDF document (by its
/// name and its bytes), or it is larger than 64 MiB (`tooLarge`).
#[tauri::command]
pub async fn preview_pdf(
    state: State<'_, PreviewState>,
    token: String,
    session_id: Option<SessionKey>,
    allow_outside: Option<bool>,
) -> CommandResult<tauri::ipc::Response> {
    let previews = Arc::clone(state.previews());
    logged_async("preview_pdf", async move {
        blocking(previews, move |previews| {
            let bytes =
                previews.pdf(&token, session_id.as_ref(), allow_outside.unwrap_or(false))?;
            Ok(tauri::ipc::Response::new(bytes))
        })
        .await
    })
    .await
}

/// What changed in the file behind `token` since the last commit, staged
/// and unstaged together.
///
/// # Errors
///
/// When the token is not valid. When Git cannot tell, the answer says why.
#[tauri::command]
pub async fn git_file_diff(
    state: State<'_, PreviewState>,
    token: String,
    session_id: Option<SessionKey>,
) -> CommandResult<FileDiff> {
    let previews = Arc::clone(state.previews());
    logged_async("git_file_diff", async move {
        blocking(previews, move |previews| {
            Ok(previews.file_diff(&token, session_id.as_ref())?)
        })
        .await
    })
    .await
}

/// The changed files of the working tree of the session `session_id`.
///
/// # Errors
///
/// Fails when there is no such session. When Git cannot tell, the answer
/// says why.
#[tauri::command]
pub async fn git_repo_changes(
    state: State<'_, PreviewState>,
    session_id: SessionKey,
) -> CommandResult<RepoChanges> {
    let previews = Arc::clone(state.previews());
    let workspace = Arc::clone(state.workspace());
    logged_async("git_repo_changes", async move {
        blocking(previews, move |previews| {
            let places = places(&workspace, &session_id).ok_or_else(|| no_session(&session_id))?;
            Ok(previews.repo_changes(&session_id, &places))
        })
        .await
    })
    .await
}

/// What [`preview_open_external`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedExternal {
    /// `vscode`, `default` (the application of the system) or `revealed`
    /// (shown in the file manager, since opening it would run it).
    pub opened: Opened,
}

/// Opens the path behind `token` in VS Code at `line` and `column`, or
/// with the application of the system when VS Code is not installed.
///
/// # Errors
///
/// When the token is not valid, the file is gone, or nothing could open
/// it.
#[tauri::command]
pub async fn preview_open_external<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, PreviewState>,
    token: String,
    line: Option<u32>,
    column: Option<u32>,
    session_id: Option<SessionKey>,
) -> CommandResult<OpenedExternal> {
    let previews = Arc::clone(state.previews());
    logged_async("preview_open_external", async move {
        blocking(previews, move |previews| {
            let system = |path: &std::path::Path, how: SystemOpen| {
                let opener = app.opener();
                match how {
                    SystemOpen::Open => opener.open_path(path.to_string_lossy(), None::<&str>),
                    SystemOpen::Reveal => opener.reveal_item_in_dir(path),
                }
                .map_err(|error| std::io::Error::other(error.to_string()))
            };
            let opened =
                previews.open_external(&token, session_id.as_ref(), line, column, system)?;
            Ok(OpenedExternal { opened })
        })
        .await
    })
    .await
}

/// Starts sending `preview-changed` with `token` when the file behind it
/// changes (debounced). The token does not expire while it is watched.
///
/// # Errors
///
/// When the token is not valid, or the system refuses to watch.
#[tauri::command]
pub async fn preview_watch(
    state: State<'_, PreviewState>,
    token: String,
    session_id: Option<SessionKey>,
) -> CommandResult<()> {
    let previews = Arc::clone(state.previews());
    logged_async("preview_watch", async move {
        blocking(previews, move |previews| {
            Ok(previews.watch(&token, session_id.as_ref())?)
        })
        .await
    })
    .await
}

/// Stops watching `token`. Not an error when it was not watched.
///
/// # Errors
///
/// Only when stopping panicked.
#[tauri::command]
pub async fn preview_unwatch(state: State<'_, PreviewState>, token: String) -> CommandResult<()> {
    let previews = Arc::clone(state.previews());
    logged_async("preview_unwatch", async move {
        blocking(previews, move |previews| {
            previews.unwatch(&token);
            Ok(())
        })
        .await
    })
    .await
}

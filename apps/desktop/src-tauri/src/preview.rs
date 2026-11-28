//! Wires the links and previews of `termx-core` into the application: the
//! folders of a session, the `preview-changed` event, opening with the
//! system, and the `termx-preview` protocol that images are shown through.
//!
//! # Images
//!
//! The webview loads the image of a preview from
//! `termx-preview://localhost/<token>` (`http://termx-preview.localhost/
//! <token>` on Windows, where WebView2 maps custom protocols to that
//! form). The protocol serves the image behind a valid token and nothing
//! else: no path is ever read from the address, only a token, and only a
//! file that is an image by its bytes, up to 20 MiB. The asset protocol of
//! Tauri, which serves paths, stays off. The content security policy
//! allows images from this protocol and nothing else from it.

use std::sync::{Arc, OnceLock};

use serde::Serialize;
use tauri::http::{Response, StatusCode, header};
use tauri::{AppHandle, Emitter, Manager, Runtime, UriSchemeContext, UriSchemeResponder};
use termx_core::diagnostics::tracing::{debug, warn};
use termx_core::preview::{GRANT_TTL, Places, PreviewConfig, PreviewError, Previews};
use termx_core::workspace::project::work_tree_of;
use termx_core::workspace::{SessionKey, Workspace};

/// The name of the protocol images are served through.
pub const PROTOCOL: &str = "termx-preview";

/// The event that says the file of a watched preview changed.
pub const CHANGED_EVENT: &str = "preview-changed";

/// The event that says a preview is no longer watched although the
/// frontend did not ask: one more was watched past the bound, or its
/// session closed. Its file is no longer followed.
pub const UNWATCHED_EVENT: &str = "preview-unwatched";

/// What the frontend receives with [`CHANGED_EVENT`] and [`UNWATCHED_EVENT`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewChanged {
    /// The token of the preview: read it again.
    pub token: String,
}

/// What the address of an image starts with on this platform.
#[must_use]
pub fn image_url_base() -> String {
    if cfg!(windows) {
        format!("http://{PROTOCOL}.localhost/")
    } else {
        format!("{PROTOCOL}://localhost/")
    }
}

type Emit = Box<dyn Fn(&'static str, &str) + Send + Sync>;

/// Application state for the previews, managed by Tauri.
pub struct PreviewState {
    previews: Arc<Previews>,
    workspace: Arc<Workspace>,
}

impl PreviewState {
    /// The previews of the sessions of `workspace`. The `PATH` of the
    /// user's shell, to find `git` and `code` on, is asked for on a thread
    /// of its own: until it is known, termx's own is used.
    pub fn start(workspace: &Arc<Workspace>) -> (Self, Arc<OnceLock<Emit>>) {
        let (state, emit) = Self::with_workspace(workspace);
        let previews = Arc::clone(&state.previews);
        let shell = workspace.launcher().shell().clone();
        let spawned = std::thread::Builder::new()
            .name("termx-search-path".to_owned())
            .spawn(move || previews.set_search_path(shell.search_path()));
        if let Err(error) = spawned {
            warn!(error = %error, "could not ask the shell for its PATH; git and code are looked for on termx's");
        }
        (state, emit)
    }

    /// [`start`](Self::start) without asking the shell for its `PATH`.
    pub fn with_workspace(workspace: &Arc<Workspace>) -> (Self, Arc<OnceLock<Emit>>) {
        let emit: Arc<OnceLock<Emit>> = Arc::new(OnceLock::new());
        let on_change = Arc::clone(&emit);
        let on_unwatched = Arc::clone(&emit);
        let sessions = Arc::downgrade(workspace);
        let previews = Previews::new(PreviewConfig {
            grant_ttl: GRANT_TTL,
            image_url_base: image_url_base(),
            session_exists: Box::new(move |key| {
                sessions
                    .upgrade()
                    .is_some_and(|workspace| workspace.session(key).is_some())
            }),
            on_change: Box::new(move |token| {
                if let Some(emit) = on_change.get() {
                    emit(CHANGED_EVENT, token);
                }
            }),
            on_unwatched: Box::new(move |token| {
                if let Some(emit) = on_unwatched.get() {
                    emit(UNWATCHED_EVENT, token);
                }
            }),
        });
        (
            Self {
                previews: Arc::new(previews),
                workspace: Arc::clone(workspace),
            },
            emit,
        )
    }

    /// The previews.
    #[must_use]
    pub fn previews(&self) -> &Arc<Previews> {
        &self.previews
    }

    /// The workspace whose sessions the previews belong to.
    #[must_use]
    pub fn workspace(&self) -> &Arc<Workspace> {
        &self.workspace
    }
}

/// The folders paths printed by `session` are looked for in. `None` when
/// there is no such session. Reads the disk (to find the working tree):
/// not for the thread of a window.
#[must_use]
pub fn places(workspace: &Workspace, session: &SessionKey) -> Option<Places> {
    let session = workspace.session(session)?;
    let work_tree = work_tree_of(session.effective_cwd());
    Some(Places {
        live_cwd: session.live_cwd.clone(),
        cwd: Some(session.cwd.clone()),
        work_tree,
        project_root: Some(session.project.root.clone()),
        home: std::env::home_dir(),
    })
}

/// Sends [`CHANGED_EVENT`] and [`UNWATCHED_EVENT`] to the webview of `app` from now on.
pub fn attach<R: Runtime>(app: &AppHandle<R>, emit: &OnceLock<Emit>) {
    let app = app.clone();
    let _ = emit.set(Box::new(move |event, token| {
        let payload = PreviewChanged {
            token: token.to_owned(),
        };
        if let Err(error) = app.emit(event, payload) {
            debug!(error = %error, "the change of a preview could not be sent");
        }
    }));
}

/// Answers a request of the `termx-preview` protocol, on a thread of its
/// own: reading an image never holds up the webview.
pub fn serve<R: Runtime>(
    context: UriSchemeContext<'_, R>,
    request: tauri::http::Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    let Some(state) = context.app_handle().try_state::<PreviewState>() else {
        responder.respond(status(StatusCode::SERVICE_UNAVAILABLE));
        return;
    };
    let previews = Arc::clone(state.previews());
    let method = request.method().clone();
    let token = request.uri().path().trim_start_matches('/').to_owned();
    tauri::async_runtime::spawn_blocking(move || {
        responder.respond(image_response(&previews, &method, &token));
    });
}

/// The response to a request for the image behind `token`.
#[must_use]
pub fn image_response(
    previews: &Previews,
    method: &tauri::http::Method,
    token: &str,
) -> Response<Vec<u8>> {
    if method != tauri::http::Method::GET {
        return status(StatusCode::METHOD_NOT_ALLOWED);
    }
    match previews.image(token) {
        Ok((bytes, mime)) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime)
            .header("X-Content-Type-Options", "nosniff")
            // An SVG opened on its own is a document: it may run nothing.
            .header(
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; style-src 'unsafe-inline'; sandbox",
            )
            .header(header::CACHE_CONTROL, "no-store")
            .body(bytes)
            .unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR)),
        Err(error) => {
            debug!(kind = error_kind(&error), "an image was not served");
            status(match error {
                PreviewError::TokenExpired | PreviewError::NotFound => StatusCode::NOT_FOUND,
                PreviewError::NotPermitted(_) => StatusCode::FORBIDDEN,
                PreviewError::TooLarge { .. } => StatusCode::PAYLOAD_TOO_LARGE,
                _ => StatusCode::INTERNAL_SERVER_ERROR,
            })
        }
    }
}

fn error_kind(error: &PreviewError) -> &'static str {
    match error {
        PreviewError::TokenExpired => "tokenExpired",
        PreviewError::NotPermitted(_) => "notPermitted",
        PreviewError::NotFound => "notFound",
        PreviewError::TooLarge { .. } => "tooLarge",
        _ => "io",
    }
}

fn status(code: StatusCode) -> Response<Vec<u8>> {
    let mut response = Response::new(Vec::new());
    *response.status_mut() = code;
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::http::Method;
    use termx_core::workspace::{NewSession, SessionKind, WorkspaceConfig};

    #[test]
    fn images_are_served_only_for_a_valid_token() {
        let dir = tempfile::tempdir().unwrap();
        let root = termx_core::workspace::project::normalize(dir.path());
        std::fs::write(root.join("a.png"), b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR").unwrap();
        std::fs::write(root.join("a.txt"), b"text").unwrap();
        let workspace = Arc::new(Workspace::open(WorkspaceConfig::in_memory()));
        let session = workspace
            .create_session(NewSession {
                show: false,
                ..NewSession::new(SessionKind::Shell, &root)
            })
            .unwrap();
        let (state, _) = PreviewState::with_workspace(&workspace);
        let places = places(&workspace, &session.id).unwrap();
        let resolve = |name: &str| {
            state
                .previews()
                .resolve(&session.id, &places, &[name.to_owned()])
                .remove(0)
                .resolved
                .unwrap()
                .token
        };
        let image = resolve("a.png");
        let text = resolve("a.txt");

        let ok = image_response(state.previews(), &Method::GET, &image);
        assert_eq!(ok.status(), StatusCode::OK);
        assert_eq!(ok.headers()[header::CONTENT_TYPE], "image/png");
        assert_eq!(ok.headers()["X-Content-Type-Options"], "nosniff");
        assert_eq!(ok.body().len(), 16);

        let refused =
            |method: &Method, token: &str| image_response(state.previews(), method, token).status();
        assert_eq!(
            refused(&Method::POST, &image),
            StatusCode::METHOD_NOT_ALLOWED
        );
        assert_eq!(refused(&Method::GET, &text), StatusCode::FORBIDDEN);
        assert_eq!(refused(&Method::GET, "a.png"), StatusCode::FORBIDDEN);
        assert_eq!(
            refused(&Method::GET, &"0".repeat(32)),
            StatusCode::NOT_FOUND
        );
        assert!(
            image_response(state.previews(), &Method::POST, &image)
                .body()
                .is_empty()
        );
    }
}

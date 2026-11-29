//! What termx does with the requests of its socket ([`crate::socket`]):
//! the reports of the hooks of Claude Code, and the operations of the
//! `termx` command and its MCP server (version 2 of the protocol, see
//! [`termx_protocol::control`]).
//!
//! # Who may ask
//!
//! Only a program with the ticket of this run of termx, which termx gives
//! to the programs of its terminals and to nothing else ([`crate::socket`]).
//! Such a program can already type into the terminal it runs in, and the
//! user can change all of this in the window: being able to change the
//! configuration, open a session or show a notification gives it nothing
//! the session could not do. A program without the ticket gets nothing.
//!
//! What is answered never includes what a terminal printed, what was typed
//! in it, the command line of a session or the content of a file.
//!
//! # Limits
//!
//! - `notify`: [`NOTIFY_BURST`] at once, then one every
//!   [`NOTIFY_INTERVAL`], for the whole run; more are refused with
//!   `rateLimited` and the seconds to wait.
//! - `themePreview`: one preview at a time, which ends on its own after its
//!   length ([`MAX_PREVIEW_SECONDS`] at most) unless it is kept.
//! - `configSet`: at most [`MAX_PATCHES`] patches, applied all or none.
//!
//! The configuration itself is behind [`ConfigService`], which the
//! configuration system implements; what the window does (notifications,
//! the preview pane) is behind [`Ui`], which the application implements.

pub mod rate;

pub use termx_protocol::configure;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use serde_json::Value;
use termx_protocol::control::{
    ConfigChange, ConfigPatch, ConfigValue, DEFAULT_PREVIEW_SECONDS, MAX_BODY_CHARS, MAX_PATCHES,
    MAX_PREVIEW_SECONDS, MAX_TITLE_CHARS, RetryAfter, Schema, SessionCreated, SessionInfo,
    Sessions, ThemePreview, Themes, Validation,
};
use termx_protocol::{ErrorKind, Op, Response};

pub use self::rate::RateLimiter;
use crate::diagnostics::tracing::{debug, info};
use crate::pty::lock;
use crate::socket::{Handler, Incoming};
use crate::workspace::{
    NewSession, Session, SessionKey, SessionKind, SessionState, Workspace, WorkspaceError,
};
pub use termx_protocol::service::{Applied, ConfigError, ConfigService};

/// How many notifications may be asked for at once.
pub const NOTIFY_BURST: u32 = 3;

/// How often a notification may be asked for after the burst.
pub const NOTIFY_INTERVAL: Duration = Duration::from_secs(10);

/// The longest path `open` takes, in bytes.
pub const MAX_PATH_BYTES: usize = 4096;

/// The name of the Claude Code session that configures termx.
pub const CONFIGURE_SESSION_NAME: &str = "Configure termx";

/// What the window does for the operations.
pub trait Ui: Send + Sync + 'static {
    /// Shows a notification of the system; clicking it goes to `session`.
    fn notify(&self, title: &str, body: &str, session: Option<&SessionKey>);

    /// Shows what `text` (a path, absolute or relative, with an optional
    /// `:line` or `:line:column`) names in the preview pane next to
    /// `session`, resolved the way a link printed in that session is: in
    /// its folders, network places refused, a token bound to the session,
    /// `outside` marked for the window to confirm. Never reads the file.
    ///
    /// # Errors
    ///
    /// [`UiError::NotFound`] when it names nothing that may be previewed,
    /// and a message for the user when the window cannot show it.
    fn open_preview(&self, session: &SessionKey, text: &str) -> Result<OpenedPreview, UiError>;
}

/// What the preview pane was asked to show.
pub use termx_protocol::control::OpenedPreview;

/// Why the window could not do something.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UiError {
    /// It names nothing that may be previewed.
    #[error("{0}")]
    NotFound(String),
    /// This build of termx cannot do it.
    #[error("{0}")]
    Unavailable(String),
    /// It failed.
    #[error("{0}")]
    Failed(String),
}

/// A window that does nothing: for termx without one, and for tests.
#[derive(Debug, Default)]
pub struct NoUi;

impl Ui for NoUi {
    fn notify(&self, _: &str, _: &str, _: Option<&SessionKey>) {}

    fn open_preview(&self, _: &SessionKey, _: &str) -> Result<OpenedPreview, UiError> {
        Err(UiError::Unavailable(
            "this termx has no window to show the file in".to_owned(),
        ))
    }
}

/// The theme being previewed.
#[derive(Debug, Default)]
struct Preview {
    /// Raised by every start and end, so that the timer of an earlier
    /// preview does not end a later one.
    generation: u64,
    name: Option<String>,
}

/// Answers the requests of the socket. See the
/// [module documentation](self).
pub struct Controller {
    workspace: Weak<Workspace>,
    config: Option<Arc<dyn ConfigService>>,
    ui: Arc<dyn Ui>,
    home: Option<PathBuf>,
    notify_limit: Mutex<RateLimiter>,
    preview: Arc<Mutex<Preview>>,
    /// One second of a preview; shorter in tests.
    preview_second: Duration,
    previews: AtomicU64,
}

impl std::fmt::Debug for Controller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Controller")
            .field("config", &self.config.is_some())
            .finish_non_exhaustive()
    }
}

impl Controller {
    /// Answers for `workspace`, with the configuration `config` (`None`
    /// when this termx has none: its operations are then `unavailable`)
    /// and the window `ui`.
    #[must_use]
    pub fn new(
        workspace: &Arc<Workspace>,
        config: Option<Arc<dyn ConfigService>>,
        ui: Arc<dyn Ui>,
    ) -> Self {
        Self {
            workspace: Arc::downgrade(workspace),
            config,
            ui,
            home: std::env::home_dir(),
            notify_limit: Mutex::new(RateLimiter::new(NOTIFY_BURST, NOTIFY_INTERVAL)),
            preview: Arc::new(Mutex::new(Preview::default())),
            preview_second: Duration::from_secs(1),
            previews: AtomicU64::new(0),
        }
    }

    /// The same, with `home` as the home directory: for tests.
    #[must_use]
    pub fn with_home(mut self, home: Option<PathBuf>) -> Self {
        self.home = home;
        self
    }

    /// The same, with `second` as the length of one second of a preview:
    /// for tests.
    #[must_use]
    pub fn with_preview_second(mut self, second: Duration) -> Self {
        self.preview_second = second;
        self
    }

    /// The same, with `limiter` for notifications: for tests.
    #[must_use]
    pub fn with_notify_limit(self, limiter: RateLimiter) -> Self {
        *lock(&self.notify_limit) = limiter;
        self
    }

    /// The configuration, when this termx has one.
    #[must_use]
    pub fn config(&self) -> Option<&Arc<dyn ConfigService>> {
        self.config.as_ref()
    }

    /// Answers `op`, asked from the session `caller`.
    #[must_use]
    pub fn answer(&self, op: Op, caller: Option<&str>) -> Response {
        let Some(workspace) = self.workspace.upgrade() else {
            return Response::error(ErrorKind::Internal, "termx is quitting");
        };
        // A caller that is not a session (closed since) is nobody.
        let caller = caller
            .and_then(|caller| SessionKey::from_raw(caller).ok())
            .and_then(|key| workspace.session(&key));
        match self.carry_out(&workspace, op, caller.as_ref()) {
            Ok(response) => response,
            Err(refusal) => refusal.into_response(),
        }
    }

    fn carry_out(
        &self,
        workspace: &Arc<Workspace>,
        op: Op,
        caller: Option<&Session>,
    ) -> Result<Response, Refusal> {
        match op {
            Op::Ping => Ok(Response::pong(crate::version())),
            Op::Hook { session, event } => {
                let key = SessionKey::from_raw(session)
                    .map_err(|_| Refusal::new(ErrorKind::UnknownSession, "no such session"))?;
                match workspace.report_hook(&key, &event) {
                    Ok(_) => Ok(Response::ok()),
                    Err(WorkspaceError::UnknownSession(_)) => {
                        Err(Refusal::new(ErrorKind::UnknownSession, "no such session"))
                    }
                    Err(_) => Err(Refusal::new(
                        ErrorKind::Internal,
                        "the report could not be applied",
                    )),
                }
            }
            Op::ConfigGet { key } => {
                let config = self.need_config()?;
                let key = key.filter(|key| !key.trim().is_empty());
                let (value, set_in_file) = config.get(key.as_deref())?;
                Ok(Response::with_result(&ConfigValue {
                    key,
                    value,
                    set_in_file,
                    path: self.shown(&config.path()),
                    problems: config.problems(),
                }))
            }
            Op::ConfigSchema => Ok(Response::with_result(&Schema {
                schema: self.need_config()?.schema(),
            })),
            Op::ConfigSet { patches, dry_run } => {
                if patches.is_empty() {
                    return Err(Refusal::new(
                        ErrorKind::Invalid,
                        "there is nothing to change",
                    ));
                }
                if patches.len() > MAX_PATCHES {
                    return Err(Refusal::new(
                        ErrorKind::Invalid,
                        format!("at most {MAX_PATCHES} changes at once"),
                    ));
                }
                self.change(&patches, dry_run)
            }
            Op::ConfigValidate { text } => {
                let problems = self.need_config()?.validate(&text);
                Ok(Response::with_result(&Validation {
                    valid: !problems
                        .iter()
                        .any(|p| p.severity == termx_protocol::control::Severity::Error),
                    problems,
                }))
            }
            Op::ThemeList => Ok(Response::with_result(&Themes {
                themes: self.need_config()?.themes(),
            })),
            Op::ThemePreview { name, seconds } => self.start_preview(&name, seconds),
            Op::ThemePreviewEnd { keep } => self.end_preview(keep),
            Op::ThemeSet { name } => {
                let patch = self.need_config()?.theme_patch(&name)?;
                self.end_preview_quietly();
                self.change(&[patch], false)
            }
            Op::KeybindingList => Ok(Response::with_result(&self.need_config()?.keybindings())),
            Op::KeybindingSet { action, key } => {
                let patch = self
                    .need_config()?
                    .keybinding_patch(&action, key.as_deref().map(str::trim))?;
                self.change(&[patch], false)
            }
            Op::SessionList => {
                let snapshot = workspace.snapshot();
                let shown: Vec<SessionKey> = snapshot
                    .layout
                    .panes()
                    .into_iter()
                    .filter_map(|(_, session)| session.cloned())
                    .collect();
                let sessions = snapshot
                    .sessions
                    .iter()
                    .map(|session| self.info(session, &shown, caller))
                    .collect();
                Ok(Response::with_result(&Sessions { sessions }))
            }
            Op::SessionNew {
                kind,
                cwd,
                command,
                name,
            } => self.new_session(workspace, kind, cwd, command, name, caller),
            Op::Open { path, line, column } => {
                if path.is_empty()
                    || path.len() > MAX_PATH_BYTES
                    || path.chars().any(char::is_control)
                {
                    return Err(Refusal::new(
                        ErrorKind::Invalid,
                        format!(
                            "a path is 1 to {MAX_PATH_BYTES} bytes, without control characters"
                        ),
                    ));
                }
                // Previews are bound to a session: its folders resolve the
                // path, and its token is the only way to the file.
                let caller = caller.ok_or_else(|| {
                    Refusal::new(
                        ErrorKind::Invalid,
                        "open works from a session of termx: TERMX_SESSION_ID names none",
                    )
                })?;
                let mut text = path;
                if let Some(line) = line.filter(|n| *n > 0) {
                    text.push_str(&format!(":{line}"));
                    if let Some(column) = column.filter(|n| *n > 0) {
                        text.push_str(&format!(":{column}"));
                    }
                }
                let opened =
                    self.ui
                        .open_preview(&caller.id, &text)
                        .map_err(|error| match error {
                            UiError::NotFound(message) => {
                                Refusal::new(ErrorKind::NotFound, message)
                            }
                            UiError::Unavailable(message) => {
                                Refusal::new(ErrorKind::Unavailable, message)
                            }
                            UiError::Failed(message) => Refusal::new(ErrorKind::Internal, message),
                        })?;
                Ok(Response::with_result(&opened))
            }
            Op::Notify { title, body } => {
                let title = notification_text(&title, MAX_TITLE_CHARS, false)
                    .filter(|title| !title.is_empty())
                    .ok_or_else(|| {
                        Refusal::new(
                            ErrorKind::Invalid,
                            format!(
                                "a title is 1 to {MAX_TITLE_CHARS} characters on one line, without control characters"
                            ),
                        )
                    })?;
                let body = notification_text(body.as_deref().unwrap_or(""), MAX_BODY_CHARS, true)
                    .ok_or_else(|| {
                        Refusal::new(
                            ErrorKind::Invalid,
                            format!(
                                "a body is at most {MAX_BODY_CHARS} characters, without control characters"
                            ),
                        )
                    })?;
                if let Err(wait) = lock(&self.notify_limit).take(Instant::now()) {
                    let seconds = u32::try_from(wait.as_secs()).unwrap_or(u32::MAX).max(1);
                    return Err(Refusal {
                        kind: ErrorKind::RateLimited,
                        message: format!("too many notifications: try again in {seconds} s"),
                        details: serde_json::to_value(RetryAfter {
                            retry_after_seconds: seconds,
                        })
                        .ok(),
                    });
                }
                self.ui
                    .notify(&title, &body, caller.map(|caller| &caller.id));
                Ok(Response::with_result(&serde_json::json!({})))
            }
        }
    }

    /// Opens the Claude Code session that configures termx in the folder
    /// of the configuration, or shows the one that is open already.
    ///
    /// # Errors
    ///
    /// Those of [`Workspace::create_session`], and a folder that cannot
    /// be created.
    pub fn configure_with_claude(&self) -> Result<Session, ConfigureError> {
        let workspace = self.workspace.upgrade().ok_or(ConfigureError::Quitting)?;
        let dir = self.configure_dir();
        std::fs::create_dir_all(&dir).map_err(|error| {
            ConfigureError::Folder(format!(
                "{} could not be created: {error}",
                self.shown(&dir)
            ))
        })?;
        let existing = workspace.snapshot().sessions.into_iter().find(|session| {
            session.kind == SessionKind::Claude
                && session.name.as_deref() == Some(CONFIGURE_SESSION_NAME)
                && same_dir(&session.cwd, &dir)
        });
        if let Some(session) = existing {
            let layout = workspace.layout();
            let pane = layout
                .pane_of(&session.id)
                .unwrap_or_else(|| layout.focused());
            workspace.show_session(pane, Some(session.id.clone()))?;
            workspace.focus_pane(pane)?;
            return Ok(session);
        }
        let mut new = NewSession::new(SessionKind::Claude, dir);
        new.name = Some(CONFIGURE_SESSION_NAME.to_owned());
        Ok(workspace.create_session(new)?)
    }

    /// The folder [`configure_with_claude`](Self::configure_with_claude)
    /// starts in: that of the configuration, else `$TERMX_CONFIG_DIR`, else
    /// `~/.config/termx`.
    #[must_use]
    pub fn configure_dir(&self) -> PathBuf {
        if let Some(config) = &self.config {
            return config.dir();
        }
        std::env::var_os("TERMX_CONFIG_DIR")
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .or_else(|| {
                self.home
                    .as_ref()
                    .map(|home| home.join(".config").join("termx"))
            })
            .unwrap_or_else(|| std::env::temp_dir().join("termx"))
    }

    fn need_config(&self) -> Result<&Arc<dyn ConfigService>, Refusal> {
        self.config.as_ref().ok_or_else(|| {
            Refusal::new(
                ErrorKind::Unavailable,
                "this build of termx has no configuration file yet",
            )
        })
    }

    fn change(&self, patches: &[ConfigPatch], dry_run: bool) -> Result<Response, Refusal> {
        let config = self.need_config()?;
        for patch in patches {
            if patch.key.trim().is_empty() || patch.key.len() > 256 {
                return Err(Refusal::new(
                    ErrorKind::Invalid,
                    "a key is 1 to 256 characters",
                ));
            }
        }
        let applied = config.apply(patches, dry_run)?;
        let written = !dry_run && !applied.diff.is_empty();
        if written {
            info!(
                keys = applied.diff.len(),
                "configuration changed through the socket"
            );
        }
        Ok(Response::with_result(&ConfigChange {
            diff: applied.diff,
            warnings: applied.warnings,
            applied: written,
            path: self.shown(&config.path()),
        }))
    }

    fn start_preview(&self, name: &str, seconds: Option<u32>) -> Result<Response, Refusal> {
        let config = Arc::clone(self.need_config()?);
        let patch = config.theme_patch(name)?;
        config.preview(&[patch])?;
        let seconds = seconds
            .unwrap_or(DEFAULT_PREVIEW_SECONDS)
            .clamp(1, MAX_PREVIEW_SECONDS);
        let generation = {
            let mut preview = lock(&self.preview);
            preview.generation += 1;
            preview.name = Some(name.to_owned());
            preview.generation
        };
        self.previews.fetch_add(1, Ordering::Relaxed);
        let state = Arc::clone(&self.preview);
        let length = self.preview_second * seconds;
        let spawned = std::thread::Builder::new()
            .name("termx-theme-preview".to_owned())
            .spawn(move || {
                std::thread::sleep(length);
                let mut preview = lock(&state);
                if preview.generation == generation {
                    preview.name = None;
                    preview.generation += 1;
                    config.end_preview();
                    debug!("theme preview ended on its own");
                }
            });
        if spawned.is_err() {
            self.end_preview_quietly();
            return Err(Refusal::new(
                ErrorKind::Internal,
                "the preview could not be timed",
            ));
        }
        Ok(Response::with_result(&ThemePreview {
            name: name.to_owned(),
            reverts_in_seconds: seconds,
        }))
    }

    fn end_preview(&self, keep: bool) -> Result<Response, Refusal> {
        let config = self.need_config()?;
        let name = {
            let mut preview = lock(&self.preview);
            preview.generation += 1;
            preview.name.take()
        };
        config.end_preview();
        let Some(name) = name else {
            return Err(Refusal::new(
                ErrorKind::NotFound,
                "no theme is being previewed (a preview ends on its own)",
            ));
        };
        if keep {
            let patch = config.theme_patch(&name)?;
            return self.change(&[patch], false);
        }
        Ok(Response::with_result(&serde_json::json!({})))
    }

    fn end_preview_quietly(&self) {
        let had = {
            let mut preview = lock(&self.preview);
            preview.generation += 1;
            preview.name.take().is_some()
        };
        if had && let Some(config) = &self.config {
            config.end_preview();
        }
    }

    fn new_session(
        &self,
        workspace: &Workspace,
        kind: termx_protocol::control::SessionKind,
        cwd: Option<String>,
        command: Option<String>,
        name: Option<String>,
        caller: Option<&Session>,
    ) -> Result<Response, Refusal> {
        // termx would run the command itself, outside the sandbox and the
        // permissions of Claude Code: a program in a session (or Claude)
        // could run anything. Only the user starts a command, in the window.
        let kind = match kind {
            termx_protocol::control::SessionKind::Claude => SessionKind::Claude,
            termx_protocol::control::SessionKind::Shell => SessionKind::Shell,
            termx_protocol::control::SessionKind::Background => {
                return Err(starting_a_program_needs_the_user());
            }
        };
        if command.is_some() {
            return Err(starting_a_program_needs_the_user());
        }
        let cwd = match cwd.filter(|cwd| !cwd.trim().is_empty()) {
            Some(cwd) => self.resolve(&cwd, caller)?,
            None => caller
                .map(|caller| caller.effective_cwd().to_owned())
                .or_else(|| self.home.clone())
                .ok_or_else(|| Refusal::new(ErrorKind::Invalid, "say which folder"))?,
        };
        let session = workspace.create_session(NewSession {
            kind,
            cwd,
            command,
            name,
            show: true,
        })?;
        let shown = vec![session.id.clone()];
        Ok(Response::with_result(&SessionCreated {
            session: self.info(&session, &shown, caller),
        }))
    }

    /// `path` as an absolute path: `~` is the home directory, a relative
    /// path is in the folder of the caller.
    fn resolve(&self, path: &str, caller: Option<&Session>) -> Result<PathBuf, Refusal> {
        if path.is_empty() || path.len() > MAX_PATH_BYTES || path.chars().any(char::is_control) {
            return Err(Refusal::new(
                ErrorKind::Invalid,
                format!("a path is 1 to {MAX_PATH_BYTES} bytes, without control characters"),
            ));
        }
        let home = || {
            self.home
                .clone()
                .ok_or_else(|| Refusal::new(ErrorKind::Invalid, "the home directory is not known"))
        };
        let path = if path == "~" {
            home()?
        } else if let Some(rest) = path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
            home()?.join(rest)
        } else {
            PathBuf::from(path)
        };
        if path.is_absolute() {
            return Ok(path);
        }
        let base = match caller {
            Some(caller) => caller.effective_cwd().to_owned(),
            None => home()?,
        };
        Ok(base.join(path))
    }

    fn info(
        &self,
        session: &Session,
        shown: &[SessionKey],
        caller: Option<&Session>,
    ) -> SessionInfo {
        let status = match &session.state {
            SessionState::Dormant => "dormant",
            SessionState::Starting => "starting",
            SessionState::Running => "running",
            SessionState::Exited { .. } => "exited",
            // A status this version does not know.
            #[allow(unreachable_patterns)]
            _ => "running",
        };
        let agent = session.agent.as_ref().and_then(|agent| {
            serde_json::to_value(agent.status)
                .ok()
                .and_then(|status| status.as_str().map(str::to_owned))
        });
        // The title of a background session defaults to its command line,
        // which can hold a secret: only a name, or a title its program
        // set, is told.
        let title = match session.kind {
            SessionKind::Background => session
                .name
                .clone()
                .or_else(|| session.auto_title.clone())
                .unwrap_or_else(|| "background command".to_owned()),
            SessionKind::Claude | SessionKind::Shell => session.title.clone(),
        };
        SessionInfo {
            id: session.id.to_string(),
            title,
            kind: match session.kind {
                SessionKind::Claude => termx_protocol::control::SessionKind::Claude,
                SessionKind::Shell => termx_protocol::control::SessionKind::Shell,
                SessionKind::Background => termx_protocol::control::SessionKind::Background,
            },
            status: status.to_owned(),
            agent,
            folder: self.shown(session.effective_cwd()),
            project: session.project.name.clone(),
            shown: shown.contains(&session.id),
            caller: caller.is_some_and(|caller| caller.id == session.id),
        }
    }

    /// `path` with the home directory as `~`.
    fn shown(&self, path: &Path) -> String {
        if let Some(home) = &self.home
            && let Ok(rest) = path.strip_prefix(home)
        {
            if rest.as_os_str().is_empty() {
                return "~".to_owned();
            }
            let separator = if cfg!(windows) { "\\" } else { "/" };
            return format!("~{separator}{}", rest.display());
        }
        path.display().to_string()
    }
}

impl Handler for Controller {
    fn handle(&self, op: Op) -> Response {
        self.answer(op, None)
    }

    fn handle_request(&self, request: Incoming) -> Response {
        self.answer(request.op, request.caller.as_deref())
    }
}

/// Why [`Controller::configure_with_claude`] failed.
#[derive(Debug, thiserror::Error)]
pub enum ConfigureError {
    /// termx is quitting.
    #[error("termx is quitting")]
    Quitting,
    /// The folder of the configuration could not be created.
    #[error("{0}")]
    Folder(String),
    /// The session could not be opened or shown.
    #[error(transparent)]
    Workspace(#[from] WorkspaceError),
}

/// A request refused, before it becomes a response.
#[derive(Debug)]
struct Refusal {
    kind: ErrorKind,
    message: String,
    details: Option<Value>,
}

impl Refusal {
    fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            details: None,
        }
    }

    fn into_response(self) -> Response {
        match self.details {
            Some(details) => Response::error_with(self.kind, self.message, &details),
            None => Response::error(self.kind, self.message).in_version(2),
        }
    }
}

impl From<ConfigError> for Refusal {
    fn from(error: ConfigError) -> Self {
        match error {
            ConfigError::Invalid(problems) => {
                let summary = problems
                    .iter()
                    .map(|problem| problem.message.as_str())
                    .collect::<Vec<_>>()
                    .join("; ");
                Self {
                    kind: ErrorKind::Invalid,
                    message: format!("nothing was changed: {summary}"),
                    details: serde_json::to_value(&problems).ok(),
                }
            }
            ConfigError::NotFound(message) => Self::new(ErrorKind::NotFound, message),
            ConfigError::Io(message) => Self::new(ErrorKind::Internal, message),
            ConfigError::Unavailable(message) => Self::new(ErrorKind::Unavailable, message),
            ConfigError::RequiresUser { keys, message } => Self {
                kind: ErrorKind::RequiresUser,
                message,
                details: serde_json::to_value(termx_protocol::control::RequiresUserKeys { keys })
                    .ok(),
            },
        }
    }
}

impl From<WorkspaceError> for Refusal {
    fn from(error: WorkspaceError) -> Self {
        let kind = match error {
            WorkspaceError::FolderNotFound(_) => ErrorKind::NotFound,
            WorkspaceError::InvalidFolder | WorkspaceError::InvalidCommand => ErrorKind::Invalid,
            WorkspaceError::UnknownSession(_) => ErrorKind::UnknownSession,
            _ => ErrorKind::Internal,
        };
        Self::new(kind, crate::diagnostics::redact::text(&error.to_string()))
    }
}

/// What a program that asked for a session running a command is told.
fn starting_a_program_needs_the_user() -> Refusal {
    Refusal {
        kind: ErrorKind::RequiresUser,
        message: "nothing was started: starting a program needs you. Open it from termx (New session, Background command); termx does not run a command a program or Claude asks for".to_owned(),
        details: serde_json::to_value(termx_protocol::control::RequiresUserKeys {
            keys: vec!["command".to_owned()],
        })
        .ok(),
    }
}

/// `text` trimmed, if it is at most `max` characters without control
/// characters (new lines allowed when `lines`).
fn notification_text(text: &str, max: usize, lines: bool) -> Option<String> {
    let text = text.trim();
    let allowed = |c: char| !c.is_control() || (lines && c == '\n');
    (text.chars().count() <= max && text.chars().all(allowed)).then(|| text.to_owned())
}

/// Whether two paths name the same folder.
fn same_dir(a: &Path, b: &Path) -> bool {
    a == b
        || matches!(
            (std::fs::canonicalize(a), std::fs::canonicalize(b)),
            (Ok(a), Ok(b)) if a == b
        )
}

#[cfg(test)]
mod tests;

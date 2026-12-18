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
//! What is answered never includes what was typed in a terminal, the
//! command line of a session or the content of a file. Only `sessionRead`
//! and `sessionWait` answer what a terminal printed, and not to anyone
//! ([`supervise`]): a program termx finds running in a session, about the
//! sessions of that session's project (every session only when the user
//! set `mcp.read_scope = "all"`).
//!
//! The `caller` of a request is only as good as the ticket: any program
//! with the ticket can name any session. For most operations it only
//! chooses defaults (the folder of a new session, where `open` looks,
//! which session a notification names), and never allows anything: see
//! "What `caller` is worth" in `docs/protocol.md`. The operations on
//! sessions of [`supervise`] do not take its word: they find the session
//! from the process that connected, and refuse a caller that names
//! another one.
//!
//! `sessionSend` types into another session only when the user turned it
//! on (`mcp.allow_send`, confirmed in the window) and allowed that send in
//! the window.
//!
//! # Limits
//!
//! - `notify`: [`NOTIFY_BURST`] at once, then one every
//!   [`NOTIFY_INTERVAL`], for the whole run; more are refused with
//!   `rateLimited` and the seconds to wait.
//! - `themePreview`: one preview at a time, which ends on its own after its
//!   length ([`MAX_PREVIEW_SECONDS`] at most) unless it is kept.
//! - `configSet`: at most [`MAX_PATCHES`] patches, applied all or none.
//! - `sessionRename`: [`supervise::RENAME_BURST`] at once per session, then
//!   one every [`supervise::RENAME_INTERVAL`].
//! - `sessionRead`: [`supervise::READ_BURST`] at once per session, then one
//!   every [`supervise::READ_INTERVAL`].
//! - `sessionWait`: [`supervise::MAX_WAITS`] at once, at most
//!   [`supervise::MAX_WAITS_PER_CALLER`] per session, each at most
//!   `MAX_WAIT_SECONDS`, and none past the client going away.
//! - `sessionSend`: [`supervise::SEND_BURST`] at once per session, then one
//!   every [`supervise::SEND_INTERVAL`]; [`supervise::MAX_PENDING_SENDS`]
//!   waiting for the user at once.
//!
//! The configuration itself is behind [`ConfigService`], which the
//! configuration system implements; what the window does (notifications,
//! the preview pane) is behind [`Ui`], which the application implements.

mod events;
mod inspect;
pub mod rate;
pub mod skill;
pub mod supervise;
pub mod target;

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
pub use self::skill::{SkillAnswer, SkillRequest};
pub use self::supervise::{Confirmation, McpApproval, McpApproved, SendRequest, TerminalOutput};
use crate::diagnostics::tracing::{debug, info};
use crate::pty::lock;
use crate::socket::{EventSink, Handler, Hangup, Incoming};
use crate::workspace::order::{SortMode, sidebar_order};
use crate::workspace::{
    NewSession, Session, SessionKey, SessionKind, SessionState, Workspace, WorkspaceError,
};
pub use termx_protocol::service::{Applied, ConfigError, ConfigService};

/// How many notifications may be asked for at once, all sessions together.
pub const NOTIFY_BURST: u32 = 3;

/// How often a notification may be asked for after the burst, all
/// sessions together.
pub const NOTIFY_INTERVAL: Duration = Duration::from_secs(10);

/// How many notifications one session may ask for at once.
pub const NOTIFY_SESSION_BURST: u32 = 2;

/// How often one session may ask for a notification after its burst.
pub const NOTIFY_SESSION_INTERVAL: Duration = Duration::from_secs(60);

/// The most sessions whose notifications are counted; past it the counts
/// start again (the global limit still holds).
const MAX_COUNTED_SESSIONS: usize = 512;

/// The longest session name in the title of a notification.
const MAX_SESSION_NAME_CHARS: usize = 40;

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

    /// What the terminal `terminal` (`Session::terminal_id`) printed, as
    /// far as it is kept, and its size. `None` when it is gone, or this
    /// window keeps nothing.
    fn terminal_output(&self, terminal: u64) -> Option<TerminalOutput> {
        let _ = terminal;
        None
    }

    /// What the terminal `terminal` printed after the position `total` (a
    /// [`TerminalOutput::total`]), as far as it is kept, and the position
    /// now. `None` when it is gone.
    fn terminal_output_since(&self, terminal: u64, total: u64) -> Option<(Vec<u8>, u64)> {
        let _ = (terminal, total);
        None
    }

    /// The process the terminal `terminal` started, while it runs.
    fn terminal_process(&self, terminal: u64) -> Option<u32> {
        let _ = terminal;
        None
    }

    /// Types `bytes` into the terminal `terminal`, as the keyboard would.
    /// Only ever called for a send the user allowed.
    ///
    /// # Errors
    ///
    /// When the terminal is gone, or cannot be written.
    fn type_into(&self, terminal: u64, bytes: &[u8]) -> Result<(), UiError> {
        let _ = (terminal, bytes);
        Err(UiError::Unavailable(
            "this termx cannot type into a session".to_owned(),
        ))
    }

    /// Asks the user, in the window, whether to type `request`, and waits
    /// for the answer at most `timeout`, and no longer than the client
    /// stays (`hangup`): the question is withdrawn then, and
    /// [`Confirmation::Cancelled`] answered. Must not block the window:
    /// the user may go on working, and answer when they like.
    fn confirm_send(
        &self,
        request: &SendRequest,
        timeout: std::time::Duration,
        hangup: &Hangup,
    ) -> Confirmation {
        let _ = (request, timeout, hangup);
        Confirmation::Unavailable("this termx has no window to ask the user in".to_owned())
    }

    /// What installing (or, with `remove`, removing) the termx plugin of
    /// `agent` would change, for the user to read before saying yes.
    ///
    /// # Errors
    ///
    /// When it cannot be told: this termx cannot set the plugin up, or its
    /// files cannot be read.
    fn skill_changes(
        &self,
        agent: &str,
        remove: bool,
    ) -> Result<Vec<termx_protocol::control::SkillChange>, UiError> {
        let _ = (agent, remove);
        Err(UiError::Unavailable(
            "this termx cannot set the plugin up".to_owned(),
        ))
    }

    /// What of the termx plugin of each coding agent is installed, as the
    /// window sees it. Reads files only.
    ///
    /// # Errors
    ///
    /// When this termx cannot tell.
    fn skill_status(&self) -> Result<termx_protocol::control::SkillStatus, UiError> {
        Err(UiError::Unavailable(
            "this termx cannot tell what is installed".to_owned(),
        ))
    }

    /// Asks the user, in the window, whether to do `request`, waits for the
    /// answer at most `timeout` and no longer than the client stays
    /// (`hangup`), and does it when the user says yes, the way the window
    /// does when the user sets the integration up there. Must not block
    /// the window.
    fn setup_skill(
        &self,
        request: &SkillRequest,
        timeout: std::time::Duration,
        hangup: &Hangup,
    ) -> SkillAnswer {
        let _ = (request, timeout, hangup);
        SkillAnswer::Unavailable("this termx has no window to ask the user in".to_owned())
    }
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
    /// Per calling session (`""` for none).
    session_limits: Mutex<std::collections::HashMap<String, RateLimiter>>,
    preview: Arc<Mutex<Preview>>,
    /// One second of a preview; shorter in tests.
    preview_second: Duration,
    previews: AtomicU64,
    /// The counts of titles, reads, waits and sends, per session.
    limits: Mutex<supervise::Limits>,
    /// What the user confirmed of `mcp.*`.
    approval: Arc<McpApproval>,
    /// The waits running.
    waits: std::sync::atomic::AtomicUsize,
    /// The sends waiting for the user.
    pending_sends: std::sync::atomic::AtomicUsize,
    /// The setups of a plugin waiting for the user.
    pending_skills: std::sync::atomic::AtomicUsize,
    /// The event streams running.
    event_streams: std::sync::atomic::AtomicUsize,
    /// How long the user has to answer a setup; shorter in tests.
    skill_timeout: Duration,
    /// How often a wait looks; shorter in tests.
    wait_poll: Duration,
    /// One second of a wait; shorter in tests.
    wait_second: Duration,
    /// How long the user has to allow a send; shorter in tests.
    confirm_timeout: Duration,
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
            session_limits: Mutex::new(std::collections::HashMap::new()),
            preview: Arc::new(Mutex::new(Preview::default())),
            preview_second: Duration::from_secs(1),
            previews: AtomicU64::new(0),
            limits: Mutex::new(supervise::Limits::default()),
            approval: Arc::default(),
            waits: std::sync::atomic::AtomicUsize::new(0),
            pending_sends: std::sync::atomic::AtomicUsize::new(0),
            pending_skills: std::sync::atomic::AtomicUsize::new(0),
            event_streams: std::sync::atomic::AtomicUsize::new(0),
            skill_timeout: Duration::from_secs(u64::from(
                termx_protocol::control::SKILL_CONFIRM_SECONDS,
            )),
            wait_poll: supervise::WAIT_POLL,
            wait_second: Duration::from_secs(1),
            confirm_timeout: Duration::from_secs(u64::from(
                termx_protocol::control::SEND_CONFIRM_SECONDS,
            )),
        }
    }

    /// The same, with `poll` as how often a wait looks, `second` as one
    /// second of a wait, and `confirm` as how long the user has to allow a
    /// send or a setup: for tests.
    #[must_use]
    pub fn with_supervision_timing(
        mut self,
        poll: Duration,
        second: Duration,
        confirm: Duration,
    ) -> Self {
        self.wait_poll = poll;
        self.wait_second = second;
        self.confirm_timeout = confirm;
        self.skill_timeout = confirm;
        self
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

    /// What the user confirmed of `mcp.*`: the settings record what the
    /// user sets there, and the window what the user confirms of a change
    /// made to the file elsewhere.
    #[must_use]
    pub fn mcp_approval(&self) -> &Arc<McpApproval> {
        &self.approval
    }

    /// The configuration, when this termx has one.
    #[must_use]
    pub fn config(&self) -> Option<&Arc<dyn ConfigService>> {
        self.config.as_ref()
    }

    /// Answers `op`, asked from the session `caller`, by a client whose
    /// process the system did not tell.
    #[must_use]
    pub fn answer(&self, op: Op, caller: Option<&str>) -> Response {
        self.answer_from(op, caller, None)
    }

    /// Answers `op`, asked from the session `caller` by the process `peer`
    /// ([`Incoming::peer`]).
    #[must_use]
    pub fn answer_from(&self, op: Op, caller: Option<&str>, peer: Option<u32>) -> Response {
        self.answer_until(op, caller, peer, &Hangup::new(), &EventSink::default())
    }

    /// Answers `request`, as long as its client stays.
    #[must_use]
    pub fn answer_request(&self, request: Incoming) -> Response {
        self.answer_until(
            request.op,
            request.caller.as_deref(),
            request.peer,
            &request.hangup,
            &request.stream,
        )
    }

    fn answer_until(
        &self,
        op: Op,
        caller: Option<&str>,
        peer: Option<u32>,
        hangup: &Hangup,
        stream: &EventSink,
    ) -> Response {
        let Some(workspace) = self.workspace.upgrade() else {
            return Response::error(ErrorKind::Internal, "termx is quitting");
        };
        // A caller that is not a session (closed since) is nobody.
        let caller = caller
            .and_then(|caller| SessionKey::from_raw(caller).ok())
            .and_then(|key| workspace.session(&key));
        // The operations that wait do not hold the workspace meanwhile.
        let waits = matches!(
            op,
            Op::SessionWait { .. }
                | Op::SessionSend { .. }
                | Op::EventsSubscribe { .. }
                | Op::SkillSetup { .. }
        );
        let workspace = if waits {
            drop(workspace);
            None
        } else {
            Some(workspace)
        };
        let answered = match (op, workspace) {
            (
                Op::SessionWait {
                    session,
                    state,
                    pattern,
                    timeout_seconds,
                    exit,
                },
                _,
            ) => self.wait(
                &session,
                state.as_deref(),
                pattern.as_deref(),
                timeout_seconds,
                exit,
                caller.as_ref(),
                peer,
                hangup,
            ),
            (Op::EventsSubscribe { session }, _) => {
                self.subscribe_events(session.as_deref(), caller.as_ref(), peer, hangup, stream)
            }
            (
                Op::SkillSetup {
                    agent,
                    remove,
                    dry_run,
                },
                _,
            ) => self.setup_skill(&agent, remove, dry_run, caller.as_ref(), peer, hangup),
            (
                Op::SessionSend {
                    session,
                    text,
                    keys,
                },
                _,
            ) => self.send(
                &session,
                text.as_deref(),
                &keys,
                caller.as_ref(),
                peer,
                hangup,
            ),
            (op, Some(workspace)) => self.carry_out(&workspace, op, caller.as_ref(), peer),
            (_, None) => Err(Refusal::new(ErrorKind::Internal, "termx is quitting")),
        };
        match answered {
            Ok(response) => response,
            Err(refusal) => refusal.into_response(),
        }
    }

    /// The workspace, or `termx is quitting`.
    fn workspace(&self) -> Result<Arc<Workspace>, Refusal> {
        self.workspace
            .upgrade()
            .ok_or_else(|| Refusal::new(ErrorKind::Internal, "termx is quitting"))
    }

    fn carry_out(
        &self,
        workspace: &Arc<Workspace>,
        op: Op,
        caller: Option<&Session>,
        peer: Option<u32>,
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
                let mode = SortMode::from_setting(
                    self.setting("sidebar.sort")
                        .as_ref()
                        .and_then(Value::as_str),
                );
                let sessions = sidebar_order(&snapshot.sessions, &snapshot.projects, mode)
                    .into_iter()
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
            Op::Notify { title, body } => self.notify(&title, body.as_deref(), caller),
            Op::SessionRename { title } => self.rename(workspace, title.as_deref(), caller, peer),
            Op::SessionRead { session, lines } => {
                self.read(workspace, &session, lines, caller, peer)
            }
            Op::SessionWait {
                session,
                state,
                pattern,
                timeout_seconds,
                exit,
            } => self.wait(
                &session,
                state.as_deref(),
                pattern.as_deref(),
                timeout_seconds,
                exit,
                caller,
                peer,
                &Hangup::new(),
            ),
            Op::Whoami => self.whoami(workspace, peer),
            Op::SkillStatus => self
                .ui
                .skill_status()
                .map(|status| Response::with_result(&status))
                .map_err(|error| match error {
                    UiError::NotFound(message) => Refusal::new(ErrorKind::NotFound, message),
                    UiError::Unavailable(message) => Refusal::new(ErrorKind::Unavailable, message),
                    UiError::Failed(message) => Refusal::new(ErrorKind::Internal, message),
                }),
            Op::SessionInspect { session } => self.inspect(workspace, &session, caller, peer),
            Op::EventsSubscribe { session } => self.subscribe_events(
                session.as_deref(),
                caller,
                peer,
                &Hangup::new(),
                &EventSink::default(),
            ),
            Op::SkillSetup {
                agent,
                remove,
                dry_run,
            } => self.setup_skill(&agent, remove, dry_run, caller, peer, &Hangup::new()),
            Op::SessionSend {
                session,
                text,
                keys,
            } => self.send(
                &session,
                text.as_deref(),
                &keys,
                caller,
                peer,
                &Hangup::new(),
            ),
        }
    }

    /// Shows a notification a program asked for: see `notify` in
    /// `docs/protocol.md`.
    fn notify(
        &self,
        title: &str,
        body: Option<&str>,
        caller: Option<&Session>,
    ) -> Result<Response, Refusal> {
        let too_long = |text: &str, max: usize| clean_text(text, true).chars().count() > max;
        if too_long(title, MAX_TITLE_CHARS) || title.contains('\n') {
            return Err(Refusal::new(
                ErrorKind::Invalid,
                format!("a title is 1 to {MAX_TITLE_CHARS} characters on one line"),
            ));
        }
        if too_long(body.unwrap_or(""), MAX_BODY_CHARS) {
            return Err(Refusal::new(
                ErrorKind::Invalid,
                format!("a body is at most {MAX_BODY_CHARS} characters"),
            ));
        }
        let title = clean_text(title, false);
        if title.is_empty() {
            return Err(Refusal::new(
                ErrorKind::Invalid,
                "a title needs at least one visible character",
            ));
        }
        let body = clean_text(body.unwrap_or(""), true);
        // The user turned them off: a program does not turn them back on.
        if let Some(config) = &self.config
            && let Ok((Value::Bool(false), _)) = config.get(Some("alerts.waiting_notify"))
        {
            return Err(Refusal::new(
                ErrorKind::Unavailable,
                "the user turned notifications off in termx (alerts.waiting_notify): none was shown",
            ));
        }
        let now = Instant::now();
        let session_wait = {
            let mut limits = lock(&self.session_limits);
            if limits.len() >= MAX_COUNTED_SESSIONS {
                limits.clear();
            }
            limits
                .entry(
                    caller
                        .map(|caller| caller.id.to_string())
                        .unwrap_or_default(),
                )
                .or_insert_with(|| RateLimiter::new(NOTIFY_SESSION_BURST, NOTIFY_SESSION_INTERVAL))
                .take(now)
        };
        if let Err(wait) = session_wait.and_then(|()| lock(&self.notify_limit).take(now)) {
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
        // Always said to come from termx and from which session, so that a
        // program cannot pass for the system or another application.
        let from: String = match caller {
            Some(caller) => {
                let name = clean_text(&self.info(caller, &[], None).title, false);
                let mut name: String = name.chars().take(MAX_SESSION_NAME_CHARS).collect();
                if name.is_empty() {
                    name = "a session".to_owned();
                }
                name
            }
            None => "a program".to_owned(),
        };
        self.ui.notify(
            &format!("termx · {from}: {title}"),
            &body,
            caller.map(|caller| &caller.id),
        );
        Ok(Response::with_result(&serde_json::json!({})))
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
        let mut session = workspace.create_session(NewSession {
            kind,
            cwd,
            command,
            // A name is the user's, typed in the window: it outranks every
            // title and names the session as a target. What a program asks
            // for is a task title, which any program could give any of its
            // sessions, so that it can never pass for another session.
            name: None,
            show: true,
            // Flags are only given from the window: one that skips the
            // permission prompts must come from the user.
            claude_args: Vec::new(),
        })?;
        if let Some(title) = name.as_deref().filter(|title| !title.trim().is_empty())
            && self.setting("claude.auto_title") != Some(Value::Bool(false))
        {
            session = workspace.set_task_title(&session.id, Some(title))?.0;
        }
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
                .or_else(|| session.task_title.clone())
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
            // A background command shows no agent, here as in the window.
            agent_id: (session.kind != SessionKind::Background)
                .then_some(session.agent_id)
                .flatten()
                .map(|id| id.as_str().to_owned()),
            folder: self.shown(session.effective_cwd()),
            project: session.project.name.clone(),
            shown: shown.contains(&session.id),
            caller: caller.is_some_and(|caller| caller.id == session.id),
            user_named: session.name.is_some(),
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
        self.answer_request(request)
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

/// Whether `c` shows as a blank: white space of any width, and the
/// characters that look like it without being white space to Unicode (the
/// Braille blank). A name made of them would show nothing at all.
fn is_blank(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{2800}' | '\u{3000}')
}

/// Whether `c` is invisible, or changes the direction or the shape of the
/// text around it: format characters (Cf), bidirectional controls, zero
/// widths, tags. A notification could otherwise show something else than
/// it says.
fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{00AD}' | '\u{034F}' | '\u{061C}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}'
        | '\u{180B}'..='\u{180F}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{206F}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' | '\u{FFA0}'
        | '\u{FFF9}'..='\u{FFFB}' | '\u{1BCA0}'..='\u{1BCA3}' | '\u{1D173}'..='\u{1D17A}'
        | '\u{E0000}'..='\u{E0FFF}')
}

/// `text` as a notification shows it: without control characters (new
/// lines kept when `lines`), invisible or bidirectional characters, and
/// with nothing a notification server could make a link or markup of
/// (`://` is written `[:]//`, `<`, `>` and `&` as look-alikes). Every run
/// of blanks (spaces of any width, tabs, controls) is one space, so that
/// blanks cannot push the rest out of sight. Trimmed.
fn clean_text(text: &str, lines: bool) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut blank = false;
    for c in text.chars().filter(|c| !is_invisible(*c)) {
        let c = match c {
            '\n' if lines => '\n',
            '<' => '\u{2039}',
            '>' => '\u{203A}',
            '&' => '\u{FF06}',
            c if is_blank(c) || c.is_control() => ' ',
            c => c,
        };
        if c == ' ' {
            if !blank {
                kept.push(' ');
            }
            blank = true;
        } else {
            blank = false;
            kept.push(c);
        }
    }
    kept.replace("://", "[:]//").trim().to_owned()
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

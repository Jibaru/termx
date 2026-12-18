//! Wires the Claude Code integration of `termx-core` into the application:
//! the local socket the hooks, the `termx` command and its MCP server talk
//! to, and the plugin installer.
//!
//! [`ClaudeState`] starts the socket ([`termx_core::socket`]) when the
//! application starts, answers it with a [`Controller`] (the reports of the
//! hooks go to the workspace, the other operations to the configuration
//! and the window), and gives the workspace the address and the ticket of
//! the socket, which every session started from then on receives in its
//! environment. Without a socket (it could not be created), termx works as
//! before, without agent states and without the `termx` command.
//!
//! It also owns the [`Integration`] behind the commands of the
//! integration ([`crate::commands::claude`]). Once the application runs,
//! [`ClaudeState::watch`] upgrades a plugin left by another version of
//! termx (when the user accepted it) and looks again every
//! [`CHECK_INTERVAL`] for changes made elsewhere.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak, mpsc};
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, Runtime};
use termx_core::claude::{Integration, IntegrationStatus, Paths, PluginStatus};
use termx_core::control::configure::TermxConfig;
use termx_core::control::{
    Confirmation, Controller, McpApproved, OpenedPreview, SendRequest, SkillAnswer, SkillRequest,
    TerminalOutput, Ui, UiError,
};
use termx_core::diagnostics::tracing::{info, warn};
use termx_core::preview::Previews;
use termx_core::session::SessionId;
use termx_core::socket::Hangup;
use termx_core::socket::{Server, ServerConfig};
use termx_core::workspace::{AgentChannel, SessionKey, Workspace};
use termx_protocol::control::SkillChange;

/// Application state for the Claude Code integration, managed by Tauri.
pub struct ClaudeState {
    integration: Integration,
    controller: Arc<Controller>,
    ui: Arc<WindowUi>,
    server: Mutex<Option<Server>>,
    /// The status the window was last given, to tell it when it changes.
    last: Mutex<Option<IntegrationStatus>>,
    /// Told whether the hooks of the plugin run, which decides whether a
    /// silent resume counts as a failed one.
    workspace: Weak<Workspace>,
}

/// Whether the hooks of the termx plugin run in Claude Code with
/// `status`: installed (or older, which still reports) and not blocked.
fn hooks_run(status: &IntegrationStatus) -> bool {
    matches!(
        status.plugin,
        PluginStatus::Installed | PluginStatus::Outdated
    )
}

/// The event the window receives, without a payload, whenever the plugin is installed, upgraded or removed, the answer of the
/// user changes, or a check finds that something else changed them (the
/// settings edited by hand).
pub const CHANGED_EVENT: &str = "claude-integration-changed";

impl ClaudeState {
    /// Starts the socket for `workspace`, and prepares the installer with
    /// the plugin in `state_dir`. The socket changes `config` (as a tool)
    /// and opens files through `previews`. Never fails: a socket that
    /// cannot be created is logged, and the sessions then get no agent
    /// state.
    #[must_use]
    pub fn start(
        workspace: &Arc<Workspace>,
        state_dir: Option<&Path>,
        config: Option<termx_core::config::ConfigService>,
        previews: Arc<Previews>,
    ) -> Self {
        let fallback = std::env::temp_dir().join("termx");
        let mut paths = Paths::of_user(state_dir.unwrap_or(&fallback));
        if state_dir.is_none() {
            paths.consent_file = None;
        }
        let integration = Integration::new(paths);

        let ui = Arc::new(WindowUi::new(workspace, Some(previews)));
        ui.set_integration(integration.clone());
        let config = config.map(|service| {
            Arc::new(TermxConfig::new(service)) as Arc<dyn termx_core::control::ConfigService>
        });
        let controller = Arc::new(Controller::new(
            workspace,
            config,
            Arc::clone(&ui) as Arc<dyn Ui>,
        ));
        let server = match Server::start(
            Arc::clone(&controller) as Arc<dyn termx_core::socket::Handler>,
            ServerConfig::default(),
        ) {
            Ok(server) => {
                workspace.set_agent_channel(Some(AgentChannel {
                    socket: server.address().to_owned(),
                    ticket: server.ticket().to_owned(),
                }));
                Some(server)
            }
            Err(error) => {
                warn!(error = %error, "the socket for claude code could not be created; sessions get no agent state");
                None
            }
        };

        let status = integration.status();
        workspace.set_hooks_installed(hooks_run(&status));
        Self {
            last: Mutex::new(Some(status)),
            integration,
            controller,
            ui,
            server: Mutex::new(server),
            workspace: Arc::downgrade(workspace),
        }
    }

    /// The integration at `integration`, for `workspace`, without a
    /// socket: for tests.
    #[must_use]
    pub fn with_integration(integration: Integration, workspace: &Arc<Workspace>) -> Self {
        let ui = Arc::new(WindowUi::new(workspace, None));
        ui.set_integration(integration.clone());
        // The home directory of the test, never the real one.
        let home = integration.paths().home.clone();
        let status = integration.status();
        workspace.set_hooks_installed(hooks_run(&status));
        Self {
            workspace: Arc::downgrade(workspace),
            last: Mutex::new(Some(status)),
            controller: Arc::new(
                Controller::new(workspace, None, Arc::clone(&ui) as Arc<dyn Ui>).with_home(home),
            ),
            integration,
            ui,
            server: Mutex::new(None),
        }
    }

    /// Gives the answer of the user to the send `id`
    /// ([`SEND_REQUESTED_EVENT`]). Returns whether it was still waiting.
    pub fn answer_send(&self, id: u64, allow: bool) -> bool {
        self.ui.answer_send(id, allow)
    }

    /// Gives the answer of the user to the setup `id`
    /// ([`SKILL_REQUESTED_EVENT`]). Returns whether it was still waiting.
    pub fn answer_skill(&self, id: u64, allow: bool) -> bool {
        self.ui.answer_skill(id, allow)
    }

    /// What the user confirmed of `mcp.*`.
    #[must_use]
    pub fn mcp_approved(&self) -> McpApproved {
        self.controller.mcp_approval().get()
    }

    /// Records that the user set `key` to `value` (`None`: the default) in
    /// the settings of the window.
    pub fn mcp_user_set(&self, key: &str, value: Option<&serde_json::Value>) {
        self.controller.mcp_approval().user_set(key, value);
    }

    /// The user confirmed `shown`, the values of `mcp.*` the window showed
    /// them. Recorded only when `config.toml` still has them: a change made
    /// since is asked about again. Returns whether it was recorded.
    pub fn confirm_mcp(&self, shown: McpApproved) -> bool {
        let read = |key: &str| {
            self.controller
                .config()
                .and_then(|config| config.get(Some(key)).ok())
                .map(|(value, _)| value)
        };
        let approved = McpApproved {
            allow_send: read("mcp.allow_send") == Some(serde_json::Value::Bool(true)),
            read_all: read("mcp.read_scope")
                .as_ref()
                .and_then(serde_json::Value::as_str)
                == Some("all"),
        };
        if approved != shown {
            return false;
        }
        self.controller.mcp_approval().set(approved);
        true
    }

    /// What answers the socket, and opens the session that configures
    /// termx.
    #[must_use]
    pub fn controller(&self) -> &Controller {
        &self.controller
    }

    /// The installer.
    #[must_use]
    pub fn integration(&self) -> &Integration {
        &self.integration
    }

    /// The status now. When it differs from the one last read (or the one
    /// at start), the window is told with [`CHANGED_EVENT`].
    pub fn check<R: Runtime>(&self, app: &AppHandle<R>) -> IntegrationStatus {
        let status = self.integration.status();
        if let Some(workspace) = self.workspace.upgrade() {
            workspace.set_hooks_installed(hooks_run(&status));
        }
        let previous = self
            .last
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .replace(status.clone());
        if previous.is_some_and(|previous| previous != status)
            && let Err(error) = app.emit(CHANGED_EVENT, ())
        {
            warn!(error = %error, "the window could not be told that the claude code integration changed");
        }
        status
    }

    /// Closes the socket. Called when the application exits.
    pub fn shutdown(&self) {
        let server = self
            .server
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        drop(server);
    }

    /// Watches the integration, on a thread of its own, once the
    /// application runs: brings an installed plugin up to date when the
    /// user accepted it, then checks every [`CHECK_INTERVAL`] whether
    /// something else changed it (the settings edited by hand, Claude Code
    /// installed), telling the window with [`CHANGED_EVENT`].
    pub fn watch<R: Runtime>(app: &AppHandle<R>) {
        if let Some(state) = app.try_state::<Self>() {
            state.ui.attach(app);
        }
        let app = app.clone();
        let spawned = std::thread::Builder::new()
            .name("termx-claude-watch".to_owned())
            .spawn(move || {
                let Some(state) = app.try_state::<Self>() else {
                    return;
                };
                if state.integration.consent() == termx_core::claude::Consent::Accepted {
                    match state.integration.upgrade() {
                        Ok(true) => info!("claude code plugin upgraded"),
                        Ok(false) => {}
                        Err(error) => {
                            warn!(kind = ?error.kind, "the claude code plugin could not be upgraded");
                        }
                    }
                }
                loop {
                    state.check(&app);
                    std::thread::sleep(CHECK_INTERVAL);
                }
            });
        if let Err(error) = spawned {
            warn!(error = %error, "could not start the thread that watches the claude code integration");
        }
    }
}

/// How often [`ClaudeState::watch`] looks at the integration again.
pub const CHECK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(30);

/// The event the window receives when a program in a session asks to show
/// a file (`termx open`, the MCP tool `open_preview`), with
/// [`PreviewOpenRequested`]: the token the preview backend issued for that
/// session, as for a link the session printed.
pub const PREVIEW_OPEN_EVENT: &str = "preview-open-requested";

/// The payload of [`PREVIEW_OPEN_EVENT`].
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewOpenRequested {
    /// The session that asked: the preview goes next to it.
    pub session_id: String,
    /// What the window reads the file with (`preview_read`).
    pub token: String,
    /// The absolute path, links resolved, as `preview_resolve_paths` gives
    /// it.
    pub path: String,
    /// The path as it is shown.
    pub display_path: String,
    /// A file or a folder.
    pub kind: termx_core::preview::FoundKind,
    /// The line, from 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// The column, from 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    /// Outside the folders of the session or a secret: the window shows
    /// it only once the user confirms, as for a click on such a link.
    pub outside: bool,
}

/// The event the window receives when a program asks to type into a
/// session (`send_to_session`), with [`SendRequested`]: the window asks the
/// user, without blocking anything, and answers with the command
/// `session_send_answer`.
pub const SEND_REQUESTED_EVENT: &str = "session-send-requested";

/// The event the window receives when a send it was asked about no longer
/// waits for an answer (the time ran out), with [`SendEnded`]: the window
/// stops asking.
pub const SEND_ENDED_EVENT: &str = "session-send-ended";

/// The payload of [`SEND_REQUESTED_EVENT`]: what the user is shown.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendRequested {
    /// What the answer names.
    pub id: u64,
    /// The session typed into.
    pub session_id: String,
    /// Its title.
    pub session_title: String,
    /// The name of its project.
    pub session_project: String,
    /// What it runs: `claude`, `shell` or `background`.
    pub session_kind: String,
    /// The session the program that asks runs in, as termx found it from
    /// its process; `None` for a program termx could not place, which the
    /// window shows as unverified.
    pub caller_id: Option<String>,
    /// Its title.
    pub caller_title: Option<String>,
    /// The text, exactly as it would be typed: shown as text, never as
    /// markup.
    pub text: String,
    /// The keys pressed after it, by name.
    pub keys: Vec<String>,
    /// How long the user has to answer, in milliseconds; no answer is a
    /// no.
    pub timeout_ms: u64,
}

/// The payload of [`SEND_ENDED_EVENT`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SendEnded {
    /// The send that no longer waits.
    pub id: u64,
}

/// What the window is sent about sends.
#[derive(Debug, Clone)]
pub enum SendEvent {
    /// [`SEND_REQUESTED_EVENT`].
    Requested(SendRequested),
    /// [`SEND_ENDED_EVENT`].
    Ended(SendEnded),
}

/// The event the window receives when a program asks to install or remove
/// the termx plugin of a coding agent (`termx skill setup`, `termx skill
/// remove`), with [`SkillRequested`]: the window asks the user, without
/// blocking anything, and answers with the command `skill_setup_answer`.
pub const SKILL_REQUESTED_EVENT: &str = "skill-setup-requested";

/// The event the window receives when a setup it was asked about no longer
/// waits for an answer, with [`SkillEnded`]: the window stops asking.
pub const SKILL_ENDED_EVENT: &str = "skill-setup-ended";

/// The payload of [`SKILL_REQUESTED_EVENT`]: what the user is shown.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillRequested {
    /// What the answer names.
    pub id: u64,
    /// The agent: `claude`.
    pub agent: String,
    /// `setup` or `remove`.
    pub action: String,
    /// The session the program that asks runs in, as termx found it from
    /// its process; `None` for a program termx could not place.
    pub caller_id: Option<String>,
    /// Its title: the one the sidebar shows, which a program may have set.
    pub caller_title: Option<String>,
    /// What it runs: `claude`, `shell` or `background`.
    pub caller_kind: Option<String>,
    /// Every change, as the setup dialog lists them.
    pub changes: Vec<termx_core::claude::Change>,
    /// How long the user has to answer, in milliseconds; no answer is a
    /// no.
    pub timeout_ms: u64,
}

/// The payload of [`SKILL_ENDED_EVENT`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SkillEnded {
    /// The setup that no longer waits.
    pub id: u64,
}

/// What the window is sent about setups.
#[derive(Debug, Clone)]
pub enum SkillEvent {
    /// [`SKILL_REQUESTED_EVENT`].
    Requested(SkillRequested),
    /// [`SKILL_ENDED_EVENT`].
    Ended(SkillEnded),
}

/// Sends [`SKILL_REQUESTED_EVENT`] or [`SKILL_ENDED_EVENT`] to the window;
/// whether it could.
type EmitSkill = Box<dyn Fn(&SkillEvent) -> bool + Send + Sync>;

/// What the user answered to a question of the window.
enum Answer {
    Allowed,
    Denied,
    TimedOut,
    Cancelled,
}

/// Waits for the answer to the question `id`, whose answer comes on
/// `answers`, at most `timeout` and no longer than the client stays; the
/// question is withdrawn from `pending` after. Returns the answer, and
/// whether the question still waited when it ended without one (the
/// window must then be told to stop asking).
fn await_answer(
    pending: &Mutex<HashMap<u64, mpsc::Sender<bool>>>,
    id: u64,
    answers: &mpsc::Receiver<bool>,
    timeout: Duration,
    hangup: &Hangup,
) -> (Answer, bool) {
    // In slices, to withdraw the question as soon as the program that
    // asked goes away.
    let deadline = std::time::Instant::now() + timeout;
    let mut answer = None;
    let mut cancelled = false;
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            break;
        }
        match answers.recv_timeout(left.min(Duration::from_millis(100))) {
            Ok(allow) => {
                answer = Some(allow);
                break;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if hangup.is_set() {
            cancelled = true;
            break;
        }
    }
    // From here an answer finds nothing to answer; one given just before
    // is in the channel.
    let waited = pending
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&id)
        .is_some();
    let answer = answer.or_else(|| answers.try_recv().ok());
    let withdraw = answer.is_none() && waited;
    let answer = match answer {
        // The program is gone: whatever the user said, nothing is done.
        _ if cancelled || hangup.is_set() => Answer::Cancelled,
        Some(true) => Answer::Allowed,
        Some(false) => Answer::Denied,
        None => Answer::TimedOut,
    };
    (answer, withdraw)
}

/// The terminals of the window, as the operations of the socket reach them.
pub trait Terminals: Send + Sync {
    /// `TerminalState::output`.
    fn output(&self, terminal: u64) -> Option<TerminalOutput>;
    /// `TerminalState::output_since`.
    fn output_since(&self, terminal: u64, total: u64) -> Option<(Vec<u8>, u64)>;
    /// `TerminalState::process_id`.
    fn process_id(&self, terminal: u64) -> Option<u32>;
    /// `TerminalState::type_into`.
    ///
    /// # Errors
    ///
    /// When the terminal is gone or cannot be written.
    fn type_into(&self, terminal: u64, bytes: &[u8]) -> Result<(), String>;
}

/// The terminals of the application, through its [`crate::terminal::TerminalState`].
struct AppTerminals<R: Runtime>(AppHandle<R>);

impl<R: Runtime> AppTerminals<R> {
    fn state(&self) -> Option<tauri::State<'_, crate::terminal::TerminalState>> {
        self.0.try_state::<crate::terminal::TerminalState>()
    }
}

impl<R: Runtime> Terminals for AppTerminals<R> {
    fn output(&self, terminal: u64) -> Option<TerminalOutput> {
        self.state()?.output(SessionId::from_raw(terminal))
    }

    fn output_since(&self, terminal: u64, total: u64) -> Option<(Vec<u8>, u64)> {
        self.state()?
            .output_since(SessionId::from_raw(terminal), total)
    }

    fn process_id(&self, terminal: u64) -> Option<u32> {
        self.state()?.process_id(SessionId::from_raw(terminal))
    }

    fn type_into(&self, terminal: u64, bytes: &[u8]) -> Result<(), String> {
        self.state()
            .ok_or_else(|| "termx is quitting".to_owned())?
            .type_into(SessionId::from_raw(terminal), bytes)
    }
}

/// What the operations of the socket do in the window: notifications, the
/// preview pane, the terminals, and asking the user about a send. Until the
/// window runs, nothing.
pub struct WindowUi {
    notify: OnceLock<Notifier>,
    emit: OnceLock<Emit>,
    emit_send: OnceLock<EmitSend>,
    terminals: OnceLock<Box<dyn Terminals>>,
    /// The sends waiting for the user, by id.
    pending: Mutex<HashMap<u64, mpsc::Sender<bool>>>,
    next_send: AtomicU64,
    emit_skill: OnceLock<EmitSkill>,
    /// The setups waiting for the user, by id.
    skills: Mutex<HashMap<u64, mpsc::Sender<bool>>>,
    /// The installer of the plugin, as the commands of the window use it.
    integration: OnceLock<Integration>,
    /// Runs once a setup changed the plugin: the window is told.
    after_skill: OnceLock<Box<dyn Fn() + Send + Sync>>,
    workspace: Weak<Workspace>,
    previews: Option<Arc<Previews>>,
}

/// Shows a notification about a session.
type Notifier = Box<dyn Fn(&str, &str, Option<&SessionKey>) + Send + Sync>;

/// Sends [`PREVIEW_OPEN_EVENT`] to the window; whether it could.
type Emit = Box<dyn Fn(&PreviewOpenRequested) -> bool + Send + Sync>;

/// Sends [`SEND_REQUESTED_EVENT`] or [`SEND_ENDED_EVENT`] to the window;
/// whether it could.
type EmitSend = Box<dyn Fn(&SendEvent) -> bool + Send + Sync>;

impl WindowUi {
    /// For the sessions of `workspace`, opening files through `previews`.
    #[must_use]
    pub fn new(workspace: &Arc<Workspace>, previews: Option<Arc<Previews>>) -> Self {
        Self {
            notify: OnceLock::new(),
            emit: OnceLock::new(),
            emit_send: OnceLock::new(),
            terminals: OnceLock::new(),
            pending: Mutex::new(HashMap::new()),
            next_send: AtomicU64::new(1),
            emit_skill: OnceLock::new(),
            skills: Mutex::new(HashMap::new()),
            integration: OnceLock::new(),
            after_skill: OnceLock::new(),
            workspace: Arc::downgrade(workspace),
            previews,
        }
    }

    /// Sends what the window would get to `emit` instead: for tests.
    #[cfg(test)]
    pub(crate) fn emit_to(&self, emit: Emit) {
        let _ = self.emit.set(emit);
    }

    /// Sends what the window would get about sends to `emit`, and reaches
    /// `terminals`, instead of those of the application: for tests.
    #[cfg(test)]
    pub(crate) fn send_to(&self, emit: EmitSend, terminals: Box<dyn Terminals>) {
        let _ = self.emit_send.set(emit);
        let _ = self.terminals.set(terminals);
    }

    /// Sets the plugin up through `integration`, as the commands of the
    /// window do.
    pub fn set_integration(&self, integration: Integration) {
        let _ = self.integration.set(integration);
    }

    /// Sends what the window would get about setups to `emit`, and runs
    /// `after` once one changed the plugin: for tests.
    #[cfg(test)]
    pub(crate) fn skill_to(&self, emit: EmitSkill, after: Box<dyn Fn() + Send + Sync>) {
        let _ = self.emit_skill.set(emit);
        let _ = self.after_skill.set(after);
    }

    /// Gives the answer of the user to the setup `id`. Returns whether it
    /// was still waiting.
    pub fn answer_skill(&self, id: u64, allow: bool) -> bool {
        let mut pending = self.skills.lock().unwrap_or_else(PoisonError::into_inner);
        pending
            .remove(&id)
            .is_some_and(|sender| sender.send(allow).is_ok())
    }

    /// Gives the answer of the user to the send `id`. Returns whether it
    /// was still waiting.
    pub fn answer_send(&self, id: u64, allow: bool) -> bool {
        // Sent under the lock: a send that just ran out of time either has
        // the answer, or finds nothing to answer.
        let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        pending
            .remove(&id)
            .is_some_and(|sender| sender.send(allow).is_ok())
    }

    /// Lets the operations reach the window of `app`.
    pub fn attach<R: Runtime>(&self, app: &AppHandle<R>) {
        let notify_app = app.clone();
        let _ = self.notify.set(Box::new(move |title, body, session| {
            crate::notify::show(
                &notify_app,
                title,
                body,
                session.map(ToString::to_string).unwrap_or_default(),
            );
        }));
        let emit_app = app.clone();
        let _ = self.emit.set(Box::new(move |payload| {
            emit_app.emit(PREVIEW_OPEN_EVENT, payload.clone()).is_ok()
        }));
        let send_app = app.clone();
        let _ = self.emit_send.set(Box::new(move |event| match event {
            SendEvent::Requested(payload) => {
                send_app.emit(SEND_REQUESTED_EVENT, payload.clone()).is_ok()
            }
            SendEvent::Ended(payload) => send_app.emit(SEND_ENDED_EVENT, payload.clone()).is_ok(),
        }));
        let _ = self.terminals.set(Box::new(AppTerminals(app.clone())));
        let skill_app = app.clone();
        let _ = self.emit_skill.set(Box::new(move |event| match event {
            SkillEvent::Requested(payload) => skill_app
                .emit(SKILL_REQUESTED_EVENT, payload.clone())
                .is_ok(),
            SkillEvent::Ended(payload) => {
                skill_app.emit(SKILL_ENDED_EVENT, payload.clone()).is_ok()
            }
        }));
        let check_app = app.clone();
        let _ = self.after_skill.set(Box::new(move || {
            if let Some(state) = check_app.try_state::<ClaudeState>() {
                state.check(&check_app);
            }
        }));
    }

    /// The installer, or why there is none.
    fn installer(&self, agent: &str) -> Result<&Integration, UiError> {
        if agent != "claude" {
            return Err(UiError::NotFound(format!(
                "termx has no plugin for {agent}"
            )));
        }
        self.integration
            .get()
            .ok_or_else(|| UiError::Unavailable("this termx cannot set the plugin up".to_owned()))
    }
}

/// `changes` as the protocol carries them.
fn skill_changes(changes: Vec<termx_core::claude::Change>) -> Vec<SkillChange> {
    changes
        .into_iter()
        .map(|change| SkillChange {
            path: change.path,
            description: change.description,
        })
        .collect()
}

impl Ui for WindowUi {
    fn notify(&self, title: &str, body: &str, session: Option<&SessionKey>) {
        if let Some(notify) = self.notify.get() {
            notify(title, body, session);
        }
    }

    fn open_preview(&self, session: &SessionKey, text: &str) -> Result<OpenedPreview, UiError> {
        let previews = self
            .previews
            .as_ref()
            .ok_or_else(|| UiError::Unavailable("this termx has no preview pane".to_owned()))?;
        let workspace = self
            .workspace
            .upgrade()
            .ok_or_else(|| UiError::Unavailable("termx is quitting".to_owned()))?;
        // Resolved as a link the session printed: its folders, network
        // places and devices refused, a token bound to the session.
        let places = crate::preview::places(&workspace, session)
            .ok_or_else(|| UiError::NotFound("the session is gone".to_owned()))?;
        let resolved = previews
            .resolve(session, &places, &[text.to_owned()])
            .into_iter()
            .next()
            .and_then(|resolution| resolution.resolved)
            .ok_or_else(|| {
                UiError::NotFound(format!(
                    "{text} names no file termx can preview: it does not exist from this session, or it is on a network place or a device"
                ))
            })?;
        let payload = PreviewOpenRequested {
            session_id: session.to_string(),
            token: resolved.token,
            path: resolved.path,
            display_path: resolved.display_path.clone(),
            kind: resolved.kind,
            line: resolved.line,
            column: resolved.column,
            outside: resolved.outside,
        };
        let sent = self.emit.get().is_some_and(|emit| emit(&payload));
        if !sent {
            return Err(UiError::Unavailable(
                "the window of termx is not open".to_owned(),
            ));
        }
        Ok(OpenedPreview {
            display_path: resolved.display_path,
            outside: resolved.outside,
            line: resolved.line,
        })
    }

    fn terminal_output(&self, terminal: u64) -> Option<TerminalOutput> {
        self.terminals.get()?.output(terminal)
    }

    fn terminal_output_since(&self, terminal: u64, total: u64) -> Option<(Vec<u8>, u64)> {
        self.terminals.get()?.output_since(terminal, total)
    }

    fn terminal_process(&self, terminal: u64) -> Option<u32> {
        self.terminals.get()?.process_id(terminal)
    }

    fn type_into(&self, terminal: u64, bytes: &[u8]) -> Result<(), UiError> {
        self.terminals
            .get()
            .ok_or_else(|| UiError::Unavailable("the window of termx is not open".to_owned()))?
            .type_into(terminal, bytes)
            .map_err(UiError::Failed)
    }

    fn confirm_send(
        &self,
        request: &SendRequest,
        timeout: Duration,
        hangup: &Hangup,
    ) -> Confirmation {
        let Some(emit) = self.emit_send.get() else {
            return Confirmation::Unavailable("the window of termx is not open".to_owned());
        };
        let id = self.next_send.fetch_add(1, Ordering::Relaxed);
        let (sender, answers) = mpsc::channel();
        self.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, sender);
        let payload = SendRequested {
            id,
            session_id: request.session.to_string(),
            session_title: request.session_title.clone(),
            session_project: request.session_project.clone(),
            session_kind: request.session_kind.clone(),
            caller_id: request.caller.as_ref().map(ToString::to_string),
            caller_title: request.caller_title.clone(),
            text: request.text.clone(),
            keys: request.keys.clone(),
            timeout_ms: u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX),
        };
        if !emit(&SendEvent::Requested(payload)) {
            self.pending
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&id);
            return Confirmation::Unavailable("the window of termx is not open".to_owned());
        }
        let (answer, withdraw) = await_answer(&self.pending, id, &answers, timeout, hangup);
        if withdraw {
            emit(&SendEvent::Ended(SendEnded { id }));
        }
        match answer {
            Answer::Cancelled => Confirmation::Cancelled,
            Answer::Allowed => Confirmation::Allowed,
            Answer::Denied => Confirmation::Denied,
            Answer::TimedOut => Confirmation::TimedOut,
        }
    }

    fn skill_changes(&self, agent: &str, remove: bool) -> Result<Vec<SkillChange>, UiError> {
        let integration = self.installer(agent)?;
        let changes = if remove {
            integration.removal_preview()
        } else {
            integration.preview()
        };
        changes
            .map(skill_changes)
            .map_err(|error| UiError::Failed(error.message))
    }

    fn skill_status(&self) -> Result<termx_protocol::control::SkillStatus, UiError> {
        let integration = self.installer("claude")?;
        let items = serde_json::to_value(integration.items())
            .and_then(serde_json::from_value)
            .map_err(|error| UiError::Failed(error.to_string()))?;
        Ok(termx_protocol::control::SkillStatus {
            source: Some("window".to_owned()),
            harnesses: vec![termx_protocol::control::Harness {
                id: "claude-code".to_owned(),
                detected: integration.status().claude_installed,
                items,
            }],
        })
    }

    fn setup_skill(
        &self,
        request: &SkillRequest,
        timeout: Duration,
        hangup: &Hangup,
    ) -> SkillAnswer {
        let integration = match self.installer(&request.agent) {
            Ok(integration) => integration,
            Err(error) => return SkillAnswer::Unavailable(error.to_string()),
        };
        let Some(emit) = self.emit_skill.get() else {
            return SkillAnswer::Unavailable("the window of termx is not open".to_owned());
        };
        let id = self.next_send.fetch_add(1, Ordering::Relaxed);
        let (sender, answers) = mpsc::channel();
        self.skills
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, sender);
        let payload = SkillRequested {
            id,
            agent: request.agent.clone(),
            action: if request.remove { "remove" } else { "setup" }.to_owned(),
            caller_id: request.caller.as_ref().map(ToString::to_string),
            caller_title: request.caller_title.clone(),
            caller_kind: request.caller_kind.clone(),
            changes: request
                .changes
                .iter()
                .map(|change| termx_core::claude::Change {
                    path: change.path.clone(),
                    description: change.description.clone(),
                })
                .collect(),
            timeout_ms: u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX),
        };
        if !emit(&SkillEvent::Requested(payload)) {
            self.skills
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&id);
            return SkillAnswer::Unavailable("the window of termx is not open".to_owned());
        }
        let (answer, withdraw) = await_answer(&self.skills, id, &answers, timeout, hangup);
        if withdraw {
            emit(&SkillEvent::Ended(SkillEnded { id }));
        }
        match answer {
            Answer::Allowed => {}
            Answer::Denied => return SkillAnswer::Denied,
            Answer::TimedOut => return SkillAnswer::TimedOut,
            Answer::Cancelled => return SkillAnswer::Cancelled,
        }
        // Only what the user saw: what would change is looked at again, and
        // nothing is done when it is not that any more.
        match self.skill_changes(&request.agent, request.remove) {
            Ok(now) if now == request.changes => {}
            Ok(_) => {
                return SkillAnswer::Failed(
                    "what would change is not what you were shown any more (the files changed meanwhile): nothing was done. Ask again".to_owned(),
                );
            }
            Err(error) => return SkillAnswer::Failed(error.to_string()),
        }
        // The code of the window's own Install and Remove, the answer
        // recorded with it.
        let done = if request.remove {
            integration
                .uninstall()
                .and_then(|()| integration.set_consent(termx_core::claude::Consent::Declined))
        } else {
            integration
                .install()
                .and_then(|()| integration.set_consent(termx_core::claude::Consent::Accepted))
        };
        // Also after a failure: half of it may have been done.
        if let Some(after) = self.after_skill.get() {
            after();
        }
        match done {
            Ok(()) => SkillAnswer::Done(request.changes.clone()),
            Err(error) => SkillAnswer::Failed(error.message),
        }
    }
}

#[cfg(test)]
mod tests {
    use termx_core::workspace::{
        AgentStatus, LaunchMode, NewSession, SessionKind, WorkspaceConfig,
    };
    use termx_protocol::{ErrorKind, HookEvent, Op, Request, client};

    use super::*;

    #[test]
    fn a_hook_reaches_the_session_through_the_socket() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = Arc::new(Workspace::open(WorkspaceConfig::in_memory()));
        let (previews, _) = crate::preview::PreviewState::with_workspace(&workspace);
        let state = ClaudeState::start(
            &workspace,
            Some(dir.path()),
            None,
            Arc::clone(previews.previews()),
        );
        let session = workspace
            .create_session(NewSession::new(SessionKind::Claude, dir.path()))
            .unwrap();
        let launch = workspace
            .begin_launch(&session.id, LaunchMode::Fresh)
            .unwrap();
        workspace.terminal_started(&session.id, launch.generation, 1);
        let socket = launch
            .command
            .env_value(termx_protocol::ENV_SOCKET)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let ticket = launch
            .command
            .env_value(termx_protocol::ENV_TICKET)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let event = HookEvent {
            name: "PermissionRequest".to_owned(),
            claude_session_id: Some("c-1".to_owned()),
            notification_type: None,
            tool: None,
            source: None,
            reason: None,
            agent: None,
            pid: None,
            at: termx_core::workspace::now_ms() * 1000,
        };

        let response = client::send(
            &socket,
            Request::new(
                &ticket,
                Op::Hook {
                    session: session.id.to_string(),
                    event: event.clone(),
                },
            )
            .to_line(),
            std::time::Duration::from_secs(10),
        )
        .unwrap();

        assert!(response.ok, "{response:?}");
        let agent = workspace.session(&session.id).unwrap().agent.unwrap();
        assert_eq!(agent.status, AgentStatus::WaitingForPermission);
        // An unknown session is said to be one.
        let unknown = client::send(
            &socket,
            Request::new(
                &ticket,
                Op::Hook {
                    session: "s-nobody".to_owned(),
                    event,
                },
            )
            .to_line(),
            std::time::Duration::from_secs(10),
        )
        .unwrap();
        assert_eq!(unknown.error.unwrap().kind, ErrorKind::UnknownSession);
        state.shutdown();
    }

    /// Terminals of a test: one, terminal 3, run by `process`.
    struct FakeTerminals {
        typed: Arc<Mutex<Vec<Vec<u8>>>>,
    }

    impl Terminals for FakeTerminals {
        fn output(&self, terminal: u64) -> Option<TerminalOutput> {
            (terminal == 3).then(|| TerminalOutput {
                output: b"hello\r\n".to_vec(),
                total: 7,
                cols: 80,
                rows: 24,
            })
        }

        fn output_since(&self, terminal: u64, total: u64) -> Option<(Vec<u8>, u64)> {
            (terminal == 3).then(|| (Vec::new(), total))
        }

        fn process_id(&self, terminal: u64) -> Option<u32> {
            (terminal == 3).then_some(42)
        }

        fn type_into(&self, _: u64, bytes: &[u8]) -> Result<(), String> {
            self.typed.lock().unwrap().push(bytes.to_vec());
            Ok(())
        }
    }

    fn send_request(workspace: &Workspace) -> SendRequest {
        let session = workspace
            .create_session(NewSession::new(SessionKind::Shell, std::env::temp_dir()))
            .unwrap();
        SendRequest {
            session: session.id,
            session_title: "Dev server".to_owned(),
            session_project: "app".to_owned(),
            session_kind: "shell".to_owned(),
            caller: None,
            caller_title: None,
            text: "npm test".to_owned(),
            keys: vec!["enter".to_owned()],
        }
    }

    #[test]
    fn the_window_is_asked_about_a_send_and_its_answer_is_kept() {
        let workspace = Arc::new(Workspace::open(WorkspaceConfig::in_memory()));
        let ui = Arc::new(WindowUi::new(&workspace, None));
        let events = Arc::new(Mutex::new(Vec::<SendEvent>::new()));
        let typed = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&events);
        ui.send_to(
            Box::new(move |event| {
                record.lock().unwrap().push(event.clone());
                true
            }),
            Box::new(FakeTerminals {
                typed: Arc::clone(&typed),
            }),
        );
        assert_eq!(ui.terminal_process(3), Some(42));
        assert_eq!(ui.terminal_output(3).unwrap().output, b"hello\r\n");
        ui.type_into(3, b"x").unwrap();
        assert_eq!(*typed.lock().unwrap(), [b"x".to_vec()]);
        let request = send_request(&workspace);

        // Allowed, from another thread, as the command answers.
        let answering = {
            let ui = Arc::clone(&ui);
            let events = Arc::clone(&events);
            std::thread::spawn(move || {
                loop {
                    let id = events.lock().unwrap().iter().find_map(|event| match event {
                        SendEvent::Requested(payload) => Some(payload.id),
                        SendEvent::Ended(_) => None,
                    });
                    if let Some(id) = id {
                        assert!(ui.answer_send(id, true));
                        assert!(!ui.answer_send(id, true), "answered twice");
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            })
        };
        let answer = ui.confirm_send(&request, Duration::from_secs(10), &Hangup::new());
        answering.join().unwrap();
        assert_eq!(answer, Confirmation::Allowed);
        let SendEvent::Requested(payload) = events.lock().unwrap()[0].clone() else {
            panic!("not asked");
        };
        assert_eq!(payload.text, "npm test");
        assert_eq!(payload.session_title, "Dev server");
        assert_eq!(payload.timeout_ms, 10_000);
        let json = serde_json::to_value(&payload).unwrap();
        assert_eq!(json["sessionId"], request.session.to_string());
        assert_eq!(json["keys"], serde_json::json!(["enter"]));

        // Not answered: a denial, and the window is told to stop asking.
        events.lock().unwrap().clear();
        let answer = ui.confirm_send(&request, Duration::from_millis(30), &Hangup::new());
        assert_eq!(answer, Confirmation::TimedOut);
        let events = events.lock().unwrap().clone();
        let [SendEvent::Requested(asked), SendEvent::Ended(ended)] = events.as_slice() else {
            panic!("{events:?}");
        };
        assert_eq!(asked.id, ended.id);
        // A late answer does nothing.
        assert!(!ui.answer_send(asked.id, true));
    }

    #[test]
    fn a_send_whose_program_went_away_is_withdrawn_and_an_allow_types_nothing() {
        let workspace = Arc::new(Workspace::open(WorkspaceConfig::in_memory()));
        let ui = Arc::new(WindowUi::new(&workspace, None));
        let events = Arc::new(Mutex::new(Vec::<SendEvent>::new()));
        let record = Arc::clone(&events);
        ui.send_to(
            Box::new(move |event| {
                record.lock().unwrap().push(event.clone());
                true
            }),
            Box::new(FakeTerminals {
                typed: Arc::new(Mutex::new(Vec::new())),
            }),
        );
        let request = send_request(&workspace);
        let hangup = Hangup::new();
        let leaving = {
            let hangup = hangup.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(50));
                hangup.set();
            })
        };

        let answer = ui.confirm_send(&request, Duration::from_secs(10), &hangup);
        leaving.join().unwrap();

        assert_eq!(answer, Confirmation::Cancelled);
        let events = events.lock().unwrap().clone();
        let [SendEvent::Requested(asked), SendEvent::Ended(ended)] = events.as_slice() else {
            panic!("{events:?}");
        };
        assert_eq!(asked.id, ended.id);
        // Allow clicked after: nothing waits for it.
        assert!(!ui.answer_send(asked.id, true));
    }

    /// What a test of setups holds: the window, what it was sent, and how
    /// many times it was told the plugin changed.
    type SkillWindow = (
        Arc<Workspace>,
        Arc<WindowUi>,
        Arc<Mutex<Vec<SkillEvent>>>,
        Arc<std::sync::atomic::AtomicUsize>,
    );

    /// An installer that only writes in `home`.
    fn skill_ui(home: &Path) -> SkillWindow {
        let sender = home.join("app").join(termx_core::claude::SENDER);
        std::fs::create_dir_all(sender.parent().unwrap()).unwrap();
        std::fs::write(&sender, b"sender").unwrap();
        let integration = Integration::new(Paths {
            config_dir: home.join("claude-config"),
            plugin_dir: home.join("state").join("claude-plugin"),
            consent_file: Some(home.join("state").join("claude-integration.json")),
            sender,
            home: Some(home.to_owned()),
            search_path: None,
            managed_settings: Vec::new(),
        });
        let workspace = Arc::new(Workspace::open(WorkspaceConfig::in_memory()));
        let ui = Arc::new(WindowUi::new(&workspace, None));
        ui.set_integration(integration);
        let events = Arc::new(Mutex::new(Vec::<SkillEvent>::new()));
        let checks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let record = Arc::clone(&events);
        let counted = Arc::clone(&checks);
        ui.skill_to(
            Box::new(move |event| {
                record.lock().unwrap().push(event.clone());
                true
            }),
            Box::new(move || {
                counted.fetch_add(1, Ordering::SeqCst);
            }),
        );
        (workspace, ui, events, checks)
    }

    /// Answers the first setup the window is asked about with `allow`.
    fn answer_setup(
        ui: &Arc<WindowUi>,
        events: &Arc<Mutex<Vec<SkillEvent>>>,
        allow: bool,
    ) -> std::thread::JoinHandle<()> {
        let ui = Arc::clone(ui);
        let events = Arc::clone(events);
        std::thread::spawn(move || {
            loop {
                let id = events.lock().unwrap().iter().find_map(|event| match event {
                    SkillEvent::Requested(payload) => Some(payload.id),
                    SkillEvent::Ended(_) => None,
                });
                if let Some(id) = id {
                    assert!(ui.answer_skill(id, allow));
                    return;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        })
    }

    #[test]
    fn a_setup_is_shown_to_the_user_and_only_done_once_they_allow_it() {
        let home = tempfile::tempdir().unwrap();
        let (_workspace, ui, events, checks) = skill_ui(home.path());
        let settings = home.path().join("claude-config").join("settings.json");
        std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
        let before = "{\n  \"model\": \"opus\"\n}\n";
        std::fs::write(&settings, before).unwrap();
        let changes = ui.skill_changes("claude", false).unwrap();
        assert!(!changes.is_empty());
        let request = SkillRequest {
            agent: "claude".to_owned(),
            remove: false,
            caller: None,
            caller_title: None,
            caller_kind: None,
            changes,
        };

        // Denied: nothing changes.
        let answering = answer_setup(&ui, &events, false);
        let answer = ui.setup_skill(&request, Duration::from_secs(10), &Hangup::new());
        answering.join().unwrap();
        assert_eq!(answer, SkillAnswer::Denied);
        assert_eq!(std::fs::read_to_string(&settings).unwrap(), before);
        assert_eq!(checks.load(Ordering::SeqCst), 0);
        let SkillEvent::Requested(asked) = events.lock().unwrap()[0].clone() else {
            panic!("not asked");
        };
        assert_eq!(asked.action, "setup");
        assert_eq!(asked.changes.len(), request.changes.len());
        assert_eq!(
            serde_json::to_value(&asked).unwrap()["callerId"],
            serde_json::Value::Null
        );

        // Allowed: installed as the window's Install does, the answer kept.
        events.lock().unwrap().clear();
        let answering = answer_setup(&ui, &events, true);
        let answer = ui.setup_skill(&request, Duration::from_secs(10), &Hangup::new());
        answering.join().unwrap();
        assert!(matches!(answer, SkillAnswer::Done(_)), "{answer:?}");
        assert!(
            std::fs::read_to_string(&settings)
                .unwrap()
                .contains("termx@termx")
        );
        assert_eq!(checks.load(Ordering::SeqCst), 1);
        let integration = ui.integration.get().unwrap();
        assert_eq!(integration.consent(), termx_core::claude::Consent::Accepted);

        // Removed the same way: the settings come back byte for byte.
        let removal = SkillRequest {
            remove: true,
            changes: ui.skill_changes("claude", true).unwrap(),
            ..request
        };
        assert!(!removal.changes.is_empty());
        events.lock().unwrap().clear();
        let answering = answer_setup(&ui, &events, true);
        let answer = ui.setup_skill(&removal, Duration::from_secs(10), &Hangup::new());
        answering.join().unwrap();
        assert!(matches!(answer, SkillAnswer::Done(_)), "{answer:?}");
        assert_eq!(std::fs::read_to_string(&settings).unwrap(), before);
        assert_eq!(integration.consent(), termx_core::claude::Consent::Declined);
        assert!(ui.skill_changes("claude", true).unwrap().is_empty());
    }

    #[test]
    fn a_setup_whose_changes_moved_while_the_user_was_asked_does_nothing() {
        let home = tempfile::tempdir().unwrap();
        let (_workspace, ui, events, checks) = skill_ui(home.path());
        let mut changes = ui.skill_changes("claude", false).unwrap();
        changes.pop();
        let request = SkillRequest {
            agent: "claude".to_owned(),
            remove: false,
            caller: None,
            caller_title: None,
            caller_kind: None,
            changes,
        };
        let answering = answer_setup(&ui, &events, true);
        let answer = ui.setup_skill(&request, Duration::from_secs(10), &Hangup::new());
        answering.join().unwrap();
        assert!(matches!(answer, SkillAnswer::Failed(_)), "{answer:?}");
        assert!(
            !home
                .path()
                .join("claude-config")
                .join("settings.json")
                .exists()
        );
        assert_eq!(checks.load(Ordering::SeqCst), 0);
        // What the window sees, for `termx skill status`.
        let status = ui.skill_status().unwrap();
        assert_eq!(status.harnesses[0].id, "claude-code");
        assert_eq!(status.harnesses[0].items[0].state, "missing");
    }

    #[test]
    fn a_setup_nobody_answers_is_withdrawn_and_changes_nothing() {
        let home = tempfile::tempdir().unwrap();
        let (_workspace, ui, events, checks) = skill_ui(home.path());
        let request = SkillRequest {
            agent: "claude".to_owned(),
            remove: false,
            caller: None,
            caller_title: None,
            caller_kind: None,
            changes: ui.skill_changes("claude", false).unwrap(),
        };
        let answer = ui.setup_skill(&request, Duration::from_millis(30), &Hangup::new());
        assert_eq!(answer, SkillAnswer::TimedOut);
        let events = events.lock().unwrap().clone();
        let [SkillEvent::Requested(asked), SkillEvent::Ended(ended)] = events.as_slice() else {
            panic!("{events:?}");
        };
        assert_eq!(asked.id, ended.id);
        assert!(!ui.answer_skill(asked.id, true));
        assert!(
            !home
                .path()
                .join("claude-config")
                .join("settings.json")
                .exists()
        );
        assert_eq!(checks.load(Ordering::SeqCst), 0);
        // Another agent is not known.
        assert!(matches!(
            ui.skill_changes("cursor", false),
            Err(UiError::NotFound(_))
        ));
    }

    #[test]
    fn without_a_window_a_send_is_not_asked_and_nothing_is_typed() {
        let workspace = Arc::new(Workspace::open(WorkspaceConfig::in_memory()));
        let ui = WindowUi::new(&workspace, None);
        let request = send_request(&workspace);
        assert!(matches!(
            ui.confirm_send(&request, Duration::from_millis(10), &Hangup::new()),
            Confirmation::Unavailable(_)
        ));
        assert!(ui.type_into(1, b"x").is_err());
        assert_eq!(ui.terminal_output(1), None);
    }

    #[test]
    fn only_the_mcp_values_the_user_was_shown_are_confirmed() {
        let dir = tempfile::tempdir().unwrap();
        let config_dir = dir.path().join("config");
        std::fs::create_dir_all(&config_dir).unwrap();
        std::fs::write(config_dir.join("config.toml"), "[mcp]\nallow_send = true\n").unwrap();
        let service = termx_core::config::ConfigService::open(
            termx_core::config::ConfigPaths::new(&config_dir),
            termx_core::config::Platform::current(),
        );
        let workspace = Arc::new(Workspace::open(WorkspaceConfig::in_memory()));
        let (previews, _) = crate::preview::PreviewState::with_workspace(&workspace);
        let state = ClaudeState::start(
            &workspace,
            Some(dir.path()),
            Some(service.clone()),
            Arc::clone(previews.previews()),
        );
        let shown = McpApproved {
            allow_send: true,
            read_all: false,
        };

        // The file changed after the window showed it: nothing is recorded.
        std::fs::write(
            config_dir.join("config.toml"),
            "[mcp]\nallow_send = true\nread_scope = \"all\"\n",
        )
        .unwrap();
        service.reload();
        assert!(!state.confirm_mcp(shown));
        assert_eq!(state.mcp_approved(), McpApproved::default());

        // As shown: recorded.
        std::fs::write(config_dir.join("config.toml"), "[mcp]\nallow_send = true\n").unwrap();
        service.reload();
        assert!(state.confirm_mcp(shown));
        assert_eq!(state.mcp_approved(), shown);
        state.shutdown();
    }

    #[test]
    fn a_file_is_opened_through_the_preview_backend_of_its_session() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("notes.md"), "# notes\n").unwrap();
        let workspace = Arc::new(Workspace::open(WorkspaceConfig::in_memory()));
        let (previews, _) = crate::preview::PreviewState::with_workspace(&workspace);
        let ui = WindowUi::new(&workspace, Some(Arc::clone(previews.previews())));
        let sent = Arc::new(Mutex::new(Vec::<PreviewOpenRequested>::new()));
        let record = Arc::clone(&sent);
        ui.emit_to(Box::new(move |payload| {
            record.lock().unwrap().push(payload.clone());
            true
        }));
        let session = workspace
            .create_session(NewSession::new(SessionKind::Shell, dir.path()))
            .unwrap();

        let opened = ui.open_preview(&session.id, "notes.md:2").unwrap();

        assert_eq!(opened.display_path, "notes.md");
        assert_eq!(opened.line, Some(2));
        assert!(!opened.outside);
        let payload = sent.lock().unwrap()[0].clone();
        assert_eq!(payload.session_id, session.id.to_string());
        // The token the backend issued, which reads the file for that
        // session only.
        assert!(
            previews
                .previews()
                .grant(&payload.token, Some(&session.id))
                .is_ok()
        );
        assert!(ui.open_preview(&session.id, "missing.md").is_err());
        let network = if cfg!(windows) {
            r"\\host\share\notes.md"
        } else {
            "/net/host/notes.md"
        };
        assert!(matches!(
            ui.open_preview(&session.id, network),
            Err(UiError::NotFound(_))
        ));
        #[cfg(unix)]
        {
            let outside = ui.open_preview(&session.id, "/etc/hosts").unwrap();
            assert!(outside.outside);
            assert!(sent.lock().unwrap().last().unwrap().outside);
        }
    }
}

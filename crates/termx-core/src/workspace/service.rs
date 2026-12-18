//! [`Workspace`]: the sessions, their layout, their persistence and the
//! thread that keeps them current.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError, mpsc};
use std::thread::{self, JoinHandle, Thread};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::agent::{self, AGENT_CHECK_INTERVAL, Agent, WORKING_SILENCE_LIMIT};
use super::launch::{
    LaunchFailure, LaunchMarker, LaunchMode, LaunchRequest, LaunchToken, Launcher, MarkerFilter,
};
use super::layout::{Direction, Edge, Layout, LayoutError, PaneId, Placement, SplitId};
use super::model::{
    MAX_COMMAND_BYTES, Session, SessionKey, SessionKind, SessionState, clean_task_title,
    clean_title, is_valid_claude_session_id, now_ms,
};
use super::notify::{ChangeHub, ChangeSet, Subscription};
use super::project::{self, Detected, Project};
use super::resume::{
    self, InvalidArguments, ResumeBlock, conversation_on_disk, elevation_of, filter_resume_args,
};
use super::store::{
    MAX_RECENT_FOLDERS, PersistedState, PersistenceMode, Store, StoredSession, WindowGeometry,
};
use crate::agent_identity::Foreground;
use crate::diagnostics::tracing::{debug, info, warn};
use crate::program_status::{Event, Scanner, Sequence, query_reply};
use crate::pty::{ExitStatus, PtyCommand, lock};
use termx_protocol::HookEvent;

/// How often, at most, the output of a session updates its
/// [`last_activity_at`](Session::last_activity_at) and notifies the
/// subscribers. Output arrives many times per second; the sidebar does not
/// need to know more than once per second.
pub const ACTIVITY_COALESCE: Duration = Duration::from_secs(1);

/// How long the workspace must be left unchanged before a change that
/// comes in bursts is saved, so that a burst costs one write: titles set by
/// programs, activity, the Git state, the window geometry, a divider being
/// dragged, the focus moving between panes. What the user does on purpose
/// is saved at once instead: see [the module documentation](super#saving).
pub const SAVE_DEBOUNCE: Duration = Duration::from_secs(1);

/// While the user types in a session, its
/// [`last_used_at`](Session::last_used_at) moves at most this often: once
/// a second is plenty to sort by, and spares a change of the workspace for
/// every key. Showing or focusing a session always moves it.
pub const USE_COALESCE: Duration = Duration::from_secs(1);

/// Who typed what is reported to [`Workspace::report_input`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputOrigin {
    /// The user, in the terminal of the window: keys, a click, a paste, an
    /// answer given from the attention island.
    User,
    /// A program, on the user's behalf: a send they allowed
    /// (`sessionSend`). It answers a prompt like the user would, but is not
    /// the user using the session.
    Program,
}

/// Longest a change waits to be saved, however many changes follow it.
pub const SAVE_MAX_WAIT: Duration = Duration::from_secs(5);

/// How long after a save failed it is tried again, for as long as it
/// fails. See [`PersistenceMode::Failing`].
pub const SAVE_RETRY: Duration = Duration::from_secs(5);

/// How often the Git state of every session is read again, to catch what
/// changed outside termx. See the [module documentation](super).
pub const GIT_POLL_INTERVAL: Duration = Duration::from_secs(10);

/// How long a caller waits for the project of a folder before it goes on
/// with the folder as its own project. The detection carries on in the
/// background, and the sessions of the folder are updated when it ends.
pub const GIT_DETECT_BUDGET: Duration = Duration::from_secs(2);

/// How long [`Workspace::shutdown`] waits for the thread of the workspace
/// to stop, and then for the last save, before it gives up on each.
pub const SHUTDOWN_WAIT: Duration = Duration::from_secs(5);

/// How long a workspace that finds its state taken by an instance that is
/// quitting tries again before it starts as a secondary one: that instance
/// lets go of the state once it has saved, a moment after its window is
/// gone (see [`Workspace::announce_quit`] and [`Workspace::shutdown`]). An
/// instance that is not quitting is not waited for.
pub const LOCK_WAIT: Duration = Duration::from_secs(3);

/// How long the script of a session has to say that it runs its command
/// before the session is given a
/// [`LaunchUnconfirmed`](LaunchFailure::LaunchUnconfirmed) warning. Long
/// enough for a slow shell profile (a Node version manager can take
/// seconds), short enough that a user staring at a bare prompt is told why.
pub const LAUNCH_CONFIRM_TIMEOUT: Duration = Duration::from_secs(15);

/// How long after it started a `claude --resume` that exits with an error
/// counts as a resume that failed, unless Claude Code reported something
/// meanwhile: see [`ResumeBlock::ResumeFailed`]. Claude Code that cannot
/// resume says so and exits within a second or two; one that ran longer
/// resumed, and exits with an error for other reasons.
pub const RESUME_FAILURE_WINDOW: Duration = Duration::from_secs(30);

/// The coarsest precision of the times of files: FAT keeps them to two
/// seconds. See [`Workspace::terminal_exited`].
const MTIME_PRECISION: Duration = Duration::from_secs(2);

/// How long a closed session can be reopened ([`Workspace::reopen_closed`]).
/// Its process ended when it was closed: reopening starts it again, the
/// way a session restored from the last run is resumed.
pub const REOPEN_WINDOW: Duration = Duration::from_secs(60);

/// How many closed sessions are kept to be reopened, the most recent ones.
pub const MAX_CLOSED: usize = 10;

/// Longest [`Workspace::reopen_closed`] waits for the process of a session
/// that is still being closed to be gone (see
/// [`Workspace::closed_terminal_ended`]). Closing waits for a process that
/// ignores the request to end until it is killed by force, which is much
/// shorter than this.
pub const REOPEN_WAIT: Duration = Duration::from_secs(10);

/// How many project keys are remembered for their order.
const MAX_PROJECT_ORDER: usize = 200;

/// Longest text accepted as a reported folder, in bytes.
const MAX_REPORTED_CWD_BYTES: usize = 4096;

/// How a [`Workspace`] is set up.
///
/// The type is `#[non_exhaustive]`: start from [`WorkspaceConfig::new`] or
/// [`WorkspaceConfig::in_memory`] and change what differs.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct WorkspaceConfig {
    /// The directory of the state file. Chosen by the application; `None`
    /// to remember nothing.
    pub state_dir: Option<PathBuf>,
    /// Builds the commands of the sessions.
    pub launcher: Launcher,
    /// See [`ACTIVITY_COALESCE`].
    pub activity_coalesce: Duration,
    /// See [`SAVE_DEBOUNCE`].
    pub save_debounce: Duration,
    /// See [`SAVE_MAX_WAIT`].
    pub save_max_wait: Duration,
    /// See [`SAVE_RETRY`].
    pub save_retry: Duration,
    /// See [`GIT_POLL_INTERVAL`].
    pub git_poll_interval: Duration,
    /// See [`GIT_DETECT_BUDGET`].
    pub git_detect_budget: Duration,
    /// See [`SHUTDOWN_WAIT`].
    pub shutdown_wait: Duration,
    /// See [`LOCK_WAIT`].
    pub lock_wait: Duration,
    /// See [`LAUNCH_CONFIRM_TIMEOUT`].
    pub launch_confirm_timeout: Duration,
    /// See [`WORKING_SILENCE_LIMIT`].
    pub working_silence_limit: Duration,
    /// See [`AGENT_CHECK_INTERVAL`].
    pub agent_check_interval: Duration,
    /// See [`agent_identity::SAMPLE_INTERVAL`](crate::agent_identity::SAMPLE_INTERVAL).
    pub identity_sample_interval: Duration,
    /// See [`RESUME_FAILURE_WINDOW`].
    pub resume_failure_window: Duration,
    /// See [`REOPEN_WINDOW`].
    pub reopen_window: Duration,
    /// See [`REOPEN_WAIT`].
    pub reopen_wait: Duration,
    /// The configuration directory of Claude Code as the sessions see it,
    /// to tell that a conversation is gone before resuming it: see
    /// [`resume::conversation_on_disk`]. `None` not to look, unless
    /// [`claude_dir_from_shell`](Self::claude_dir_from_shell).
    pub claude_dir: Option<PathBuf>,
    /// Without [`claude_dir`](Self::claude_dir), ask the shell of the
    /// launcher for it once, when it is first needed
    /// ([`Shell::claude_config_dir`](super::launch::Shell::claude_config_dir)):
    /// a desktop application does not have what the shell profile
    /// exports, and a folder that may not be the one Claude Code uses
    /// proves nothing.
    pub claude_dir_from_shell: bool,
    /// Whether termx runs elevated: [`resume::process_is_elevated`],
    /// replaced by tests.
    pub(crate) elevated: fn() -> bool,
    /// Whether a process runs: [`agent::process_is_running`], replaced by
    /// tests.
    pub(crate) process_running: fn(u32) -> bool,
    /// Finds the project of a folder: [`project::detect`], replaced by
    /// tests that need a detection that hangs.
    pub(crate) detector: fn(&Path) -> Detected,
}

impl WorkspaceConfig {
    /// A workspace that keeps its state in `state_dir`.
    #[must_use]
    pub fn new(state_dir: impl Into<PathBuf>) -> Self {
        Self {
            state_dir: Some(state_dir.into()),
            ..Self::in_memory()
        }
    }

    /// A workspace that remembers nothing.
    #[must_use]
    pub fn in_memory() -> Self {
        Self {
            state_dir: None,
            launcher: Launcher::default(),
            activity_coalesce: ACTIVITY_COALESCE,
            save_debounce: SAVE_DEBOUNCE,
            save_max_wait: SAVE_MAX_WAIT,
            save_retry: SAVE_RETRY,
            git_poll_interval: GIT_POLL_INTERVAL,
            git_detect_budget: GIT_DETECT_BUDGET,
            shutdown_wait: SHUTDOWN_WAIT,
            lock_wait: LOCK_WAIT,
            launch_confirm_timeout: LAUNCH_CONFIRM_TIMEOUT,
            working_silence_limit: WORKING_SILENCE_LIMIT,
            agent_check_interval: AGENT_CHECK_INTERVAL,
            identity_sample_interval: crate::agent_identity::SAMPLE_INTERVAL,
            resume_failure_window: RESUME_FAILURE_WINDOW,
            reopen_window: REOPEN_WINDOW,
            reopen_wait: REOPEN_WAIT,
            claude_dir: None,
            claude_dir_from_shell: false,
            elevated: resume::process_is_elevated,
            process_running: agent::process_is_running,
            detector: project::detect,
        }
    }
}

/// What a new session is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSession {
    /// What it runs.
    pub kind: SessionKind,
    /// The folder it runs in. Must be an existing directory.
    pub cwd: PathBuf,
    /// The command line, for [`SessionKind::Background`]. Ignored for the
    /// other kinds.
    pub command: Option<String>,
    /// A name, as if the user had renamed the session.
    pub name: Option<String>,
    /// Whether to show the session in the focused pane.
    pub show: bool,
    /// The launch flags of Claude Code, for [`SessionKind::Claude`]: all of
    /// them are used for the first start, and only those
    /// [`filter_resume_args`] keeps for the next ones. Must be empty for
    /// the other kinds.
    pub claude_args: Vec<String>,
}

impl NewSession {
    /// A session of `kind` in `cwd`, shown in the focused pane.
    #[must_use]
    pub fn new(kind: SessionKind, cwd: impl Into<PathBuf>) -> Self {
        Self {
            kind,
            cwd: cwd.into(),
            command: None,
            name: None,
            show: true,
            claude_args: Vec::new(),
        }
    }
}

/// What to run to start a session. See [`Workspace::begin_launch`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    /// The command to start in a terminal.
    pub command: PtyCommand,
    /// Identifies this start of the session. Pass it back with what
    /// becomes of the terminal, so that news of an earlier start is not
    /// taken for news of this one.
    pub generation: u64,
    /// The terminal the session was running in, which must now be closed.
    pub previous_terminal: Option<u64>,
    /// The token the script of this start prints its markers with. Pass
    /// the output of the terminal through
    /// [`Workspace::output_filter`], which takes them out and reports
    /// them. `None` for a shell session, which runs no script.
    pub token: Option<LaunchToken>,
}

/// Why an operation on the workspace was refused. Nothing was changed,
/// unless the documentation of the operation says otherwise.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum WorkspaceError {
    /// No session has this key.
    #[error("no session with id {0}")]
    UnknownSession(SessionKey),
    /// No project has this key.
    #[error("no such project")]
    UnknownProject,
    /// The session has a process: stop it first.
    #[error("the session {0} is running; stop it first")]
    SessionRunning(SessionKey),
    /// The folder does not exist or is not a directory.
    #[error("the folder {} does not exist or is not a folder", .0.display())]
    FolderNotFound(PathBuf),
    /// The folder is not an absolute path, or its name is not Unicode.
    #[error("the folder must be an absolute path with a Unicode name")]
    InvalidFolder,
    /// A background session was given no command, one that is too long, or
    /// one with control characters.
    #[error(
        "a background session needs a command of at most {MAX_COMMAND_BYTES} bytes, without control characters"
    )]
    InvalidCommand,
    /// The identifier of the Claude Code conversation is not one.
    #[error("the Claude Code session identifier is not valid")]
    InvalidClaudeSessionId,
    /// The launch flags of a new session are not acceptable, or were given
    /// to a session that is not Claude Code.
    #[error("the launch flags are not valid: {0}")]
    InvalidArguments(#[from] InvalidArguments),
    /// The process of a closed session is still being ended: it cannot be
    /// reopened yet.
    #[error("the session {0} is still being closed; try again in a moment")]
    SessionClosing(SessionKey),
    /// The session is not started again, for the reason given; it is also
    /// in [`Session::resume_block`]. Nothing was started.
    #[error("{}", .0.message())]
    ResumeBlocked(ResumeBlock),
    /// The layout refused the operation.
    #[error(transparent)]
    Layout(#[from] LayoutError),
    /// The session could not be started.
    #[error(transparent)]
    Launch(#[from] LaunchFailure),
}

/// Everything a frontend needs to draw the workspace.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// Counts the changes of the workspace. A [`Delta`] with a lower
    /// revision than a snapshot is older than it.
    pub revision: u64,
    /// The sessions, in the order the user gave them.
    pub sessions: Vec<Session>,
    /// The projects of the sessions, in the order the user gave them.
    pub projects: Vec<Project>,
    /// The layout of the main area.
    pub layout: Layout,
    /// The folders sessions were created in, most recent first.
    #[serde(serialize_with = "super::lossy_paths")]
    pub recent_folders: Vec<PathBuf>,
    /// Whether the workspace is saved, and why not when it is not. A
    /// frontend warns the user while it is
    /// [`Failing`](PersistenceMode::Failing).
    pub persistence: PersistenceMode,
}

/// The parts of the workspace that changed, with their current values.
///
/// Applying a delta is idempotent, and every part carries the state at
/// [`revision`](Self::revision), so a frontend can apply deltas as they
/// come without comparing revisions.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Delta {
    /// The revision of the workspace when the delta was read.
    pub revision: u64,
    /// The sessions that were added or changed, as they are now.
    pub sessions: Vec<Session>,
    /// The sessions that were removed.
    pub removed: Vec<SessionKey>,
    /// The keys of all the sessions in order, when sessions were added,
    /// removed or reordered.
    pub session_order: Option<Vec<SessionKey>>,
    /// All the projects in order, when they changed.
    pub projects: Option<Vec<Project>>,
    /// The layout, when it changed.
    pub layout: Option<Layout>,
    /// The recent folders, when they changed.
    #[serde(serialize_with = "super::lossy_paths_option")]
    pub recent_folders: Option<Vec<PathBuf>>,
    /// Whether the workspace is saved, when that changed.
    pub persistence: Option<PersistenceMode>,
}

/// Records that a session printed something. Cheap enough to call for
/// every batch of output: it stores a time and, at most once per
/// [`ACTIVITY_COALESCE`], wakes the thread that passes it on. It takes no
/// lock and never blocks.
#[derive(Clone)]
pub struct ActivityHandle {
    stamp: Arc<AtomicU64>,
    signals: Arc<Signals>,
}

impl ActivityHandle {
    /// Records activity now.
    pub fn touch(&self) {
        self.stamp.store(now_ms(), Ordering::Relaxed);
        if !self.signals.activity.swap(true, Ordering::AcqRel) {
            self.signals.wake();
        }
    }
}

impl std::fmt::Debug for ActivityHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActivityHandle").finish_non_exhaustive()
    }
}

/// What the other threads tell the ticker thread.
#[derive(Default)]
struct Signals {
    /// Some session recorded activity that was not passed on yet.
    activity: AtomicBool,
    /// The Git state of every session is to be read again.
    git: AtomicBool,
    stop: AtomicBool,
    /// When a save was first and last asked for, while one is due.
    save: Mutex<Option<(Instant, Instant)>>,
    /// When to try saving again after a save failed.
    retry: Mutex<Option<Instant>>,
    /// A save is due now. See [`Mutation::persist_now`].
    urgent: AtomicBool,
    ticker: OnceLock<Thread>,
    /// How many times the ticker thread went round its loop: a thread
    /// that does not sleep shows here.
    turns: AtomicU64,
}

impl Signals {
    fn wake(&self) {
        if let Some(ticker) = self.ticker.get() {
            ticker.unpark();
        }
    }

    fn request_save(&self) {
        let now = Instant::now();
        let mut save = lock(&self.save);
        *save = Some((save.map_or(now, |(first, _)| first), now));
        drop(save);
        self.wake();
    }

    /// Asks for a save as soon as the thread of the workspace wakes up.
    fn request_save_now(&self) {
        self.urgent.store(true, Ordering::Release);
        self.wake();
    }

    /// Asks for a save `delay` from now, to try again after one failed.
    fn request_save_after(&self, delay: Duration) {
        *lock(&self.retry) = Some(after(Instant::now(), delay));
        self.wake();
    }
}

struct Entry {
    session: Session,
    /// The time of the last output that was not passed on yet, or 0.
    activity: Arc<AtomicU64>,
    /// Counts the starts of the session. See [`Launch::generation`].
    generation: u64,
    /// What the script of the current start has said, while it has a
    /// process.
    launch: Option<Tracked>,
    /// What the agent of the session does, and which agent it is.
    /// Mirrored in [`Session::agent`] and [`Session::agent_id`].
    agent: Agent,
    /// When to look at the foreground process of its terminal.
    sampling: Sampling,
    /// The launch flags the user gave, for the first start only: they may
    /// include what is never replayed, so they are neither shown nor
    /// saved. `None` once used.
    launch_args: Option<Vec<String>>,
    /// Whether what the session runs is elevated: a background command
    /// through `sudo` and the like, or anything but a shell started by an
    /// elevated termx. Saved. That termx runs elevated now is not: it only
    /// holds for this run. See [`resume`].
    elevated: bool,
    /// The user asked to resume despite a reason not to
    /// ([`Workspace::retry_resume`]): the next resume is tried once.
    force_resume: bool,
    /// The program of this session reported its status (`OSC 7501`) in
    /// this run: its Claude Code speaks the protocol.
    speaks_status: bool,
}

impl Entry {
    fn new(mut session: Session) -> Self {
        let agent = Agent::new(session.kind == SessionKind::Claude);
        session.agent_id = agent.agent_id();
        Self {
            session,
            activity: Arc::default(),
            generation: 0,
            launch: None,
            agent,
            sampling: Sampling::default(),
            launch_args: None,
            elevated: false,
            force_resume: false,
            speaks_status: false,
        }
    }

    /// Forgets the agent: the terminal started again or went away.
    fn reset_agent(&mut self) {
        self.agent.reset();
        self.sampling = Sampling::default();
        self.sync_agent();
    }

    /// The user used the session at `now` ([`Session::last_used_at`]),
    /// unless they did less than `coalesce` ago. Saved with the next
    /// debounced save: losing the last second of it to a crash costs
    /// nothing.
    fn used(&mut self, now: u64, coalesce: Option<Duration>, mutation: &mut Mutation) {
        let last = self.session.last_used_at;
        // A clock set back is a fresh use: otherwise the session would stay
        // "used" in the future, and typing would not move it for that long.
        let recent = now >= last
            && coalesce.is_some_and(|coalesce| u128::from(now - last) < coalesce.as_millis());
        if now == last || recent {
            return;
        }
        self.session.last_used_at = now;
        mutation.changes.session(&self.session.id);
        mutation.persist = true;
    }

    /// Mirrors the agent in the session. Returns whether that changed it.
    fn sync_agent(&mut self) -> bool {
        let state = self.agent.state().cloned();
        let id = self.agent.agent_id();
        let changed = self.session.agent != state || self.session.agent_id != id;
        self.session.agent = state;
        self.session.agent_id = id;
        changed
    }

    /// Whether its terminal can be looked at at all: a shell session that
    /// runs. A Claude Code session is Claude Code, and background commands
    /// show no agent.
    fn samplable(&self) -> bool {
        self.session.kind == SessionKind::Shell
            && self.session.state == SessionState::Running
            && self.session.terminal_id.is_some()
    }

    /// When its terminal is next to be looked at, if it printed something
    /// since it was last: never for one that cannot be ([`Self::samplable`]).
    fn sample_deadline(&self, interval: Duration) -> Option<Instant> {
        if !self.samplable() || !self.sampling.output {
            return None;
        }
        Some(
            self.sampling
                .last
                .map_or_else(Instant::now, |last| after(last, interval)),
        )
    }

    /// Whether the foreground process of its terminal is to be looked at
    /// now: see [`Self::samplable`].
    fn sample_due(&self, now: Instant, interval: Duration) -> bool {
        if !self.samplable() {
            return false;
        }
        let sampling = &self.sampling;
        sampling.forced
            || sampling.output
                && (sampling.after_prompt
                    || sampling
                        .last
                        .is_none_or(|last| now.saturating_duration_since(last) >= interval))
    }
}

/// When to look at the foreground process of a terminal: see
/// [`agent_identity`](crate::agent_identity#when-the-process-is-looked-at).
#[derive(Debug, Default, Clone, Copy)]
struct Sampling {
    /// The session was shown.
    forced: bool,
    /// It printed something since it was last looked at.
    output: bool,
    /// A shell prompt started since: the next output is a new command.
    after_prompt: bool,
    /// When it was last looked at.
    last: Option<Instant>,
}

/// A session closed in this run, kept for a while to be reopened. See
/// [`Workspace::reopen_closed`]. Never saved: it is gone when termx quits.
struct Closed {
    entry: Entry,
    /// When it was closed.
    at: Instant,
    /// Where it was in the order of the sessions: the session after it,
    /// the one before it, and its index, tried in that order.
    next: Option<SessionKey>,
    previous: Option<SessionKey>,
    index: usize,
    /// The pane that showed it.
    pane: Option<PaneId>,
    /// Its terminal is being closed: its process may still run, and its
    /// exit may still be reported. See [`Workspace::closed_terminal_ended`].
    closing: bool,
}

impl Entry {
    /// The entry of a closed session, ready to be put back: dormant, and
    /// deaf to its old terminal. The launch flags of its first start are
    /// dropped (only those [`filter_resume_args`] kept are used again), and
    /// whatever made it elevated stays.
    fn revive(mut self) -> Self {
        // Whatever the terminal it had still reports is not news.
        self.generation += 1;
        self.launch = None;
        self.launch_args = None;
        self.force_resume = false;
        self.activity = Arc::default();
        self.reset_agent();
        self.session.state = SessionState::Dormant;
        self.session.terminal_id = None;
        self.session.live_cwd = None;
        self.session.warning = None;
        self
    }
}

/// Forgets the closed sessions older than `window`, and all but the
/// [`MAX_CLOSED`] most recent.
fn prune_closed(closed: &mut Vec<Closed>, now: Instant, window: Duration) {
    closed.retain(|entry| now.saturating_duration_since(entry.at) < window);
    let excess = closed.len().saturating_sub(MAX_CLOSED);
    closed.drain(..excess);
}

/// What an exit says of a resume. See [`Workspace::resume_verdict`].
enum Verdict {
    /// It failed: it is not tried again.
    Failed(ResumeBlock),
    /// It exited with this code without a word: the file of its
    /// conversation decides.
    Silent(u32),
    /// Nothing.
    None,
}

/// What is known of the start of a session whose script prints markers.
struct Tracked {
    /// When it was started.
    started: Instant,
    /// The script said that it runs the command.
    confirmed: bool,
    /// The script said that `claude` is missing.
    claude_missing: bool,
    /// Claude Code was asked to resume a conversation.
    resume: bool,
    /// Claude Code was expected to report in, through the hooks of the
    /// termx plugin or the Program Status Protocol, when the start began.
    /// Without that, its silence says nothing.
    signal_expected: bool,
    /// When it was started, by the clock of the files.
    started_at: std::time::SystemTime,
    /// A hook of Claude Code, or the program itself (`OSC 7501`), reported
    /// something: it runs.
    heard: bool,
}

/// Watches the output of one start of a session (see
/// [`Workspace::output_filter`]): takes the markers of its script out, and
/// passes them and what programs report about their status (`OSC 7501`,
/// with the shell prompts and full resets that end records) to the
/// workspace. Answers the feature query of the protocol.
struct OutputWatch {
    markers: Option<MarkerFilter>,
    scanner: Scanner,
    shared: std::sync::Weak<Shared>,
    key: SessionKey,
    generation: u64,
    /// The answer to a feature query, until the pump takes it.
    reply: Option<Vec<u8>>,
    /// When the last answer was given: at most one per
    /// [`QUERY_REPLY_INTERVAL`].
    replied_at: Option<Instant>,
    /// A refused report was logged already for this start.
    rejection_logged: bool,
}

/// Shortest time between two answers to the feature query of `OSC 7501`
/// in one terminal. A program asks once; one that asks in a loop is not
/// answered faster than this.
const QUERY_REPLY_INTERVAL: Duration = Duration::from_millis(100);

impl OutputWatch {
    /// Looks at `bytes`, which are passed on unchanged.
    fn watch(&mut self, bytes: &[u8]) {
        let mut events = Vec::new();
        self.scanner.feed(bytes, &mut events);
        if events.is_empty() {
            return;
        }
        events.retain(|event| match event {
            Event::Status(Ok(Sequence::Query), terminator) => {
                let now = Instant::now();
                if self
                    .replied_at
                    .is_none_or(|at| now.saturating_duration_since(at) >= QUERY_REPLY_INTERVAL)
                {
                    self.replied_at = Some(now);
                    self.reply = Some(query_reply(*terminator));
                }
                false
            }
            Event::Status(Err(rejection), _) => {
                if !self.rejection_logged {
                    self.rejection_logged = true;
                    // Never what the program printed: only why it was refused.
                    debug!(reason = %rejection, "refused a program status report");
                }
                false
            }
            _ => true,
        });
        if events.is_empty() {
            return;
        }
        if let Some(shared) = self.shared.upgrade() {
            shared.program_status(&self.key, self.generation, &events);
        }
    }

    fn markers(&mut self, markers: Vec<LaunchMarker>) {
        if markers.is_empty() {
            return;
        }
        if let Some(shared) = self.shared.upgrade() {
            for marker in markers {
                shared.launch_marker(&self.key, self.generation, marker);
            }
        }
    }
}

impl crate::session::OutputFilter for OutputWatch {
    fn filter(&mut self, bytes: Vec<u8>) -> Vec<u8> {
        let bytes = match &mut self.markers {
            Some(filter) => {
                let (bytes, markers) = filter.filter(bytes);
                self.markers(markers);
                bytes
            }
            None => bytes,
        };
        self.watch(&bytes);
        bytes
    }

    fn finish(&mut self) -> Vec<u8> {
        let held = self
            .markers
            .as_mut()
            .map(MarkerFilter::finish)
            .unwrap_or_default();
        self.watch(&held);
        held
    }

    fn release_at(&self) -> Option<Instant> {
        self.markers.as_ref().and_then(MarkerFilter::release_at)
    }

    fn release(&mut self) -> Vec<u8> {
        self.finish()
    }

    fn take_reply(&mut self) -> Option<Vec<u8>> {
        self.reply.take()
    }
}

struct State {
    entries: Vec<Entry>,
    project_order: Vec<String>,
    layout: Layout,
    recent_folders: Vec<PathBuf>,
    window: Option<WindowGeometry>,
    revision: u64,
    /// Starts as the mode of the store, and follows whether saving fails.
    persistence: PersistenceMode,
    /// The sessions closed lately, the most recent last.
    closed: Vec<Closed>,
}

impl State {
    fn entry(&mut self, key: &SessionKey) -> Result<&mut Entry, WorkspaceError> {
        self.entries
            .iter_mut()
            .find(|entry| entry.session.id == *key)
            .ok_or_else(|| WorkspaceError::UnknownSession(key.clone()))
    }

    fn position(&self, key: &SessionKey) -> Result<usize, WorkspaceError> {
        self.entries
            .iter()
            .position(|entry| entry.session.id == *key)
            .ok_or_else(|| WorkspaceError::UnknownSession(key.clone()))
    }

    /// The projects of the sessions, in the order the user gave them.
    fn projects(&self) -> Vec<Project> {
        let mut projects: Vec<&Project> = Vec::new();
        for entry in &self.entries {
            if !projects.iter().any(|p| p.key == entry.session.project.key) {
                projects.push(&entry.session.project);
            }
        }
        let rank = |project: &Project| {
            self.project_order
                .iter()
                .position(|key| *key == project.key)
                .unwrap_or(usize::MAX)
        };
        // Stable: projects without a rank keep the order of their sessions.
        projects.sort_by_key(|project| rank(project));
        projects.into_iter().cloned().collect()
    }

    /// Gives every project in use a place in the order, new ones last.
    fn rank_new_projects(&mut self) {
        for entry in &self.entries {
            let key = &entry.session.project.key;
            if !self.project_order.contains(key) {
                self.project_order.push(key.clone());
            }
        }
        if self.project_order.len() > MAX_PROJECT_ORDER {
            let in_use: HashSet<&str> = self
                .entries
                .iter()
                .map(|entry| entry.session.project.key.as_str())
                .collect();
            let mut excess = self.project_order.len() - MAX_PROJECT_ORDER;
            self.project_order.retain(|key| {
                if excess > 0 && !in_use.contains(key.as_str()) {
                    excess -= 1;
                    false
                } else {
                    true
                }
            });
        }
    }

    fn persisted(&self) -> PersistedState {
        PersistedState {
            sessions: self
                .entries
                .iter()
                .map(|entry| {
                    let session = &entry.session;
                    StoredSession {
                        id: session.id.clone(),
                        kind: session.kind,
                        cwd: session.cwd.clone(),
                        command: session.command.clone(),
                        name: session.name.clone(),
                        task_title: session.task_title.clone(),
                        auto_title: session.auto_title.clone(),
                        project: Some(session.project.clone()),
                        git: session.git.clone(),
                        created_at: session.created_at,
                        last_activity_at: session.last_activity_at,
                        last_used_at: Some(session.last_used_at),
                        claude_session_id: session.claude_session_id.clone(),
                        previous_claude_session_id: session.previous_claude_session_id.clone(),
                        resume_args: session.resume_args.clone(),
                        dropped_flags: session.dropped_flags.clone(),
                        resume_block: session
                            .resume_block
                            .clone()
                            .filter(ResumeBlock::is_remembered),
                        elevated: entry.elevated,
                    }
                })
                .collect(),
            project_order: self.project_order.clone(),
            layout: Some(self.layout.clone()),
            recent_folders: self.recent_folders.clone(),
            window: self.window,
        }
    }
}

/// What a change did, for [`Shared::mutate`].
#[derive(Default)]
struct Mutation {
    changes: ChangeSet,
    /// Whether something that is saved changed: it is saved after
    /// [`SAVE_DEBOUNCE`], with what changes after it.
    persist: bool,
    /// Whether something the user did on purpose changed, which is saved
    /// at once: a session was created, closed, renamed or moved, the
    /// layout changed, a conversation became known.
    persist_now: bool,
}

struct Shared {
    state: Mutex<State>,
    hub: ChangeHub,
    store: Store,
    /// Held for the whole of a [`save`](Self::save), from the copy of the
    /// state to the record of how the write went: two saves (the thread of
    /// the workspace and a [`flush`](Workspace::flush)) never overlap, so
    /// an older one never reports after a newer one. Without it, a save of
    /// a copy taken before a change could, when it ended last, mark the
    /// workspace as saved while the change had failed to be written.
    saving: Mutex<()>,
    config: WorkspaceConfig,
    signals: Arc<Signals>,
    /// The folders whose project is being detected, so that a folder on a
    /// drive that does not answer costs one waiting thread, not one more
    /// every time it is looked at.
    detecting: Mutex<HashSet<PathBuf>>,
    /// Where the hooks of Claude Code report to, given to every session
    /// started from then on. See [`Workspace::set_agent_channel`].
    channel: Mutex<Option<AgentChannel>>,
    /// Builds the commands of the sessions: [`WorkspaceConfig::launcher`]
    /// until [`Workspace::set_launcher`] replaces it.
    launcher: Mutex<Launcher>,
    /// Whether the hooks of the termx plugin are installed and enabled in
    /// Claude Code. See [`Workspace::set_hooks_installed`].
    hooks_installed: AtomicBool,
    /// The configuration directory of Claude Code, once asked: see
    /// [`WorkspaceConfig::claude_dir_from_shell`].
    claude_dir: OnceLock<Option<PathBuf>>,
    /// Woken when the terminal of a closed session has been closed: see
    /// [`Workspace::reopen_closed`].
    closed_ended: Condvar,
    /// Tells what runs in the foreground of a terminal. See
    /// [`Workspace::set_foreground_probe`].
    foreground_probe: Mutex<Option<ForegroundProbe>>,
}

/// Tells what runs in the foreground of the terminal with this identifier
/// (see [`Session::terminal_id`]): usually
/// [`SessionManager::foreground`](crate::session::SessionManager::foreground).
pub type ForegroundProbe = Arc<dyn Fn(u64) -> Option<Foreground> + Send + Sync>;

/// Where the hooks of Claude Code report: the address and the ticket of
/// the socket of termx ([`crate::socket`]).
#[derive(Clone, PartialEq, Eq)]
pub struct AgentChannel {
    /// [`termx_protocol::ENV_SOCKET`].
    pub socket: String,
    /// [`termx_protocol::ENV_TICKET`].
    pub ticket: String,
}

impl std::fmt::Debug for AgentChannel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The ticket is a secret of this run.
        f.debug_struct("AgentChannel").finish_non_exhaustive()
    }
}

/// What became of a report of a hook. See [`Workspace::report_hook`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum HookOutcome {
    /// It changed the state of the agent, or the conversation.
    Applied,
    /// It changed nothing: a repeat, a report that came late, another
    /// conversation than the one followed, a session that does not run.
    Ignored,
}

impl Shared {
    /// Runs a change under the lock, then publishes what it changed and
    /// asks for a save if it needs one.
    fn mutate<R>(&self, change: impl FnOnce(&mut State, &mut Mutation) -> R) -> R {
        let mut state = lock(&self.state);
        let projects_before = state.projects();
        let mut mutation = Mutation::default();
        let result = change(&mut state, &mut mutation);

        state.rank_new_projects();
        if state.projects() != projects_before {
            mutation.changes.projects = true;
        }
        if !mutation.changes.is_empty() {
            state.revision += 1;
            mutation.changes.revision = state.revision;
            // Published under the lock, so that revisions reach the
            // subscribers in order.
            self.hub.publish(&mutation.changes);
        }
        drop(state);
        if mutation.persist_now {
            self.signals.request_save_now();
        } else if mutation.persist {
            self.signals.request_save();
        }
        result
    }

    /// Passes on the activity recorded since the last call. Returns the
    /// folders of the sessions that were active.
    fn flush_activity(&self) -> Vec<PathBuf> {
        self.mutate(|state, mutation| {
            let mut folders = Vec::new();
            for entry in &mut state.entries {
                let stamp = entry.activity.swap(0, Ordering::Relaxed);
                if stamp == 0 {
                    continue;
                }
                folders.push(entry.session.effective_cwd().to_owned());
                entry.sampling.output = true;
                if stamp > entry.session.last_activity_at {
                    entry.session.last_activity_at = stamp;
                    mutation.changes.session(&entry.session.id);
                }
            }
            folders
        })
    }

    /// Reads the Git state of the sessions again: of those in `folders`,
    /// or of all of them. Returns at once: the disk is read on threads of
    /// their own, which update the sessions when they are done (see
    /// [`start_detection`](Self::start_detection)).
    fn refresh_git(self: &Arc<Self>, folders: Option<&[PathBuf]>) {
        let mut targets: Vec<PathBuf> = lock(&self.state)
            .entries
            .iter()
            .map(|entry| entry.session.effective_cwd().to_owned())
            .filter(|folder| folders.is_none_or(|folders| folders.contains(folder)))
            .collect();
        targets.sort();
        targets.dedup();
        for folder in targets {
            let _ = self.start_detection(folder);
        }
    }

    /// Starts finding the project of `folder` on a thread of its own. When
    /// it is found, the sessions shown in that folder are updated, however
    /// long it took. Returns where the result arrives, or `None` when that
    /// folder is being detected already or no thread could be started.
    fn start_detection(self: &Arc<Self>, folder: PathBuf) -> Option<mpsc::Receiver<Detected>> {
        if !lock(&self.detecting).insert(folder.clone()) {
            return None;
        }
        let (sender, receiver) = mpsc::channel();
        let shared = Arc::downgrade(self);
        let detector = self.config.detector;
        let spawned = thread::Builder::new().name("termx-git".to_owned()).spawn({
            let folder = folder.clone();
            move || {
                let detected = detector(&folder);
                if let Some(shared) = shared.upgrade() {
                    lock(&shared.detecting).remove(&folder);
                    shared.apply_detected(&folder, &detected);
                }
                let _ = sender.send(detected);
            }
        });
        if let Err(error) = spawned {
            lock(&self.detecting).remove(&folder);
            debug!(error = %error, "the project of a folder could not be detected");
            return None;
        }
        Some(receiver)
    }

    /// The project of `folder`, if it is found within
    /// [`WorkspaceConfig::git_detect_budget`]. When it is not, the
    /// detection goes on in the background (see
    /// [`start_detection`](Self::start_detection)).
    fn detect_within(self: &Arc<Self>, folder: &Path) -> Option<Detected> {
        let receiver = self.start_detection(folder.to_owned())?;
        receiver.recv_timeout(self.config.git_detect_budget).ok()
    }

    /// Shows `detected` for the sessions shown in `folder`.
    fn apply_detected(&self, folder: &Path, detected: &Detected) {
        self.mutate(|state, mutation| {
            for entry in &mut state.entries {
                let session = &mut entry.session;
                // The folder may have changed while the disk was read.
                if session.effective_cwd() != folder {
                    continue;
                }
                if session.project != detected.project || session.git != detected.git {
                    session.project = detected.project.clone();
                    session.git.clone_from(&detected.git);
                    mutation.changes.session(&session.id);
                    mutation.persist = true;
                }
            }
        });
    }

    /// The configuration directory of Claude Code, when it can be told:
    /// see [`WorkspaceConfig::claude_dir_from_shell`]. Can wait for the
    /// shell the first time.
    fn claude_dir(&self) -> Option<PathBuf> {
        if let Some(dir) = &self.config.claude_dir {
            return Some(dir.clone());
        }
        if !self.config.claude_dir_from_shell {
            return None;
        }
        self.claude_dir
            .get_or_init(|| {
                let shell = lock(&self.launcher).shell().clone();
                shell.claude_config_dir(std::env::home_dir().as_deref())
            })
            .clone()
    }

    /// Applies what the programs of a start of the session reported about
    /// their status: see [`agent`](super::agent). News of a start that is
    /// not the current one is ignored.
    fn program_status(&self, key: &SessionKey, generation: u64, events: &[Event]) {
        self.mutate(|state, mutation| {
            let Ok(entry) = state.entry(key) else {
                return;
            };
            if entry.generation != generation || !entry.session.state.is_active() {
                return;
            }
            // The program of this session reported its status: a resume it
            // was asked for worked, and it speaks the protocol. Shell
            // prompts, resets and refused sequences say neither.
            if events
                .iter()
                .any(|event| matches!(event, Event::Status(Ok(_), _)))
            {
                entry.speaks_status = true;
                if let Some(launch) = &mut entry.launch {
                    launch.heard = true;
                }
            }
            entry.agent.apply_status(events, now_ms());
            if events
                .iter()
                .any(|event| matches!(event, Event::PromptStart))
            {
                // What the user types next is looked at when it prints.
                entry.sampling.after_prompt = true;
            }
            if entry.sync_agent() {
                mutation.changes.session(key);
            }
        });
        // The thread of the workspace watches the agents that need it.
        self.signals.wake();
    }

    /// Records what the script of a start said. A marker only ever
    /// improves the state: one that comes late clears the warning.
    fn launch_marker(&self, key: &SessionKey, generation: u64, marker: LaunchMarker) {
        self.mutate(|state, mutation| {
            let Ok(entry) = state.entry(key) else {
                return;
            };
            if entry.generation != generation {
                return;
            }
            let Some(launch) = &mut entry.launch else {
                return;
            };
            match marker {
                LaunchMarker::Exec => {
                    launch.confirmed = true;
                    if entry.session.warning.take().is_some() {
                        mutation.changes.session(key);
                    }
                }
                LaunchMarker::ClaudeMissing => {
                    if !launch.confirmed {
                        launch.claude_missing = true;
                    }
                }
            }
        });
    }

    /// Gives a warning to the sessions whose script has not said in time
    /// that it runs the command. Returns when the next one is due.
    fn flag_unconfirmed(&self, now: Instant) -> Option<Instant> {
        let timeout = self.config.launch_confirm_timeout;
        let waiting = lock(&self.state).entries.iter().any(|entry| {
            entry
                .launch
                .as_ref()
                .is_some_and(|launch| !launch.confirmed && !launch.claude_missing)
                && entry.session.warning.is_none()
        });
        if !waiting {
            return None;
        }
        self.mutate(|state, mutation| {
            let mut next: Option<Instant> = None;
            for entry in &mut state.entries {
                let Some(launch) = &entry.launch else {
                    continue;
                };
                if launch.confirmed || launch.claude_missing || entry.session.warning.is_some() {
                    continue;
                }
                let due = after(launch.started, timeout);
                if due > now {
                    next = Some(next.map_or(due, |next| next.min(due)));
                } else if entry.session.state.is_active() {
                    entry.session.warning = Some(LaunchFailure::launch_unconfirmed());
                    mutation.changes.session(&entry.session.id);
                }
            }
            next
        })
    }

    /// Degrades the agent states termx can no longer vouch for. Returns
    /// whether some agent is still to be watched.
    fn check_agents(&self) -> bool {
        let watched = lock(&self.state)
            .entries
            .iter()
            .any(|entry| entry.agent.needs_checks());
        if !watched {
            return false;
        }
        let now = now_ms();
        let running = self.config.process_running;
        let limit = self.config.working_silence_limit;
        self.mutate(|state, mutation| {
            let mut watched = false;
            for entry in &mut state.entries {
                if !entry.agent.needs_checks() {
                    continue;
                }
                // The output not passed on yet counts too.
                let output = entry
                    .session
                    .last_activity_at
                    .max(entry.activity.load(Ordering::Relaxed));
                entry.agent.check(now, output, limit, running);
                if entry.sync_agent() {
                    mutation.changes.session(&entry.session.id);
                }
                watched |= entry.agent.needs_checks();
            }
            watched
        })
    }

    /// Looks at the foreground process of the terminals that are due (see
    /// [`Entry::sample_due`]), outside the lock: the probe asks the
    /// terminals. Returns when the next one is due, if one printed
    /// something since it was last looked at.
    fn sample_identities(&self, now: Instant) -> Option<Instant> {
        let interval = self.config.identity_sample_interval;
        let probe = lock(&self.foreground_probe).clone()?;
        let due: Vec<(SessionKey, u64, u64, bool)> = {
            let mut state = lock(&self.state);
            state
                .entries
                .iter_mut()
                .filter(|entry| entry.sample_due(now, interval))
                .filter_map(|entry| {
                    let after_prompt = entry.sampling.after_prompt;
                    entry.sampling = Sampling {
                        last: Some(now),
                        ..Sampling::default()
                    };
                    Some((
                        entry.session.id.clone(),
                        entry.generation,
                        entry.session.terminal_id?,
                        after_prompt,
                    ))
                })
                .collect()
        };
        let seen: Vec<_> = due
            .into_iter()
            .filter_map(|(key, generation, terminal, after_prompt)| {
                probe(terminal)
                    .map(|foreground| (key, generation, terminal, after_prompt, foreground))
            })
            .collect();
        self.mutate(|state, mutation| {
            for (key, generation, terminal, after_prompt, foreground) in seen {
                let Ok(entry) = state.entry(&key) else {
                    continue;
                };
                if entry.generation != generation || entry.session.terminal_id != Some(terminal) {
                    continue;
                }
                entry.agent.sampled(foreground);
                // Still at the prompt (the user is typing): the command
                // that follows is looked at as soon as it prints.
                if after_prompt && foreground == Foreground::Shell {
                    entry.sampling.after_prompt = true;
                }
                if entry.sync_agent() {
                    mutation.changes.session(&key);
                }
            }
            // Never in the past: a deadline that is gone already would keep
            // the thread from sleeping.
            let soonest = after(Instant::now(), Duration::from_millis(10));
            state
                .entries
                .iter()
                .filter_map(|entry| entry.sample_deadline(interval))
                .min()
                .map(|deadline| deadline.max(soonest))
        })
    }

    /// Passes the activity on and writes the state file now.
    fn flush(&self) -> io::Result<bool> {
        *lock(&self.signals.save) = None;
        self.signals.urgent.store(false, Ordering::Release);
        self.signals.activity.store(false, Ordering::Release);
        self.flush_activity();
        self.save()
    }

    /// Writes the state file now, and records whether that worked: see
    /// [`PersistenceMode::Failing`]. A save that fails is tried again after
    /// [`SAVE_RETRY`].
    fn save(&self) -> io::Result<bool> {
        let _saving = lock(&self.saving);
        let persisted = lock(&self.state).persisted();
        let result = self.store.save(&persisted);
        let failing = result.as_ref().err().map(ToString::to_string);
        let started_failing = self.mutate(|state, mutation| {
            let next = match (&state.persistence, &failing) {
                (PersistenceMode::Primary, Some(reason)) => PersistenceMode::Failing {
                    reason: reason.clone(),
                    since: now_ms(),
                },
                (PersistenceMode::Failing { since, .. }, Some(reason)) => {
                    PersistenceMode::Failing {
                        reason: reason.clone(),
                        since: *since,
                    }
                }
                (PersistenceMode::Failing { .. }, None) => PersistenceMode::Primary,
                (other, _) => other.clone(),
            };
            let started = matches!(state.persistence, PersistenceMode::Primary)
                && matches!(next, PersistenceMode::Failing { .. });
            if next != state.persistence {
                state.persistence = next;
                mutation.changes.persistence = true;
            }
            started
        });
        if let Err(error) = &result {
            // Once per episode: the retries that follow are the same event.
            if started_failing {
                warn!(error = %error, "the workspace could not be saved; trying again");
            }
            self.signals.request_save_after(self.config.save_retry);
        }
        result
    }

    fn save_logged(&self) {
        if let Ok(true) = self.save() {
            debug!("workspace saved");
        }
    }
}

/// `instant` plus `duration`, or a day later when that cannot be
/// represented: an interval configured as "never" must not be a panic.
fn after(instant: Instant, duration: Duration) -> Instant {
    instant
        .checked_add(duration)
        .or_else(|| instant.checked_add(Duration::from_secs(24 * 60 * 60)))
        .unwrap_or(instant)
}

/// The thread that passes activity on, keeps the Git state current and
/// saves, each no more often than configured.
fn run_ticker(shared: &Arc<Shared>) {
    let signals = &shared.signals;
    let config = &shared.config;
    let mut last_activity: Option<Instant> = None;
    let mut last_git: Option<Instant> = None;
    let mut last_agents: Option<Instant> = None;
    let mut agents_watched = false;
    let due = |last: Option<Instant>, every: Duration, now: Instant| {
        last.is_none_or(|last| now.saturating_duration_since(last) >= every)
    };

    while !signals.stop.load(Ordering::Acquire) {
        signals.turns.fetch_add(1, Ordering::Relaxed);
        let now = Instant::now();

        let mut active = Vec::new();
        if signals.activity.load(Ordering::Acquire)
            && due(last_activity, config.activity_coalesce, now)
        {
            signals.activity.store(false, Ordering::Release);
            active = shared.flush_activity();
            last_activity = Some(now);
        }

        let requested = signals.git.swap(false, Ordering::AcqRel);
        if requested || due(last_git, config.git_poll_interval, now) {
            shared.refresh_git(None);
            last_git = Some(now);
        } else if !active.is_empty() {
            shared.refresh_git(Some(&active));
        }

        let save_at = |request: Option<(Instant, Instant)>| {
            request.map(|(first, last)| {
                after(last, config.save_debounce).min(after(first, config.save_max_wait))
            })
        };
        let save_due = {
            let mut save = lock(&signals.save);
            let mut retry = lock(&signals.retry);
            let due = signals.urgent.swap(false, Ordering::AcqRel)
                || save_at(*save)
                    .into_iter()
                    .chain(*retry)
                    .any(|deadline| deadline <= now);
            if due {
                *save = None;
                *retry = None;
            }
            due
        };
        if save_due {
            shared.save_logged();
        }

        // Closed sessions past the window are let go of.
        prune_closed(&mut lock(&shared.state).closed, now, config.reopen_window);

        let unconfirmed = shared.flag_unconfirmed(now);
        let sample_at = shared.sample_identities(now);

        // Cheap when no agent needs watching: one pass under the lock.
        if due(last_agents, config.agent_check_interval, now) {
            agents_watched = shared.check_agents();
            last_agents = Some(now);
        }

        // Sleep until the earliest thing that is due, or until woken.
        let mut wake = last_git.map_or(now, |last| after(last, config.git_poll_interval));
        if signals.activity.load(Ordering::Acquire) {
            wake =
                wake.min(last_activity.map_or(now, |last| after(last, config.activity_coalesce)));
        }
        if let Some(deadline) = save_at(*lock(&signals.save)) {
            wake = wake.min(deadline);
        }
        if let Some(deadline) = *lock(&signals.retry) {
            wake = wake.min(deadline);
        }
        if let Some(deadline) = unconfirmed {
            wake = wake.min(deadline);
        }
        if let Some(deadline) = sample_at {
            wake = wake.min(deadline);
        }
        // A report that needs watching wakes the thread (`report_hook`),
        // which then sees whether to come back.
        if agents_watched
            || lock(&shared.state)
                .entries
                .iter()
                .any(|e| e.agent.needs_checks())
        {
            wake =
                wake.min(last_agents.map_or(now, |last| after(last, config.agent_check_interval)));
        }
        if signals.git.load(Ordering::Acquire)
            || signals.stop.load(Ordering::Acquire)
            || signals.urgent.load(Ordering::Acquire)
        {
            continue;
        }
        let sleep = wake.saturating_duration_since(Instant::now());
        if !sleep.is_zero() {
            thread::park_timeout(sleep);
        }
    }
}

/// The sessions of the application. See the [module documentation](super).
///
/// Dropping the workspace [shuts it down](Self::shutdown).
pub struct Workspace {
    shared: Arc<Shared>,
    ticker: Mutex<Option<JoinHandle<()>>>,
}

impl Workspace {
    /// Opens the workspace: restores what the state file holds, as dormant
    /// sessions, and starts the thread that keeps it current.
    ///
    /// This never fails. When the state cannot be saved,
    /// [`persistence`](Self::persistence) says why, and the workspace works
    /// without remembering.
    #[must_use]
    pub fn open(config: WorkspaceConfig) -> Self {
        let (store, persisted) = match &config.state_dir {
            Some(dir) => Store::open_waiting(dir, config.lock_wait),
            None => (Store::in_memory(), PersistedState::default()),
        };

        let elevated_now = (config.elevated)();
        let entries: Vec<Entry> = persisted
            .sessions
            .into_iter()
            .map(|stored| {
                let command = match stored.kind {
                    SessionKind::Background => stored.command.clone(),
                    SessionKind::Claude | SessionKind::Shell => None,
                };
                let restored =
                    restored_resume(&stored.kind, command.as_deref(), elevated_now, &stored);
                let mut session = Session {
                    id: stored.id,
                    kind: stored.kind,
                    // Shown at once as it was; read again right away.
                    project: stored
                        .project
                        .unwrap_or_else(|| Project::folder(&stored.cwd)),
                    cwd: stored.cwd,
                    live_cwd: None,
                    command,
                    title: String::new(),
                    name: stored.name.and_then(|name| clean_title(&name, false)),
                    task_title: stored.task_title.and_then(|title| clean_task_title(&title)),
                    auto_title: stored
                        .auto_title
                        .and_then(|title| clean_title(&title, false)),
                    git: stored.git,
                    state: SessionState::Dormant,
                    terminal_id: None,
                    created_at: stored.created_at,
                    last_activity_at: stored.last_activity_at,
                    last_used_at: stored.last_used_at.unwrap_or(stored.created_at),
                    agent: None,
                    agent_id: None,
                    warning: None,
                    claude_session_id: stored
                        .claude_session_id
                        .filter(|id| is_valid_claude_session_id(id)),
                    previous_claude_session_id: stored
                        .previous_claude_session_id
                        .filter(|id| is_valid_claude_session_id(id)),
                    resume_args: restored.resume_args,
                    dropped_flags: restored.dropped_flags,
                    resume_block: restored.block,
                };
                session.refresh_title();
                let mut entry = Entry::new(session);
                entry.elevated = restored.elevated;
                entry
            })
            .collect();

        let mut layout = persisted.layout.unwrap_or_default();
        layout.sanitize(|key| entries.iter().any(|entry| entry.session.id == *key));
        let mut state = State {
            entries,
            project_order: persisted.project_order,
            layout,
            recent_folders: persisted.recent_folders,
            window: persisted.window,
            revision: 0,
            persistence: store.mode().clone(),
            closed: Vec::new(),
        };
        state.rank_new_projects();
        info!(
            sessions = state.entries.len(),
            saved = matches!(store.mode(), PersistenceMode::Primary),
            "workspace opened"
        );

        let signals = Arc::new(Signals::default());
        // The projects and branches that were restored may be out of date.
        signals.git.store(true, Ordering::Release);
        let shared = Arc::new(Shared {
            state: Mutex::new(state),
            hub: ChangeHub::default(),
            store,
            saving: Mutex::new(()),
            launcher: Mutex::new(config.launcher.clone()),
            config,
            signals,
            detecting: Mutex::default(),
            channel: Mutex::default(),
            hooks_installed: AtomicBool::new(false),
            claude_dir: OnceLock::new(),
            closed_ended: Condvar::new(),
            foreground_probe: Mutex::new(None),
        });

        let ticker = thread::Builder::new()
            .name("termx-workspace".to_owned())
            .spawn({
                let shared = Arc::clone(&shared);
                move || run_ticker(&shared)
            });
        let ticker = match ticker {
            Ok(ticker) => {
                // Set before anyone can ask for anything: a wake-up that
                // comes before the thread first sleeps is not lost.
                let _ = shared.signals.ticker.set(ticker.thread().clone());
                Some(ticker)
            }
            Err(error) => {
                warn!(error = %error, "the workspace thread could not be started; changes are only saved on exit");
                None
            }
        };
        spawn_restore_check(&shared);
        Self {
            shared,
            ticker: Mutex::new(ticker),
        }
    }

    /// Whether the workspace is saved, and why not when it is not.
    #[must_use]
    pub fn persistence(&self) -> PersistenceMode {
        lock(&self.shared.state).persistence.clone()
    }

    /// The path of the state file, when the workspace has a directory.
    #[must_use]
    pub fn state_file(&self) -> Option<PathBuf> {
        self.shared.store.path()
    }

    /// Builds the commands of the sessions.
    #[must_use]
    pub fn launcher(&self) -> Launcher {
        lock(&self.shared.launcher).clone()
    }

    /// Builds the commands of the sessions started from now on with
    /// `launcher`: the configuration changed the shell or the grace period.
    /// Sessions that run keep theirs.
    pub fn set_launcher(&self, launcher: Launcher) {
        *lock(&self.shared.launcher) = launcher;
    }

    /// Everything a frontend needs to draw the workspace.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        let state = lock(&self.shared.state);
        Snapshot {
            revision: state.revision,
            sessions: state
                .entries
                .iter()
                .map(|entry| entry.session.clone())
                .collect(),
            projects: state.projects(),
            layout: state.layout.clone(),
            recent_folders: state.recent_folders.clone(),
            persistence: state.persistence.clone(),
        }
    }

    /// The current values of what `changes` says has changed.
    #[must_use]
    pub fn delta(&self, changes: &ChangeSet) -> Delta {
        let state = lock(&self.shared.state);
        let mut removed: Vec<SessionKey> = changes.removed.iter().cloned().collect();
        let mut sessions = Vec::new();
        for key in &changes.sessions {
            match state.entries.iter().find(|entry| entry.session.id == *key) {
                Some(entry) => sessions.push(entry.session.clone()),
                // Removed since: say so, in case that news is still on its
                // way.
                None if !removed.contains(key) => removed.push(key.clone()),
                None => {}
            }
        }
        Delta {
            revision: state.revision,
            sessions,
            removed,
            session_order: changes.session_order.then(|| {
                state
                    .entries
                    .iter()
                    .map(|entry| entry.session.id.clone())
                    .collect()
            }),
            projects: changes.projects.then(|| state.projects()),
            layout: changes.layout.then(|| state.layout.clone()),
            recent_folders: changes.recent_folders.then(|| state.recent_folders.clone()),
            persistence: changes.persistence.then(|| state.persistence.clone()),
        }
    }

    /// Subscribes to the changes of the workspace. See
    /// [`notify`](super::notify). Read [`delta`](Self::delta) for each
    /// change set received.
    ///
    /// To start a frontend without missing a change, subscribe first and
    /// take the [`snapshot`](Self::snapshot) second.
    #[must_use]
    pub fn subscribe(&self) -> Subscription {
        self.shared.hub.subscribe()
    }

    /// The session with this key, as it is now.
    #[must_use]
    pub fn session(&self, key: &SessionKey) -> Option<Session> {
        lock(&self.shared.state)
            .entries
            .iter()
            .find(|entry| entry.session.id == *key)
            .map(|entry| entry.session.clone())
    }

    /// Creates a session, in the [`Starting`](SessionState::Starting)
    /// state: start it with [`begin_launch`](Self::begin_launch). Its
    /// folder becomes the most recent of the recent folders.
    ///
    /// This reads the disk to find the project of the folder: do not call
    /// it from a thread that must stay responsive.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::InvalidFolder`], [`WorkspaceError::FolderNotFound`]
    /// and, for a background session, [`WorkspaceError::InvalidCommand`].
    pub fn create_session(&self, new: NewSession) -> Result<Session, WorkspaceError> {
        if !new.cwd.is_absolute() || new.cwd.to_str().is_none() {
            return Err(WorkspaceError::InvalidFolder);
        }
        if !new.cwd.is_dir() {
            return Err(WorkspaceError::FolderNotFound(new.cwd));
        }
        let command = match new.kind {
            SessionKind::Background => {
                let command = new.command.as_deref().map(str::trim).unwrap_or_default();
                let valid = !command.is_empty()
                    && command.len() <= MAX_COMMAND_BYTES
                    && !command.chars().any(|c| c.is_control() && c != '\t');
                if !valid {
                    return Err(WorkspaceError::InvalidCommand);
                }
                Some(command.to_owned())
            }
            SessionKind::Claude | SessionKind::Shell => None,
        };
        let filtered = match new.kind {
            SessionKind::Claude => {
                resume::check_arguments(&new.claude_args)?;
                filter_resume_args(&new.claude_args)
            }
            SessionKind::Shell | SessionKind::Background if new.claude_args.is_empty() => {
                resume::FilteredArgs::default()
            }
            SessionKind::Shell | SessionKind::Background => {
                return Err(InvalidArguments::Invalid.into());
            }
        };
        let elevated = match new.kind {
            SessionKind::Shell => false,
            SessionKind::Claude => (self.shared.config.elevated)(),
            SessionKind::Background => {
                (self.shared.config.elevated)()
                    || command.as_deref().and_then(elevation_of).is_some()
            }
        };
        let detected = self
            .shared
            .detect_within(&new.cwd)
            .unwrap_or_else(|| Detected {
                project: Project::folder(&new.cwd),
                git: None,
            });
        let now = now_ms();
        let mut session = Session {
            id: SessionKey::generate(),
            kind: new.kind,
            cwd: new.cwd,
            live_cwd: None,
            command,
            title: String::new(),
            name: new.name.and_then(|name| clean_title(&name, false)),
            task_title: None,
            auto_title: None,
            project: detected.project,
            git: detected.git,
            state: SessionState::Starting,
            terminal_id: None,
            created_at: now,
            last_activity_at: now,
            last_used_at: now,
            agent: None,
            agent_id: None,
            warning: None,
            claude_session_id: None,
            previous_claude_session_id: None,
            resume_args: filtered.kept,
            dropped_flags: filtered.dropped,
            resume_block: None,
        };
        session.refresh_title();
        info!(session = %session.id, kind = ?session.kind, "session created");
        let launch_args = (!new.claude_args.is_empty()).then_some(new.claude_args);

        Ok(self.shared.mutate(|state, mutation| {
            if new.show {
                let focused = state.layout.focused();
                // The focused pane always exists.
                let _ = state.layout.show(focused, Some(session.id.clone()));
                mutation.changes.layout = true;
            }
            state.recent_folders.retain(|folder| *folder != session.cwd);
            state.recent_folders.insert(0, session.cwd.clone());
            state.recent_folders.truncate(MAX_RECENT_FOLDERS);
            mutation.changes.recent_folders = true;
            mutation.changes.session(&session.id);
            mutation.changes.session_order = true;
            mutation.persist_now = true;
            let mut entry = Entry::new(session);
            entry.launch_args = launch_args;
            entry.elevated = elevated;
            let session = entry.session.clone();
            state.entries.push(entry);
            session
        }))
    }

    /// Creates another Claude Code session in the folder `key` was created
    /// in, without asking anything: "one more in the same project".
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::UnknownSession`], and those of
    /// [`create_session`](Self::create_session).
    pub fn create_sibling(&self, key: &SessionKey) -> Result<Session, WorkspaceError> {
        let cwd = self
            .session(key)
            .ok_or_else(|| WorkspaceError::UnknownSession(key.clone()))?
            .cwd;
        self.create_session(NewSession::new(SessionKind::Claude, cwd))
    }

    /// Gives a session a name, which is shown instead of any automatic
    /// title from then on. `None`, or a name with nothing to show, removes
    /// the name: the automatic title shows again.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::UnknownSession`].
    pub fn rename_session(
        &self,
        key: &SessionKey,
        name: Option<&str>,
    ) -> Result<(), WorkspaceError> {
        let name = name.and_then(|name| clean_title(name, false));
        self.shared.mutate(|state, mutation| {
            let session = &mut state.entry(key)?.session;
            if session.name != name {
                // A name of the user replaces the title of the task: the
                // task title would show again, stale, once the name is
                // cleared.
                if name.is_some() {
                    session.task_title = None;
                }
                session.name = name;
                session.refresh_title();
                mutation.changes.session(key);
                mutation.persist_now = true;
            }
            Ok(())
        })
    }

    /// The project of `folder`, as a session created there has it: found
    /// now, on this thread, by the detector of the workspace, and nothing
    /// is shown from it. It reads the disk: do not call it from a thread
    /// that must stay responsive.
    #[must_use]
    pub fn project_of(&self, folder: &Path) -> Project {
        (self.shared.config.detector)(folder).project
    }

    /// Gives a session the title of the task Claude Code works on in it, or
    /// removes it (`None`, or a title with nothing to show). Refused while
    /// the user named the session: a name of the user is never replaced.
    /// The title is cleaned as a name is, and cut at
    /// [`MAX_TASK_TITLE_CHARS`](super::MAX_TASK_TITLE_CHARS) characters.
    ///
    /// Returns the session as it is now, and whether the title was set
    /// (`false` when the user named it).
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::UnknownSession`].
    pub fn set_task_title(
        &self,
        key: &SessionKey,
        title: Option<&str>,
    ) -> Result<(Session, bool), WorkspaceError> {
        let title = title.and_then(clean_task_title);
        self.shared.mutate(|state, mutation| {
            let session = &mut state.entry(key)?.session;
            if session.name.is_some() {
                return Ok((session.clone(), false));
            }
            if session.task_title != title {
                session.task_title = title;
                session.refresh_title();
                mutation.changes.session(key);
                mutation.persist = true;
            }
            Ok((session.clone(), true))
        })
    }

    /// Records the title a program set for its terminal (OSC 0 and 2), as
    /// observed by the frontend. It becomes the title of the session
    /// unless the user named it: a name is never overwritten.
    ///
    /// The status mark Claude Code animates in front of its title is
    /// dropped, so reporting every frame of it costs nothing. An empty
    /// title removes the automatic title.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::UnknownSession`].
    pub fn report_title(&self, key: &SessionKey, title: &str) -> Result<(), WorkspaceError> {
        let title = clean_title(title, true);
        self.shared.mutate(|state, mutation| {
            let session = &mut state.entry(key)?.session;
            if session.auto_title != title {
                session.auto_title = title;
                session.refresh_title();
                mutation.changes.session(key);
                mutation.persist = true;
            }
            Ok(())
        })
    }

    /// Records the folder a program says it is in (OSC 7), as observed by
    /// the frontend: a `file://` URL or a plain path. The project and the
    /// branch of the session follow it. A report that is not an existing
    /// local folder is ignored; returns whether it was used.
    ///
    /// This reads the disk: do not call it from a thread that must stay
    /// responsive.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::UnknownSession`].
    pub fn report_cwd(&self, key: &SessionKey, reported: &str) -> Result<bool, WorkspaceError> {
        let current = self
            .session(key)
            .ok_or_else(|| WorkspaceError::UnknownSession(key.clone()))?;
        let Some(folder) = parse_reported_cwd(reported).filter(|folder| folder.is_dir()) else {
            return Ok(false);
        };
        if current.live_cwd.as_ref() == Some(&folder) {
            return Ok(true);
        }
        // When the folder takes too long to read, its project is shown
        // once the detection ends.
        let detected = self.shared.detect_within(&folder);
        self.shared.mutate(|state, mutation| {
            let session = &mut state.entry(key)?.session;
            // Only a running program has a folder to report.
            if !session.state.is_active() {
                return Ok(false);
            }
            session.live_cwd = Some(folder);
            mutation.changes.session(key);
            if let Some(detected) = detected
                && (session.project != detected.project || session.git != detected.git)
            {
                session.project = detected.project;
                session.git = detected.git;
                mutation.persist = true;
            }
            Ok(true)
        })
    }

    /// Records the identifier Claude Code gave the conversation of a
    /// session, with which it is resumed, or forgets it.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::UnknownSession`] and
    /// [`WorkspaceError::InvalidClaudeSessionId`].
    pub fn set_claude_session_id(
        &self,
        key: &SessionKey,
        id: Option<&str>,
    ) -> Result<(), WorkspaceError> {
        if id.is_some_and(|id| !is_valid_claude_session_id(id)) {
            return Err(WorkspaceError::InvalidClaudeSessionId);
        }
        self.shared.mutate(|state, mutation| {
            let session = &mut state.entry(key)?.session;
            if session.claude_session_id.as_deref() != id {
                session.claude_session_id = id.map(str::to_owned);
                mutation.changes.session(key);
                mutation.persist_now = true;
            }
            Ok(())
        })
    }

    /// Gives every session started from now on the address and the ticket
    /// of the socket the hooks of Claude Code report to
    /// ([`termx_protocol::ENV_VARIABLES`]), or stops doing so. Sessions
    /// that run already keep what they were started with.
    pub fn set_agent_channel(&self, channel: Option<AgentChannel>) {
        *lock(&self.shared.channel) = channel;
    }

    /// Sets what tells the foreground process of a terminal, to know which
    /// agent runs in a shell session (see
    /// [`agent_identity`](crate::agent_identity)). Without one, only the
    /// hooks, `OSC 7501` and the kind of a session say it.
    pub fn set_foreground_probe(&self, probe: Option<ForegroundProbe>) {
        *lock(&self.shared.foreground_probe) = probe;
        self.shared.signals.wake();
    }

    /// Applies what a hook of Claude Code reported for the session `key`:
    /// see [`agent`](super::agent). The identifier of a conversation that
    /// becomes the one the session follows is saved at once, so that the
    /// session resumes it.
    ///
    /// A report for a session that does not run is ignored: it comes from
    /// a process of a terminal that is gone.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::UnknownSession`] when no session has this key.
    pub fn report_hook(
        &self,
        key: &SessionKey,
        event: &HookEvent,
    ) -> Result<HookOutcome, WorkspaceError> {
        let now = now_ms();
        let outcome = self.shared.mutate(|state, mutation| {
            let entry = state.entry(key)?;
            if !entry.session.state.is_active() {
                return Ok::<_, WorkspaceError>(HookOutcome::Ignored);
            }
            if let Some(launch) = &mut entry.launch {
                launch.heard = true;
            }
            let applied = entry.agent.apply_hook(event, now);
            let mut outcome = HookOutcome::Ignored;
            if entry.sync_agent() {
                mutation.changes.session(key);
            }
            if applied.changed {
                outcome = HookOutcome::Applied;
            }
            if let Some(id) = applied
                .conversation
                .filter(|id| is_valid_claude_session_id(id))
                && entry.session.claude_session_id.as_deref() != Some(id.as_str())
            {
                entry.session.claude_session_id = Some(id);
                mutation.changes.session(key);
                mutation.persist_now = true;
                outcome = HookOutcome::Applied;
            }
            Ok(outcome)
        })?;
        // The thread of the workspace watches the agents that need it.
        self.shared.signals.wake();
        Ok(outcome)
    }

    /// Records what was typed in the terminal of the session `key`, as far
    /// as the agent state and the last use go: an answer to a permission
    /// prompt ([`agent::is_answer`]) ends the wait at once, rather than when
    /// the approved tool has run, which can be minutes later, and a key
    /// pressed ([`agent::is_user_presence`]) means a `done` or an `error`
    /// was seen. A key the [`User`](InputOrigin::User) pressed also uses
    /// the session ([`Session::last_used_at`], at most once every
    /// [`USE_COALESCE`]); what the terminal answers on its own never does.
    /// Cheap: call it for every write. Unknown sessions are ignored.
    pub fn report_input(&self, key: &SessionKey, input: &[u8], origin: InputOrigin) {
        let presence = agent::is_user_presence(input);
        if !agent::is_answer(input) && !presence {
            return;
        }
        let now = now_ms();
        self.shared.mutate(|state, mutation| {
            let Ok(entry) = state.entry(key) else {
                return;
            };
            entry.agent.user_input(input, now);
            if entry.sync_agent() {
                mutation.changes.session(key);
            }
            if presence && origin == InputOrigin::User {
                entry.used(now, Some(USE_COALESCE), mutation);
            }
        });
    }

    /// Moves a session just before the session `before` in the order of
    /// the sessions, or to the end.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::UnknownSession`] for either key.
    pub fn reorder_session(
        &self,
        key: &SessionKey,
        before: Option<&SessionKey>,
    ) -> Result<(), WorkspaceError> {
        self.shared.mutate(|state, mutation| {
            let from = state.position(key)?;
            if let Some(before) = before {
                state.position(before)?;
            }
            if before == Some(key) {
                return Ok(());
            }
            let order_before: Vec<SessionKey> =
                state.entries.iter().map(|e| e.session.id.clone()).collect();
            let entry = state.entries.remove(from);
            let to = match before {
                Some(before) => state.position(before)?,
                None => state.entries.len(),
            };
            state.entries.insert(to, entry);
            if state
                .entries
                .iter()
                .map(|e| &e.session.id)
                .ne(order_before.iter())
            {
                mutation.changes.session_order = true;
                mutation.persist_now = true;
            }
            Ok(())
        })
    }

    /// Moves a project just before the project `before` in the order of
    /// the projects, or to the end.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::UnknownProject`] for either key, when no session
    /// belongs to it.
    pub fn reorder_project(&self, key: &str, before: Option<&str>) -> Result<(), WorkspaceError> {
        self.shared.mutate(|state, mutation| {
            let in_use = |wanted: &str| state.projects().iter().any(|p| p.key == wanted);
            if !in_use(key) || before.is_some_and(|before| !in_use(before)) {
                return Err(WorkspaceError::UnknownProject);
            }
            if before == Some(key) {
                return Ok(());
            }
            state.rank_new_projects();
            state.project_order.retain(|other| other != key);
            let to = before
                .and_then(|before| state.project_order.iter().position(|k| k == before))
                .unwrap_or(state.project_order.len());
            state.project_order.insert(to, key.to_owned());
            // `mutate` notices whether the order of the projects changed.
            mutation.persist_now = true;
            Ok(())
        })
    }

    /// Gives the sessions and the projects a new order at once: those
    /// named, in the order named, then the others in the order they had.
    /// Keys that name nothing are ignored. This is how the sidebar keeps
    /// the order it shows when it stops sorting by use (see
    /// [`order`](super::order)).
    pub fn set_order(&self, sessions: &[SessionKey], projects: &[String]) {
        self.shared.mutate(|state, mutation| {
            let before: Vec<SessionKey> =
                state.entries.iter().map(|e| e.session.id.clone()).collect();
            let rank = |key: &SessionKey| {
                sessions
                    .iter()
                    .position(|named| named == key)
                    .unwrap_or(usize::MAX)
            };
            // Stable: the sessions not named keep their order, after the others.
            state.entries.sort_by_key(|entry| rank(&entry.session.id));
            if state
                .entries
                .iter()
                .map(|e| &e.session.id)
                .ne(before.iter())
            {
                mutation.changes.session_order = true;
                mutation.persist_now = true;
            }
            state.rank_new_projects();
            let project_rank = |key: &String| {
                projects
                    .iter()
                    .position(|named| named == key)
                    .unwrap_or(usize::MAX)
            };
            let projects_before = state.project_order.clone();
            state.project_order.sort_by_key(project_rank);
            if state.project_order != projects_before {
                // `mutate` notices whether the order of the projects changed.
                mutation.persist_now = true;
            }
        });
    }

    /// Stops a session without removing it: it becomes
    /// [`Dormant`](SessionState::Dormant), keeps its place, its name and
    /// its conversation, and can be started again, fresh or resuming.
    /// Returns the terminal it was running in, which the caller must close;
    /// `None` for a session that was not running, which is left as it is.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::UnknownSession`].
    pub fn stop_session(&self, key: &SessionKey) -> Result<Option<u64>, WorkspaceError> {
        let (terminal, moved) = self.shared.mutate(|state, mutation| {
            let entry = state.entry(key)?;
            if !entry.session.state.is_active() {
                return Ok::<_, WorkspaceError>((None, false));
            }
            // Whatever the old terminal still reports is not news.
            entry.generation += 1;
            entry.launch = None;
            entry.reset_agent();
            entry.session.warning = None;
            entry.session.state = SessionState::Dormant;
            let terminal = entry.session.terminal_id.take();
            mutation.changes.session(key);
            Ok((terminal, entry.session.live_cwd.take().is_some()))
        })?;
        if moved {
            self.refresh_git();
        }
        info!(session = %key, "session stopped");
        Ok(terminal)
    }

    /// Removes a session that is not running, for good, and empties the
    /// pane that showed it. To end a running one at the same time, use
    /// [`close_session`](Self::close_session).
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::UnknownSession`], and
    /// [`WorkspaceError::SessionRunning`] for a session that is starting
    /// or running, which is left as it is.
    pub fn remove_session(&self, key: &SessionKey) -> Result<(), WorkspaceError> {
        let session = self
            .session(key)
            .ok_or_else(|| WorkspaceError::UnknownSession(key.clone()))?;
        if session.state.is_active() {
            return Err(WorkspaceError::SessionRunning(key.clone()));
        }
        self.remove_if(key, |session| !session.state.is_active())
            .map(|_| ())
    }

    /// Removes a session for good, and empties the pane that showed it.
    /// Returns the terminal it was running in, which the caller must
    /// close.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::UnknownSession`].
    pub fn close_session(&self, key: &SessionKey) -> Result<Option<u64>, WorkspaceError> {
        self.remove_if(key, |_| true)
    }

    /// Removes the session `key` if `allowed` says so, under the lock.
    fn remove_if(
        &self,
        key: &SessionKey,
        allowed: impl FnOnce(&Session) -> bool,
    ) -> Result<Option<u64>, WorkspaceError> {
        let window = self.shared.config.reopen_window;
        let terminal = self.shared.mutate(|state, mutation| {
            let position = state.position(key)?;
            if !allowed(&state.entries[position].session) {
                return Err(WorkspaceError::SessionRunning(key.clone()));
            }
            let pane = state.layout.pane_of(key);
            let entry = state.entries.remove(position);
            if state.layout.remove_session(key) {
                mutation.changes.layout = true;
            }
            mutation.changes.removed.insert(key.clone());
            mutation.changes.session_order = true;
            mutation.persist_now = true;
            let mut entry = entry;
            let terminal = entry.session.terminal_id;
            // The flags of a first start are never used again, and what its
            // agent did ended with it. Its launch is kept: an exit reported
            // while its terminal is being closed still judges a resume.
            entry.launch_args = None;
            entry.reset_agent();
            let now = Instant::now();
            state.closed.push(Closed {
                closing: terminal.is_some(),
                next: state
                    .entries
                    .get(position)
                    .map(|next| next.session.id.clone()),
                previous: position
                    .checked_sub(1)
                    .and_then(|index| state.entries.get(index))
                    .map(|previous| previous.session.id.clone()),
                index: position,
                pane,
                at: now,
                entry,
            });
            prune_closed(&mut state.closed, now, window);
            Ok::<_, WorkspaceError>(terminal)
        })?;
        info!(session = %key, "session removed");
        Ok(terminal)
    }

    /// Puts back a session closed less than [`REOPEN_WINDOW`] ago: `key`,
    /// or the one closed last when `None`. It comes back where it was in
    /// the order of the sessions, with its name, folder, kind and
    /// conversation, shown in the pane that showed it if that pane is still
    /// there and empty, else in the focused pane, which gets the focus.
    ///
    /// Its process ended when it was closed: it comes back
    /// [`Dormant`](SessionState::Dormant), to be started with
    /// [`begin_launch`](Self::begin_launch) in [`LaunchMode::Resume`],
    /// under the same rules as a session restored from the last run (see
    /// [`resume`]): the launch flags given for its first start are not
    /// replayed, and an elevated command is never started again.
    ///
    /// A session whose terminal is still being closed is waited for, at
    /// most [`REOPEN_WAIT`]: its process must be gone before the session
    /// starts again, so that two of its Claude Code never write the same
    /// conversation.
    ///
    /// Returns the session, or `None` when there is none to reopen.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::SessionClosing`] when the process of the session
    /// is still not gone after [`REOPEN_WAIT`]. It stays closed, and can be
    /// reopened later.
    pub fn reopen_closed(
        &self,
        key: Option<&SessionKey>,
    ) -> Result<Option<Session>, WorkspaceError> {
        let window = self.shared.config.reopen_window;
        // The one to reopen, once its process is gone.
        let target = {
            let mut state = lock(&self.shared.state);
            prune_closed(&mut state.closed, Instant::now(), window);
            let Some(target) = (match key {
                Some(key) => state
                    .closed
                    .iter()
                    .rev()
                    .find(|closed| closed.entry.session.id == *key),
                None => state.closed.last(),
            })
            .map(|closed| closed.entry.session.id.clone()) else {
                return Ok(None);
            };
            let closing = |state: &mut State| {
                state
                    .closed
                    .iter()
                    .any(|closed| closed.entry.session.id == target && closed.closing)
            };
            let (state, _) = self
                .shared
                .closed_ended
                .wait_timeout_while(state, self.shared.config.reopen_wait, closing)
                .unwrap_or_else(PoisonError::into_inner);
            let still = state
                .closed
                .iter()
                .any(|closed| closed.entry.session.id == target && closed.closing);
            drop(state);
            if still {
                warn!(session = %target, "a closed session is not reopened: its process is still being ended");
                return Err(WorkspaceError::SessionClosing(target));
            }
            target
        };
        let reopened = self.shared.mutate(|state, mutation| {
            let index = state
                .closed
                .iter()
                .rposition(|closed| closed.entry.session.id == target)?;
            let closed = state.closed.remove(index);
            let id = closed.entry.session.id.clone();
            // Keys are never reused; a session with this one is not it.
            if state.position(&id).is_ok() {
                return None;
            }
            let at = |key: &SessionKey| {
                state
                    .entries
                    .iter()
                    .position(|entry| entry.session.id == *key)
            };
            let position = closed
                .next
                .as_ref()
                .and_then(at)
                .or_else(|| closed.previous.as_ref().and_then(at).map(|index| index + 1))
                .unwrap_or_else(|| closed.index.min(state.entries.len()));
            let entry = closed.entry.revive();
            let session = entry.session.clone();
            state.entries.insert(position, entry);
            let pane = closed
                .pane
                .filter(|pane| matches!(state.layout.session_of(*pane), Ok(None)))
                .unwrap_or_else(|| state.layout.focused());
            // The pane exists: it is the focused one, or was just looked at.
            let _ = state.layout.show(pane, Some(id.clone()));
            let _ = state.layout.focus(pane);
            mutation.changes.layout = true;
            mutation.changes.session(&id);
            mutation.changes.session_order = true;
            mutation.persist_now = true;
            Some(session)
        });
        if let Some(session) = &reopened {
            info!(session = %session.id, kind = ?session.kind, "closed session reopened");
            self.see_focused(true);
        }
        Ok(reopened)
    }

    /// Records that the terminal of the closed session `key` was closed
    /// (its process is gone, and with it any report of its exit): from now
    /// on it can be reopened at once. See [`reopen_closed`](Self::reopen_closed).
    pub fn closed_terminal_ended(&self, key: &SessionKey) {
        let mut state = lock(&self.shared.state);
        for closed in &mut state.closed {
            if closed.entry.session.id == *key {
                closed.closing = false;
            }
        }
        drop(state);
        self.shared.closed_ended.notify_all();
    }

    /// Prepares the start of a session and returns what to run. The
    /// session becomes [`Starting`](SessionState::Starting); report what
    /// follows with [`terminal_started`](Self::terminal_started),
    /// [`terminal_exited`](Self::terminal_exited) or
    /// [`launch_failed`](Self::launch_failed).
    ///
    /// A session that is running is restarted: close the terminal named by
    /// [`Launch::previous_terminal`].
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::UnknownSession`], and [`WorkspaceError::Launch`]
    /// when there is nothing to run, typically because the folder is gone.
    /// In that case a session that was not running becomes
    /// [`Exited`](SessionState::Exited) with that failure, so that its
    /// pane can say why; one that was running is left running.
    pub fn begin_launch(
        &self,
        key: &SessionKey,
        mode: LaunchMode,
    ) -> Result<Launch, WorkspaceError> {
        let (session, first, elevated, launch_args, generation, forced) = {
            let state = lock(&self.shared.state);
            let entry = state
                .entries
                .iter()
                .find(|entry| entry.session.id == *key)
                .ok_or_else(|| WorkspaceError::UnknownSession(key.clone()))?;
            // Created in this run and never started yet, or whose first
            // start failed before anything ran (its flags are still there).
            let first = entry.launch_args.is_some()
                || (entry.generation == 0 && entry.session.state == SessionState::Starting);
            (
                entry.session.clone(),
                first,
                entry.elevated,
                entry.launch_args.clone(),
                entry.generation,
                entry.force_resume,
            )
        };
        // Reads the disk for the conversation: outside the lock.
        if let Some(block) = self.refusal(&session, mode, first, elevated, forced) {
            self.shared.mutate(|state, mutation| {
                // Not if the session was started meanwhile: the reason was
                // about what it was then.
                if let Ok(entry) = state.entry(key)
                    && entry.generation == generation
                    && entry.session.resume_block.as_ref() != Some(&block)
                {
                    entry.session.resume_block = Some(block.clone());
                    mutation.changes.session(key);
                    mutation.persist_now = block.is_remembered();
                }
            });
            info!(session = %key, "session not started again: {}", block_kind(&block));
            return Err(WorkspaceError::ResumeBlocked(block));
        }
        let claude_args = match (first, launch_args) {
            (true, Some(args)) => args,
            _ => session.resume_args.clone(),
        };
        let launcher = self.launcher();
        let token = launcher
            .uses_markers(session.kind)
            .then(LaunchToken::generate);
        // Checks that the folder exists: outside the lock.
        let channel = lock(&self.shared.channel).clone();
        let command = launcher
            .command(&LaunchRequest {
                kind: session.kind,
                cwd: &session.cwd,
                command: session.command.as_deref(),
                claude_session_id: session.claude_session_id.as_deref(),
                claude_args: match session.kind {
                    SessionKind::Claude => &claude_args,
                    SessionKind::Shell | SessionKind::Background => &[],
                },
                mode,
                token: token.as_ref(),
            })
            .map(|command| with_agent_channel(command, key, channel.as_ref()));

        let launch = self.shared.mutate(|state, mutation| {
            let entry = state.entry(key)?;
            match command {
                Ok(command) => {
                    entry.generation += 1;
                    let previous_terminal = entry.session.terminal_id.take();
                    entry.session.live_cwd = None;
                    entry.session.state = SessionState::Starting;
                    entry.session.warning = None;
                    entry.session.last_activity_at = now_ms();
                    entry.reset_agent();
                    entry.launch = token.as_ref().map(|_| Tracked {
                        started: Instant::now(),
                        confirmed: false,
                        claude_missing: false,
                        resume: entry.session.kind == SessionKind::Claude
                            && mode == LaunchMode::Resume,
                        // The hooks only report when the plugin is
                        // installed; a socket alone is not enough. Or the
                        // Claude Code of this very session reported its
                        // status in an earlier start: it does again. What
                        // other terminals report says nothing about it.
                        signal_expected: channel.is_some()
                            && self.shared.hooks_installed.load(Ordering::Acquire)
                            || entry.speaks_status,
                        started_at: std::time::SystemTime::now(),
                        heard: false,
                    });
                    if mode == LaunchMode::Resume {
                        entry.force_resume = false;
                    }
                    entry.launch_args = None;
                    match &entry.session.resume_block {
                        // The folder is there.
                        Some(ResumeBlock::FolderMissing { .. }) => {
                            entry.session.resume_block = None;
                        }
                        // A new conversation, in place of the one that is
                        // gone: the next resume carries on with it
                        // (`--continue`), never with the old one, which is
                        // kept to be found again.
                        Some(
                            ResumeBlock::ResumeFailed { .. }
                            | ResumeBlock::ConversationNotFound { .. },
                        ) if mode == LaunchMode::Fresh => {
                            entry.session.resume_block = None;
                            if let Some(old) = entry.session.claude_session_id.take() {
                                entry.session.previous_claude_session_id = Some(old);
                            }
                            mutation.persist_now = true;
                        }
                        _ => {}
                    }
                    mutation.changes.session(key);
                    Ok(Launch {
                        command,
                        generation: entry.generation,
                        previous_terminal,
                        token,
                    })
                }
                Err(failure) => {
                    if entry.session.terminal_id.is_none() {
                        entry.generation += 1;
                        entry.launch = None;
                        entry.reset_agent();
                        entry.session.warning = None;
                        entry.session.state = SessionState::Exited {
                            code: None,
                            signal: None,
                            failure: Some(failure.clone()),
                        };
                        mutation.changes.session(key);
                    }
                    Err(WorkspaceError::Launch(failure))
                }
            }
        });
        // The ticker watches for a confirmation that does not come.
        self.shared.signals.wake();
        if launch.is_ok() && session.live_cwd.is_some() {
            // The project shown was that of a folder the session has left.
            self.refresh_git();
        }
        launch
    }

    /// Why the session must not be started in `mode`, if it must not. See
    /// [`resume`]. `first` is the first start of a session created in
    /// this run, which runs what the user just asked for.
    fn refusal(
        &self,
        session: &Session,
        mode: LaunchMode,
        first: bool,
        elevated: bool,
        forced: bool,
    ) -> Option<ResumeBlock> {
        if first {
            return None;
        }
        let elevated_now = (self.shared.config.elevated)();
        match session.kind {
            SessionKind::Shell => None,
            // Starting it again from scratch runs the same command.
            SessionKind::Background if elevated => Some(ResumeBlock::elevated(
                session.command.as_deref().and_then(elevation_of).as_deref(),
            )),
            SessionKind::Background => elevated_now.then(ResumeBlock::elevated_now),
            SessionKind::Claude if mode == LaunchMode::Fresh => None,
            SessionKind::Claude => {
                if elevated {
                    return Some(ResumeBlock::elevated(None));
                }
                if elevated_now {
                    return Some(ResumeBlock::elevated_now());
                }
                // The user asked to try once more.
                if forced {
                    return None;
                }
                if let Some(
                    block @ (ResumeBlock::ResumeFailed { .. }
                    | ResumeBlock::ConversationNotFound { .. }),
                ) = &session.resume_block
                {
                    return Some(block.clone());
                }
                let id = session.claude_session_id.as_deref()?;
                let dir = self.shared.claude_dir()?;
                (conversation_on_disk(&dir, &session.cwd, id) == Some(false))
                    .then(ResumeBlock::conversation_not_found)
            }
        }
    }

    /// Takes away the reason a session is not resumed, when it is one the
    /// user may overrule (a resume that failed, a conversation that seems
    /// gone), for the next resume only: "Try resuming anyway". Returns
    /// whether there was one. An elevated session cannot be overruled.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::UnknownSession`].
    pub fn retry_resume(&self, key: &SessionKey) -> Result<bool, WorkspaceError> {
        self.shared.mutate(|state, mutation| {
            let entry = state.entry(key)?;
            let overruled = matches!(
                entry.session.resume_block,
                Some(ResumeBlock::ResumeFailed { .. } | ResumeBlock::ConversationNotFound { .. })
            );
            if overruled {
                entry.session.resume_block = None;
                entry.force_resume = true;
                mutation.changes.session(key);
                mutation.persist_now = true;
                info!(session = %key, "resuming anyway, once");
            }
            Ok(overruled)
        })
    }

    /// Says whether the hooks of the termx plugin are installed and
    /// enabled in Claude Code, so that a Claude Code that resumed reports
    /// in. Without them, or a terminal that reported a program status
    /// (`OSC 7501`), the silence of a resume says nothing, and only the
    /// file of the conversation can tell that it failed.
    pub fn set_hooks_installed(&self, installed: bool) {
        self.shared
            .hooks_installed
            .store(installed, Ordering::Release);
    }

    /// Records that the terminal of a launch is running. Returns `false`
    /// when the launch is not the current one of the session any more (the
    /// session was closed, or started again): the caller must then close
    /// the terminal.
    pub fn terminal_started(&self, key: &SessionKey, generation: u64, terminal_id: u64) -> bool {
        self.shared.mutate(|state, mutation| {
            let Ok(entry) = state.entry(key) else {
                return false;
            };
            if entry.generation != generation {
                return false;
            }
            // A process that ended at once may have reported its exit
            // before its start: it stays exited.
            if entry.session.state == SessionState::Starting {
                entry.session.state = SessionState::Running;
                entry.session.terminal_id = Some(terminal_id);
                mutation.changes.session(key);
            }
            true
        })
    }

    /// Records that the process of a launch has exited. The session
    /// becomes [`Exited`](SessionState::Exited), with a
    /// [`LaunchFailure`] when the exit means that the program could not be
    /// found. News of a launch that is not the current one is ignored.
    pub fn terminal_exited(&self, key: &SessionKey, generation: u64, status: &ExitStatus) {
        let mut silent_resume = None;
        let moved = self.shared.mutate(|state, mutation| {
            let Ok(entry) = state.entry(key) else {
                // Closed while it exited: a resume that failed is still
                // judged, so that reopening it does not try it again.
                if let Some(closed) = state.closed.iter_mut().rev().find(|closed| {
                    closed.entry.session.id == *key && closed.entry.generation == generation
                }) && let Some(launch) = closed.entry.launch.take()
                {
                    match self.resume_verdict(&launch, status) {
                        Verdict::Failed(block) => {
                            info!(session = %key, "resuming the conversation of a closed session failed; it will not be tried again");
                            closed.entry.session.resume_block = Some(block);
                        }
                        Verdict::Silent(code) => {
                            silent_resume = closed.entry.session.claude_session_id.clone().map(
                                |id| (id, closed.entry.session.cwd.clone(), launch.started_at, code),
                            );
                        }
                        Verdict::None => {}
                    }
                }
                return false;
            };
            if entry.generation != generation || !entry.session.state.is_active() {
                return false;
            }
            let launch = entry.launch.take();
            let failure = match &launch {
                Some(launch) if launch.claude_missing => Some(LaunchFailure::claude_not_found(
                    lock(&self.shared.launcher).claude_program_name(),
                )),
                // The script ended without getting to the command.
                Some(launch) if !launch.confirmed => Some(LaunchFailure::launch_unconfirmed()),
                _ => None,
            };
            if let Some(launch) = &launch {
                match self.resume_verdict(launch, status) {
                    Verdict::Failed(block) => {
                        entry.session.resume_block = Some(block);
                        mutation.persist_now = true;
                        info!(session = %key, "resuming the conversation failed; it will not be tried again");
                    }
                    Verdict::Silent(code) => {
                        // Its silence says nothing: the file of the
                        // conversation decides, outside the lock.
                        silent_resume = entry
                            .session
                            .claude_session_id
                            .clone()
                            .map(|id| (id, entry.session.cwd.clone(), launch.started_at, code));
                    }
                    Verdict::None => {}
                }
            }
            entry.session.warning = None;
            // What finished stays until the user has seen it; nothing
            // works or waits any more.
            entry.agent.process_exited(now_ms());
            entry.sampling = Sampling::default();
            entry.sync_agent();
            entry.session.state = SessionState::Exited {
                code: status.code(),
                signal: status.signal().map(str::to_owned),
                failure,
            };
            entry.session.terminal_id = None;
            entry.session.last_activity_at = now_ms();
            mutation.changes.session(key);
            entry.session.live_cwd.take().is_some()
        });
        if let Some((id, cwd, started_at, code)) = silent_resume {
            self.judge_silent_resume(key, generation, &id, &cwd, started_at, code);
        }
        if moved {
            // Back in the folder it was created in: show that project.
            self.refresh_git();
        }
    }

    /// What the exit of `launch` with `status` says of a resume: Claude
    /// Code was asked to resume, ran, and exited with an error right away,
    /// without reporting anything.
    fn resume_verdict(&self, launch: &Tracked, status: &ExitStatus) -> Verdict {
        let Some(code) = status.code().filter(|&code| code != 0) else {
            return Verdict::None;
        };
        if !(launch.resume
            && launch.confirmed
            && !launch.heard
            && launch.started.elapsed() <= self.shared.config.resume_failure_window)
        {
            return Verdict::None;
        }
        if launch.signal_expected {
            // It would have reported in had it resumed: the conversation
            // could not be resumed, and is not tried again.
            Verdict::Failed(ResumeBlock::resume_failed(format!(
                "Claude Code exited with code {code}"
            )))
        } else {
            Verdict::Silent(code)
        }
    }

    /// Decides whether a resume that exited with an error without
    /// reporting anything failed, from the file of its conversation: one
    /// that is gone is [`ConversationNotFound`](ResumeBlock::ConversationNotFound);
    /// one that Claude Code did not write to since the start is
    /// [`ResumeFailed`](ResumeBlock::ResumeFailed); one it wrote to, or
    /// that cannot be found where Claude Code surely keeps it, says
    /// nothing.
    fn judge_silent_resume(
        &self,
        key: &SessionKey,
        generation: u64,
        id: &str,
        cwd: &Path,
        started_at: std::time::SystemTime,
        code: u32,
    ) {
        let Some(dir) = self.shared.claude_dir() else {
            return;
        };
        let block = match resume::find_conversation(&dir, cwd, id) {
            resume::Conversation::Missing => ResumeBlock::conversation_not_found(),
            resume::Conversation::Found(path) => {
                // Some file systems keep times to the second or two (FAT,
                // some network drives): only a file older than that before
                // the start counts as untouched.
                let before = started_at
                    .checked_sub(MTIME_PRECISION)
                    .unwrap_or(started_at);
                let untouched = std::fs::metadata(&path)
                    .and_then(|metadata| metadata.modified())
                    .is_ok_and(|modified| modified < before);
                if !untouched {
                    return;
                }
                ResumeBlock::resume_failed(format!("Claude Code exited with code {code}"))
            }
            resume::Conversation::Unknown => return,
        };
        self.shared.mutate(|state, mutation| {
            let Ok(entry) = state.entry(key) else {
                // Closed meanwhile: it is judged all the same.
                if let Some(closed) = state.closed.iter_mut().rev().find(|closed| {
                    closed.entry.session.id == *key && closed.entry.generation == generation
                }) {
                    info!(session = %key, code, "resuming the conversation of a closed session failed: {}", block_kind(&block));
                    closed.entry.session.resume_block = Some(block);
                }
                return;
            };
            if entry.generation != generation || entry.session.state.is_active() {
                return;
            }
            info!(session = %key, code, "resuming the conversation failed: {}", block_kind(&block));
            mutation.persist_now = block.is_remembered();
            entry.session.resume_block = Some(block);
            mutation.changes.session(key);
        });
    }

    /// Records that the terminal of a launch could not be started. The
    /// session becomes [`Exited`](SessionState::Exited) with `failure`.
    pub fn launch_failed(&self, key: &SessionKey, generation: u64, failure: LaunchFailure) {
        self.shared.mutate(|state, mutation| {
            let Ok(entry) = state.entry(key) else {
                return;
            };
            if entry.generation != generation {
                return;
            }
            entry.session.state = SessionState::Exited {
                code: None,
                signal: None,
                failure: Some(failure),
            };
            entry.session.terminal_id = None;
            entry.session.warning = None;
            entry.launch = None;
            entry.reset_agent();
            mutation.changes.session(key);
        });
    }

    /// Records that the terminal of a session was taken away without its
    /// process exiting on its own, as when the window that showed it
    /// reloads. The session becomes [`Dormant`](SessionState::Dormant) and
    /// can be resumed. Returns whether the session was active.
    pub fn suspend_session(&self, key: &SessionKey) -> bool {
        let (suspended, moved) = self.shared.mutate(|state, mutation| {
            let Ok(entry) = state.entry(key) else {
                return (false, false);
            };
            if !entry.session.state.is_active() {
                return (false, false);
            }
            // Whatever the old terminal still reports is not news.
            entry.generation += 1;
            entry.session.state = SessionState::Dormant;
            entry.session.terminal_id = None;
            entry.session.warning = None;
            entry.launch = None;
            entry.reset_agent();
            mutation.changes.session(key);
            (true, entry.session.live_cwd.take().is_some())
        });
        if moved {
            self.refresh_git();
        }
        suspended
    }

    /// The filter to pass the output of the terminal of `launch` through:
    /// it takes the markers of its script out (see
    /// [`launch`](super::launch)) and records what they say in the state
    /// of the session, and it reads what programs report about their
    /// status (`OSC 7501`, see [`agent`](super::agent)), which it leaves in
    /// the output. It answers the feature query of that protocol through
    /// [`OutputFilter::take_reply`](crate::session::OutputFilter::take_reply).
    /// Always `Some`; an `Option` for the callers that pass it on as one.
    #[must_use]
    pub fn output_filter(
        &self,
        key: &SessionKey,
        launch: &Launch,
    ) -> Option<Box<dyn crate::session::OutputFilter>> {
        Some(Box::new(OutputWatch {
            markers: launch.token.as_ref().map(MarkerFilter::new),
            scanner: Scanner::default(),
            shared: Arc::downgrade(&self.shared),
            key: key.clone(),
            generation: launch.generation,
            reply: None,
            replied_at: None,
            rejection_logged: false,
        }))
    }

    /// A handle that records the output of a session cheaply. `None` for
    /// an unknown session.
    #[must_use]
    pub fn activity_handle(&self, key: &SessionKey) -> Option<ActivityHandle> {
        let state = lock(&self.shared.state);
        let entry = state.entries.iter().find(|e| e.session.id == *key)?;
        Some(ActivityHandle {
            stamp: Arc::clone(&entry.activity),
            signals: Arc::clone(&self.shared.signals),
        })
    }

    /// Asks for the Git state of every session to be read again, on the
    /// thread of the workspace. Returns at once.
    pub fn refresh_git(&self) {
        self.shared.signals.git.store(true, Ordering::Release);
        self.shared.signals.wake();
    }

    /// The layout of the main area.
    #[must_use]
    pub fn layout(&self) -> Layout {
        lock(&self.shared.state).layout.clone()
    }

    /// Splits a pane. See [`Layout::split`].
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::UnknownSession`] for a session that does not
    /// exist, and the errors of [`Layout::split`].
    pub fn split_pane(
        &self,
        pane: PaneId,
        direction: Direction,
        placement: Placement,
        session: Option<SessionKey>,
    ) -> Result<PaneId, WorkspaceError> {
        let pane = self.change_layout(session.as_ref(), false, |layout| {
            layout.split(pane, direction, placement, session.clone())
        })?;
        // The new pane has the focus: a session put in it is used.
        if session.is_some() {
            self.shared.mutate(|state, mutation| {
                let focused = state.layout.focused();
                if let Ok(Some(key)) = state
                    .layout
                    .session_of(focused)
                    .map(Option::<&SessionKey>::cloned)
                    && let Ok(entry) = state.entry(&key)
                {
                    entry.used(now_ms(), None, mutation);
                }
            });
        }
        Ok(pane)
    }

    /// Closes a pane. See [`Layout::close`].
    ///
    /// # Errors
    ///
    /// The errors of [`Layout::close`].
    pub fn close_pane(&self, pane: PaneId) -> Result<(), WorkspaceError> {
        self.change_layout(None, false, |layout| layout.close(pane))
    }

    /// Moves a pane. See [`Layout::move_pane`].
    ///
    /// # Errors
    ///
    /// The errors of [`Layout::move_pane`].
    pub fn move_pane(
        &self,
        pane: PaneId,
        target: PaneId,
        edge: Edge,
    ) -> Result<(), WorkspaceError> {
        self.change_layout(None, false, |layout| layout.move_pane(pane, target, edge))
    }

    /// Resizes a split and returns the ratio that was set. See
    /// [`Layout::resize`].
    ///
    /// # Errors
    ///
    /// The errors of [`Layout::resize`].
    pub fn resize_split(&self, split: SplitId, ratio: f64) -> Result<f64, WorkspaceError> {
        self.change_layout(None, true, |layout| layout.resize(split, ratio))
    }

    /// Gives the focus to a pane. See [`Layout::focus`]. The session in it
    /// is seen (see [`agent`](super::agent#lifetime)), and used when the
    /// focus moved to it ([`Session::last_used_at`]).
    ///
    /// # Errors
    ///
    /// The errors of [`Layout::focus`].
    pub fn focus_pane(&self, pane: PaneId) -> Result<(), WorkspaceError> {
        let moved = self.change_layout(None, true, |layout| {
            let before = layout.focused();
            layout.focus(pane)?;
            Ok(layout.focused() != before)
        })?;
        self.see_focused(moved);
        Ok(())
    }

    /// Shows a session in a pane, or empties the pane. See
    /// [`Layout::show`]. A session shown in the focused pane is seen (see
    /// [`agent`](super::agent#lifetime)).
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::UnknownSession`] for a session that does not
    /// exist, and the errors of [`Layout::show`].
    pub fn show_session(
        &self,
        pane: PaneId,
        session: Option<SessionKey>,
    ) -> Result<(), WorkspaceError> {
        self.change_layout(session.as_ref(), false, |layout| {
            layout.show(pane, session.clone())
        })?;
        self.see_focused(true);
        Ok(())
    }

    /// Shows a session in a pane, as [`show_session`](Self::show_session),
    /// for the window putting back what it showed when it starts: the
    /// session is seen, but not used ([`Session::last_used_at`]), since the
    /// user did nothing.
    ///
    /// # Errors
    ///
    /// Those of [`show_session`](Self::show_session).
    pub fn restore_session(
        &self,
        pane: PaneId,
        session: Option<SessionKey>,
    ) -> Result<(), WorkspaceError> {
        self.change_layout(session.as_ref(), false, |layout| {
            layout.show(pane, session.clone())
        })?;
        self.see_focused(false);
        Ok(())
    }

    /// Changes the layout. `frequent` is for the changes that come in
    /// bursts (dragging a divider, moving the focus around), which are
    /// saved after [`SAVE_DEBOUNCE`]; the others are saved at once.
    fn change_layout<R>(
        &self,
        session: Option<&SessionKey>,
        frequent: bool,
        change: impl FnOnce(&mut Layout) -> Result<R, LayoutError>,
    ) -> Result<R, WorkspaceError> {
        self.shared.mutate(|state, mutation| {
            if let Some(session) = session {
                state.position(session)?;
            }
            let before = state.layout.clone();
            let result = change(&mut state.layout)?;
            if state.layout != before {
                mutation.changes.layout = true;
                mutation.persist = true;
                mutation.persist_now = !frequent;
            }
            Ok(result)
        })
    }

    /// The user focused a pane or picked a session for it: the session in
    /// the focused pane is seen, running or not, and a `done` or an `error`
    /// in it is dimmed. It is also used ([`Session::last_used_at`]) when
    /// `used`: the focus came to it, rather than stayed. Other changes of the layout (a divider
    /// dragged, a pane split, closed or moved) say nothing of where the
    /// user looks.
    fn see_focused(&self, used: bool) {
        self.shared.mutate(|state, mutation| {
            let focused = state.layout.focused();
            let Ok(Some(key)) = state
                .layout
                .session_of(focused)
                .map(Option::<&SessionKey>::cloned)
            else {
                return;
            };
            let Ok(entry) = state.entry(&key) else {
                return;
            };
            let now = now_ms();
            entry.agent.seen(now);
            // Shown: what runs in it is looked at.
            entry.sampling.forced = true;
            if entry.sync_agent() {
                mutation.changes.session(&key);
            }
            if used {
                entry.used(now, None, mutation);
            }
        });
        // The thread of the workspace looks at it.
        self.shared.signals.wake();
    }

    /// The folders sessions were created in, most recent first.
    #[must_use]
    pub fn recent_folders(&self) -> Vec<PathBuf> {
        lock(&self.shared.state).recent_folders.clone()
    }

    /// Removes a folder from the recent folders. Returns whether it was
    /// one of them.
    pub fn forget_recent_folder(&self, folder: &Path) -> bool {
        self.shared.mutate(|state, mutation| {
            let before = state.recent_folders.len();
            state.recent_folders.retain(|other| other != folder);
            let removed = state.recent_folders.len() != before;
            if removed {
                mutation.changes.recent_folders = true;
                mutation.persist_now = true;
            }
            removed
        })
    }

    /// The geometry the window had when it was last recorded.
    #[must_use]
    pub fn window_geometry(&self) -> Option<WindowGeometry> {
        lock(&self.shared.state).window
    }

    /// Records the geometry of the window, to restore it at the next
    /// start. An invalid geometry is ignored. Subscribers are not told:
    /// the window knows its own geometry.
    pub fn set_window_geometry(&self, geometry: WindowGeometry) {
        if !geometry.is_valid() {
            return;
        }
        self.shared.mutate(|state, mutation| {
            if state.window != Some(geometry) {
                state.window = Some(geometry);
                mutation.persist = true;
            }
        });
    }

    /// Saves the workspace now, instead of after the usual delay. Returns
    /// whether the state file was written: it is not when nothing changed,
    /// or when the workspace is not saved at all
    /// ([`persistence`](Self::persistence)).
    ///
    /// # Errors
    ///
    /// The error of the file system. The state file is then unchanged.
    pub fn flush(&self) -> io::Result<bool> {
        self.shared.flush()
    }

    /// Says that termx is quitting: termx started again before this
    /// workspace has [shut down](Self::shutdown) waits up to
    /// [`WorkspaceConfig::lock_wait`] for its state instead of starting as a
    /// secondary instance. Call it as soon as quitting starts. Does nothing
    /// unless this workspace owns the state.
    pub fn announce_quit(&self) {
        if let Err(error) = self.shared.store.announce_quit() {
            warn!(error = %error, "could not say that termx is quitting; termx started meanwhile will not wait for the state");
        }
    }

    /// Stops the thread of the workspace, saves, and ends every
    /// subscription. Call it before the application exits. The workspace
    /// can still be read afterwards, but changes are no longer saved on
    /// their own. Called automatically when the workspace is dropped.
    ///
    /// This never waits longer than [`WorkspaceConfig::shutdown_wait`] for
    /// the thread to stop, nor as long again for the last save: a disk that
    /// does not answer must not keep the application from quitting. A save
    /// cut short leaves the previous state file, never a damaged one.
    pub fn shutdown(&self) {
        self.shared.signals.stop.store(true, Ordering::Release);
        self.shared.signals.wake();
        let ticker = lock(&self.ticker).take();
        if let Some(ticker) = ticker {
            let wait = self.shared.config.shutdown_wait;
            if join_within(ticker, wait) {
                let shared = Arc::clone(&self.shared);
                let saved = run_within(wait, move || shared.flush());
                match &saved {
                    Some(Ok(_)) => {}
                    Some(Err(error)) => {
                        warn!(error = %error, "the workspace could not be saved on exit");
                    }
                    None => warn!("the workspace was not saved on exit: the disk did not answer"),
                }
                // Done with the file: termx started again may take it over
                // now, while this one finishes quitting. A save still under
                // way keeps the lock until the process ends.
                if saved.is_some() {
                    self.shared.store.release();
                }
            } else {
                warn!(
                    "the workspace thread did not stop in time; the last changes may not be saved"
                );
            }
            info!("workspace shut down");
        }
        self.shared.hub.close();
    }
}

/// Joins `thread` if it ends within `wait`. Returns whether it did; a
/// thread that does not is left to end on its own.
/// What a restored session keeps of how it was started, and why it will
/// not be resumed.
struct RestoredResume {
    resume_args: Vec<String>,
    dropped_flags: Vec<String>,
    block: Option<ResumeBlock>,
    elevated: bool,
}

/// Most dropped flags remembered for a session.
const MAX_DROPPED_FLAGS: usize = 32;

/// Reads again, from the state file, what decides how a session is
/// resumed. Nothing in the file is trusted: the flags are filtered again,
/// an elevated command is recognised again, and only the blocks termx
/// cannot see by looking are taken from it.
fn restored_resume(
    kind: &SessionKind,
    command: Option<&str>,
    elevated_now: bool,
    stored: &StoredSession,
) -> RestoredResume {
    let through = command.and_then(elevation_of);
    // What ran elevated stays so. That termx runs elevated now is only a
    // reason for this run, and is never saved for a session it did not
    // start.
    let elevated = match kind {
        SessionKind::Shell => false,
        SessionKind::Claude | SessionKind::Background => stored.elevated || through.is_some(),
    };
    let (resume_args, mut dropped_flags) = match kind {
        SessionKind::Claude => {
            let filtered = filter_resume_args(&stored.resume_args);
            (filtered.kept, filtered.dropped)
        }
        SessionKind::Shell | SessionKind::Background => (Vec::new(), Vec::new()),
    };
    if *kind == SessionKind::Claude {
        for flag in &stored.dropped_flags {
            let shown = resume::is_flag_name(flag)
                || flag == resume::DROPPED_PROMPT
                || flag == resume::DROPPED_FLAG;
            if shown && !dropped_flags.contains(flag) && dropped_flags.len() < MAX_DROPPED_FLAGS {
                dropped_flags.push(flag.clone());
            }
        }
    }
    let block = if elevated {
        Some(ResumeBlock::elevated(through.as_deref()))
    } else if elevated_now && *kind != SessionKind::Shell {
        Some(ResumeBlock::elevated_now())
    } else if *kind == SessionKind::Claude {
        stored
            .resume_block
            .clone()
            .filter(ResumeBlock::is_remembered)
    } else {
        None
    };
    RestoredResume {
        resume_args,
        dropped_flags,
        block,
        elevated,
    }
}

/// The kind of a block, for the log: never its message.
fn block_kind(block: &ResumeBlock) -> &'static str {
    match block {
        ResumeBlock::FolderMissing { .. } => "folder missing",
        ResumeBlock::ConversationNotFound { .. } => "conversation not found",
        ResumeBlock::ResumeFailed { .. } => "resume failed",
        ResumeBlock::Elevated { .. } => "elevated",
    }
}

/// Looks, on a thread of its own, at what the sessions restored from the
/// state file need to be resumed, so that a dormant session says at once
/// why it will not be: its folder, and its conversation for Claude Code.
/// A folder on a drive that does not answer holds up that thread only.
fn spawn_restore_check(shared: &Arc<Shared>) {
    let restored: Vec<(SessionKey, SessionKind, PathBuf, Option<String>)> = lock(&shared.state)
        .entries
        .iter()
        .filter(|entry| entry.session.state == SessionState::Dormant)
        .map(|entry| {
            let session = &entry.session;
            (
                session.id.clone(),
                session.kind,
                session.cwd.clone(),
                session.claude_session_id.clone(),
            )
        })
        .collect();
    if restored.is_empty() {
        return;
    }
    let weak = Arc::downgrade(shared);
    let spawned = thread::Builder::new()
        .name("termx-restore-check".to_owned())
        .spawn(move || {
            // Asked only when a restored session has a conversation.
            let mut claude_dir: Option<Option<PathBuf>> = None;
            for (key, kind, cwd, conversation) in restored {
                let block = if cwd.is_dir() {
                    let dir = match (kind, &conversation) {
                        (SessionKind::Claude, Some(_)) => claude_dir
                            .get_or_insert_with(|| {
                                weak.upgrade().and_then(|shared| shared.claude_dir())
                            })
                            .clone(),
                        _ => None,
                    };
                    match (conversation, dir) {
                        (Some(id), Some(dir))
                            if conversation_on_disk(&dir, &cwd, &id) == Some(false) =>
                        {
                            Some(ResumeBlock::conversation_not_found())
                        }
                        _ => None,
                    }
                } else {
                    Some(ResumeBlock::folder_missing())
                };
                let Some(block) = block else { continue };
                let Some(shared) = weak.upgrade() else { return };
                shared.mutate(|state, mutation| {
                    let Ok(entry) = state.entry(&key) else { return };
                    // Only a session still waiting, which nothing else
                    // stops from resuming.
                    if entry.session.state == SessionState::Dormant
                        && entry.session.resume_block.is_none()
                    {
                        mutation.persist_now = block.is_remembered();
                        entry.session.resume_block = Some(block);
                        mutation.changes.session(&key);
                    }
                });
            }
        });
    if let Err(error) = spawned {
        debug!(error = %error, "the restored sessions could not be checked");
    }
}

fn join_within(thread: JoinHandle<()>, wait: Duration) -> bool {
    let deadline = after(Instant::now(), wait);
    while !thread.is_finished() {
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(5));
    }
    // The thread panics only if a bug makes it; nothing depends on it.
    let _ = thread.join();
    true
}

/// Runs `work` on a thread of its own and returns its result if it comes
/// within `wait`.
fn run_within<T: Send + 'static>(
    wait: Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .name("termx-workspace-exit".to_owned())
        .spawn(move || {
            let _ = sender.send(work());
        })
        .ok()?;
    receiver.recv_timeout(wait).ok()
}

impl Drop for Workspace {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl std::fmt::Debug for Workspace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Workspace")
            .field("sessions", &lock(&self.shared.state).entries.len())
            .field("persistence", &lock(&self.shared.state).persistence)
            .finish_non_exhaustive()
    }
}

/// Gives `command` the variables that tell the hooks of Claude Code which
/// session of termx they run in, and where to report.
fn with_agent_channel(
    command: PtyCommand,
    key: &SessionKey,
    channel: Option<&AgentChannel>,
) -> PtyCommand {
    let Some(channel) = channel else {
        return command;
    };
    command
        .env(termx_protocol::ENV_SESSION_ID, key.as_str())
        .env(termx_protocol::ENV_SOCKET, &channel.socket)
        .env(termx_protocol::ENV_TICKET, &channel.ticket)
}

/// The folder named by what a program reported with OSC 7: a
/// `file://host/path` URL, percent-encoded, or a plain absolute path.
/// `None` for anything else.
///
/// The host is not compared with the name of this machine, which would
/// take a system call that is not available everywhere: a report from a
/// remote shell is only used if the same path exists here.
#[must_use]
pub fn parse_reported_cwd(reported: &str) -> Option<PathBuf> {
    if reported.len() > MAX_REPORTED_CWD_BYTES || reported.contains('\0') {
        return None;
    }
    let path = match reported.strip_prefix("file://") {
        Some(rest) => {
            // The host ends at the first slash; the path includes it.
            let path = &rest[rest.find('/')?..];
            percent_decode(path)?
        }
        None => reported.to_owned(),
    };
    // A Windows path in a URL: `/C:/Users/me`.
    let bytes = path.as_bytes();
    let path = if cfg!(windows)
        && bytes.len() >= 3
        && bytes[0] == b'/'
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b':'
    {
        path[1..].replace('/', "\\")
    } else {
        path
    };
    let path = PathBuf::from(path);
    path.is_absolute().then_some(path)
}

/// Decodes `%XX` sequences. `None` if one is malformed or the result is
/// not UTF-8.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = text.get(index + 1..index + 3)?;
            decoded.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reported_folders_are_parsed() {
        let cases: &[(&str, Option<&str>)] = if cfg!(windows) {
            &[
                (
                    "file:///C:/Users/me/My%20Code",
                    Some(r"C:\Users\me\My Code"),
                ),
                ("file://host/C:/x", Some(r"C:\x")),
                (r"C:\Users\me", Some(r"C:\Users\me")),
                ("relative", None),
                ("file://host", None),
            ]
        } else {
            &[
                (
                    "file://host.local/Users/me/My%20Code",
                    Some("/Users/me/My Code"),
                ),
                ("file:///tmp/a%C3%A9", Some("/tmp/a\u{e9}")),
                ("/plain/path", Some("/plain/path")),
                ("relative/path", None),
                ("file://host", None),
                ("file:///bad%2", None),
                ("file:///bad%zz", None),
                ("file:///not-utf8%ff", None),
                ("", None),
                ("/with\0nul", None),
            ]
        };
        for (reported, expected) in cases {
            assert_eq!(
                parse_reported_cwd(reported),
                expected.map(PathBuf::from),
                "{reported:?}"
            );
        }
        assert_eq!(parse_reported_cwd(&"/x".repeat(5000)), None);
    }

    /// Finds the project of a folder, except that it never answers for a
    /// folder named `hangs`: a network drive that does not respond.
    fn hanging_detector(folder: &Path) -> Detected {
        if folder.file_name().is_some_and(|name| name == "hangs") {
            thread::sleep(Duration::from_secs(3600));
        }
        project::detect(folder)
    }

    #[test]
    fn a_folder_that_does_not_answer_stalls_neither_saving_nor_quitting() {
        let dir = tempfile::tempdir().unwrap();
        let hangs = dir.path().join("hangs");
        std::fs::create_dir(&hangs).unwrap();
        let mut config = WorkspaceConfig::new(dir.path().join("state"));
        config.detector = hanging_detector;
        config.git_detect_budget = Duration::from_millis(100);
        config.git_poll_interval = Duration::from_millis(10);
        config.save_debounce = Duration::from_millis(10);
        config.shutdown_wait = Duration::from_secs(1);
        let workspace = Workspace::open(config);

        // Creating the session waits a little, then goes on with the folder
        // as its own project.
        let started = Instant::now();
        let session = workspace
            .create_session(NewSession::new(SessionKind::Shell, &hangs))
            .unwrap();
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
        assert_eq!(session.project, Project::folder(&hangs));

        // The thread of the workspace keeps polling Git, and saving.
        workspace
            .rename_session(&session.id, Some("renamed"))
            .unwrap();
        let state = dir
            .path()
            .join("state")
            .join(super::super::store::STATE_FILE);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !std::fs::read_to_string(&state).is_ok_and(|text| text.contains("renamed")) {
            assert!(Instant::now() < deadline, "the workspace was never saved");
            thread::sleep(Duration::from_millis(10));
        }
        // One thread waits on the folder, however often it is looked at.
        assert_eq!(lock(&workspace.shared.detecting).len(), 1);

        let started = Instant::now();
        workspace.shutdown();
        assert!(
            started.elapsed() < Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
    }

    #[cfg(unix)]
    #[test]
    fn saves_that_fail_are_reported_and_retried_until_they_work() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let state_dir = dir.path().join("state");
        let mut config = WorkspaceConfig::new(&state_dir);
        config.save_retry = Duration::from_millis(20);
        let workspace = Workspace::open(config);
        let subscription = workspace.subscribe();
        let session = workspace
            .create_session(NewSession::new(SessionKind::Shell, dir.path()))
            .unwrap();
        workspace.flush().unwrap();
        assert_eq!(workspace.persistence(), PersistenceMode::Primary);

        // The directory can no longer be written, as on a full disk.
        let mode =
            |bits| std::fs::set_permissions(&state_dir, std::fs::Permissions::from_mode(bits));
        mode(0o500).unwrap();
        workspace
            .rename_session(&session.id, Some("unsaved"))
            .unwrap();
        let failed = workspace.flush();
        if failed.is_ok() {
            // Running as the administrator, who may write anyway.
            mode(0o700).unwrap();
            return;
        }
        let PersistenceMode::Failing { reason, since } = workspace.persistence() else {
            panic!("not failing: {:?}", workspace.persistence());
        };
        assert!(!reason.is_empty());
        assert!(since > 0);
        assert_eq!(workspace.snapshot().persistence, workspace.persistence());
        let mut told = false;
        while let Some(changes) = subscription.try_recv() {
            told |= workspace.delta(&changes).persistence.is_some();
        }
        assert!(told, "the subscribers were not told");

        // Once the disk takes writes again, the next attempt saves.
        mode(0o700).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        while workspace.persistence() != PersistenceMode::Primary {
            assert!(Instant::now() < deadline, "saving never recovered");
            thread::sleep(Duration::from_millis(10));
        }
        let text =
            std::fs::read_to_string(state_dir.join(super::super::store::STATE_FILE)).unwrap();
        assert!(text.contains("unsaved"));
    }

    #[test]
    fn what_the_user_does_is_saved_at_once_and_titles_later() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = WorkspaceConfig::new(dir.path().join("state"));
        // Without an immediate save, nothing would be written in this test.
        config.save_debounce = Duration::from_secs(3600);
        config.save_max_wait = Duration::from_secs(3600);
        let workspace = Workspace::open(config);
        let state = dir
            .path()
            .join("state")
            .join(super::super::store::STATE_FILE);
        let saved =
            |needle: &str| std::fs::read_to_string(&state).is_ok_and(|text| text.contains(needle));
        let wait_for = |needle: &str| {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !saved(needle) {
                assert!(Instant::now() < deadline, "{needle:?} was never saved");
                thread::sleep(Duration::from_millis(5));
            }
        };

        let session = workspace
            .create_session(NewSession::new(SessionKind::Shell, dir.path()))
            .unwrap();
        wait_for(session.id.as_str());
        workspace
            .rename_session(&session.id, Some("by-hand"))
            .unwrap();
        wait_for("by-hand");
        let pane = workspace.layout().focused();
        workspace
            .split_pane(pane, Direction::Column, Placement::After, None)
            .unwrap();
        wait_for("column");

        // A title set by a program changes too often to be saved each time.
        workspace.report_title(&session.id, "from-program").unwrap();
        thread::sleep(Duration::from_millis(300));
        assert!(!saved("from-program"));
        workspace.flush().unwrap();
        assert!(saved("from-program"));
    }

    /// A running session of a workspace whose agents are checked often,
    /// where only the process 7 runs.
    fn watched_workspace(silence: Duration) -> (Workspace, SessionKey, tempfile::TempDir) {
        fn only_seven(pid: u32) -> bool {
            pid == 7
        }
        let dir = tempfile::tempdir().unwrap();
        let mut config = WorkspaceConfig::in_memory();
        config.working_silence_limit = silence;
        config.agent_check_interval = Duration::from_millis(10);
        config.process_running = only_seven;
        let workspace = Workspace::open(config);
        let session = workspace
            .create_session(NewSession::new(SessionKind::Claude, dir.path()))
            .unwrap();
        let launch = workspace
            .begin_launch(&session.id, LaunchMode::Fresh)
            .unwrap();
        assert!(workspace.terminal_started(&session.id, launch.generation, 1));
        (workspace, session.id, dir)
    }

    #[test]
    fn the_thread_sleeps_once_a_shell_that_printed_has_exited() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = WorkspaceConfig::in_memory();
        config.activity_coalesce = Duration::from_millis(5);
        config.identity_sample_interval = Duration::from_millis(20);
        let workspace = Workspace::open(config);
        workspace.set_foreground_probe(Some(Arc::new(|_| Some(Foreground::Shell))));
        let session = workspace
            .create_session(NewSession::new(SessionKind::Shell, dir.path()))
            .unwrap();
        let launch = workspace
            .begin_launch(&session.id, LaunchMode::Fresh)
            .unwrap();
        assert!(workspace.terminal_started(&session.id, launch.generation, 1));
        let activity = workspace.activity_handle(&session.id).unwrap();
        // It prints, is looked at, and prints again: a deadline is pending.
        for _ in 0..5 {
            activity.touch();
            thread::sleep(Duration::from_millis(15));
        }
        activity.touch();
        thread::sleep(Duration::from_millis(10));
        workspace.terminal_exited(&session.id, launch.generation, &ExitStatus::from_code(0));
        thread::sleep(Duration::from_millis(100));

        let turns = || workspace.shared.signals.turns.load(Ordering::Relaxed);
        let before = turns();
        thread::sleep(Duration::from_millis(500));
        let spent = turns() - before;
        // Asleep but for its own timers (Git, every 10 s by default).
        assert!(spent < 20, "the thread went round {spent} times in 500 ms");
    }

    fn hook(name: &str, pid: Option<u32>) -> HookEvent {
        HookEvent {
            name: name.to_owned(),
            claude_session_id: Some("c".to_owned()),
            notification_type: None,
            tool: None,
            source: None,
            reason: None,
            agent: None,
            pid,
            at: now_ms() * 1000,
        }
    }

    fn wait_for_stale(workspace: &Workspace, key: &SessionKey) -> super::super::AgentState {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let agent = workspace.session(key).unwrap().agent.unwrap();
            if agent.stale {
                return agent;
            }
            assert!(Instant::now() < deadline, "never went stale: {agent:?}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_working_agent_that_goes_silent_is_no_longer_shown_working() {
        let (workspace, key, _dir) = watched_workspace(Duration::from_millis(150));
        workspace
            .report_hook(&key, &hook("UserPromptSubmit", None))
            .unwrap();
        assert_eq!(
            workspace.session(&key).unwrap().agent.unwrap().status,
            super::super::AgentStatus::Working
        );

        let agent = wait_for_stale(&workspace, &key);

        assert_eq!(agent.status, super::super::AgentStatus::Unknown);
        assert_eq!(agent.waiting_since, None);
    }

    #[test]
    fn an_agent_whose_claude_is_gone_is_no_longer_shown_waiting() {
        let (workspace, key, _dir) = watched_workspace(Duration::from_secs(3600));
        // Process 8 does not run; two reports agree on it.
        workspace
            .report_hook(&key, &hook("UserPromptSubmit", Some(8)))
            .unwrap();
        workspace
            .report_hook(&key, &hook("PermissionRequest", Some(8)))
            .unwrap();

        let agent = wait_for_stale(&workspace, &key);

        assert_eq!(agent.status, super::super::AgentStatus::Unknown);
    }

    #[test]
    fn an_agent_whose_claude_runs_stays_as_it_is() {
        let (workspace, key, _dir) = watched_workspace(Duration::from_secs(3600));
        workspace
            .report_hook(&key, &hook("UserPromptSubmit", Some(7)))
            .unwrap();
        workspace
            .report_hook(&key, &hook("PermissionRequest", Some(7)))
            .unwrap();

        thread::sleep(Duration::from_millis(200));

        let agent = workspace.session(&key).unwrap().agent.unwrap();
        assert_eq!(
            agent.status,
            super::super::AgentStatus::WaitingForPermission
        );
        assert!(!agent.stale);
    }

    #[test]
    fn a_session_without_a_name_or_a_title_shows_a_default() {
        let dir = tempfile::tempdir().unwrap();
        let workspace = Workspace::open(WorkspaceConfig::in_memory());

        let session = workspace
            .create_session(NewSession::new(SessionKind::Claude, dir.path()))
            .unwrap();

        assert_eq!(session.title, "Claude Code");
    }

    #[test]
    fn nothing_started_by_an_elevated_termx_is_resumed() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state");
        let config = |elevated: fn() -> bool| {
            let mut config = WorkspaceConfig::new(&state);
            config.launcher = Launcher::new(super::super::launch::Shell::new(if cfg!(windows) {
                "powershell.exe"
            } else {
                "/bin/sh"
            }));
            config.elevated = elevated;
            config
        };
        let (claude, shell, background) = {
            let workspace = Workspace::open(config(|| true));
            let claude = workspace
                .create_session(NewSession::new(SessionKind::Claude, dir.path()))
                .unwrap()
                .id;
            let shell = workspace
                .create_session(NewSession::new(SessionKind::Shell, dir.path()))
                .unwrap()
                .id;
            let mut new = NewSession::new(SessionKind::Background, dir.path());
            new.command = Some("pnpm dev".to_owned());
            let background = workspace.create_session(new).unwrap().id;
            for key in [&claude, &shell, &background] {
                workspace.begin_launch(key, LaunchMode::Fresh).unwrap();
            }
            // Claude Code is not resumed, but may start a new conversation.
            assert!(matches!(
                workspace.begin_launch(&claude, LaunchMode::Resume),
                Err(WorkspaceError::ResumeBlocked(ResumeBlock::Elevated { .. }))
            ));
            workspace.begin_launch(&claude, LaunchMode::Fresh).unwrap();
            // A command is the same command again.
            assert!(matches!(
                workspace.begin_launch(&background, LaunchMode::Fresh),
                Err(WorkspaceError::ResumeBlocked(ResumeBlock::Elevated { .. }))
            ));
            // A shell is a new shell: nothing is replayed.
            workspace.begin_launch(&shell, LaunchMode::Resume).unwrap();
            workspace.shutdown();
            (claude, shell, background)
        };

        // Restarted without privileges, what ran with them stays blocked.
        let workspace = Workspace::open(config(|| false));
        let block = |key: &SessionKey| workspace.session(key).unwrap().resume_block;
        assert!(matches!(block(&claude), Some(ResumeBlock::Elevated { .. })));
        assert!(matches!(
            block(&background),
            Some(ResumeBlock::Elevated { .. })
        ));
        assert_eq!(block(&shell), None);
        assert!(matches!(
            workspace.begin_launch(&claude, LaunchMode::Resume),
            Err(WorkspaceError::ResumeBlocked(ResumeBlock::Elevated { .. }))
        ));
        workspace.begin_launch(&shell, LaunchMode::Resume).unwrap();
    }

    #[test]
    fn an_elevated_run_that_starts_nothing_blocks_nothing_afterwards() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state");
        let config = |elevated: fn() -> bool| {
            let mut config = WorkspaceConfig::new(&state);
            config.launcher = Launcher::new(super::super::launch::Shell::new(if cfg!(windows) {
                "powershell.exe"
            } else {
                "/bin/sh"
            }));
            config.elevated = elevated;
            config
        };
        // Started by a termx that is not elevated.
        let (claude, background) = {
            let workspace = Workspace::open(config(|| false));
            let claude = workspace
                .create_session(NewSession::new(SessionKind::Claude, dir.path()))
                .unwrap()
                .id;
            let mut new = NewSession::new(SessionKind::Background, dir.path());
            new.command = Some("pnpm dev".to_owned());
            let background = workspace.create_session(new).unwrap().id;
            workspace.begin_launch(&claude, LaunchMode::Fresh).unwrap();
            workspace
                .begin_launch(&background, LaunchMode::Fresh)
                .unwrap();
            workspace.shutdown();
            (claude, background)
        };
        // An elevated termx is opened, and does nothing: it does not
        // resume them, and says why.
        {
            let workspace = Workspace::open(config(|| true));
            for key in [&claude, &background] {
                assert!(matches!(
                    workspace.session(key).unwrap().resume_block,
                    Some(ResumeBlock::Elevated { .. })
                ));
                assert!(matches!(
                    workspace.begin_launch(key, LaunchMode::Resume),
                    Err(WorkspaceError::ResumeBlocked(ResumeBlock::Elevated { .. }))
                ));
            }
            workspace.flush().unwrap();
            workspace.shutdown();
        }
        // Back without privileges, nothing is held against them.
        let workspace = Workspace::open(config(|| false));
        for key in [&claude, &background] {
            assert_eq!(workspace.session(key).unwrap().resume_block, None);
        }
        workspace.begin_launch(&claude, LaunchMode::Resume).unwrap();
        workspace
            .begin_launch(&background, LaunchMode::Resume)
            .unwrap();
    }
}

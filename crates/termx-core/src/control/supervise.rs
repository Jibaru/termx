//! The operations on sessions a program may ask for beyond listing and
//! opening them: titling its own session (`sessionRename`), and
//! supervising another one: reading it (`sessionRead`), waiting on it
//! (`sessionWait`) and typing into it (`sessionSend`). See "Sessions" in
//! `docs/protocol.md`.
//!
//! # Who asks
//!
//! A request names the session it comes from (`caller`, from
//! `TERMX_SESSION_ID`), which only the ticket vouches for. termx does not
//! take its word for these operations: the system tells which process
//! connected ([`Incoming::peer`](crate::socket::Incoming::peer)), and the
//! session it runs in is the one whose terminal process is its nearest
//! ancestor ([`Who`]). A claim that names another session is refused
//! (`unauthorized`). A program termx cannot place (no process told, or one
//! that runs in no session) is "unverified":
//!
//! - it may not title a session, nor read or wait on one;
//! - its sends are shown to the user as from an unverified program, and
//!   all unverified programs share one count.
//!
//! # Reading
//!
//! Only from a session, and by default only the sessions of its own
//! project (`mcp.read_scope = "project"`); `"all"` reads every one.
//!
//! # Typing into a session
//!
//! Off unless the user turned `mcp.allow_send` on (a key tools may not
//! change). Even then every send waits for the user to allow it in the
//! window ([`Ui::confirm_send`]), which shows the session and the whole
//! text; no answer within [`SEND_CONFIRM_SECONDS`], or the client going
//! away, is a no. Every send is logged: who asked, which session, how many
//! characters and keys, and the answer; never the text.
//!
//! # Settings changed outside Settings
//!
//! `mcp.*` turns on more than a tool should have: a value written to
//! `config.toml` by anything but the settings of the window (a program, an
//! editor driven by Claude) only counts once the user confirmed it in the
//! window ([`McpApproval`]).

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use serde_json::Value;
use termx_protocol::control::{
    DEFAULT_READ_LINES, DEFAULT_WAIT_SECONDS, MAX_PATTERN_CHARS, MAX_READ_LINES, MAX_SEND_CHARS,
    MAX_SEND_KEYS, MAX_SEND_SPACES, MAX_SESSION_TITLE_CHARS, MAX_WAIT_SECONDS, RequiresUserKeys,
    RetryAfter, SEND_CONFIRM_SECONDS, SEND_KEYS, SessionCapture, SessionRenamed, SessionSent,
    SessionWaited, WaitOutcome, send_key,
};
use termx_protocol::{ErrorKind, Response};

use super::{Controller, RateLimiter, Refusal, is_blank, is_invisible};
use crate::diagnostics::tracing::info;
use crate::pty::lock;
use crate::session::capture;
use crate::socket::Hangup;
use crate::workspace::{Session, SessionKey, SessionKind, SessionState, Workspace};

/// How many titles one session may give itself at once.
pub const RENAME_BURST: u32 = 3;

/// How often a session may give itself a title after its burst.
pub const RENAME_INTERVAL: Duration = Duration::from_secs(20);

/// How many sends one session (or all unverified programs) may ask for at
/// once.
pub const SEND_BURST: u32 = 2;

/// How often after its burst.
pub const SEND_INTERVAL: Duration = Duration::from_secs(15);

/// The most sends waiting for the user at once, all sessions together.
pub const MAX_PENDING_SENDS: usize = 3;

/// How many reads one session may ask for at once.
pub const READ_BURST: u32 = 10;

/// How often after its burst.
pub const READ_INTERVAL: Duration = Duration::from_millis(500);

/// The most waits at once, all sessions together.
pub const MAX_WAITS: usize = 16;

/// The most waits of one session at once.
pub const MAX_WAITS_PER_CALLER: usize = termx_protocol::control::MAX_WAITS_PER_CALLER;

/// How often a wait looks at the session.
pub const WAIT_POLL: Duration = Duration::from_millis(200);

/// How a send is told apart from the others while it waits.
const UNVERIFIED: &str = "unverified";

/// The most output a wait keeps to look for its pattern in; older output
/// is dropped.
const WAIT_KEPT_BYTES: usize = 64 * 1024;

/// The most sessions whose titles and sends are counted; past it the
/// counts start again.
const MAX_COUNTED_SESSIONS: usize = 512;

/// How long between the text and each key of a send: a program that reads
/// a burst of input as a paste would take a key typed with the text as
/// part of it.
const KEY_DELAY: Duration = Duration::from_millis(40);

/// The agent states a wait can be for, as `sessionList` names them.
const AGENT_STATES: &[&str] = &[
    "working",
    "waitingForPermission",
    "waitingForInput",
    "waitingForAuth",
    "done",
    "error",
    "idle",
];

/// What a terminal printed, as the window keeps it for a frontend that
/// attaches later (`ReplayBuffer`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TerminalOutput {
    /// The output kept, from a clean place, without the sequences that
    /// restore modes: `ReplayBuffer::output`.
    pub output: Vec<u8>,
    /// How many bytes the terminal ever printed: `ReplayBuffer::total`.
    pub total: u64,
    /// Its width, in columns.
    pub cols: u16,
    /// Its height, in rows.
    pub rows: u16,
}

/// A send the user is asked to allow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendRequest {
    /// The session typed into.
    pub session: SessionKey,
    /// Its title, as the sidebar shows it.
    pub session_title: String,
    /// The name of its project.
    pub session_project: String,
    /// What it runs: `claude`, `shell` or `background`.
    pub session_kind: String,
    /// The session the program that asks runs in, as termx found it from
    /// its process; `None` for an unverified program.
    pub caller: Option<SessionKey>,
    /// Its title.
    pub caller_title: Option<String>,
    /// The text, exactly as it will be typed.
    pub text: String,
    /// The keys pressed after it, by name.
    pub keys: Vec<String>,
}

/// What the user answered to a [`SendRequest`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confirmation {
    /// Type it.
    Allowed,
    /// Do not.
    Denied,
    /// No answer in time: do not.
    TimedOut,
    /// The program that asked went away while the user was asked: do not.
    Cancelled,
    /// The user could not be asked (no window): do not.
    Unavailable(String),
}

/// What the user confirmed of `mcp.*`, in the window: the settings, or a
/// prompt about a change made to `config.toml` outside them. A value of
/// the file only counts once confirmed. Kept for the run only.
#[derive(Debug, Default)]
pub struct McpApproval {
    approved: Mutex<McpApproved>,
}

/// The values of `mcp.*` the user confirmed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpApproved {
    /// `mcp.allow_send = true`.
    pub allow_send: bool,
    /// `mcp.read_scope = "all"`.
    pub read_all: bool,
}

impl McpApproval {
    /// What the user confirmed.
    #[must_use]
    pub fn get(&self) -> McpApproved {
        *lock(&self.approved)
    }

    /// Records what the user confirmed.
    pub fn set(&self, approved: McpApproved) {
        *lock(&self.approved) = approved;
    }

    /// Records the value the user gave `key` in the settings (`None`: the
    /// default). Other keys are ignored.
    pub fn user_set(&self, key: &str, value: Option<&Value>) {
        let mut approved = lock(&self.approved);
        let key = key.trim();
        if key == "mcp.allow_send" || key == "mcp" {
            let value = if key == "mcp" {
                value.and_then(|table| table.get("allow_send"))
            } else {
                value
            };
            approved.allow_send = value == Some(&Value::Bool(true));
        }
        if key == "mcp.read_scope" || key == "mcp" {
            let value = if key == "mcp" {
                value.and_then(|table| table.get("read_scope"))
            } else {
                value
            };
            approved.read_all = value.and_then(Value::as_str) == Some("all");
        }
    }
}

/// The counts of [`Controller`] for these operations.
#[derive(Debug, Default)]
pub(super) struct Limits {
    renames: HashMap<String, RateLimiter>,
    sends: HashMap<String, RateLimiter>,
    reads: HashMap<String, RateLimiter>,
    pub(super) skills: HashMap<String, RateLimiter>,
    waits: HashMap<String, usize>,
    /// The event streams of each session.
    pub(super) streams: HashMap<String, usize>,
}

/// Who asks, as termx found it from the process that connected.
#[derive(Debug, Clone)]
// Made once per request: its size does not matter.
#[allow(clippy::large_enum_variant)]
pub(super) enum Who {
    /// A program that runs in this session.
    Session(Session),
    /// A program termx cannot place.
    Unverified,
}

impl Who {
    /// What its counts are kept under.
    fn key(&self) -> String {
        match self {
            Self::Session(session) => session.id.to_string(),
            Self::Unverified => UNVERIFIED.to_owned(),
        }
    }

    fn session(&self) -> Option<&Session> {
        match self {
            Self::Session(session) => Some(session),
            Self::Unverified => None,
        }
    }
}

/// One of something a caller may only run a few of at once (waits, event
/// streams), given back when dropped.
pub(super) struct CallerCount<'a> {
    limits: &'a Mutex<Limits>,
    which: fn(&mut Limits) -> &mut HashMap<String, usize>,
    who: String,
}

impl<'a> CallerCount<'a> {
    /// One more for `who` in the counts `which` picks, unless it runs `max`
    /// already.
    pub(super) fn take(
        limits: &'a Mutex<Limits>,
        which: fn(&mut Limits) -> &mut HashMap<String, usize>,
        who: &str,
        max: usize,
    ) -> Option<Self> {
        let mut counts = lock(limits);
        let count = which(&mut counts).entry(who.to_owned()).or_insert(0);
        if *count >= max {
            return None;
        }
        *count += 1;
        Some(Self {
            limits,
            which,
            who: who.to_owned(),
        })
    }
}

impl Drop for CallerCount<'_> {
    fn drop(&mut self) {
        let mut limits = lock(self.limits);
        let counts = (self.which)(&mut limits);
        if let Some(count) = counts.get_mut(&self.who) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                counts.remove(&self.who);
            }
        }
    }
}

/// One more of something counted at once, given back when dropped.
pub(super) struct Slot<'a>(&'a std::sync::atomic::AtomicUsize);

impl<'a> Slot<'a> {
    pub(super) fn take(counter: &'a std::sync::atomic::AtomicUsize, max: usize) -> Option<Self> {
        counter
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < max).then_some(n + 1)
            })
            .ok()
            .map(|_| Self(counter))
    }
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

pub(super) fn rate_limited(what: &str, wait: Duration) -> Refusal {
    let seconds = u32::try_from(wait.as_secs()).unwrap_or(u32::MAX).max(1);
    Refusal {
        kind: ErrorKind::RateLimited,
        message: format!("too many {what}: try again in {seconds} s"),
        details: serde_json::to_value(RetryAfter {
            retry_after_seconds: seconds,
        })
        .ok(),
    }
}

/// Takes one from the limiter of `who` in `limits`.
pub(super) fn take(
    limits: &mut HashMap<String, RateLimiter>,
    who: &str,
    burst: u32,
    interval: Duration,
) -> Result<(), Duration> {
    if limits.len() >= MAX_COUNTED_SESSIONS {
        limits.clear();
    }
    limits
        .entry(who.to_owned())
        .or_insert_with(|| RateLimiter::new(burst, interval))
        .take(Instant::now())
}

/// `status` as `sessionList` and `sessionWait` name it, without case,
/// `_` or `-`: `waiting_for_input` is `waitingForInput`.
fn normalized(status: &str) -> String {
    status
        .chars()
        .filter(|c| *c != '_' && *c != '-' && !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

/// What the agent of `session` does, as `sessionList` names it.
pub(super) fn agent_of(session: &Session) -> Option<String> {
    session.agent.as_ref().and_then(|agent| {
        serde_json::to_value(agent.status)
            .ok()
            .and_then(|status| status.as_str().map(str::to_owned))
    })
}

/// Where `session` is in its life, for a wait.
fn life_of(session: &Session) -> (u8, Option<u64>) {
    let stage = match session.state {
        SessionState::Dormant => 0,
        SessionState::Starting => 1,
        SessionState::Running => 2,
        SessionState::Exited { .. } => 3,
        // A state this version does not know.
        #[allow(unreachable_patterns)]
        _ => 4,
    };
    (stage, session.terminal_id)
}

/// The status the program of `session` ended with, once it ended; `None`
/// when a signal ended it.
pub(super) fn exit_code_of(session: &Session) -> Option<u32> {
    match &session.state {
        SessionState::Exited { code, .. } => *code,
        _ => None,
    }
}

impl Controller {
    /// Who asks: the session the process `peer` runs in, the one whose
    /// terminal process is its nearest ancestor (the session it names when
    /// several are as near). Refused when it names another session as its
    /// caller.
    pub(super) fn who(
        &self,
        workspace: &Workspace,
        claimed: Option<&Session>,
        peer: Option<u32>,
    ) -> Result<Who, Refusal> {
        let Some(line) = peer
            .filter(|peer| *peer > 0)
            .and_then(termx_protocol::parent::ancestry)
        else {
            return Ok(Who::Unverified);
        };
        let mut found: Option<(usize, Session)> = None;
        for session in workspace.snapshot().sessions {
            let Some(process) = session
                .terminal_id
                .and_then(|terminal| self.ui.terminal_process(terminal))
            else {
                continue;
            };
            let Some(depth) = line.iter().position(|pid| *pid == process) else {
                continue;
            };
            let nearer = match &found {
                None => true,
                Some((best, _)) if depth < *best => true,
                Some((best, _)) => {
                    depth == *best && claimed.is_some_and(|claimed| claimed.id == session.id)
                }
            };
            if nearer {
                found = Some((depth, session));
            }
        }
        match (found, claimed) {
            (Some((_, session)), Some(claimed)) if session.id != claimed.id => {
                info!(
                    claimed = %claimed.id,
                    runs_in = %session.id,
                    "a program claimed to run in another session: refused"
                );
                Err(Refusal::new(
                    ErrorKind::Unauthorized,
                    format!(
                        "this program runs in {}, not in {}: TERMX_SESSION_ID does not match",
                        session.id, claimed.id
                    ),
                ))
            }
            (Some((_, session)), _) => Ok(Who::Session(session)),
            (None, Some(claimed)) => {
                info!(claimed = %claimed.id, "a program claimed a session it does not run in: refused");
                Err(Refusal::new(
                    ErrorKind::Unauthorized,
                    format!("this program does not run in {}", claimed.id),
                ))
            }
            (None, None) => Ok(Who::Unverified),
        }
    }

    /// The value of `key` in the configuration, `None` without one.
    pub(super) fn setting(&self, key: &str) -> Option<Value> {
        self.config
            .as_ref()
            .and_then(|config| config.get(Some(key)).ok())
            .map(|(value, _)| value)
    }

    /// `sessionRename`: titles the caller's own session.
    pub(super) fn rename(
        &self,
        workspace: &Workspace,
        title: Option<&str>,
        caller: Option<&Session>,
        peer: Option<u32>,
    ) -> Result<Response, Refusal> {
        let Who::Session(caller) = self.who(workspace, caller, peer)? else {
            return Err(Refusal::new(
                ErrorKind::Unauthorized,
                "rename_session titles the session this program runs in, and termx cannot tell which one that is",
            ));
        };
        if self.setting("claude.auto_title") == Some(Value::Bool(false)) {
            return Err(Refusal::new(
                ErrorKind::Unavailable,
                "the user turned titles off in termx (claude.auto_title): the session keeps its title",
            ));
        }
        let title = match title {
            Some(title) => {
                let visible: String = title.chars().filter(|c| !is_invisible(*c)).collect();
                if visible.contains(['\n', '\r'])
                    || visible.trim().chars().count() > MAX_SESSION_TITLE_CHARS
                {
                    return Err(Refusal::new(
                        ErrorKind::Invalid,
                        format!(
                            "a title is at most {MAX_SESSION_TITLE_CHARS} characters on one line: a few words"
                        ),
                    ));
                }
                Some(visible)
            }
            None => None,
        };
        let allowed = take(
            &mut lock(&self.limits).renames,
            caller.id.as_str(),
            RENAME_BURST,
            RENAME_INTERVAL,
        );
        if let Err(wait) = allowed {
            return Err(rate_limited("titles", wait));
        }
        let (session, applied) = workspace.set_task_title(&caller.id, title.as_deref())?;
        if !applied {
            return Err(Refusal::new(
                ErrorKind::RequiresUser,
                "the user named this session, and a name of the user is never replaced: keep it, or ask the user to clear the name (Rename in termx) to let you title the session",
            ));
        }
        let shown = self.shown_sessions(workspace);
        Ok(Response::with_result(&SessionRenamed {
            session: self.info(&session, &shown, Some(&caller)),
        }))
    }

    /// The session `target` names ([`resolve`](Self::resolve)), if the
    /// program that asks may read it: it runs in a session, and the target
    /// was started in the same project (the projects of the folders both
    /// were started in, not where they went since) unless the user allows
    /// every session (`mcp.read_scope`).
    pub(super) fn readable(
        &self,
        workspace: &Workspace,
        id: &str,
        caller: Option<&Session>,
        peer: Option<u32>,
    ) -> Result<(Session, Session), Refusal> {
        let who = self.who(workspace, caller, peer)?;
        // `self` of an unverified program: there is none to speak of.
        if matches!(who, Who::Unverified) && id.trim() == super::target::SELF_TARGET {
            self.resolve_target(workspace, id, &who, None)?;
        }
        let Who::Session(reader) = &who else {
            return Err(Refusal::new(
                ErrorKind::Unauthorized,
                "only a program that runs in a session of termx may read, inspect, wait on or follow sessions, and termx cannot tell which session this one runs in",
            ));
        };
        let all = self.reads_all();
        // By the folders the sessions were started in, which a program
        // cannot change: the folder it reports (OSC 7, `cd`) moves what the
        // sidebar shows, not what it may read.
        let reader_project = workspace.project_of(&reader.cwd);
        let target = self.resolve_target(
            workspace,
            id,
            &who,
            (!all).then_some(reader_project.key.as_str()),
        )?;
        let target_project = workspace.project_of(&target.cwd);
        if !all && target_project.key != reader_project.key {
            return Err(Refusal {
                kind: ErrorKind::RequiresUser,
                message: format!(
                    "{} was started in another project ({}) than this session ({}): only sessions of the same project may be read. The user can allow every session in termx Settings (Tools for Claude > Sessions Claude may read, mcp.read_scope)",
                    target.id, target_project.name, reader_project.name
                ),
                details: serde_json::to_value(RequiresUserKeys {
                    keys: vec!["mcp.read_scope".to_owned()],
                })
                .ok(),
            });
        }
        Ok((reader.clone(), target))
    }

    /// Whether the user allows reading every session: `mcp.read_scope =
    /// "all"` in the file, and confirmed in the window.
    pub(super) fn reads_all(&self) -> bool {
        self.setting("mcp.read_scope")
            .as_ref()
            .and_then(Value::as_str)
            == Some("all")
            && self.approval.get().read_all
    }

    /// `sessionRead`: the screen of a session, and lines above it.
    pub(super) fn read(
        &self,
        workspace: &Workspace,
        id: &str,
        lines: Option<u32>,
        caller: Option<&Session>,
        peer: Option<u32>,
    ) -> Result<Response, Refusal> {
        let (reader, session) = self.readable(workspace, id, caller, peer)?;
        if let Err(wait) = take(
            &mut lock(&self.limits).reads,
            reader.id.as_str(),
            READ_BURST,
            READ_INTERVAL,
        ) {
            return Err(rate_limited("reads", wait));
        }
        let lines = lines.unwrap_or(DEFAULT_READ_LINES).min(MAX_READ_LINES);
        let output = session
            .terminal_id
            .and_then(|terminal| self.ui.terminal_output(terminal))
            .ok_or_else(|| {
                Refusal::new(
                    ErrorKind::Unavailable,
                    format!("{id} is not running: there is no screen to read"),
                )
            })?;
        let read = capture::screen(
            &output.output,
            output.cols,
            output.rows,
            usize::try_from(lines).unwrap_or(usize::MAX),
        );
        let shown = self.shown_sessions(workspace);
        Ok(Response::with_result(&SessionCapture {
            session: self.info(&session, &shown, Some(&reader)),
            screen: read.screen.join("\n"),
            scrollback_lines: u32::try_from(read.scrollback.len()).unwrap_or(u32::MAX),
            scrollback: read.scrollback.join("\n"),
            cols: output.cols,
            rows: output.rows,
        }))
    }

    /// `sessionWait`: waits for an agent state, a change, or a pattern in
    /// new output, until the client goes away at the latest.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn wait(
        &self,
        id: &str,
        state: Option<&str>,
        pattern: Option<&str>,
        timeout_seconds: Option<u32>,
        exit: bool,
        caller: Option<&Session>,
        peer: Option<u32>,
        hangup: &Hangup,
    ) -> Result<Response, Refusal> {
        let workspace = self.workspace()?;
        let (reader, start) = self.readable(&workspace, id, caller, peer)?;
        let state = state.map(str::trim).filter(|state| !state.is_empty());
        if exit && (state.is_some() || pattern.is_some()) {
            return Err(Refusal::new(
                ErrorKind::Invalid,
                "a wait for the exit takes no state and no pattern",
            ));
        }
        let target = match state {
            // Only the end of the program: no state, no change.
            None if exit => None,
            None if pattern.is_some() => None,
            None => Some(None),
            Some(state) if normalized(state) == "any" => Some(None),
            Some(state) => {
                let known = AGENT_STATES
                    .iter()
                    .find(|known| normalized(known) == normalized(state))
                    .ok_or_else(|| {
                        Refusal::new(
                            ErrorKind::Invalid,
                            format!("a state is one of {}, or any", AGENT_STATES.join(", ")),
                        )
                    })?;
                Some(Some((*known).to_owned()))
            }
        };
        let pattern = match pattern {
            Some(pattern) if pattern.chars().count() > MAX_PATTERN_CHARS || pattern.is_empty() => {
                return Err(Refusal::new(
                    ErrorKind::Invalid,
                    format!("a pattern is 1 to {MAX_PATTERN_CHARS} characters"),
                ));
            }
            Some(pattern) => Some(
                regex::RegexBuilder::new(pattern)
                    .size_limit(1 << 20)
                    .dfa_size_limit(1 << 20)
                    .build()
                    .map_err(|error| {
                        Refusal::new(
                            ErrorKind::Invalid,
                            format!("the pattern is not a regular expression: {error}"),
                        )
                    })?,
            ),
            None => None,
        };
        let seconds = timeout_seconds
            .unwrap_or(DEFAULT_WAIT_SECONDS)
            .clamp(1, MAX_WAIT_SECONDS);
        let Some(_slot) = Slot::take(&self.waits, MAX_WAITS) else {
            return Err(Refusal::new(
                ErrorKind::RateLimited,
                format!("{MAX_WAITS} waits already run: try again when one ends"),
            ));
        };
        let Some(_own) = CallerCount::take(
            &self.limits,
            |limits| &mut limits.waits,
            reader.id.as_str(),
            MAX_WAITS_PER_CALLER,
        ) else {
            return Err(Refusal::new(
                ErrorKind::RateLimited,
                format!(
                    "this session already runs {MAX_WAITS_PER_CALLER} waits: try again when one ends"
                ),
            ));
        };
        let started = Instant::now();
        let deadline = started + self.wait_second * seconds;
        let initial_agent = agent_of(&start);
        let initial_life = life_of(&start);
        let done = |outcome: WaitOutcome, session: Option<&Session>, matched: Option<String>| {
            let exit_code = session
                .filter(|_| outcome == WaitOutcome::Exited)
                .and_then(exit_code_of);
            let session = session.map(|session| self.info(session, &[], Some(&reader)));
            Response::with_result(&SessionWaited {
                outcome,
                session,
                matched,
                waited_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                exit_code,
            })
        };
        // A program that has ended already.
        if exit && matches!(start.state, SessionState::Exited { .. }) {
            return Ok(done(WaitOutcome::Exited, Some(&start), None));
        }
        if let Some(Some(target)) = &target
            && initial_agent.as_deref() == Some(target.as_str())
        {
            return Ok(done(WaitOutcome::State, Some(&start), None));
        }
        drop(workspace);
        // Where the output of each terminal was at the start, and what came
        // since.
        let mut marks: HashMap<u64, u64> = HashMap::new();
        if let Some(terminal) = start.terminal_id
            && let Some(output) = self.ui.terminal_output(terminal)
        {
            marks.insert(terminal, output.total);
        }
        let mut seen: Vec<u8> = Vec::new();
        loop {
            std::thread::sleep(
                self.wait_poll
                    .min(deadline.saturating_duration_since(Instant::now())),
            );
            if hangup.is_set() {
                return Err(gone_away());
            }
            // Not held while sleeping: termx must be able to quit.
            let workspace = self.workspace()?;
            let Some(session) = workspace.session(&start.id) else {
                return Ok(done(WaitOutcome::Closed, None, None));
            };
            let agent = agent_of(&session);
            let life = life_of(&session);
            match &target {
                Some(Some(target)) if agent.as_deref() == Some(target.as_str()) => {
                    return Ok(done(WaitOutcome::State, Some(&session), None));
                }
                Some(None) if agent != initial_agent || life != initial_life => {
                    let outcome = if matches!(session.state, SessionState::Exited { .. }) {
                        WaitOutcome::Exited
                    } else {
                        WaitOutcome::Changed
                    };
                    return Ok(done(outcome, Some(&session), None));
                }
                _ => {}
            }
            if let (Some(pattern), Some(terminal)) = (&pattern, session.terminal_id) {
                let mark = *marks.entry(terminal).or_insert(0);
                if let Some((new, total)) = self.ui.terminal_output_since(terminal, mark) {
                    marks.insert(terminal, total);
                    seen.extend_from_slice(&new);
                    if seen.len() > WAIT_KEPT_BYTES {
                        seen.drain(..seen.len() - WAIT_KEPT_BYTES);
                    }
                    if let Some(line) = capture::plain_lines(&seen)
                        .into_iter()
                        .find(|line| pattern.is_match(line))
                    {
                        let line: String = line.chars().take(1000).collect();
                        return Ok(done(WaitOutcome::Matched, Some(&session), Some(line)));
                    }
                }
            }
            let ended = matches!(session.state, SessionState::Exited { .. })
                && (exit || !matches!(initial_life.0, 3));
            if ended {
                return Ok(done(WaitOutcome::Exited, Some(&session), None));
            }
            if Instant::now() >= deadline {
                return Ok(done(WaitOutcome::TimedOut, Some(&session), None));
            }
        }
    }

    /// Whether typing into other sessions is on: in the file, and confirmed
    /// by the user in the window.
    fn send_allowed(&self) -> Result<(), Refusal> {
        let in_file = self.setting("mcp.allow_send") == Some(Value::Bool(true));
        let message = if !in_file {
            "nothing was typed: typing into other sessions is off. Only the user can turn it on, in termx Settings (Tools for Claude > Allow typing into other sessions, mcp.allow_send); even then termx asks them to allow every send"
        } else if !self.approval.get().allow_send {
            "nothing was typed: config.toml turns typing into other sessions on, but the user has not confirmed it in the termx window yet"
        } else {
            return Ok(());
        };
        Err(Refusal {
            kind: ErrorKind::RequiresUser,
            message: message.to_owned(),
            details: serde_json::to_value(RequiresUserKeys {
                keys: vec!["mcp.allow_send".to_owned()],
            })
            .ok(),
        })
    }

    /// `sessionSend`: types into another session once the user allows it.
    pub(super) fn send(
        &self,
        id: &str,
        text: Option<&str>,
        keys: &[String],
        caller: Option<&Session>,
        peer: Option<u32>,
        hangup: &Hangup,
    ) -> Result<Response, Refusal> {
        // Off unless the user turned it on; without a configuration, off.
        if let Err(refusal) = self.send_allowed() {
            info!(
                caller = caller
                    .map(|caller| caller.id.to_string())
                    .unwrap_or_default(),
                "a send to a session was refused: mcp.allow_send is not on"
            );
            return Err(refusal);
        }
        let text = text.unwrap_or("");
        check_text(text)?;
        if keys.len() > MAX_SEND_KEYS {
            return Err(Refusal::new(
                ErrorKind::Invalid,
                format!("at most {MAX_SEND_KEYS} keys at once"),
            ));
        }
        let mut typed_keys = Vec::with_capacity(keys.len());
        for key in keys {
            let typed = send_key(key).ok_or_else(|| {
                let names: Vec<&str> = SEND_KEYS.iter().map(|(name, _)| *name).collect();
                Refusal::new(
                    ErrorKind::Invalid,
                    format!("no key {key}: keys are {}", names.join(", ")),
                )
            })?;
            typed_keys.push(typed);
        }
        if text.is_empty() && keys.is_empty() {
            return Err(Refusal::new(
                ErrorKind::Invalid,
                "there is nothing to type: give a text, keys, or both",
            ));
        }
        let workspace = self.workspace()?;
        let who = self.who(&workspace, caller, peer)?;
        // A name or the end of an identifier is only looked for in the
        // project of the program that asks (every project when the user
        // allows reading all); an unverified program names a session by its
        // identifier only.
        // An unverified program names the session by its full identifier
        // only: not by name, the end of one, `focused` or `self`.
        if matches!(who, Who::Unverified)
            && SessionKey::from_raw(id.trim())
                .ok()
                .and_then(|key| workspace.session(&key))
                .is_none()
        {
            return Err(Refusal::new(
                ErrorKind::Unauthorized,
                "termx cannot tell which session this program runs in: it may only name the session to type into by its full identifier (termx session list)",
            ));
        }
        let project = match &who {
            Who::Session(_) if self.reads_all() => None,
            Who::Session(session) => Some(workspace.project_of(&session.cwd).key),
            Who::Unverified => Some(String::new()),
        };
        let target = self.resolve_target(&workspace, id, &who, project.as_deref())?;
        let id = target.id.as_str();
        let terminal = match (&target.state, target.terminal_id) {
            (SessionState::Running | SessionState::Starting, Some(terminal)) => terminal,
            _ => {
                return Err(Refusal::new(
                    ErrorKind::Unavailable,
                    format!("{id} has ended or is not running: there is nothing to type into"),
                ));
            }
        };
        // Its own session, as found from its process, or as it says when it
        // cannot be found.
        let own = match &who {
            Who::Session(session) => session.id == target.id,
            Who::Unverified => caller.is_some_and(|caller| caller.id == target.id),
        };
        if own {
            info!(session = %target.id, "a send into the session that asked was refused");
            return Err(Refusal::new(
                ErrorKind::Invalid,
                "a session cannot type into itself: send_to_session is for other sessions",
            ));
        }
        let key = who.key();
        if let Err(wait) = take(
            &mut lock(&self.limits).sends,
            &key,
            SEND_BURST,
            SEND_INTERVAL,
        ) {
            return Err(rate_limited("sends", wait));
        }
        let Some(_pending) = Slot::take(&self.pending_sends, MAX_PENDING_SENDS) else {
            return Err(Refusal::new(
                ErrorKind::RateLimited,
                "the user already has sends to answer: try again once they did",
            ));
        };
        let request = SendRequest {
            session: target.id.clone(),
            session_title: self.info(&target, &[], None).title,
            session_project: target.project.name.clone(),
            session_kind: kind_name(target.kind).to_owned(),
            caller: who.session().map(|session| session.id.clone()),
            caller_title: who
                .session()
                .map(|session| self.info(session, &[], None).title),
            text: text.to_owned(),
            keys: keys
                .iter()
                .map(|key| key.trim().to_ascii_lowercase())
                .collect(),
        };
        let asked_agent = agent_of(&target);
        drop(workspace);
        info!(
            caller = %key,
            session = %target.id,
            chars = text.chars().count(),
            keys = keys.len(),
            "a send to a session waits for the user"
        );
        let answer = self.ui.confirm_send(&request, self.confirm_timeout, hangup);
        let refused = |kind, outcome: &str, message: String| {
            info!(caller = %key, session = %target.id, outcome, "a send to a session was not typed");
            Err(Refusal::new(kind, message))
        };
        match answer {
            Confirmation::Allowed => {}
            Confirmation::Denied => {
                return refused(
                    ErrorKind::Denied,
                    "denied",
                    "the user denied it: nothing was typed. Do not ask again unless the user asks you to".to_owned(),
                );
            }
            Confirmation::TimedOut => {
                return refused(
                    ErrorKind::Denied,
                    "timedOut",
                    format!(
                        "the user did not allow it within {SEND_CONFIRM_SECONDS} s: nothing was typed"
                    ),
                );
            }
            Confirmation::Cancelled => {
                return refused(
                    ErrorKind::Denied,
                    "cancelled",
                    "the request went away before the user answered: nothing was typed".to_owned(),
                );
            }
            Confirmation::Unavailable(why) => {
                return refused(
                    ErrorKind::Unavailable,
                    "unavailable",
                    format!("nothing was typed: {why}"),
                );
            }
        }
        if hangup.is_set() {
            return refused(
                ErrorKind::Denied,
                "cancelled",
                "the request went away before it was typed: nothing was typed".to_owned(),
            );
        }
        // The session must still be as the user saw it: running the same
        // terminal, its agent doing the same.
        let workspace = self.workspace()?;
        let now = workspace.session(&target.id);
        let same = now.as_ref().is_some_and(|session| {
            session.terminal_id == Some(terminal)
                && matches!(
                    session.state,
                    SessionState::Running | SessionState::Starting
                )
        });
        let Some(now) = now.filter(|_| same) else {
            return refused(
                ErrorKind::Unavailable,
                "gone",
                format!("{id} ended or restarted while the user was asked: nothing was typed"),
            );
        };
        if agent_of(&now) != asked_agent {
            return refused(
                ErrorKind::Unavailable,
                "changed",
                format!(
                    "what {id} does changed while the user was asked ({} then, {} now): nothing was typed",
                    asked_agent.as_deref().unwrap_or("unknown"),
                    agent_of(&now).as_deref().unwrap_or("unknown")
                ),
            );
        }
        drop(workspace);
        let mut typing = Vec::with_capacity(1 + typed_keys.len());
        if !text.is_empty() {
            typing.push(text.as_bytes().to_vec());
        }
        typing.extend(typed_keys.iter().map(|typed| typed.as_bytes().to_vec()));
        for (index, bytes) in typing.iter().enumerate() {
            if index > 0 {
                std::thread::sleep(KEY_DELAY);
            }
            self.ui.type_into(terminal, bytes).map_err(|error| {
                info!(caller = %key, session = %target.id, "a send to a session failed");
                Refusal::new(ErrorKind::Internal, error.to_string())
            })?;
        }
        info!(caller = %key, session = %target.id, outcome = "allowed", "a send to a session was typed");
        let shown = self
            .workspace
            .upgrade()
            .map(|workspace| self.shown_sessions(&workspace))
            .unwrap_or_default();
        Ok(Response::with_result(&SessionSent {
            session: self.info(&now, &shown, who.session()),
        }))
    }

    /// The sessions a pane shows.
    pub(super) fn shown_sessions(&self, workspace: &Workspace) -> Vec<SessionKey> {
        workspace
            .layout()
            .panes()
            .into_iter()
            .filter_map(|(_, session)| session.cloned())
            .collect()
    }
}

/// What the client of a request that went away is told (nobody reads it).
pub(super) fn gone_away() -> Refusal {
    Refusal::new(ErrorKind::Unavailable, "the client went away")
}

/// `kind` as the protocol names it.
pub(super) fn kind_name(kind: SessionKind) -> &'static str {
    match kind {
        SessionKind::Claude => "claude",
        SessionKind::Shell => "shell",
        SessionKind::Background => "background",
    }
}

/// Whether the user, shown `text`, sees all of it: short, one line,
/// nothing invisible, no blank but the plain space, and no long run of
/// spaces that would push the rest out of sight.
fn check_text(text: &str) -> Result<(), Refusal> {
    if text.chars().count() > MAX_SEND_CHARS {
        return Err(Refusal::new(
            ErrorKind::Invalid,
            format!("a text is at most {MAX_SEND_CHARS} characters"),
        ));
    }
    if text
        .chars()
        .any(|c| c.is_control() || is_invisible(c) || (c != ' ' && is_blank(c)))
    {
        return Err(Refusal::new(
            ErrorKind::Invalid,
            "a text is one line of visible characters and plain spaces, without control, invisible or other blank characters: press keys (enter, tab...) with `keys`",
        ));
    }
    // Characters with no glyph of their own to show (private use,
    // unassigned), and stacks of combining marks that draw over the line.
    static UNSHOWN: std::sync::LazyLock<Option<regex::Regex>> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\p{Co}|\p{Cn}|\p{M}{3,}").ok());
    if UNSHOWN
        .as_ref()
        .is_none_or(|unshown| unshown.is_match(text))
    {
        return Err(Refusal::new(
            ErrorKind::Invalid,
            "a text has no private-use or unassigned characters, and at most 2 combining marks in a row",
        ));
    }
    let mut run = 0usize;
    for c in text.chars() {
        run = if c == ' ' { run + 1 } else { 0 };
        if run > MAX_SEND_SPACES {
            return Err(Refusal::new(
                ErrorKind::Invalid,
                format!("a text has at most {MAX_SEND_SPACES} spaces in a row"),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;

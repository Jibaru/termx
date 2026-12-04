//! The operations on sessions a program may ask for beyond listing and
//! opening them: titling its own session (`sessionRename`), and
//! supervising another one: reading it (`sessionRead`), waiting on it
//! (`sessionWait`) and typing into it (`sessionSend`). See "Sessions" in
//! `docs/protocol.md`.
//!
//! # Who a caller is
//!
//! A request names the session it comes from (`caller`, from
//! `TERMX_SESSION_ID`), which only the ticket vouches for. Where the
//! system tells which process connected (always on macOS, Linux and
//! Windows: [`Incoming::peer`](crate::socket::Incoming::peer)), termx
//! checks the claim: a program runs in a session when its process descends
//! from the process of that session's terminal. So:
//!
//! - `sessionRename` titles the caller's session only, and only when the
//!   process that asks runs in it.
//! - `sessionSend` never types into the session the process that asks runs
//!   in, whatever session it names as its caller.
//!
//! # Typing into a session
//!
//! Off unless the user turned `mcp.allow_send` on (a key tools may not
//! change). Even then every send waits for the user to allow it in the
//! window ([`Ui::confirm_send`]), which shows the session and the exact
//! text; no answer within [`SEND_CONFIRM_SECONDS`] is a no. Every send is
//! logged: who asked, which session, how many characters and keys, and the
//! answer; never the text.

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use serde_json::Value;
use termx_protocol::control::{
    DEFAULT_READ_LINES, DEFAULT_WAIT_SECONDS, MAX_PATTERN_CHARS, MAX_READ_LINES, MAX_SEND_CHARS,
    MAX_SEND_KEYS, MAX_SESSION_TITLE_CHARS, MAX_WAIT_SECONDS, RetryAfter, SEND_CONFIRM_SECONDS,
    SEND_KEYS, SessionCapture, SessionRenamed, SessionSent, SessionWaited, WaitOutcome, send_key,
};
use termx_protocol::{ErrorKind, Response};

use super::{Controller, RateLimiter, Refusal, is_invisible};
use crate::diagnostics::tracing::info;
use crate::pty::lock;
use crate::session::capture;
use crate::workspace::{Session, SessionKey, SessionState, Workspace};

/// How many titles one session may give itself at once.
pub const RENAME_BURST: u32 = 3;

/// How often a session may give itself a title after its burst.
pub const RENAME_INTERVAL: Duration = Duration::from_secs(20);

/// How many sends one session may ask for at once.
pub const SEND_BURST: u32 = 2;

/// How often a session may ask for a send after its burst.
pub const SEND_INTERVAL: Duration = Duration::from_secs(15);

/// The most sends waiting for the user at once, all sessions together.
pub const MAX_PENDING_SENDS: usize = 3;

/// The most waits at once, all sessions together.
pub const MAX_WAITS: usize = 16;

/// How often a wait looks at the session.
pub const WAIT_POLL: Duration = Duration::from_millis(200);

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
const AGENT_STATES: &[&str] = &["working", "waitingForPermission", "waitingForInput", "done"];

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
    /// The session that asks, when it said.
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
    /// The user could not be asked (no window): do not.
    Unavailable(String),
}

/// The counts of [`Controller`] for these operations.
#[derive(Debug, Default)]
pub(super) struct Limits {
    renames: HashMap<String, RateLimiter>,
    sends: HashMap<String, RateLimiter>,
}

/// One more of something counted at once, given back when dropped.
struct Slot<'a>(&'a std::sync::atomic::AtomicUsize);

impl<'a> Slot<'a> {
    fn take(counter: &'a std::sync::atomic::AtomicUsize, max: usize) -> Option<Self> {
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

fn rate_limited(what: &str, wait: Duration) -> Refusal {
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
fn take(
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
fn agent_of(session: &Session) -> Option<String> {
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

impl Controller {
    /// The session `id` names, or `unknownSession`.
    fn target(workspace: &Workspace, id: &str) -> Result<Session, Refusal> {
        SessionKey::from_raw(id)
            .ok()
            .and_then(|key| workspace.session(&key))
            .ok_or_else(|| Refusal::new(ErrorKind::UnknownSession, format!("no session {id}")))
    }

    /// Whether the process `peer` runs in `session`: it descends from the
    /// process of its terminal. `None` when that cannot be told: the
    /// system did not say who connected, or does not tell the parents of
    /// processes.
    fn runs_in(&self, peer: Option<u32>, session: &Session) -> Option<bool> {
        let peer = peer?;
        let Some(process) = session
            .terminal_id
            .and_then(|terminal| self.ui.terminal_process(terminal))
        else {
            // No process: nothing runs in it.
            return Some(false);
        };
        termx_protocol::parent::descends_from(peer, process)
    }

    /// `sessionRename`: titles the caller's own session.
    pub(super) fn rename(
        &self,
        workspace: &Workspace,
        title: Option<&str>,
        caller: Option<&Session>,
        peer: Option<u32>,
    ) -> Result<Response, Refusal> {
        let caller = caller.ok_or_else(|| {
            Refusal::new(
                ErrorKind::Invalid,
                "rename_session titles the session it runs in: TERMX_SESSION_ID names no session of termx",
            )
        })?;
        if self.runs_in(peer, caller) == Some(false) {
            info!(
                session = %caller.id,
                "a program that does not run in a session asked to title it: refused"
            );
            return Err(Refusal::new(
                ErrorKind::Unauthorized,
                format!(
                    "this program does not run in {}: a program may only title the session it runs in",
                    caller.id
                ),
            ));
        }
        if let Some(config) = &self.config
            && let Ok((Value::Bool(false), _)) = config.get(Some("claude.auto_title"))
        {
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
            session: self.info(&session, &shown, Some(caller)),
        }))
    }

    /// `sessionRead`: the screen of a session, and lines above it.
    pub(super) fn read(
        &self,
        workspace: &Workspace,
        id: &str,
        lines: Option<u32>,
        caller: Option<&Session>,
    ) -> Result<Response, Refusal> {
        let session = Self::target(workspace, id)?;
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
            session: self.info(&session, &shown, caller),
            screen: read.screen.join("\n"),
            scrollback_lines: u32::try_from(read.scrollback.len()).unwrap_or(u32::MAX),
            scrollback: read.scrollback.join("\n"),
            cols: output.cols,
            rows: output.rows,
        }))
    }

    /// `sessionWait`: waits for an agent state, a change, or a pattern in
    /// new output.
    pub(super) fn wait(
        &self,
        id: &str,
        state: Option<&str>,
        pattern: Option<&str>,
        timeout_seconds: Option<u32>,
        caller: Option<&Session>,
    ) -> Result<Response, Refusal> {
        let workspace = self.workspace()?;
        let start = Self::target(&workspace, id)?;
        let state = state.map(str::trim).filter(|state| !state.is_empty());
        let target = match state {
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
        let started = Instant::now();
        let deadline = started + self.wait_second * seconds;
        let initial_agent = agent_of(&start);
        let initial_life = life_of(&start);
        let done = |outcome: WaitOutcome, session: Option<&Session>, matched: Option<String>| {
            let session = session.map(|session| self.info(session, &[], caller));
            Response::with_result(&SessionWaited {
                outcome,
                session,
                matched,
                waited_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            })
        };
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
                && !matches!(initial_life.0, 3);
            if ended {
                return Ok(done(WaitOutcome::Exited, Some(&session), None));
            }
            if Instant::now() >= deadline {
                return Ok(done(WaitOutcome::TimedOut, Some(&session), None));
            }
        }
    }

    /// `sessionSend`: types into another session once the user allows it.
    pub(super) fn send(
        &self,
        id: &str,
        text: Option<&str>,
        keys: &[String],
        caller: Option<&Session>,
        peer: Option<u32>,
    ) -> Result<Response, Refusal> {
        // Off unless the user turned it on; without a configuration, off.
        let allowed = self
            .config
            .as_ref()
            .and_then(|config| config.get(Some("mcp.allow_send")).ok())
            .is_some_and(|(value, _)| value == Value::Bool(true));
        if !allowed {
            info!(
                caller = caller
                    .map(|caller| caller.id.to_string())
                    .unwrap_or_default(),
                "a send to a session was refused: the user has not turned mcp.allow_send on"
            );
            return Err(Refusal {
                kind: ErrorKind::RequiresUser,
                message: "nothing was typed: typing into other sessions is off. Only the user can turn it on, in termx Settings (Tools for Claude > Allow typing into other sessions, mcp.allow_send); even then termx asks them to allow every send".to_owned(),
                details: serde_json::to_value(termx_protocol::control::RequiresUserKeys {
                    keys: vec!["mcp.allow_send".to_owned()],
                })
                .ok(),
            });
        }
        let text = text.unwrap_or("");
        if text.chars().count() > MAX_SEND_CHARS {
            return Err(Refusal::new(
                ErrorKind::Invalid,
                format!("a text is at most {MAX_SEND_CHARS} characters"),
            ));
        }
        // What the user is shown is exactly what is typed: nothing that
        // would not show, or would move or hide the rest.
        if text.chars().any(|c| c.is_control() || is_invisible(c)) {
            return Err(Refusal::new(
                ErrorKind::Invalid,
                "a text is one line without control or invisible characters: press keys (enter, tab...) with `keys`",
            ));
        }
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
        let target = Self::target(&workspace, id)?;
        let terminal = match (&target.state, target.terminal_id) {
            (SessionState::Running | SessionState::Starting, Some(terminal)) => terminal,
            _ => {
                return Err(Refusal::new(
                    ErrorKind::Unavailable,
                    format!("{id} has ended or is not running: there is nothing to type into"),
                ));
            }
        };
        let own = caller.is_some_and(|caller| caller.id == target.id)
            || self.runs_in(peer, &target) == Some(true);
        if own {
            info!(session = %target.id, "a send into the session that asked was refused");
            return Err(Refusal::new(
                ErrorKind::Invalid,
                "a session cannot type into itself: send_to_session is for other sessions",
            ));
        }
        if caller.is_none() && peer.is_none() {
            return Err(Refusal::new(
                ErrorKind::Invalid,
                "send_to_session works from a session of termx: TERMX_SESSION_ID names none",
            ));
        }
        let who = caller
            .map(|caller| caller.id.to_string())
            .unwrap_or_default();
        if let Err(wait) = take(
            &mut lock(&self.limits).sends,
            &who,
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
            caller: caller.map(|caller| caller.id.clone()),
            caller_title: caller.map(|caller| self.info(caller, &[], None).title),
            text: text.to_owned(),
            keys: keys
                .iter()
                .map(|key| key.trim().to_ascii_lowercase())
                .collect(),
        };
        drop(workspace);
        info!(
            caller = %who,
            session = %target.id,
            chars = text.chars().count(),
            keys = keys.len(),
            "a send to a session waits for the user"
        );
        let answer = self.ui.confirm_send(&request, self.confirm_timeout);
        let refused = |kind, outcome: &str, message: String| {
            info!(caller = %who, session = %target.id, outcome, "a send to a session was not typed");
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
            Confirmation::Unavailable(why) => {
                return refused(
                    ErrorKind::Unavailable,
                    "unavailable",
                    format!("nothing was typed: {why}"),
                );
            }
        }
        // The session must still be the one the user allowed: running the
        // same terminal.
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
                info!(caller = %who, session = %target.id, "a send to a session failed");
                Refusal::new(ErrorKind::Internal, error.to_string())
            })?;
        }
        info!(caller = %who, session = %target.id, outcome = "allowed", "a send to a session was typed");
        let shown = self
            .workspace
            .upgrade()
            .map(|workspace| self.shown_sessions(&workspace))
            .unwrap_or_default();
        Ok(Response::with_result(&SessionSent {
            session: self.info(&now, &shown, caller),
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

#[cfg(test)]
mod tests;

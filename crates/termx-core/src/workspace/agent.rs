//! What the agent of a session is doing, from the hooks of Claude Code and
//! from what the program reports in its output.
//!
//! termx has two sources, and needs neither:
//!
//! - **The hooks** of its Claude Code plugin report every event of Claude
//!   Code to termx ([`termx_protocol::HookEvent`]); a [`Tracker`] per
//!   session turns them into an [`AgentState`]. They also give the
//!   conversation to resume, and the process of Claude Code.
//! - **The Program Status Protocol** (`OSC 7501`,
//!   [`program_status`](crate::program_status)): the program writes its
//!   state in its own output. Claude Code does since 2.1.295, and so can any
//!   other program, in any kind of session. termx reads it in the output of
//!   every session, plugin or not.
//!
//! termx never reads the transcript of Claude Code, and never guesses from
//! what is printed: a state comes from a report, or degrades to
//! [`AgentStatus::Unknown`] when termx can no longer vouch for it.
//!
//! # Two sources
//!
//! An [`Agent`] keeps both and shows one, by this rule: **once the program
//! reports through the protocol, its reports are the authority on what it
//! does.** While the terminal holds a record that still matters (anything
//! but a `done` or an `error` the user has already seen), that record is
//! shown, whatever the hooks say, and the hooks only serve what the
//! protocol cannot say: the conversation to resume and the process of
//! Claude Code to watch. When the terminal holds no such record (the
//! program never reported, or what it reported has ended, been cleared, or
//! been seen), what the hooks say is shown.
//!
//! Comparing the times of the two would not do: the hooks run in processes
//! of their own and say nothing when Claude Code is interrupted, so a hook
//! that ran a few milliseconds after the program said `idle` would keep a
//! `working` that no one ends. The program's own word is always the
//! latest one about itself.
//!
//! Claude Code with the plugin reports through both, and they agree. A
//! program without hooks, or a Claude Code without the plugin, is shown
//! from its reports alone; a Claude Code older than 2.1.295 from its hooks
//! alone. [`AgentState::source`] says which one is shown.
//!
//! The terminal keeps the records of the protocol (up to 256, one per
//! `id`); the one that matters most speaks for the session (see
//! [`Records::summary`]): `blocked` with `kind=permission` is
//! `waitingForPermission`, with `kind=question` (or no kind)
//! `waitingForInput`, with `kind=auth` `waitingForAuth`; `error` is
//! `error`, `idle` is `idle`, and `working` and `done` are themselves.
//!
//! # The events of the hooks
//!
//! | Event                                        | Becomes                                     |
//! | -------------------------------------------- | ------------------------------------------- |
//! | `SessionStart` (`startup`, `resume`, `clear`, `fork`) | `unknown` (Claude waits at its prompt; nothing asked yet) |
//! | `SessionStart` (`compact`)                   | unchanged                                   |
//! | Enter, a digit or Escape typed in the terminal while it waits for permission | `working` |
//! | `UserPromptSubmit`                           | `working`                                   |
//! | `PreToolUse`                                 | `working` (but never ends a permission wait); `waitingForInput` for `AskUserQuestion` and `ExitPlanMode` |
//! | `PostToolUse`, `PostToolUseFailure`, `PermissionDenied` | `working`                        |
//! | `PermissionRequest`                          | `waitingForPermission`                      |
//! | `Notification` `permission_prompt`           | `waitingForPermission`                      |
//! | `Notification` `elicitation_dialog`, `elicitation_url_dialog`, `agent_needs_input` | `waitingForInput` |
//! | `Notification` `elicitation_complete`, `elicitation_response` | `working`                  |
//! | `Notification` `idle_prompt`                 | `waitingForInput` unless already waiting or `done` |
//! | `Elicitation` / `ElicitationResult`          | `waitingForInput` / `working`               |
//! | `Stop`                                       | `done`                                      |
//! | `StopFailure`                                | `waitingForInput`                           |
//! | `SubagentStart`, `SubagentStop`, others      | unchanged (they still show Claude is alive) |
//! | `SessionEnd`                                 | no agent (`null`)                           |
//!
//! `done` and `waitingForInput` are both Claude at its prompt, and differ
//! in what the user is to do. `done` is a turn that ended normally
//! (`Stop`): Claude finished what it was asked, and the user reads the
//! result when they like. `waitingForInput` is Claude needing an answer to
//! go on, or a turn that could not end (`StopFailure`: a rate limit, an
//! authentication or server error, which the user must deal with). Claude's
//! own reminder that it waits (`idle_prompt`, about 60 s after a turn) does
//! not turn `done` into `waitingForInput`: nothing new is asked.
//!
//! # Waiting
//!
//! `waitingForPermission`, `waitingForAuth`, `waitingForInput`, `done` and
//! `error` all wait for the user. [`AgentState::waiting_since`] is set when the agent starts waiting
//! and kept while it goes from one of them to another (it waited all
//! along); it is cleared when the agent works again. "The session that has
//! waited longest" is the one with the smallest `waiting_since`.
//!
//! # Order, repeats and other agents
//!
//! Each hook runs in a process of its own, so reports can arrive out of
//! order or twice. Each carries the time its hook started; a report older
//! than the last one applied is dropped, and applying the same one twice
//! changes nothing.
//!
//! One terminal can run more than one Claude Code: a `claude -p` started by
//! the agent itself, or a new `claude` in a shell. The tracker follows one
//! conversation, the *current* one, and ignores the others. Another
//! conversation becomes the current one when it starts (`SessionStart`)
//! and the current one has ended, or was replaced on purpose (`/clear`,
//! `/resume`, `--fork-session`: sources `clear`, `resume`, `fork`,
//! `compact`), or does not work at the moment (a `claude -p` started by the
//! agent runs while the agent works, so it never takes over). Its
//! identifier becomes the conversation of the session, which `claude
//! --resume` resumes.
//!
//! Hooks also run for subagents. A subagent that asks for something makes
//! the session wait like the main agent does; only that subagent, or the
//! main agent, ends that wait. A subagent never turns `done` into
//! `working`: a turn that ended stays ended while background work goes on.
//!
//! # Lifetime
//!
//! - **`working` and blocked records** end when the process of the terminal
//!   exits, when the process of Claude Code that the hooks named is gone,
//!   or when a new shell prompt starts (`OSC 133;A`, which a shell with
//!   shell integration prints). A new prompt also ends what the hooks said
//!   while the agent worked or waited: the Claude Code that said it is no
//!   longer in the foreground.
//! - **`done` and `error`** stay, even after the process exits, until the
//!   user has seen the session: pressed a key in its terminal (not the
//!   answers the terminal gives to programs on its own), or acted on the
//!   layout while it was in the focused pane. They are then shown dimmed
//!   ([`AgentState::seen`]) and ask for nothing, until the next report.
//! - **`idle`** stays until it is replaced, and goes with the process or
//!   when a new shell prompt starts. An `idle` alone never hides a wait
//!   the hooks report: it only speaks for the session while the hooks say
//!   nothing louder.
//! - A full reset of the terminal (`ESC c`) removes every record.
//! - Stopping or starting the session again forgets everything.
//!
//! The protocol has no heartbeat, and a program that reports does not have
//! to repeat itself: no record goes stale with time.
//!
//! ## The silence limit, for the hooks alone
//!
//! The hooks say nothing when Claude Code is interrupted (Escape during a
//! turn ends it without a `Stop`), so a state that comes from the hooks
//! alone keeps a safety net: `working` with neither a report nor any output
//! in the terminal for [`WORKING_SILENCE_LIMIT`] becomes `unknown`, marked
//! [`stale`](AgentState::stale) (Claude Code animates its status while it
//! works, so a working agent is never silent that long). It applies whenever
//! what is shown comes from the hooks, and never to a record: a Claude Code
//! that reports through the protocol says `idle` when it is interrupted,
//! and needs no guess. The hooks also name the process of
//! Claude Code ([`termx_protocol::HookEvent::pid`]); once two reports agree
//! on it, termx checks every [`AGENT_CHECK_INTERVAL`] that it still runs,
//! and when it does not, what the hooks said becomes `unknown`, and the
//! `working` and blocked records go too.
//!
//! The agent state is never saved: a restored session has none until its
//! program reports again. Only the identifier of the conversation is saved,
//! to resume it.

use std::time::Duration;

use termx_protocol::HookEvent;

use super::model::{AgentState, AgentStatus, MAX_AGENT_MESSAGE_CHARS};
use crate::agent_identity::{AgentId, Foreground, Identity};
use crate::program_status::parse::display_text;
use crate::program_status::{BlockKind, Event, Records, Sequence, State, Summary};

/// How long an agent may be `working` without a report from its hooks and
/// without printing anything before termx stops vouching for it, while
/// what is shown comes from the hooks. See the
/// [module documentation](self#the-silence-limit-for-the-hooks-alone).
pub const WORKING_SILENCE_LIMIT: Duration = Duration::from_secs(60);

/// How often termx checks that the process of Claude Code still runs, and
/// that a working agent is not silent. See the
/// [module documentation](self#the-silence-limit-for-the-hooks-alone).
pub const AGENT_CHECK_INTERVAL: Duration = Duration::from_secs(2);

/// How far in the future a report may be dated, in microseconds. A report
/// dated later is taken as dated that much after it arrived: the clock of a
/// hook is the clock of this machine, so that only happens when the clock
/// moved, and a report from the future must not shut out the next ones
/// for long.
pub const MAX_FUTURE: Duration = Duration::from_secs(2);

/// The sources of `SessionStart` that replace the conversation on purpose.
const REPLACING_SOURCES: &[&str] = &["clear", "resume", "fork", "compact"];

/// What a report changed.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Applied {
    /// The agent state changed.
    pub changed: bool,
    /// The conversation the session follows now, when it changed.
    pub conversation: Option<String>,
    /// The report was about the current conversation and said what the
    /// agent does: it counts as the latest news of the hooks, even when it
    /// repeats what they said before.
    pub stated: bool,
}

/// Follows the agent of one session. See the [module documentation](self).
#[derive(Debug, Default, Clone)]
pub(crate) struct Tracker {
    state: Option<AgentState>,
    /// The conversation followed.
    current: Option<String>,
    /// The current conversation said it ended (`SessionEnd`), or its
    /// process is gone.
    ended: bool,
    /// When the last report applied was made, in microseconds.
    last_at: u64,
    /// When the last report from the current conversation arrived, in
    /// milliseconds.
    last_report_ms: u64,
    /// The subagent the agent waits for, when a subagent asked.
    waiting_for: Option<String>,
    /// The process of Claude Code once two reports agreed on it.
    process: Option<u32>,
    /// The process the last report named, not confirmed yet.
    candidate: Option<u32>,
}

impl Tracker {
    /// The state to show.
    pub fn state(&self) -> Option<&AgentState> {
        self.state.as_ref()
    }

    /// Forgets everything: the terminal of the session started again or
    /// went away.
    pub fn reset(&mut self) -> bool {
        let had = self.state.is_some();
        *self = Self::default();
        had
    }

    /// Applies a report that arrived at `now_ms`.
    pub fn apply(&mut self, event: &HookEvent, now_ms: u64) -> Applied {
        let at = event.at.min(
            now_ms
                .saturating_mul(1000)
                .saturating_add(u64::try_from(MAX_FUTURE.as_micros()).unwrap_or(u64::MAX)),
        );
        if at < self.last_at {
            return Applied::default();
        }
        let name = event.name.as_str();
        let id = event.claude_session_id.as_deref();
        let mut applied = Applied::default();

        // Which conversation this is.
        let is_current = match (&self.current, id) {
            (_, None) => true,
            (None, Some(id)) => {
                self.follow(id);
                applied.conversation = Some(id.to_owned());
                true
            }
            (Some(current), Some(id)) if current == id => true,
            (Some(_), Some(id)) => {
                let takes_over = self.ended
                    || (name == "SessionStart"
                        && (event
                            .source
                            .as_deref()
                            .is_some_and(|source| REPLACING_SOURCES.contains(&source))
                            || !self.is_working()));
                if takes_over {
                    self.follow(id);
                    applied.conversation = Some(id.to_owned());
                }
                takes_over
            }
        };
        if !is_current {
            return applied;
        }
        self.last_at = at;
        self.last_report_ms = now_ms;
        if event.agent.is_none() {
            self.note_process(event.pid);
        }

        let before = self.state.clone();
        if name == "SessionEnd" {
            applied.stated = true;
            self.state = None;
            self.ended = true;
            self.process = None;
            self.candidate = None;
            self.waiting_for = None;
        } else {
            self.ended = false;
            if let Some(status) = self.next_status(event) {
                applied.stated = true;
                self.enter(status, event.agent.as_deref(), now_ms);
            } else if self.state.is_none() || self.state.as_ref().is_some_and(|s| s.stale) {
                // Any report shows the agent is there again.
                self.enter(self.status().unwrap_or(AgentStatus::Unknown), None, now_ms);
                if let Some(state) = &mut self.state {
                    state.stale = false;
                }
            }
        }
        applied.changed = self.state != before;
        applied
    }

    /// The user answered a permission prompt in the terminal (see
    /// [`is_answer`]): the agent works again. Its next report says what it
    /// does exactly. Returns whether the state changed; only a permission
    /// wait is ended this way.
    pub fn user_answered(&mut self, now_ms: u64) -> bool {
        if self.status() != Some(AgentStatus::WaitingForPermission) {
            return false;
        }
        self.enter(AgentStatus::Working, None, now_ms);
        true
    }

    /// A new shell prompt started in the terminal (`OSC 133;A`): the Claude
    /// Code that worked or waited in it is gone, whatever it last said.
    /// Returns whether the state changed.
    pub fn prompt_started(&mut self) -> bool {
        if !matches!(
            self.status(),
            Some(
                AgentStatus::Working
                    | AgentStatus::WaitingForPermission
                    | AgentStatus::WaitingForInput
            )
        ) {
            return false;
        }
        self.state = None;
        self.ended = true;
        self.process = None;
        self.candidate = None;
        self.waiting_for = None;
        true
    }

    /// Degrades a state termx can no longer vouch for. `last_output_ms` is
    /// when the terminal last printed something, `silence_limit` is
    /// [`WORKING_SILENCE_LIMIT`] but for tests, and `running` says whether
    /// a process runs. Returns whether the state changed.
    pub fn check(
        &mut self,
        now_ms: u64,
        last_output_ms: u64,
        silence_limit: Duration,
        running: impl Fn(u32) -> bool,
    ) -> bool {
        let Some(state) = &self.state else {
            return false;
        };
        if let Some(process) = self.process
            && !running(process)
        {
            self.process = None;
            self.candidate = None;
            self.ended = true;
            self.degrade(now_ms);
            return true;
        }
        let silent_since = self.last_report_ms.max(last_output_ms);
        let limit = u64::try_from(silence_limit.as_millis()).unwrap_or(u64::MAX);
        if state.status == AgentStatus::Working && now_ms.saturating_sub(silent_since) >= limit {
            self.degrade(now_ms);
            return true;
        }
        false
    }

    /// Whether [`check`](Self::check) has anything to watch.
    pub fn needs_checks(&self) -> bool {
        self.state.as_ref().is_some_and(|state| {
            self.process.is_some() || state.status == AgentStatus::Working && !state.stale
        })
    }

    fn status(&self) -> Option<AgentStatus> {
        self.state.as_ref().map(|state| state.status)
    }

    fn is_working(&self) -> bool {
        self.state
            .as_ref()
            .is_some_and(|state| state.status == AgentStatus::Working && !state.stale)
    }

    /// Starts following the conversation `id`.
    fn follow(&mut self, id: &str) {
        self.current = Some(id.to_owned());
        self.ended = false;
        self.process = None;
        self.candidate = None;
        self.waiting_for = None;
    }

    /// Confirms the process of Claude Code once two reports name it.
    fn note_process(&mut self, pid: Option<u32>) {
        let Some(pid) = pid else { return };
        if self.process.is_some() {
            return;
        }
        if self.candidate == Some(pid) {
            self.process = Some(pid);
        } else {
            self.candidate = Some(pid);
        }
    }

    /// The status `event` leads to, or `None` when it changes nothing.
    fn next_status(&self, event: &HookEvent) -> Option<AgentStatus> {
        use AgentStatus::{Done, Unknown, WaitingForInput, WaitingForPermission, Working};

        let current = self.status();
        let next = match event.name.as_str() {
            "SessionStart" => {
                if event.source.as_deref() == Some("compact") {
                    return current.is_none().then_some(Unknown);
                }
                Unknown
            }
            "UserPromptSubmit" => Working,
            "PreToolUse" => match event.tool.as_deref() {
                Some("AskUserQuestion" | "ExitPlanMode") => WaitingForInput,
                // The hooks are asynchronous: the PreToolUse of a tool can
                // be dated after the PermissionRequest it led to. A prompt
                // that is open stays open until the tool ran or failed,
                // the user acted on it in the terminal, or the turn ended.
                _ if current == Some(WaitingForPermission) => return None,
                _ => Working,
            },
            "PostToolUse" | "PostToolUseFailure" | "PermissionDenied" | "ElicitationResult" => {
                Working
            }
            "PermissionRequest" => WaitingForPermission,
            "Elicitation" => WaitingForInput,
            "Notification" => match event.notification_type.as_deref()? {
                "permission_prompt" => WaitingForPermission,
                "elicitation_dialog" | "elicitation_url_dialog" | "agent_needs_input" => {
                    WaitingForInput
                }
                "elicitation_complete" | "elicitation_response" => Working,
                "idle_prompt" => match current {
                    Some(WaitingForPermission | WaitingForInput | Done) => return None,
                    _ => WaitingForInput,
                },
                _ => return None,
            },
            "Stop" => Done,
            "StopFailure" => WaitingForInput,
            "SubagentStop" if event.agent.is_some() && event.agent == self.waiting_for => Working,
            _ => return None,
        };
        // What a subagent may not do: end a wait it did not cause, or
        // reopen a turn that ended.
        if let Some(agent) = &event.agent {
            let waiting = matches!(current, Some(WaitingForPermission | WaitingForInput));
            if next == Working {
                if current == Some(Done) {
                    return None;
                }
                if waiting && self.waiting_for.as_ref() != Some(agent) {
                    return None;
                }
            }
        }
        Some(next)
    }

    /// Enters `status`, asked by the subagent `agent` if any.
    fn enter(&mut self, status: AgentStatus, agent: Option<&str>, now_ms: u64) {
        let waits = status.is_waiting();
        if waits && !self.status().is_some_and(AgentStatus::is_waiting) {
            self.waiting_for = agent.map(str::to_owned);
        } else if !waits {
            self.waiting_for = None;
        }
        let previous = self.state.take();
        let waiting_since = match (&previous, waits) {
            (_, false) => None,
            (Some(previous), true) if !previous.stale => previous.waiting_since.or(Some(now_ms)),
            _ => Some(now_ms),
        };
        let since = match &previous {
            Some(previous) if previous.status == status && !previous.stale => previous.since,
            _ => now_ms,
        };
        self.state = Some(AgentState::new(status, waiting_since, since));
    }

    /// The agent may not be doing what was last reported.
    fn degrade(&mut self, now_ms: u64) {
        self.waiting_for = None;
        self.state = Some(AgentState::new(AgentStatus::Unknown, None, now_ms).stale());
    }
}

/// What the agent of one session does, from both sources: the hooks of
/// Claude Code ([`Tracker`]) and the records the program reports in its
/// output ([`Records`]). See the [module documentation](self#two-sources).
#[derive(Debug, Default, Clone)]
pub(crate) struct Agent {
    hooks: Tracker,
    /// The user has seen the `done` the hooks report.
    hooks_seen: bool,
    records: Records,
    /// What is shown: [`Session::agent`](super::Session::agent).
    shown: Option<AgentState>,
    /// Which agent runs: [`Session::agent_id`](super::Session::agent_id).
    identity: Identity,
    /// The session is a Claude Code session (`SessionKind::Claude`).
    claude_session: bool,
}

impl Agent {
    /// The agent of a session, a Claude Code session or not.
    pub fn new(claude_session: bool) -> Self {
        Self {
            claude_session,
            ..Self::default()
        }
    }

    /// The state to show.
    pub fn state(&self) -> Option<&AgentState> {
        self.shown.as_ref()
    }

    /// Which agent runs in the session, when termx knows: see
    /// [`agent_identity`](crate::agent_identity).
    pub fn agent_id(&self) -> Option<AgentId> {
        self.identity.current(self.claude_session)
    }

    /// Forgets everything: the session stopped or starts again. Returns
    /// whether something was shown.
    pub fn reset(&mut self) -> bool {
        let had = self.shown.is_some();
        *self = Self::new(self.claude_session);
        had
    }

    /// Runs a change, then keeps or lets go of the identity of a finished
    /// run ([`Identity::settle`]).
    fn identified<R>(&mut self, change: impl FnOnce(&mut Self) -> R) -> R {
        let before = self.agent_id();
        let result = change(self);
        let unseen_result = self.shown.as_ref().is_some_and(|state| {
            matches!(state.status, AgentStatus::Done | AgentStatus::Error) && !state.seen
        });
        self.identity
            .settle(before, unseen_result, self.claude_session);
        result
    }

    /// Applies a report of a hook that arrived at `now_ms`. `changed` says
    /// whether the state shown changed.
    pub fn apply_hook(&mut self, event: &HookEvent, now_ms: u64) -> Applied {
        self.identified(|agent| {
            let mut applied = agent.hooks.apply(event, now_ms);
            if applied.stated {
                agent.hooks_seen = false;
                // Claude Code reports through its hooks: that is who runs,
                // until its conversation ends.
                agent.identity.hooks(event.name != "SessionEnd");
            }
            applied.changed = agent.refresh(now_ms);
            applied
        })
    }

    /// Applies what the scanner found in the output, at `now_ms`. Returns
    /// whether the state shown changed. Queries are answered by the filter
    /// of the output, not here.
    pub fn apply_status(&mut self, events: &[Event], now_ms: u64) -> bool {
        self.identified(|agent| {
            for event in events {
                match event {
                    Event::Status(Ok(sequence), _) => {
                        agent.records.apply(sequence);
                        match sequence {
                            Sequence::Report(report) => {
                                if let Some(app) = &report.app {
                                    agent.identity.app(app);
                                }
                            }
                            Sequence::Clear { id: None } => agent.identity.app_cleared(),
                            Sequence::Clear { .. } | Sequence::Query => {}
                        }
                    }
                    Event::Status(Err(_), _) => {}
                    Event::PromptStart => {
                        agent.records.end_prompt();
                        agent.hooks.prompt_started();
                        agent.identity.run_ended();
                    }
                    Event::FullReset => {
                        agent.records.reset();
                        agent.identity.app_cleared();
                    }
                }
            }
            agent.refresh(now_ms)
        })
    }

    /// What runs in the foreground of the terminal now. Returns whether
    /// the agent shown changed.
    pub fn sampled(&mut self, foreground: Foreground) -> bool {
        let before = self.agent_id();
        self.identified(|agent| agent.identity.sampled(foreground));
        self.agent_id() != before
    }

    /// What the user typed in the terminal: an answer to a permission
    /// prompt ends the wait the hooks report ([`is_answer`]), and a key
    /// the user pressed means they have seen the session
    /// ([`is_user_presence`]). Returns whether the state shown changed.
    pub fn user_input(&mut self, input: &[u8], now_ms: u64) -> bool {
        self.identified(|agent| {
            if is_answer(input) {
                agent.hooks.user_answered(now_ms);
            }
            if is_user_presence(input) {
                agent.mark_seen();
            }
            agent.refresh(now_ms)
        })
    }

    /// The user has seen the session: a `done` or an `error` is dimmed.
    /// Returns whether the state shown changed.
    pub fn seen(&mut self, now_ms: u64) -> bool {
        self.identified(|agent| {
            agent.mark_seen();
            agent.refresh(now_ms)
        })
    }

    fn mark_seen(&mut self) {
        self.records.mark_seen();
        if self
            .hooks
            .state()
            .is_some_and(|state| state.status == AgentStatus::Done && !state.stale)
        {
            self.hooks_seen = true;
        }
    }

    /// The process of the terminal exited: what the hooks said is over,
    /// and so are the `working`, `blocked` and `idle` records. A `done` or
    /// an `error` stays until the user has seen it. Returns whether the
    /// state shown changed.
    pub fn process_exited(&mut self, now_ms: u64) -> bool {
        self.identified(|agent| {
            agent.hooks.reset();
            agent.hooks_seen = false;
            agent.records.end_process();
            agent.identity.run_ended();
            agent.refresh(now_ms)
        })
    }

    /// Degrades what the hooks said when termx can no longer vouch for it
    /// (see [`Tracker::check`]); when the process of Claude Code is gone,
    /// its `working` and `blocked` records go with it. The silence limit
    /// applies whenever what is shown comes from the hooks, that is while
    /// the records do not speak for the session ([`Self::records_rule`]).
    /// Returns whether the state shown changed.
    pub fn check(
        &mut self,
        now_ms: u64,
        last_output_ms: u64,
        silence_limit: Duration,
        running: impl Fn(u32) -> bool,
    ) -> bool {
        let limit = if self.records_rule() {
            Duration::MAX
        } else {
            silence_limit
        };
        let watched_process = self.hooks.process.is_some();
        if !self.hooks.check(now_ms, last_output_ms, limit, running) {
            return false;
        }
        self.identified(|agent| {
            if watched_process && agent.hooks.process.is_none() {
                agent.records.end_activity();
                // Its Claude Code is gone.
                agent.identity.hooks(false);
            }
            agent.refresh(now_ms)
        })
    }

    /// Whether [`check`](Self::check) has anything to watch.
    pub fn needs_checks(&self) -> bool {
        self.hooks.process.is_some() || !self.records_rule() && self.hooks.needs_checks()
    }

    /// Whether the records speak for the session: whenever the program
    /// reported something that still holds, other than a `done` or an
    /// `error` the user has already seen. The hooks are then only used for
    /// what the protocol cannot say: the conversation and the process of
    /// Claude Code.
    ///
    /// An `idle` alone never hides what the hooks say when they say the
    /// agent waits for the user (a permission, an answer, a sign-in): a
    /// stray `idle` left by some other program must not swallow a wait.
    fn records_rule(&self) -> bool {
        self.records
            .summary()
            .is_some_and(|summary| match summary.state {
                State::Done | State::Error => !summary.seen,
                State::Idle => !self.hooks.state().is_some_and(|state| {
                    !state.stale
                        && matches!(
                            state.status,
                            AgentStatus::WaitingForPermission
                                | AgentStatus::WaitingForInput
                                | AgentStatus::WaitingForAuth
                        )
                }),
                State::Working | State::Blocked => true,
            })
    }

    /// Recomputes the state shown. Returns whether it changed.
    fn refresh(&mut self, now_ms: u64) -> bool {
        let summary = self.records.summary();
        let hooks = self.hooks.state();
        // A finished state the user has seen gives way to anything the
        // hooks say that is still news.
        let from_records =
            summary.is_some() && (self.records_rule() || hooks.is_none_or(|hooks| hooks.stale));
        let next = if from_records {
            summary.map(|summary| from_summary(&summary, now_ms))
        } else {
            hooks.cloned().map(|state| {
                let seen = self.hooks_seen && state.status == AgentStatus::Done;
                state.seen(seen)
            })
        };
        let next = next.map(|next| continue_from(self.shown.as_ref(), next));
        if next == self.shown {
            return false;
        }
        self.shown = next;
        true
    }
}

/// The state a summary of the records stands for, as if it started at
/// `now_ms`.
fn from_summary(summary: &Summary, now_ms: u64) -> AgentState {
    let status = match (summary.state, summary.kind) {
        (State::Idle, _) => AgentStatus::Idle,
        (State::Working, _) => AgentStatus::Working,
        (State::Blocked, Some(BlockKind::Permission)) => AgentStatus::WaitingForPermission,
        (State::Blocked, Some(BlockKind::Auth)) => AgentStatus::WaitingForAuth,
        (State::Blocked, Some(BlockKind::Question) | None) => AgentStatus::WaitingForInput,
        (State::Done, _) => AgentStatus::Done,
        (State::Error, _) => AgentStatus::Error,
    };
    let message = summary
        .msg
        .as_deref()
        .map(|msg| display_text(msg, MAX_AGENT_MESSAGE_CHARS))
        .filter(|msg| !msg.trim().is_empty());
    AgentState::new(status, status.is_waiting().then_some(now_ms), now_ms)
        .from_program(summary.progress, message, summary.app.clone())
        .seen(summary.seen)
}

/// `next`, keeping when it started from `previous`: the same status goes
/// on since it began, and a wait that goes on (from a permission to an
/// answer, from one source to the other) since it began.
fn continue_from(previous: Option<&AgentState>, mut next: AgentState) -> AgentState {
    if let Some(previous) = previous
        && !previous.stale
        && !next.stale
    {
        if previous.status == next.status {
            next.since = previous.since;
        }
        if next.status.is_waiting() && previous.status.is_waiting() {
            next.waiting_since = previous.waiting_since.or(next.waiting_since);
        }
    }
    next
}

/// Whether what was written to a terminal holds a key the user pressed (or a
/// click, or a paste), rather than only answers the terminal gives a
/// program on its own: a cursor position, device attributes or status, a
/// window report, a mode, a colour or another OSC or DCS answer, and the
/// focus coming in or going out (which follows the window, not the user's
/// eyes). Input that joins both counts as the user's.
#[must_use]
pub fn is_user_presence(input: &[u8]) -> bool {
    let mut rest = input;
    while let Some((&first, tail)) = rest.split_first() {
        if first != 0x1b {
            return true;
        }
        match tail.split_first() {
            // Escape alone, or Escape then Escape: the Escape key.
            None | Some((0x1b, _)) => return true,
            Some((b'[', body)) => {
                // A control sequence: parameters, intermediates, a final
                // byte.
                let Some(end) = body.iter().position(|b| (0x40..=0x7e).contains(b)) else {
                    return true;
                };
                let final_byte = body[end];
                let parameters = &body[..end];
                let answer = matches!(final_byte, b'R' | b'c' | b'n' | b't' | b'I' | b'O')
                    && !(final_byte == b'R' && parameters.is_empty())
                    || final_byte == b'y' && parameters.ends_with(b"$");
                if !answer {
                    return true;
                }
                rest = &body[end + 1..];
            }
            Some((b']' | b'P' | b'_' | b'^', body)) => {
                // A string answer, ended by BEL or ST.
                let end = body
                    .iter()
                    .enumerate()
                    .find_map(|(i, &b)| match b {
                        0x07 => Some(i + 1),
                        0x1b if body.get(i + 1) == Some(&b'\\') => Some(i + 2),
                        _ => None,
                    })
                    .unwrap_or(body.len());
                rest = &body[end..];
            }
            // Alt with a key, or an SS3 key (arrows, F1 to F4).
            Some(_) => return true,
        }
    }
    false
}

/// Whether what was typed in a terminal answers a permission prompt of
/// Claude Code: Enter (to choose the highlighted option), a digit (to
/// choose by number), or Escape alone (to refuse). Moving through the
/// options with the arrows does not.
#[must_use]
pub fn is_answer(input: &[u8]) -> bool {
    input.contains(&b'\r')
        || input.contains(&b'\n')
        || input == b"\x1b"
        || matches!(input, [digit] if digit.is_ascii_digit())
}

/// Whether the process `pid` still runs.
#[cfg(unix)]
pub(crate) fn process_is_running(pid: u32) -> bool {
    let Some(pid) = i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    else {
        return false;
    };
    match rustix::process::test_kill_process(pid) {
        Ok(()) => true,
        Err(error) => error == rustix::io::Errno::PERM,
    }
}

/// Whether the process `pid` still runs.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn process_is_running(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    // SAFETY: plain calls; the handle is closed before returning.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut code = 0u32;
        let read = GetExitCodeProcess(handle, &raw mut code);
        CloseHandle(handle);
        read != 0 && code == STILL_ACTIVE.cast_unsigned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::AgentSource;
    use AgentStatus::{
        Done, Error, Idle, Unknown, WaitingForAuth, WaitingForInput, WaitingForPermission, Working,
    };

    const ID: &str = "0b9d6f7e-3c1a-4f3e-9a55-2f6f1f0f8a10";

    /// A report of the main agent of `ID`, made at `at` milliseconds.
    fn event(name: &str, at_ms: u64) -> HookEvent {
        HookEvent {
            name: name.to_owned(),
            claude_session_id: Some(ID.to_owned()),
            notification_type: None,
            tool: None,
            source: None,
            reason: None,
            agent: None,
            pid: None,
            at: at_ms * 1000,
        }
    }

    fn notification(kind: &str, at_ms: u64) -> HookEvent {
        HookEvent {
            notification_type: Some(kind.to_owned()),
            ..event("Notification", at_ms)
        }
    }

    fn tool(name: &str, tool: &str, at_ms: u64) -> HookEvent {
        HookEvent {
            tool: Some(tool.to_owned()),
            ..event(name, at_ms)
        }
    }

    fn start(source: &str, id: &str, at_ms: u64) -> HookEvent {
        HookEvent {
            source: Some(source.to_owned()),
            claude_session_id: Some(id.to_owned()),
            ..event("SessionStart", at_ms)
        }
    }

    fn of_subagent(event: HookEvent, agent: &str) -> HookEvent {
        HookEvent {
            agent: Some(agent.to_owned()),
            ..event
        }
    }

    /// Applies each event at the time it was made.
    fn run(tracker: &mut Tracker, events: &[HookEvent]) {
        for event in events {
            tracker.apply(event, event.at / 1000);
        }
    }

    fn status(tracker: &Tracker) -> Option<AgentStatus> {
        tracker.state().map(|state| state.status)
    }

    #[test]
    fn every_event_maps_to_its_status() {
        let cases: Vec<(HookEvent, Option<AgentStatus>)> = vec![
            (start("startup", ID, 1), Some(Unknown)),
            (event("UserPromptSubmit", 1), Some(Working)),
            (event("PreToolUse", 1), Some(Working)),
            (
                tool("PreToolUse", "AskUserQuestion", 1),
                Some(WaitingForInput),
            ),
            (tool("PreToolUse", "ExitPlanMode", 1), Some(WaitingForInput)),
            (event("PostToolUse", 1), Some(Working)),
            (event("PostToolUseFailure", 1), Some(Working)),
            (event("PermissionDenied", 1), Some(Working)),
            (event("PermissionRequest", 1), Some(WaitingForPermission)),
            (
                notification("permission_prompt", 1),
                Some(WaitingForPermission),
            ),
            (notification("elicitation_dialog", 1), Some(WaitingForInput)),
            (
                notification("elicitation_url_dialog", 1),
                Some(WaitingForInput),
            ),
            (notification("agent_needs_input", 1), Some(WaitingForInput)),
            (notification("elicitation_complete", 1), Some(Working)),
            (notification("idle_prompt", 1), Some(WaitingForInput)),
            (event("Elicitation", 1), Some(WaitingForInput)),
            (event("ElicitationResult", 1), Some(Working)),
            (event("Stop", 1), Some(Done)),
            (event("StopFailure", 1), Some(WaitingForInput)),
            // Not about the state: an agent appears, nothing more.
            (event("SubagentStart", 1), Some(Unknown)),
            (event("SubagentStop", 1), Some(Unknown)),
            (notification("auth_success", 1), Some(Unknown)),
            (event("SomethingNew", 1), Some(Unknown)),
            (event("SessionEnd", 1), None),
        ];
        for (event, expected) in cases {
            let mut tracker = Tracker::default();
            tracker.apply(&event, 1);
            assert_eq!(
                status(&tracker),
                expected,
                "{} {:?}",
                event.name,
                event.notification_type
            );
        }
    }

    #[test]
    fn a_turn_with_a_permission_prompt() {
        let mut tracker = Tracker::default();
        let mut seen = Vec::new();
        for event in [
            start("startup", ID, 1),
            event("UserPromptSubmit", 2),
            event("PreToolUse", 3),
            event("PermissionRequest", 4),
            notification("permission_prompt", 10),
            event("PostToolUse", 20),
            tool("PreToolUse", "AskUserQuestion", 30),
            event("PostToolUse", 40),
            event("Stop", 50),
            notification("idle_prompt", 110),
        ] {
            tracker.apply(&event, event.at / 1000);
            seen.push((
                status(&tracker).unwrap(),
                tracker.state().unwrap().waiting_since,
            ));
        }
        assert_eq!(
            seen,
            [
                (Unknown, None),
                (Working, None),
                (Working, None),
                (WaitingForPermission, Some(4)),
                // The late notification of the same prompt: waiting since the request.
                (WaitingForPermission, Some(4)),
                (Working, None),
                (WaitingForInput, Some(30)),
                (Working, None),
                (Done, Some(50)),
                // Claude's reminder does not make a finished turn ask anything.
                (Done, Some(50)),
            ]
        );
    }

    #[test]
    fn waiting_since_is_kept_from_one_wait_to_the_next() {
        let mut tracker = Tracker::default();
        run(
            &mut tracker,
            &[
                event("UserPromptSubmit", 1),
                event("PermissionRequest", 5),
                event("StopFailure", 9),
            ],
        );
        let state = tracker.state().unwrap();
        assert_eq!(state.status, WaitingForInput);
        assert_eq!(state.waiting_since, Some(5));
        assert_eq!(state.since, 9);
    }

    #[test]
    fn since_is_when_the_status_was_entered() {
        let mut tracker = Tracker::default();
        run(
            &mut tracker,
            &[
                event("UserPromptSubmit", 1),
                event("PreToolUse", 5),
                event("PostToolUse", 9),
            ],
        );
        assert_eq!(tracker.state().unwrap().since, 1);
    }

    #[test]
    fn reports_that_arrive_late_or_twice_change_nothing() {
        let mut tracker = Tracker::default();
        run(
            &mut tracker,
            &[event("UserPromptSubmit", 1), event("Stop", 10)],
        );
        // A PreToolUse made before the Stop arrives after it.
        let late = tracker.apply(&event("PreToolUse", 5), 11);
        assert!(!late.changed);
        assert_eq!(status(&tracker), Some(Done));

        // The same report twice.
        let mut tracker = Tracker::default();
        run(
            &mut tracker,
            &[event("UserPromptSubmit", 1), event("PermissionRequest", 2)],
        );
        let before = tracker.state().cloned();
        let again = tracker.apply(&event("PermissionRequest", 2), 3);
        assert!(!again.changed);
        assert_eq!(tracker.state().cloned(), before);
    }

    #[test]
    fn a_report_dated_in_the_future_does_not_shut_out_the_next_ones() {
        let mut tracker = Tracker::default();
        // Dated a day ahead, received at 1 s: taken as made at most
        // MAX_FUTURE after it arrived.
        tracker.apply(&event("UserPromptSubmit", 86_400_000), 1_000);
        tracker.apply(&event("Stop", 3_500), 3_500);
        assert_eq!(status(&tracker), Some(Done));
    }

    #[test]
    fn a_tool_that_starts_while_permission_is_asked_does_not_hide_the_prompt() {
        let mut tracker = Tracker::default();
        // The PreToolUse hook started after the PermissionRequest hook.
        run(
            &mut tracker,
            &[event("UserPromptSubmit", 1), event("PermissionRequest", 2)],
        );
        tracker.apply(&event("PreToolUse", 3), 3);
        assert_eq!(status(&tracker), Some(WaitingForPermission));
        // The tool ran: the prompt was answered.
        tracker.apply(&event("PostToolUse", 4), 4);
        assert_eq!(status(&tracker), Some(Working));
    }

    #[test]
    fn input_in_the_terminal_ends_a_permission_wait() {
        let mut tracker = Tracker::default();
        run(
            &mut tracker,
            &[event("UserPromptSubmit", 1), event("PermissionRequest", 2)],
        );

        assert!(tracker.user_answered(10));

        let state = tracker.state().unwrap();
        assert_eq!(
            (state.status, state.waiting_since, state.since),
            (Working, None, 10)
        );
        // Only a permission wait: input elsewhere changes nothing.
        assert!(!tracker.user_answered(11));
        run(&mut tracker, &[event("Stop", 12)]);
        assert!(!tracker.user_answered(13));
        assert_eq!(status(&tracker), Some(Done));
    }

    #[test]
    fn the_conversation_is_captured_and_follows_clear_and_resume() {
        let mut tracker = Tracker::default();
        let first = tracker.apply(&start("startup", ID, 1), 1);
        assert_eq!(first.conversation.as_deref(), Some(ID));
        run(
            &mut tracker,
            &[event("UserPromptSubmit", 2), event("Stop", 3)],
        );

        // `/clear`: the old conversation ends, a new one starts.
        let end = tracker.apply(&event("SessionEnd", 4), 4);
        assert!(end.changed);
        assert_eq!(status(&tracker), None);
        let cleared = tracker.apply(&start("clear", "new-id", 5), 5);
        assert_eq!(cleared.conversation.as_deref(), Some("new-id"));
        assert_eq!(status(&tracker), Some(Unknown));

        // `/resume` of another one, without a SessionEnd first.
        tracker.apply(
            &HookEvent {
                claude_session_id: Some("new-id".to_owned()),
                ..event("UserPromptSubmit", 6)
            },
            6,
        );
        let resumed = tracker.apply(&start("resume", "older-id", 7), 7);
        assert_eq!(resumed.conversation.as_deref(), Some("older-id"));
    }

    #[test]
    fn a_claude_started_by_the_agent_does_not_take_over() {
        let mut tracker = Tracker::default();
        run(
            &mut tracker,
            &[
                start("startup", ID, 1),
                event("UserPromptSubmit", 2),
                event("PreToolUse", 3),
            ],
        );

        // `claude -p` run by a tool of the agent, in the same terminal.
        let nested = [
            start("startup", "nested", 4),
            HookEvent {
                claude_session_id: Some("nested".to_owned()),
                ..event("UserPromptSubmit", 5)
            },
            HookEvent {
                claude_session_id: Some("nested".to_owned()),
                ..event("Stop", 6)
            },
            HookEvent {
                claude_session_id: Some("nested".to_owned()),
                ..event("SessionEnd", 7)
            },
        ];
        for event in &nested {
            let applied = tracker.apply(event, event.at / 1000);
            assert_eq!(applied, Applied::default(), "{}", event.name);
        }
        assert_eq!(status(&tracker), Some(Working));
    }

    #[test]
    fn a_new_claude_takes_over_once_the_last_one_is_idle_or_gone() {
        let mut tracker = Tracker::default();
        run(&mut tracker, &[start("startup", ID, 1), event("Stop", 2)]);
        // The user quit Claude Code without a SessionEnd reaching termx,
        // then started it again in the same shell.
        let again = tracker.apply(&start("startup", "second", 3), 3);
        assert_eq!(again.conversation.as_deref(), Some("second"));

        let mut tracker = Tracker::default();
        run(
            &mut tracker,
            &[start("startup", ID, 1), event("SessionEnd", 2)],
        );
        let next = tracker.apply(
            &HookEvent {
                claude_session_id: Some("third".to_owned()),
                ..event("UserPromptSubmit", 3)
            },
            3,
        );
        assert_eq!(next.conversation.as_deref(), Some("third"));
        assert_eq!(status(&tracker), Some(Working));
    }

    #[test]
    fn a_subagent_ends_only_its_own_wait_and_never_reopens_a_turn() {
        let mut tracker = Tracker::default();
        run(
            &mut tracker,
            &[
                event("UserPromptSubmit", 1),
                of_subagent(event("PermissionRequest", 2), "a"),
                // Another subagent carries on meanwhile.
                of_subagent(event("PostToolUse", 3), "b"),
            ],
        );
        assert_eq!(status(&tracker), Some(WaitingForPermission));
        tracker.apply(&of_subagent(event("PostToolUse", 4), "a"), 4);
        assert_eq!(status(&tracker), Some(Working));

        // A subagent that asked and then stopped.
        run(
            &mut tracker,
            &[
                of_subagent(event("PermissionRequest", 5), "c"),
                of_subagent(event("SubagentStop", 6), "c"),
            ],
        );
        assert_eq!(status(&tracker), Some(Working));

        // Background work after the turn ended.
        run(
            &mut tracker,
            &[event("Stop", 7), of_subagent(event("PreToolUse", 8), "d")],
        );
        assert_eq!(status(&tracker), Some(Done));
        // The main agent can.
        tracker.apply(&event("UserPromptSubmit", 9), 9);
        assert_eq!(status(&tracker), Some(Working));
    }

    #[test]
    fn a_silent_working_agent_goes_stale() {
        let limit = u64::try_from(WORKING_SILENCE_LIMIT.as_millis()).unwrap();
        let mut tracker = Tracker::default();
        tracker.apply(&event("UserPromptSubmit", 1_000), 1_000);

        // Output keeps it fresh.
        assert!(!tracker.check(
            1_000 + limit + 10,
            1_000 + limit,
            WORKING_SILENCE_LIMIT,
            |_| true
        ));
        assert_eq!(status(&tracker), Some(Working));
        // Silence does not.
        assert!(tracker.check(
            1_000 + 2 * limit,
            1_000 + limit - 1,
            WORKING_SILENCE_LIMIT,
            |_| true
        ));
        let state = tracker.state().unwrap();
        assert_eq!((state.status, state.stale), (Unknown, true));
        assert!(!tracker.needs_checks());

        // The next report brings it back.
        tracker.apply(
            &event("PreToolUse", 1_000 + 2 * limit + 5),
            1_000 + 2 * limit + 5,
        );
        let state = tracker.state().unwrap();
        assert_eq!((state.status, state.stale), (Working, false));
    }

    #[test]
    fn a_waiting_agent_does_not_go_stale_from_silence() {
        let mut tracker = Tracker::default();
        run(
            &mut tracker,
            &[event("UserPromptSubmit", 1), event("Stop", 2)],
        );
        assert!(!tracker.check(10_000_000, 0, WORKING_SILENCE_LIMIT, |_| true));
        assert_eq!(status(&tracker), Some(Done));
    }

    #[test]
    fn an_agent_whose_process_is_gone_goes_stale_whatever_it_did() {
        let with_pid = |name: &str, at: u64| HookEvent {
            pid: Some(4242),
            ..event(name, at)
        };
        let mut tracker = Tracker::default();
        run(
            &mut tracker,
            &[
                with_pid("UserPromptSubmit", 1),
                with_pid("PermissionRequest", 2),
            ],
        );
        assert!(tracker.needs_checks());
        assert!(!tracker.check(3, 3, WORKING_SILENCE_LIMIT, |pid| pid == 4242));

        assert!(tracker.check(4, 4, WORKING_SILENCE_LIMIT, |_| false));

        let state = tracker.state().unwrap();
        assert_eq!(
            (state.status, state.stale, state.waiting_since),
            (Unknown, true, None)
        );
        // And a new Claude in the same terminal is followed at once.
        let next = tracker.apply(&start("startup", "after", 5), 5);
        assert_eq!(next.conversation.as_deref(), Some("after"));
    }

    #[test]
    fn a_process_named_by_one_report_only_is_not_trusted() {
        // Each hook names a different process: a wrapper between Claude
        // Code and the hook, which ends with the hook.
        let mut tracker = Tracker::default();
        for (n, at) in [(100, 1), (101, 2), (102, 3)] {
            tracker.apply(
                &HookEvent {
                    pid: Some(n),
                    ..event("PermissionRequest", at)
                },
                at,
            );
        }
        assert!(!tracker.check(4, 4, WORKING_SILENCE_LIMIT, |_| false));
        assert_eq!(status(&tracker), Some(WaitingForPermission));
    }

    #[test]
    fn a_reset_forgets_everything() {
        let mut tracker = Tracker::default();
        run(&mut tracker, &[start("startup", ID, 1), event("Stop", 2)]);
        assert!(tracker.reset());
        assert_eq!(tracker.state(), None);
        // The next report, even an older one, is welcome.
        let applied = tracker.apply(&start("resume", ID, 1), 1);
        assert_eq!(applied.conversation.as_deref(), Some(ID));
    }

    #[test]
    fn answers_to_a_prompt_are_told_from_moving_through_it() {
        for answer in [&b"\r"[..], b"1", b"3", b"\x1b", b"y\r"] {
            assert!(is_answer(answer), "{answer:?}");
        }
        for other in [&b"\x1b[A"[..], b"\x1b[B", b"a", b"", b"12"] {
            assert!(!is_answer(other), "{other:?}");
        }
    }

    #[test]
    fn this_process_is_running_and_an_impossible_one_is_not() {
        assert!(process_is_running(std::process::id()));
        assert!(!process_is_running(u32::MAX - 7));
    }

    // --- Both sources ----------------------------------------------------

    use crate::program_status::{Terminator, parse::parse};

    /// What the scanner finds for the report `body`.
    fn osc(body: &str) -> Event {
        Event::Status(parse(body.as_bytes()), Terminator::St)
    }

    fn shown(agent: &Agent) -> Option<AgentStatus> {
        agent.state().map(|state| state.status)
    }

    #[test]
    fn a_program_is_shown_from_its_reports_alone() {
        let mut agent = Agent::default();
        // "Password required", with a bidi override that must not reach the UI.
        assert!(agent.apply_status(
            &[osc(
                "state=blocked:kind=auth:app=brew:progress=30:msg=UGFzc3dvcmTigK4gcmVxdWlyZWQ="
            )],
            10,
        ));
        let state = agent.state().unwrap();
        assert_eq!(state.status, WaitingForAuth);
        assert_eq!(state.source, AgentSource::ProgramStatus);
        assert_eq!(state.progress, Some(30));
        assert_eq!(state.app.as_deref(), Some("brew"));
        assert_eq!(state.message.as_deref(), Some("Password required"));
        assert_eq!(state.waiting_since, Some(10));

        for (body, expected) in [
            ("state=blocked:kind=permission", WaitingForPermission),
            ("state=blocked:kind=question", WaitingForInput),
            ("state=blocked", WaitingForInput),
            ("state=working", Working),
            ("state=idle", Idle),
            ("state=done", Done),
            ("state=error", Error),
        ] {
            let mut agent = Agent::default();
            agent.apply_status(&[osc(body)], 1);
            assert_eq!(shown(&agent), Some(expected), "{body}");
        }
    }

    #[test]
    fn refused_reports_and_queries_change_nothing() {
        let mut agent = Agent::default();
        assert!(!agent.apply_status(
            &[osc("state=working:msg=SR=="), osc("?"), osc("state=nap")],
            1
        ));
        assert_eq!(agent.state(), None);
        assert!(agent.records.is_empty());
    }

    #[test]
    fn the_program_is_the_authority_once_it_reports() {
        let mut agent = Agent::default();
        agent.apply_hook(&event("UserPromptSubmit", 1_000), 1_000);
        assert_eq!(agent.state().unwrap().source, AgentSource::Hooks);
        agent.apply_status(&[osc("state=blocked:kind=permission")], 2_000);
        assert_eq!(shown(&agent), Some(WaitingForPermission));
        // Hooks, late or not, do not override what the program says.
        agent.apply_hook(&event("PostToolUse", 1_500), 3_000);
        agent.apply_hook(&event("PostToolUse", 4_000), 4_000);
        let state = agent.state().unwrap();
        assert_eq!(
            (state.status, state.source),
            (WaitingForPermission, AgentSource::ProgramStatus)
        );
        agent.apply_status(&[osc("state=done")], 5_000);
        assert_eq!(shown(&agent), Some(Done));
    }

    #[test]
    fn a_hook_after_an_idle_never_makes_a_working_that_sticks() {
        // Escape during a turn: the program says idle, a hook that ran just
        // after it (the tool that was interrupted failing) says nothing new.
        let mut agent = Agent::default();
        agent.apply_hook(&event("UserPromptSubmit", 1_000), 1_000);
        agent.apply_status(&[osc("state=working")], 1_100);
        agent.apply_status(&[osc("state=idle")], 5_000);
        agent.apply_hook(&event("PostToolUseFailure", 5_010), 5_010);
        assert_eq!(shown(&agent), Some(Idle));
        // And nothing needs a guess afterwards.
        assert!(!agent.needs_checks());
        assert!(!agent.check(1_000_000, 5_010, Duration::from_millis(100), |_| true));
        assert_eq!(shown(&agent), Some(Idle));
    }

    #[test]
    fn a_stray_idle_never_hides_a_wait_the_hooks_report() {
        // Regression: a program said idle for a part of its work, the
        // shell printed a prompt, and Claude Code asked for permission.
        let mut agent = Agent::default();
        agent.apply_status(&[osc("id=tool:state=idle")], 1_000);
        assert_eq!(shown(&agent), Some(Idle));
        agent.apply_status(&[Event::PromptStart], 1_100);
        // The new prompt drops the idle.
        assert_eq!(shown(&agent), None);
        agent.apply_hook(&event("PermissionRequest", 1_200), 1_200);
        let state = agent.state().unwrap();
        assert_eq!(
            (state.status, state.source),
            (WaitingForPermission, AgentSource::Hooks)
        );
    }

    #[test]
    fn an_idle_alone_gives_way_to_any_wait_of_the_hooks() {
        for (hook, expected) in [
            (event("PermissionRequest", 1_200), WaitingForPermission),
            (
                tool("PreToolUse", "AskUserQuestion", 1_200),
                WaitingForInput,
            ),
            (event("StopFailure", 1_200), WaitingForInput),
        ] {
            let mut agent = Agent::default();
            // No prompt in between: the idle is still there.
            agent.apply_status(&[osc("id=tool:state=idle")], 1_000);
            agent.apply_hook(&hook, 1_200);
            let state = agent.state().unwrap();
            assert_eq!((state.status, state.source), (expected, AgentSource::Hooks));
            // Once the wait ends, the idle speaks again.
            agent.apply_hook(&event("PostToolUse", 1_300), 1_300);
            assert_eq!(shown(&agent), Some(Idle));
        }
        // An idle still hides work and a done of the hooks.
        let mut agent = Agent::default();
        agent.apply_status(&[osc("state=idle")], 1_000);
        agent.apply_hook(&event("Stop", 1_200), 1_200);
        assert_eq!(shown(&agent), Some(Idle));
        // Anything louder than idle in the records still rules.
        agent.apply_hook(&event("PermissionRequest", 1_300), 1_300);
        agent.apply_status(&[osc("id=job:state=working")], 1_400);
        let state = agent.state().unwrap();
        assert_eq!(
            (state.status, state.source),
            (Working, AgentSource::ProgramStatus)
        );
    }

    #[test]
    fn the_hooks_speak_again_once_the_program_has_nothing_left_to_say() {
        let limit = Duration::from_millis(100);
        let mut agent = Agent::default();
        agent.apply_status(&[osc("state=done")], 1);
        agent.seen(2);
        // A seen done gives way to a hook that is news, which is guarded by
        // the silence limit like any state of the hooks alone.
        agent.apply_hook(&event("UserPromptSubmit", 3), 3);
        let state = agent.state().unwrap();
        assert_eq!((state.status, state.source), (Working, AgentSource::Hooks));
        assert!(agent.needs_checks());
        assert!(agent.check(1_000, 3, limit, |_| true));
        // Stale hooks are no news: the done the user saw shows again.
        let state = agent.state().unwrap();
        assert_eq!((state.status, state.seen), (Done, true));
    }

    #[test]
    fn only_a_hook_that_says_something_is_news() {
        let mut agent = Agent::default();
        agent.apply_hook(&event("UserPromptSubmit", 1_000), 1_000);
        agent.apply_status(&[osc("state=blocked:kind=question")], 2_000);
        agent.apply_hook(&event("SubagentStart", 3_000), 3_000);
        assert_eq!(shown(&agent), Some(WaitingForInput));
    }

    #[test]
    fn a_wait_goes_on_from_one_source_to_the_other() {
        let mut agent = Agent::default();
        agent.apply_hook(&event("PermissionRequest", 1_000), 1_000);
        agent.apply_status(&[osc("state=blocked:kind=permission")], 1_100);
        let state = agent.state().unwrap();
        assert_eq!(
            (state.source, state.since, state.waiting_since),
            (AgentSource::ProgramStatus, 1_000, Some(1_000))
        );
    }

    #[test]
    fn a_stale_hook_never_hides_a_report() {
        let mut agent = Agent::default();
        let with_pid = |name: &str, at: u64| HookEvent {
            pid: Some(7),
            ..event(name, at)
        };
        agent.apply_hook(&with_pid("UserPromptSubmit", 1), 1);
        agent.apply_hook(&with_pid("Stop", 2), 2);
        agent.apply_status(&[osc("state=done")], 3);
        // Claude Code is gone: the hooks go stale, the done stays.
        assert!(agent.needs_checks());
        agent.check(10, 10, WORKING_SILENCE_LIMIT, |_| false);
        assert_eq!(shown(&agent), Some(Done));
        assert_eq!(agent.state().unwrap().source, AgentSource::ProgramStatus);
    }

    #[test]
    fn the_process_of_claude_code_takes_its_work_with_it() {
        let mut agent = Agent::default();
        let with_pid = |name: &str, at: u64| HookEvent {
            pid: Some(7),
            ..event(name, at)
        };
        agent.apply_hook(&with_pid("UserPromptSubmit", 1), 1);
        agent.apply_hook(&with_pid("PreToolUse", 2), 2);
        agent.apply_status(&[osc("state=working"), osc("state=done:id=job")], 3);
        assert_eq!(shown(&agent), Some(Working));
        assert!(agent.check(10, 10, WORKING_SILENCE_LIMIT, |_| false));
        // The working record went with the process; the done stays.
        assert_eq!(shown(&agent), Some(Done));
    }

    #[test]
    fn the_silence_limit_only_guards_the_hooks_alone() {
        let limit = Duration::from_millis(100);
        // Hooks alone: a silent worker goes stale.
        let mut agent = Agent::default();
        agent.apply_hook(&event("UserPromptSubmit", 1), 1);
        assert!(agent.needs_checks());
        assert!(agent.check(1_000, 1, limit, |_| true));
        let state = agent.state().unwrap();
        assert_eq!((state.status, state.stale), (Unknown, true));

        // What the program reports is never guessed about.
        let mut agent = Agent::default();
        agent.apply_status(&[osc("state=working")], 1);
        agent.apply_hook(&event("UserPromptSubmit", 2), 2);
        assert!(!agent.needs_checks());
        assert!(!agent.check(1_000_000, 2, limit, |_| true));
        assert_eq!(shown(&agent), Some(Working));
        assert_eq!(agent.state().unwrap().source, AgentSource::ProgramStatus);
    }

    #[test]
    fn working_and_blocked_end_with_the_process_and_done_waits_to_be_seen() {
        let mut agent = Agent::default();
        agent.apply_hook(&event("UserPromptSubmit", 1), 1);
        agent.apply_status(&[osc("state=working"), osc("state=idle:id=x")], 2);
        assert!(agent.process_exited(3));
        assert_eq!(agent.state(), None);

        let mut agent = Agent::default();
        agent.apply_status(&[osc("state=working:id=a"), osc("state=error:id=b")], 2);
        agent.process_exited(3);
        let state = agent.state().unwrap();
        assert_eq!((state.status, state.seen), (Error, false));
        assert!(agent.seen(4));
        let state = agent.state().unwrap();
        assert_eq!((state.status, state.seen), (Error, true));
        assert!(!agent.seen(5));
    }

    #[test]
    fn a_new_prompt_ends_what_worked_or_waited() {
        let mut agent = Agent::default();
        agent.apply_hook(&event("PermissionRequest", 1), 1);
        agent.apply_status(
            &[
                osc("state=blocked:kind=permission"),
                osc("state=done:id=build"),
            ],
            2,
        );
        assert!(agent.apply_status(&[Event::PromptStart], 3));
        assert_eq!(shown(&agent), Some(Done));
        assert_eq!(agent.hooks.state(), None);

        // Without records, the hooks' wait ends all the same.
        let mut agent = Agent::default();
        agent.apply_hook(&event("UserPromptSubmit", 1), 1);
        assert!(agent.apply_status(&[Event::PromptStart], 2));
        assert_eq!(agent.state(), None);
        // A finished turn is not ended by a prompt.
        let mut agent = Agent::default();
        agent.apply_hook(&event("Stop", 1), 1);
        assert!(!agent.apply_status(&[Event::PromptStart], 2));
        assert_eq!(shown(&agent), Some(Done));
    }

    #[test]
    fn a_full_reset_removes_every_record() {
        let mut agent = Agent::default();
        agent.apply_status(&[osc("state=done"), osc("state=working:id=a")], 1);
        assert!(agent.apply_status(&[Event::FullReset], 2));
        assert_eq!(agent.state(), None);
    }

    #[test]
    fn a_key_the_user_presses_dims_a_done_of_either_source() {
        let mut agent = Agent::default();
        agent.apply_hook(&event("Stop", 1), 1);
        // The terminal answering a program is not the user.
        assert!(!agent.user_input(b"\x1b[12;40R", 2));
        assert!(!agent.state().unwrap().seen);
        assert!(agent.user_input(b"l", 3));
        let state = agent.state().unwrap();
        assert_eq!((state.status, state.seen), (Done, true));
        // The next turn is news again.
        agent.apply_hook(&event("UserPromptSubmit", 4), 4);
        agent.apply_hook(&event("Stop", 5), 5);
        assert!(!agent.state().unwrap().seen);

        let mut agent = Agent::default();
        agent.apply_status(&[osc("state=done")], 1);
        // The focus coming in is the window, not the user's eyes.
        assert!(!agent.user_input(b"\x1b[I", 2));
        assert!(agent.user_input(b"\x1b[A", 2));
        assert!(agent.state().unwrap().seen);
        // Reported again: not seen.
        agent.apply_status(&[osc("state=done:msg=YWdhaW4=")], 3);
        assert!(!agent.state().unwrap().seen);
    }

    #[test]
    fn an_answer_typed_to_a_permission_prompt_ends_the_wait_of_the_hooks() {
        let mut agent = Agent::default();
        agent.apply_hook(&event("PermissionRequest", 1), 1);
        assert!(agent.user_input(b"\r", 3));
        assert_eq!(shown(&agent), Some(Working));
        // The program's own wait ends when the program says so.
        let mut agent = Agent::default();
        agent.apply_hook(&event("PermissionRequest", 1), 1);
        agent.apply_status(&[osc("state=blocked:kind=permission")], 2);
        agent.user_input(b"\r", 3);
        assert_eq!(shown(&agent), Some(WaitingForPermission));
    }

    #[test]
    fn what_the_user_types_is_told_from_what_the_terminal_answers() {
        for typed in [
            &b"a"[..],
            b"\r",
            b"\x1b",
            b"\x1b[A",
            b"\x1b[1;5A",
            b"\x1bOP",
            b"\x1bb",
            b"\x1b[200~x\x1b[201~",
            b"\x1b[<0;3;4M",
            b"\x1b[15~",
            // Answers joined with a key: the key counts.
            b"\x1b[12;40Ra",
            b"\x1b]11;rgb:0000/0000/0000\x07\r",
            b"\x1b[I\x1b[A",
        ] {
            assert!(is_user_presence(typed), "{typed:?}");
        }
        for answer in [
            &b""[..],
            b"\x1b[12;40R",
            b"\x1b[?62;22c",
            b"\x1b[>0;10;1c",
            b"\x1b[0n",
            b"\x1b]11;rgb:0000/0000/0000\x1b\\",
            b"\x1bP1$r0m\x1b\\",
            b"\x1b[I",
            b"\x1b[O",
            b"\x1b[8;24;80t",
            b"\x1b[?2026;2$y",
            // Several answers at once.
            b"\x1b[I\x1b[12;40R\x1b]10;rgb:ffff/ffff/ffff\x07",
        ] {
            assert!(!is_user_presence(answer), "{answer:?}");
        }
    }
}

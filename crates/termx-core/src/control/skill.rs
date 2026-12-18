//! `skillSetup` (version 3): installing or removing the termx plugin of a
//! coding agent from inside termx, as `termx skill setup` and `termx skill
//! remove` ask it.
//!
//! The window does it ([`Ui::setup_skill`]), with the code it uses when
//! the user sets the integration up from the window, and only once the
//! user said yes in the window: it shows who asks (as termx found it from
//! the process, or "unverified"), what is installed or removed and every
//! file it changes. No answer within
//! [`SKILL_CONFIRM_SECONDS`](termx_protocol::control::SKILL_CONFIRM_SECONDS),
//! or the client going away, is a no (`denied`). A dry run only says what
//! would change, and asks nothing. One request waits for the user at a
//! time, and each session may ask [`SKILL_BURST`] times at once, then once
//! every [`SKILL_INTERVAL`].

use std::time::Duration;

use termx_protocol::control::{SKILL_AGENTS, SkillChange, SkillChanged};
use termx_protocol::{ErrorKind, Response};

use super::supervise::{Slot, Who, rate_limited, take};
use super::{Controller, Refusal, UiError};
use crate::diagnostics::tracing::info;
use crate::pty::lock;
use crate::socket::Hangup;
use crate::workspace::{Session, SessionKey};

/// How many setups one session (or all unverified programs) may ask for at
/// once.
pub const SKILL_BURST: u32 = 2;

/// How often after its burst.
pub const SKILL_INTERVAL: Duration = Duration::from_secs(30);

/// A setup the user is asked to allow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillRequest {
    /// The agent: one of [`SKILL_AGENTS`].
    pub agent: String,
    /// Remove the plugin instead of installing it.
    pub remove: bool,
    /// The session of the program that asks, as termx found it from its
    /// process; `None` for an unverified program.
    pub caller: Option<SessionKey>,
    /// Its title.
    pub caller_title: Option<String>,
    /// What it runs: `claude`, `shell` or `background`.
    pub caller_kind: Option<String>,
    /// What it changes, as the window shows it.
    pub changes: Vec<SkillChange>,
}

/// What became of a [`SkillRequest`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkillAnswer {
    /// The user allowed it, and this was changed.
    Done(Vec<SkillChange>),
    /// The user said no.
    Denied,
    /// No answer in time.
    TimedOut,
    /// The program that asked went away.
    Cancelled,
    /// The user could not be asked (no window).
    Unavailable(String),
    /// The user allowed it, and it failed: the message says why.
    Failed(String),
}

impl Controller {
    /// `skillSetup`: installs or removes the plugin of `agent` once the
    /// user allows it in the window.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn setup_skill(
        &self,
        agent: &str,
        remove: bool,
        dry_run: bool,
        caller: Option<&Session>,
        peer: Option<u32>,
        hangup: &Hangup,
    ) -> Result<Response, Refusal> {
        let agent = agent.trim().to_ascii_lowercase();
        if !SKILL_AGENTS.contains(&agent.as_str()) {
            return Err(Refusal::new(
                ErrorKind::Invalid,
                format!(
                    "termx sets up {} only: no agent {agent:?}",
                    SKILL_AGENTS.join(", ")
                ),
            ));
        }
        let workspace = self.workspace()?;
        let who = self.who(&workspace, caller, peer)?;
        // Only a program termx found running in one of its sessions may
        // ask the user: anything else could keep asking under any name.
        let (caller, caller_title, caller_kind) = match &who {
            Who::Session(session) => (
                Some(session.id.clone()),
                Some(self.info(session, &[], None).title),
                Some(super::supervise::kind_name(session.kind).to_owned()),
            ),
            Who::Unverified if !dry_run => {
                return Err(Refusal::new(
                    ErrorKind::Unauthorized,
                    "only a program that runs in a session of termx may ask to set the plugin up from inside termx, and termx cannot tell which session this one runs in: run it yourself on a terminal outside termx",
                ));
            }
            Who::Unverified => (None, None, None),
        };
        drop(workspace);
        let action = if remove { "remove" } else { "setup" };
        let changes = self
            .ui
            .skill_changes(&agent, remove)
            .map_err(|error| match error {
                UiError::NotFound(message) => Refusal::new(ErrorKind::NotFound, message),
                UiError::Unavailable(message) => Refusal::new(ErrorKind::Unavailable, message),
                UiError::Failed(message) => Refusal::new(ErrorKind::Internal, message),
            })?;
        let answer = |applied: bool, changes: Vec<SkillChange>| {
            Ok(Response::with_result(&SkillChanged {
                agent: agent.clone(),
                action: action.to_owned(),
                applied,
                changes,
            }))
        };
        // Nothing to ask about: a dry run, or nothing would change.
        if dry_run || changes.is_empty() {
            return answer(false, changes);
        }
        let key = match &caller {
            Some(caller) => caller.to_string(),
            None => "unverified".to_owned(),
        };
        if let Err(wait) = take(
            &mut lock(&self.limits).skills,
            &key,
            SKILL_BURST,
            SKILL_INTERVAL,
        ) {
            return Err(rate_limited("setups", wait));
        }
        let Some(_pending) = Slot::take(&self.pending_skills, 1) else {
            return Err(Refusal::new(
                ErrorKind::RateLimited,
                "the user already has a setup to answer: try again once they did",
            ));
        };
        let request = SkillRequest {
            agent: agent.clone(),
            remove,
            caller,
            caller_title,
            caller_kind,
            changes,
        };
        info!(caller = %key, agent = %agent, action, "a setup of a plugin waits for the user");
        let outcome = self.ui.setup_skill(&request, self.skill_timeout, hangup);
        let refused = |kind, outcome: &str, message: String| {
            info!(caller = %key, agent = %agent, action, outcome, "a setup of a plugin was not done");
            Err(Refusal::new(kind, message))
        };
        match outcome {
            SkillAnswer::Done(changes) => {
                info!(caller = %key, agent = %agent, action, "a setup of a plugin was done");
                answer(true, changes)
            }
            SkillAnswer::Denied => refused(
                ErrorKind::Denied,
                "denied",
                "the user said no: nothing was changed. Do not ask again unless the user asks you to".to_owned(),
            ),
            SkillAnswer::TimedOut => refused(
                ErrorKind::Denied,
                "timedOut",
                "the user did not answer in time: nothing was changed".to_owned(),
            ),
            SkillAnswer::Cancelled => refused(
                ErrorKind::Denied,
                "cancelled",
                "the request went away before the user answered: nothing was changed".to_owned(),
            ),
            SkillAnswer::Unavailable(why) => refused(
                ErrorKind::Unavailable,
                "unavailable",
                format!("nothing was changed: {why}"),
            ),
            SkillAnswer::Failed(why) => refused(ErrorKind::Internal, "failed", why),
        }
    }
}

//! What a program may learn about itself and about a session without
//! reading what it printed: `whoami` and `sessionInspect` (version 3).
//!
//! Neither tells anything a program chose to show: the message, title or
//! program name of an `OSC 7501` report are left out, only the values
//! termx parsed into a known set (state, kind, progress) are told.

use serde_json::Value;
use termx_protocol::control::{
    AgentDetail, ProgramStatus, SessionInspected, Whoami, WhoamiSettings,
};
use termx_protocol::{Response, SUPPORTED_VERSIONS};

use super::supervise::{Who, exit_code_of};
use super::{Controller, Refusal};
use crate::workspace::{AgentSource, AgentStatus, Session, Workspace};

/// What `session`'s agent does, as `sessionInspect` tells it.
pub(super) fn agent_detail(session: &Session) -> Option<AgentDetail> {
    let agent = session.agent.as_ref()?;
    let name = |value: Result<Value, serde_json::Error>| {
        value
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_else(|| "unknown".to_owned())
    };
    Some(AgentDetail {
        status: name(serde_json::to_value(agent.status)),
        source: name(serde_json::to_value(agent.source)),
        since: agent.since,
        waiting_since: agent.waiting_since,
        stale: agent.stale,
    })
}

/// What the program of `session` reported with `OSC 7501`, while that is
/// what termx shows for it: its state, what it waits for and its progress,
/// never its title or message.
pub(super) fn program_status(session: &Session) -> Option<ProgramStatus> {
    let agent = session.agent.as_ref()?;
    if agent.source != AgentSource::ProgramStatus {
        return None;
    }
    let (state, kind) = match agent.status {
        AgentStatus::Working => ("working", None),
        AgentStatus::WaitingForPermission => ("blocked", Some("permission")),
        AgentStatus::WaitingForInput => ("blocked", Some("question")),
        AgentStatus::WaitingForAuth => ("blocked", Some("auth")),
        AgentStatus::Done => ("done", None),
        AgentStatus::Error => ("error", None),
        AgentStatus::Idle => ("idle", None),
        // A status this version does not know, or none to tell.
        #[allow(unreachable_patterns)]
        _ => return None,
    };
    Some(ProgramStatus {
        state: state.to_owned(),
        kind: kind.map(str::to_owned),
        progress: agent.progress.filter(|progress| *progress <= 100),
    })
}

impl Controller {
    /// `whoami`: the session the program runs in, as found from its
    /// process (never from what it claims), and what the user allows.
    pub(super) fn whoami(
        &self,
        workspace: &Workspace,
        peer: Option<u32>,
    ) -> Result<Response, Refusal> {
        // What it claims is not asked: the answer is what termx finds.
        let who = self.who(workspace, None, peer)?;
        let shown = self.shown_sessions(workspace);
        let (session, project, folder) = match &who {
            Who::Session(session) => (
                Some(self.info(session, &shown, Some(session))),
                Some(workspace.project_of(&session.cwd).name),
                Some(self.shown(session.effective_cwd())),
            ),
            Who::Unverified => (None, None, None),
        };
        let allow_send = self.setting("mcp.allow_send") == Some(Value::Bool(true))
            && self.approval.get().allow_send;
        Ok(Response::with_result(&Whoami {
            verified: session.is_some(),
            session,
            project,
            folder,
            termx_version: crate::version().to_owned(),
            protocols: SUPPORTED_VERSIONS.to_vec(),
            socket_reachable: true,
            settings: WhoamiSettings {
                allow_send,
                read_scope: if self.reads_all() { "all" } else { "project" }.to_owned(),
                auto_title: self.setting("claude.auto_title") != Some(Value::Bool(false)),
            },
        }))
    }

    /// `sessionInspect`: a session, what its agent does and what its
    /// program last reported, by any target, for a verified program and
    /// within the scope of reading.
    pub(super) fn inspect(
        &self,
        workspace: &Workspace,
        target: &str,
        caller: Option<&Session>,
        peer: Option<u32>,
    ) -> Result<Response, Refusal> {
        // Held to the scope of reading: what a program reports about itself
        // is for the sessions of the same project.
        let (reader, session) = self.readable(workspace, target, caller, peer)?;
        let shown = self.shown_sessions(workspace);
        let asker = Some(&reader);
        Ok(Response::with_result(&SessionInspected {
            session: self.info(&session, &shown, asker),
            agent_state: agent_detail(&session),
            program_status: program_status(&session),
            exit_code: exit_code_of(&session),
        }))
    }
}

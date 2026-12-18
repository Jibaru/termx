//! `eventsSubscribe` (version 3): what happens to the sessions of the
//! caller's project, streamed as it happens, metadata only.
//!
//! # What is told
//!
//! The types of [`EVENT_TYPES`]: a session created, closed or whose
//! program exited (with its status), what its agent does, what its program
//! reports with `OSC 7501` (state, kind, progress), that its title changed
//! and who changed it (`user` or `task`, never the title), and that the
//! focus moved. Never output, the title or message a program chose, the
//! clipboard, a link or a path.
//!
//! # Who may follow
//!
//! As `sessionRead`: only a program termx finds running in a session, and
//! only the sessions started in that session's project unless the user
//! allows every one (`mcp.read_scope = "all"`, confirmed in the window;
//! looked at again on every change). An unverified program is refused.
//!
//! # Limits
//!
//! [`MAX_EVENT_STREAMS`] streams at once, [`MAX_EVENT_STREAMS_PER_CALLER`]
//! per session. A stream ends when its client goes away (the connection
//! closes), when it does not read its lines ([`EventsEnded`] `tooSlow`),
//! when the one session it follows is closed (`sessionClosed`) or may no
//! longer be read (`scopeChanged`), and when termx quits (`quitting`).

use std::collections::HashMap;
use std::time::Duration;

use serde_json::{Value, json};
use termx_protocol::control::{
    EVENT_TYPES, Event, EventsEnded, EventsSubscribed, MAX_EVENT_STREAMS,
    MAX_EVENT_STREAMS_PER_CALLER, ProgramStatus,
};
use termx_protocol::{ErrorKind, Response};

use super::inspect::program_status;
use super::supervise::{CallerCount, Slot, Who, exit_code_of, gone_away};
use super::{Controller, Refusal};
use crate::diagnostics::tracing::info;

use crate::socket::{Emitted, EventSink, Hangup};
use crate::workspace::{Session, SessionKey, SessionState, Snapshot, now_ms};

/// How often a stream looks whether its client went away, when nothing
/// changes.
const LOOK: Duration = Duration::from_millis(200);

/// What a stream knows of a session, to tell what changed.
#[derive(Debug, Clone, PartialEq)]
struct Seen {
    /// The key of the project it was started in.
    project: String,
    exited: bool,
    agent: Option<String>,
    /// Which coding agent runs in it, as `SessionInfo::agent_id` says.
    agent_id: Value,
    program: Option<ProgramStatus>,
    name: Option<String>,
    task_title: Option<String>,
}

impl Seen {
    fn of(session: &Session, project: String) -> Self {
        Self {
            project,
            exited: matches!(session.state, SessionState::Exited { .. }),
            agent: super::supervise::agent_of(session),
            // As `sessionList` tells it: a background command shows none.
            agent_id: (session.kind != crate::workspace::SessionKind::Background)
                .then_some(session.agent_id)
                .flatten()
                .map_or(Value::Null, |id| Value::String(id.as_str().to_owned())),
            program: program_status(session),
            name: session.name.clone(),
            task_title: session.task_title.clone(),
        }
    }
}

/// The session the focused pane shows.
fn focused(snapshot: &Snapshot) -> Option<SessionKey> {
    snapshot
        .layout
        .session_of(snapshot.layout.focused())
        .ok()
        .flatten()
        .cloned()
}

/// One event about `session`.
fn event(kind: &str, session: Option<&SessionKey>, payload: Value) -> Event {
    debug_assert!(EVENT_TYPES.contains(&kind), "{kind}");
    Event {
        kind: kind.to_owned(),
        at: now_ms(),
        session: session.map(ToString::to_string),
        payload,
    }
}

/// The payload of `program_status_changed`.
fn program_payload(status: Option<&ProgramStatus>) -> Value {
    match status {
        Some(status) => json!({
            "state": status.state,
            "kind": status.kind,
            "progress": status.progress,
        }),
        None => json!({ "state": null, "kind": null, "progress": null }),
    }
}

/// What a stream follows, and what it saw.
struct Stream {
    /// The key of the reader's project.
    project: String,
    /// The one session followed, when one was asked for.
    only: Option<SessionKey>,
    seen: HashMap<SessionKey, Seen>,
    focused: Option<SessionKey>,
}

impl Stream {
    /// Whether the stream tells about a session started in `project`.
    fn follows(&self, key: &SessionKey, project: &str, all: bool) -> bool {
        self.only.as_ref().is_none_or(|only| only == key) && (all || project == self.project)
    }

    /// What changed from what it saw to `snapshot`, in order; remembers
    /// `snapshot`. `project_of` finds the project a new session was
    /// started in.
    fn changes(
        &mut self,
        snapshot: &Snapshot,
        all: bool,
        project_of: &dyn Fn(&Session) -> String,
    ) -> Vec<Event> {
        let mut events = Vec::new();
        let mut now: HashMap<SessionKey, Seen> = HashMap::with_capacity(snapshot.sessions.len());
        for session in &snapshot.sessions {
            let key = &session.id;
            let before = self.seen.get(key);
            let project = before.map_or_else(|| project_of(session), |seen| seen.project.clone());
            let seen = Seen::of(session, project);
            if self.follows(key, &seen.project, all) {
                match before {
                    None => {
                        events.push(event(
                            "session_created",
                            Some(key),
                            json!({
                                "kind": crate::control::supervise::kind_name(session.kind),
                                "agentId": seen.agent_id,
                            }),
                        ));
                        // Created and ended between two looks.
                        if seen.exited {
                            events.push(event(
                                "session_exited",
                                Some(key),
                                json!({ "exitCode": exit_code_of(session) }),
                            ));
                        }
                    }
                    Some(before) => {
                        if seen.exited && !before.exited {
                            events.push(event(
                                "session_exited",
                                Some(key),
                                json!({ "exitCode": exit_code_of(session) }),
                            ));
                        }
                        if seen.agent != before.agent || seen.agent_id != before.agent_id {
                            events.push(event(
                                "agent_state_changed",
                                Some(key),
                                json!({ "state": seen.agent, "agentId": seen.agent_id }),
                            ));
                        }
                        if seen.program != before.program {
                            events.push(event(
                                "program_status_changed",
                                Some(key),
                                program_payload(seen.program.as_ref()),
                            ));
                        }
                        if seen.name != before.name {
                            events.push(event(
                                "title_changed",
                                Some(key),
                                json!({ "source": "user" }),
                            ));
                        }
                        if seen.task_title != before.task_title {
                            events.push(event(
                                "title_changed",
                                Some(key),
                                json!({ "source": "task" }),
                            ));
                        }
                    }
                }
            }
            now.insert(key.clone(), seen);
        }
        for (key, before) in &self.seen {
            if !now.contains_key(key) && self.follows(key, &before.project, all) {
                events.push(event("session_closed", Some(key), json!({})));
            }
        }
        self.seen = now;
        let focus = focused(snapshot);
        if focus != self.focused {
            let shown = |key: Option<&SessionKey>| -> Option<SessionKey> {
                key.filter(|key| {
                    self.seen
                        .get(*key)
                        .is_some_and(|seen| self.follows(key, &seen.project, all))
                })
                .cloned()
            };
            let before = shown(self.focused.as_ref());
            let after = shown(focus.as_ref());
            // A stream of one session hears when it gains or loses the
            // focus; one of a project, whenever the focus moves.
            if self.only.is_none() || before.is_some() || after.is_some() {
                events.push(event("focus_changed", after.as_ref(), json!({})));
            }
            self.focused = focus;
        }
        events
    }
}

impl Controller {
    /// `eventsSubscribe`: streams the events of the caller's project (or
    /// of the session `target`) to `sink` until the client goes away.
    pub(super) fn subscribe_events(
        &self,
        target: Option<&str>,
        caller: Option<&Session>,
        peer: Option<u32>,
        hangup: &Hangup,
        sink: &EventSink,
    ) -> Result<Response, Refusal> {
        if !sink.streams() {
            return Err(Refusal::new(
                ErrorKind::Unavailable,
                "events are streamed on a connection of their own",
            ));
        }
        let workspace = self.workspace()?;
        let who = self.who(&workspace, caller, peer)?;
        let Who::Session(reader) = &who else {
            return Err(Refusal::new(
                ErrorKind::Unauthorized,
                "only a program that runs in a session of termx may follow sessions, and termx cannot tell which session this one runs in",
            ));
        };
        let only = match target {
            Some(target) => Some(self.readable(&workspace, target, caller, peer)?.1),
            None => None,
        };
        let Some(_slot) = Slot::take(&self.event_streams, MAX_EVENT_STREAMS) else {
            return Err(Refusal::new(
                ErrorKind::RateLimited,
                format!("{MAX_EVENT_STREAMS} event streams already run: try again when one ends"),
            ));
        };
        let Some(_own) = CallerCount::take(
            &self.limits,
            |limits| &mut limits.streams,
            reader.id.as_str(),
            MAX_EVENT_STREAMS_PER_CALLER,
        ) else {
            return Err(Refusal::new(
                ErrorKind::RateLimited,
                format!(
                    "this session already follows {MAX_EVENT_STREAMS_PER_CALLER} event streams: end one first"
                ),
            ));
        };
        let reader_project = workspace.project_of(&reader.cwd);
        // Subscribed before the first look, so that nothing is missed.
        let subscription = workspace.subscribe();
        let snapshot = workspace.snapshot();
        let mut stream = Stream {
            project: reader_project.key.clone(),
            only: only.as_ref().map(|session| session.id.clone()),
            seen: snapshot
                .sessions
                .iter()
                .map(|session| {
                    (
                        session.id.clone(),
                        Seen::of(session, workspace.project_of(&session.cwd).key),
                    )
                })
                .collect(),
            focused: focused(&snapshot),
        };
        let subscribed = EventsSubscribed {
            project: (!self.reads_all()).then(|| reader_project.name.clone()),
            session: stream.only.as_ref().map(ToString::to_string),
        };
        drop(workspace);
        info!(caller = %reader.id, "an event stream started");
        let ended = |why: &str| {
            info!(caller = %reader.id, ended = why, "an event stream ended");
            Ok(Response::with_result(&EventsEnded {
                ended: why.to_owned(),
            }))
        };
        if sink.emit(Response::with_result(&subscribed).in_version(3)) != Emitted::Sent {
            return Err(gone_away());
        }
        loop {
            if hangup.is_set() {
                info!(caller = %reader.id, "an event stream ended: its client went away");
                return Err(gone_away());
            }
            match subscription.recv_timeout(LOOK) {
                Ok(_) => {}
                Err(crate::workspace::RecvError::Timeout) => continue,
                Err(_) => return ended("quitting"),
            }
            // Not held while waiting: termx must be able to quit.
            let Ok(workspace) = self.workspace() else {
                return ended("quitting");
            };
            let all = self.reads_all();
            let snapshot = workspace.snapshot();
            let project_of = |session: &Session| workspace.project_of(&session.cwd).key;
            let events = stream.changes(&snapshot, all, &project_of);
            drop(workspace);
            for event in &events {
                match sink.emit(Response::with_event(event)) {
                    Emitted::Sent => {}
                    Emitted::Full => return ended("tooSlow"),
                    Emitted::Closed => return Err(gone_away()),
                }
            }
            if let Some(only) = &stream.only {
                match stream.seen.get(only) {
                    None => return ended("sessionClosed"),
                    // The user narrowed what may be read since.
                    Some(seen) if !stream.follows(only, &seen.project, all) => {
                        return ended("scopeChanged");
                    }
                    Some(_) => {}
                }
            }
        }
    }
}

//! Connects the terminal sessions of `termx-core` to the webview.
//!
//! [`TerminalState`] is the application state behind the session commands
//! (`commands::session`). It owns the [`SessionManager`], remembers which
//! window each terminal belongs to, so that the terminals of a window can be
//! closed with it, and kills everything when the application exits.
//!
//! # Terminals and sessions
//!
//! A *terminal* here is one running process in a pseudo-terminal,
//! identified by a number ([`SessionId`]) for as long as it runs. A
//! *session* is what the user sees in the sidebar, identified by a
//! [`SessionKey`] for its whole life (`termx_core::workspace`). A session
//! gets a new terminal every time it is started;
//! [`TerminalState::start_session`] is where the two meet: it asks the
//! workspace what to run, runs it, and tells the workspace what became of
//! it.
//!
//! # What the frontend receives
//!
//! Each session streams to one [`Channel`] created by the frontend:
//!
//! - **Output** is sent as raw bytes ([`InvokeResponseBody::Raw`]), which
//!   reach JavaScript as an `ArrayBuffer`. They are not wrapped in JSON: a
//!   JSON array of numbers would be several times larger and slow to parse.
//! - **The exit** of the process is sent as a JSON message
//!   ([`SessionEvent::Exit`]) on the same channel. A channel delivers its
//!   messages in the order they were sent, so the frontend always sees the
//!   exit after the last output, and can never miss it by subscribing too
//!   late, which a separate event could not guarantee.
//!
//! # Surviving a reload
//!
//! A page that reloads (or a webview that crashes and comes back) does not
//! end the terminals of its window: they keep running, and their output
//! keeps being recorded in a bounded [`ReplayBuffer`] while nothing shows
//! it. The new page attaches to each one again ([`TerminalState::attach`]):
//! it gets a new channel, which first receives the replay, then the output
//! that follows, with nothing lost or repeated in between, and the
//! terminal is resized so that a full-screen program redraws. Only closing
//! the window ends its terminals.
//!
//! Nothing here logs what a session runs beyond the path of its shell:
//! never a command line, an argument or an environment value. The output
//! kept for a replay is never logged either.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::Serialize;
use tauri::ipc::{Channel, InvokeResponseBody, IpcResponse};
use termx_core::diagnostics::tracing::{error, info, warn};
use termx_core::pty::{ExitStatus, PtyError, PtySize};
use termx_core::session::{
    OutputFilter, ReplayBuffer, SessionId, SessionManager, SessionOptions, SessionSink,
};
use termx_core::workspace::{
    ActivityHandle, InputOrigin, LaunchFailure, LaunchMode, SessionKey, SessionState, Workspace,
};

use crate::commands::error::{ErrorKind, Failure};

/// How long quitting waits for the processes terminals left behind.
const LEFTOVER_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// A message about a session, sent on its channel as JSON. Output is not
/// one of them: it is sent as raw bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "event", rename_all = "camelCase")]
pub enum SessionEvent {
    /// The process has exited and all its output was sent.
    Exit {
        /// The exit code, unless the process was terminated by a signal or
        /// its status is unknown.
        code: Option<u32>,
        /// Description of the signal that terminated the process, if any.
        signal: Option<String>,
        /// Why the session could not do its job, when termx knows: for
        /// instance that `claude` is not installed. Its message is for the
        /// user. Absent for an ordinary exit.
        #[serde(skip_serializing_if = "Option::is_none")]
        failure: Option<LaunchFailure>,
    },
}

impl From<&ExitStatus> for SessionEvent {
    fn from(status: &ExitStatus) -> Self {
        Self::Exit {
            code: status.code(),
            signal: status.signal().map(str::to_owned),
            failure: None,
        }
    }
}

/// The session of the workspace a terminal runs for.
#[derive(Clone)]
struct SessionLink {
    workspace: Arc<Workspace>,
    key: SessionKey,
    /// Which start of the session this terminal is. See
    /// [`termx_core::workspace::Launch::generation`].
    generation: u64,
}

/// Where the output of a terminal goes, and what it keeps for the next
/// frontend that attaches to it. Shared by its sink, which sends, and the
/// commands, which attach and acknowledge: one lock orders the two, so that
/// a new channel gets the replay and then exactly what follows it.
struct Attachment {
    /// The channel of the page that shows the terminal; `None` between a
    /// reload and the new page attaching.
    channel: Option<Channel<InvokeResponseBody>>,
    /// A failed delivery was logged already: once per channel is enough.
    delivery_failed: bool,
    /// The recent output, raw. Never logged.
    replay: ReplayBuffer,
    /// How many bytes the frontend acknowledges for the replay it was sent.
    /// The session never counted them, so they are not passed on.
    replay_acks: u64,
    /// The size the terminal was last given.
    size: PtySize,
}

type SharedAttachment = Arc<Mutex<Attachment>>;

fn lock_attachment(attachment: &SharedAttachment) -> MutexGuard<'_, Attachment> {
    attachment.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What is remembered of a running terminal.
struct Owner {
    /// The label of the window the terminal belongs to.
    window: String,
    /// The session it runs for, unless it is a bare terminal.
    session: Option<SessionLink>,
    attachment: SharedAttachment,
}

/// The running terminals.
type Owners = Mutex<HashMap<SessionId, Owner>>;

fn lock(owners: &Owners) -> MutexGuard<'_, HashMap<SessionId, Owner>> {
    owners.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Application state for the terminal sessions, managed by Tauri.
pub struct TerminalState {
    /// The manager, or why it could not be started.
    manager: Result<Arc<SessionManager>, String>,
    owners: Arc<Owners>,
}

impl TerminalState {
    /// Starts the session manager. A failure is logged and remembered: the
    /// application still runs, and creating a session reports the reason.
    #[must_use]
    pub fn start() -> Self {
        let manager = SessionManager::new().map(Arc::new).map_err(|source| {
            error!(error = %source, "the session manager could not be started");
            format!("terminal sessions are not available: {source}")
        });
        Self {
            manager,
            owners: Arc::default(),
        }
    }

    /// The session manager.
    ///
    /// # Errors
    ///
    /// Fails with the reason when the manager could not be started.
    pub fn manager(&self) -> Result<&Arc<SessionManager>, String> {
        self.manager.as_ref().map_err(Clone::clone)
    }

    /// Starts a bare terminal for the window `owner`, running `options`
    /// and streaming to `channel`. It belongs to no session of the
    /// workspace.
    ///
    /// # Errors
    ///
    /// Fails when the manager is not running or the process cannot be
    /// started.
    pub fn create(
        &self,
        owner: &str,
        options: &SessionOptions,
        channel: Channel<InvokeResponseBody>,
    ) -> Result<SessionId, String> {
        self.spawn(owner, options, None, channel, None)
    }

    /// Starts the session `key` of `workspace` in a new terminal of the
    /// given size, for the window `owner`, streaming to `channel`.
    ///
    /// A session that is already running is restarted: its terminal is
    /// closed first. The workspace is told what becomes of the terminal,
    /// so the state of the session follows on its own.
    ///
    /// This blocks while a previous terminal is being closed: call it from
    /// a thread that may.
    ///
    /// # Errors
    ///
    /// Fails when the manager is not running, when the session does not
    /// exist, when there is nothing to run (its folder is gone) or when
    /// the process cannot be started. Except in the first two cases the
    /// session is left [`Exited`](SessionState::Exited) with the reason.
    pub fn start_session(
        &self,
        owner: &str,
        workspace: &Arc<Workspace>,
        key: &SessionKey,
        mode: LaunchMode,
        size: PtySize,
        channel: Channel<InvokeResponseBody>,
    ) -> Result<SessionId, Failure> {
        self.manager()?;
        let launch = workspace.begin_launch(key, mode)?;
        if let Some(previous) = launch.previous_terminal {
            self.close(SessionId::from_raw(previous));
        }
        let link = SessionLink {
            workspace: Arc::clone(workspace),
            key: key.clone(),
            generation: launch.generation,
        };
        // Takes the markers of the launch script out of the output, and
        // tells the workspace what they say.
        let filter = workspace.output_filter(key, &launch);
        // Builds for the end-to-end suite can name the program a shell
        // session runs.
        #[cfg(feature = "e2e")]
        let launch = crate::e2e::override_shell(launch);
        let options = SessionOptions::new(launch.command).size(size);
        let id = match self.spawn(owner, &options, filter, channel, Some(link)) {
            Ok(id) => id,
            Err(reason) => {
                let failure = LaunchFailure::spawn_failed(reason.trim_end_matches('.'));
                workspace.launch_failed(key, launch.generation, failure.clone());
                return Err(failure.into());
            }
        };
        if !workspace.terminal_started(key, launch.generation, id.as_u64()) {
            // Closed or started again in the meantime: nobody wants this
            // terminal any more.
            self.close(id);
            return Err(Failure::new(
                ErrorKind::NotFound,
                "the session was closed while it was starting",
            ));
        }
        Ok(id)
    }

    fn spawn(
        &self,
        owner: &str,
        options: &SessionOptions,
        filter: Option<Box<dyn OutputFilter>>,
        channel: Channel<InvokeResponseBody>,
        session: Option<SessionLink>,
    ) -> Result<SessionId, String> {
        let manager = self.manager()?;
        let activity = session
            .as_ref()
            .and_then(|link| link.workspace.activity_handle(&link.key));
        let attachment = Arc::new(Mutex::new(Attachment {
            channel: Some(channel),
            delivery_failed: false,
            replay: ReplayBuffer::default(),
            replay_acks: 0,
            size: options.size,
        }));
        let sink = ChannelSink {
            attachment: Arc::clone(&attachment),
            owners: Arc::clone(&self.owners),
            session: session.clone(),
            activity,
        };
        // Held until the owner is recorded: a session that ends at once
        // waits here before it removes its entry, instead of leaving one
        // behind by removing it too early.
        let mut owners = lock(&self.owners);
        let id = manager
            .create_filtered(options, filter, sink)
            .map_err(|source| source.to_string())?;
        owners.insert(
            id,
            Owner {
                window: owner.to_owned(),
                session,
                attachment,
            },
        );
        Ok(id)
    }

    /// Lets go of the page of the window `owner`, which is reloading,
    /// without ending its terminals: they keep running, and keep their
    /// recent output for the new page to [`attach`](Self::attach) to.
    /// Returns how many there were. Never blocks on a process.
    pub fn release_page(&self, owner: &str) -> usize {
        let owners = lock(&self.owners);
        let mut released = 0;
        for terminal in owners.values().filter(|terminal| terminal.window == owner) {
            let mut attachment = lock_attachment(&terminal.attachment);
            attachment.channel = None;
            attachment.delivery_failed = false;
            released += 1;
        }
        if released > 0 {
            info!(released, "kept the sessions of a page that reloaded");
        }
        released
    }

    /// Gives the running terminal `id` a new channel, for the window
    /// `owner`, and makes it repaint: the channel first receives the recent
    /// output of the terminal, then everything that follows, with nothing
    /// lost or repeated in between. Output the previous page never
    /// acknowledged is written off, so that the terminal is not held back
    /// for it. Finally the terminal is resized to `size`, through another
    /// size if it has that one already, so that its program is told the
    /// size changed (`SIGWINCH`) and a full-screen program redraws.
    ///
    /// # Errors
    ///
    /// Fails when the terminal does not run any more.
    pub fn attach(
        &self,
        owner: &str,
        id: SessionId,
        size: PtySize,
        channel: Channel<InvokeResponseBody>,
    ) -> Result<(), Failure> {
        let manager = self.manager()?;
        let attachment = {
            let mut owners = lock(&self.owners);
            let terminal = owners.get_mut(&id).ok_or_else(|| {
                Failure::new(ErrorKind::NotFound, "the session does not run any more")
            })?;
            terminal.window = owner.to_owned();
            Arc::clone(&terminal.attachment)
        };
        let previous_size = {
            let mut attachment = lock_attachment(&attachment);
            let replay = attachment.replay.replay();
            attachment.replay_acks = replay.len() as u64;
            if !replay.is_empty()
                && let Err(source) = channel.send(InvokeResponseBody::Raw(replay))
            {
                warn!(session_id = id.as_u64(), error = %source, "could not send the replay of a session");
            }
            attachment.channel = Some(channel);
            attachment.delivery_failed = false;
            attachment.size
        };
        // Nobody will acknowledge what the previous page was sent.
        manager.acknowledge(id, u64::MAX);
        if previous_size == size {
            let nudge = PtySize::new(size.cols, size.rows.saturating_sub(1).max(1));
            let nudge = if nudge == size {
                PtySize::new(size.cols.saturating_add(1), size.rows)
            } else {
                nudge
            };
            self.resize(id, nudge)
                .map_err(|source| source.to_string())?;
        }
        self.resize(id, size).map_err(|source| source.to_string())?;
        info!(session_id = id.as_u64(), "attached to a running session");
        Ok(())
    }

    /// Changes the size of the terminal `id`.
    ///
    /// # Errors
    ///
    /// Those of [`SessionManager::resize`].
    pub fn resize(&self, id: SessionId, size: PtySize) -> Result<(), PtyError> {
        let manager = self.manager().map_err(|_| PtyError::UnknownSession(id))?;
        manager.resize(id, size)?;
        if let Some(terminal) = lock(&self.owners).get(&id) {
            lock_attachment(&terminal.attachment).size = size;
        }
        Ok(())
    }

    /// Records that the frontend processed `bytes` of the output of the
    /// terminal `id`. What it acknowledges for a replay was never counted
    /// by the session, and is not passed on.
    ///
    /// # Errors
    ///
    /// Fails when the manager is not running.
    pub fn acknowledge(&self, id: SessionId, bytes: u64) -> Result<(), String> {
        let manager = self.manager()?;
        let mut bytes = bytes;
        if let Some(terminal) = lock(&self.owners).get(&id) {
            let mut attachment = lock_attachment(&terminal.attachment);
            let skipped = bytes.min(attachment.replay_acks);
            attachment.replay_acks -= skipped;
            bytes -= skipped;
        }
        if bytes > 0 {
            manager.acknowledge(id, bytes);
        }
        Ok(())
    }

    /// Closes every terminal of the window `owner`, killing their
    /// processes, and returns how many there were. Used when a window goes
    /// away or reloads its page: nothing is left to display them. The
    /// sessions they ran for become dormant, and can be resumed.
    ///
    /// This blocks while processes that resist are killed. A caller that
    /// must not block does the two halves itself:
    /// [`detach_owned_by`](Self::detach_owned_by) at once, and
    /// [`close_detached`](Self::close_detached) on another thread.
    pub fn close_owned_by(&self, owner: &str) -> usize {
        let terminals = self.detach_owned_by(owner);
        self.close_detached(&terminals)
    }

    /// Takes the terminals of the window `owner` away from it, and returns
    /// them to be closed with [`close_detached`](Self::close_detached).
    /// Their sessions become dormant at once. Never blocks on a process.
    ///
    /// Doing this part immediately is what keeps a page that reloads from
    /// losing the terminals it starts right after: only those that existed
    /// when the old page went away are closed.
    #[must_use]
    pub fn detach_owned_by(&self, owner: &str) -> Vec<SessionId> {
        let mut owners = lock(&self.owners);
        let ids: Vec<SessionId> = owners
            .iter()
            .filter(|(_, terminal)| terminal.window == owner)
            .map(|(&id, _)| id)
            .collect();
        let links: Vec<SessionLink> = ids
            .iter()
            .filter_map(|id| owners.remove(id)?.session)
            .collect();
        drop(owners);
        for link in links {
            link.workspace.suspend_session(&link.key);
        }
        ids
    }

    /// Kills the processes of terminals that were detached, all at once:
    /// those that resist are waited for together. Returns how many there
    /// were.
    pub fn close_detached(&self, terminals: &[SessionId]) -> usize {
        let Ok(manager) = self.manager() else {
            return 0;
        };
        let closed = manager.close_all(terminals);
        if closed > 0 {
            info!(closed, "closed the sessions of a window");
        }
        closed
    }

    /// Closes one session, killing its process. Returns whether it existed.
    pub fn close(&self, id: SessionId) -> bool {
        lock(&self.owners).remove(&id);
        self.manager().is_ok_and(|manager| manager.close(id))
    }

    /// Kills every session. Called when the application exits, so that no
    /// shell outlives it.
    pub fn shutdown(&self) {
        if let Ok(manager) = self.manager() {
            manager.shutdown();
        }
        lock(&self.owners).clear();
        end_leftover_processes(LEFTOVER_WAIT);
    }

    /// Kills every session, giving each process at most `limit` after
    /// `SIGHUP` before `SIGKILL`, whatever the grace period of its command.
    /// Called when the application quits (see `crate::shutdown`), while
    /// [`end_leftover_processes`] runs on another thread.
    pub fn end_sessions(&self, limit: std::time::Duration) {
        if let Ok(manager) = self.manager() {
            manager.shutdown_within(limit);
        }
        lock(&self.owners).clear();
    }

    /// Tells the workspace what was typed in the terminal `id`, and by
    /// whom, so that an answer to a permission prompt of Claude Code ends
    /// the wait at once (see `termx_core::workspace::agent::is_answer`) and
    /// a key the user pressed counts as a use of the session (see
    /// `Session::last_used_at`). Nothing is kept or logged.
    pub fn report_input(&self, id: SessionId, bytes: &[u8], origin: InputOrigin) {
        let link = lock(&self.owners)
            .get(&id)
            .and_then(|owner| owner.session.clone());
        if let Some(link) = link {
            link.workspace.report_input(&link.key, bytes, origin);
        }
    }

    /// What the terminal `id` printed, as far as it is kept for a replay,
    /// and its size: for the programs that read another session
    /// (`sessionRead`). Never logged.
    #[must_use]
    pub fn output(&self, id: SessionId) -> Option<termx_core::control::TerminalOutput> {
        let attachment = Arc::clone(&lock(&self.owners).get(&id)?.attachment);
        let attachment = lock_attachment(&attachment);
        Some(termx_core::control::TerminalOutput {
            output: attachment.replay.output(),
            total: attachment.replay.total(),
            cols: attachment.size.cols,
            rows: attachment.size.rows,
        })
    }

    /// What the terminal `id` printed after the position `total`, as far as
    /// it is kept, and the position now (`sessionWait`). Never logged.
    #[must_use]
    pub fn output_since(&self, id: SessionId, total: u64) -> Option<(Vec<u8>, u64)> {
        let attachment = Arc::clone(&lock(&self.owners).get(&id)?.attachment);
        let attachment = lock_attachment(&attachment);
        Some((attachment.replay.since(total), attachment.replay.total()))
    }

    /// The process the terminal `id` started, while it runs.
    #[must_use]
    pub fn process_id(&self, id: SessionId) -> Option<u32> {
        if !lock(&self.owners).contains_key(&id) {
            return None;
        }
        self.manager().ok()?.process_id(id)
    }

    /// Types `bytes` into the terminal `id`, as the keyboard would: for a
    /// send the user allowed (`sessionSend`).
    ///
    /// # Errors
    ///
    /// When the terminal is gone or cannot be written.
    pub fn type_into(&self, id: SessionId, bytes: &[u8]) -> Result<(), String> {
        if !lock(&self.owners).contains_key(&id) {
            return Err("the session does not run any more".to_owned());
        }
        let manager = self.manager()?;
        // A program types it, on the user's behalf: not the user using it.
        self.report_input(id, bytes, InputOrigin::Program);
        manager.write(id, bytes).map_err(|error| error.to_string())
    }

    /// The window a terminal belongs to.
    #[cfg(test)]
    fn owner_of(&self, id: SessionId) -> Option<String> {
        lock(&self.owners)
            .get(&id)
            .map(|terminal| terminal.window.clone())
    }
}

/// Ends the jobs that shells which ended on their own left behind, waiting
/// for them for at most `wait`. Returns whether they are gone.
pub fn end_leftover_processes(wait: std::time::Duration) -> bool {
    let ended = termx_core::pty::end_leftover_processes(wait);
    if !ended {
        warn!("some processes left by terminals did not end in time");
    }
    ended
}

/// Whether an operation failed only because the session has ended, which is
/// not an error for the frontend: it normally still sends input, resizes
/// and acknowledgements for a moment after a process exits.
#[must_use]
pub fn session_is_gone(error: &PtyError) -> bool {
    matches!(error, PtyError::UnknownSession(_) | PtyError::Exited)
}

/// Delivers what a session produces to the channel of its frontend, and
/// keeps the recent output for the next one (see [`Attachment`]).
struct ChannelSink {
    attachment: SharedAttachment,
    owners: Arc<Owners>,
    /// The session the terminal runs for, to tell the workspace its exit.
    session: Option<SessionLink>,
    /// Records that the session printed something.
    activity: Option<ActivityHandle>,
}

impl ChannelSink {
    fn send(attachment: &mut Attachment, session: SessionId, body: InvokeResponseBody) {
        let Some(channel) = &attachment.channel else {
            return;
        };
        if let Err(source) = channel.send(body)
            && !attachment.delivery_failed
        {
            attachment.delivery_failed = true;
            warn!(
                session_id = session.as_u64(),
                error = %source,
                "could not deliver the output of a session to its window"
            );
        }
    }
}

impl SessionSink for ChannelSink {
    fn output(&mut self, session: SessionId, bytes: Vec<u8>) {
        if let Some(activity) = &self.activity {
            // A time and a flag: nothing that could hold the output up.
            activity.touch();
        }
        let mut attachment = lock_attachment(&self.attachment);
        attachment.replay.push(&bytes);
        Self::send(&mut attachment, session, InvokeResponseBody::Raw(bytes));
    }

    fn exited(&mut self, session: SessionId, status: ExitStatus) {
        lock(&self.owners).remove(&session);
        info!(
            session_id = session.as_u64(),
            exit_code = status.code(),
            signalled = status.signal().is_some(),
            "session ended"
        );
        let mut event = SessionEvent::from(&status);
        if let Some(link) = &self.session {
            link.workspace
                .terminal_exited(&link.key, link.generation, &status);
            // What the workspace made of the exit, for the terminal to say.
            if let (
                SessionEvent::Exit { failure, .. },
                Some(SessionState::Exited {
                    failure: reason, ..
                }),
            ) = (
                &mut event,
                link.workspace.session(&link.key).map(|found| found.state),
            ) {
                *failure = reason;
            }
        }
        match event.body() {
            Ok(body) => Self::send(&mut lock_attachment(&self.attachment), session, body),
            Err(source) => warn!(
                session_id = session.as_u64(),
                error = %source,
                "could not encode the exit of a session"
            ),
        }
    }

    fn is_alive(&self) -> bool {
        // A channel that failed belongs to a webview that is gone. A
        // terminal between a reload and its new page waits for it.
        !lock_attachment(&self.attachment).delivery_failed
    }
}

/// The build number of Windows, which xterm.js needs to know how the
/// pseudo-console behaves (`windowsPty.buildNumber`). `None` elsewhere, and
/// when the version cannot be read.
#[must_use]
pub fn windows_build_number() -> Option<u32> {
    if !cfg!(windows) {
        return None;
    }
    match os_info::get().version() {
        os_info::Version::Semantic(_, _, build) => u32::try_from(*build).ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{self, Receiver};
    use std::time::{Duration, Instant};

    use termx_core::pty::PtyCommand;
    use termx_core::workspace::launch::{CLAUDE_MISSING_EXIT_CODE, Shell};
    use termx_core::workspace::{Launcher, NewSession, SessionKind, WorkspaceConfig};

    use super::*;

    /// Upper bound for any wait: generous, because CI machines are slow
    /// (starting PowerShell alone can take several seconds).
    const TIMEOUT: Duration = Duration::from_secs(60);

    /// What a frontend would receive on the channel of a session.
    #[derive(Debug, PartialEq, Eq)]
    enum Message {
        Output(Vec<u8>),
        Json(serde_json::Value),
    }

    /// A channel whose messages arrive in the returned receiver instead of
    /// in a webview.
    fn channel() -> (Channel<InvokeResponseBody>, Receiver<Message>) {
        let (sender, receiver) = mpsc::channel();
        let channel = Channel::new(move |body| {
            let message = match body {
                InvokeResponseBody::Raw(bytes) => Message::Output(bytes),
                InvokeResponseBody::Json(json) => {
                    Message::Json(serde_json::from_str(&json).expect("invalid JSON"))
                }
            };
            let _ = sender.send(message);
            Ok(())
        });
        (channel, receiver)
    }

    /// A program that prints `ready` and then waits for its input to end.
    fn waiting_program() -> SessionOptions {
        let (program, args): (&str, &[&str]) = if cfg!(windows) {
            (
                "powershell.exe",
                &[
                    "-NoLogo",
                    "-NoProfile",
                    "-Command",
                    "Write-Output 'ready'; while ($null -ne [Console]::ReadLine()) {}",
                ],
            )
        } else {
            (
                "/bin/sh",
                &["-c", "echo ready; while read line; do :; done"],
            )
        };
        SessionOptions::new(PtyCommand::new(program).args(args))
    }

    /// A program that prints `bye` and exits with code 3.
    fn exiting_program() -> SessionOptions {
        let (program, args): (&str, &[&str]) = if cfg!(windows) {
            (
                "powershell.exe",
                &[
                    "-NoLogo",
                    "-NoProfile",
                    "-Command",
                    "Write-Output 'bye'; exit 3",
                ],
            )
        } else {
            ("/bin/sh", &["-c", "echo bye; exit 3"])
        };
        SessionOptions::new(PtyCommand::new(program).args(args))
    }

    /// Receives messages until the output contains `needle`.
    fn wait_for_output(messages: &Receiver<Message>, needle: &str) {
        let mut output = Vec::new();
        while !String::from_utf8_lossy(&output).contains(needle) {
            match messages.recv_timeout(TIMEOUT) {
                Ok(Message::Output(bytes)) => output.extend_from_slice(&bytes),
                other => panic!("expected output containing {needle:?}, got {other:?}"),
            }
        }
    }

    /// Whether a process with this identifier exists.
    fn is_running(process_id: u32) -> bool {
        let pid = process_id.to_string();
        if cfg!(windows) {
            let filter = format!("PID eq {pid}");
            let output = std::process::Command::new("tasklist")
                .args(["/FI", &filter, "/FO", "CSV", "/NH"])
                .output()
                .expect("cannot run tasklist");
            String::from_utf8_lossy(&output.stdout).contains(&format!("\"{pid}\""))
        } else {
            std::process::Command::new("kill")
                .args(["-0", &pid])
                .stderr(std::process::Stdio::null())
                .status()
                .expect("cannot run kill")
                .success()
        }
    }

    fn wait_until_gone(process_ids: &[u32]) {
        let deadline = Instant::now() + TIMEOUT;
        while process_ids.iter().any(|&pid| is_running(pid)) {
            assert!(
                Instant::now() < deadline,
                "a process outlived its session: {process_ids:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn the_exit_is_encoded_as_a_tagged_json_message() {
        let exit = SessionEvent::Exit {
            code: Some(3),
            signal: None,
            failure: None,
        };

        assert_eq!(
            serde_json::to_value(&exit).unwrap(),
            serde_json::json!({ "event": "exit", "code": 3, "signal": null })
        );
    }

    #[test]
    fn output_arrives_as_raw_bytes_and_the_exit_as_the_last_message() {
        let state = TerminalState::start();
        let (channel, messages) = channel();

        let id = state.create("main", &exiting_program(), channel).unwrap();

        let mut output = Vec::new();
        let exit = loop {
            match messages.recv_timeout(TIMEOUT).expect("no exit was sent") {
                Message::Output(bytes) => output.extend_from_slice(&bytes),
                Message::Json(json) => break json,
            }
        };
        assert!(String::from_utf8_lossy(&output).contains("bye"));
        assert_eq!(
            exit,
            serde_json::json!({ "event": "exit", "code": 3, "signal": null })
        );

        // Nothing follows the exit, and the session is forgotten.
        assert!(messages.recv_timeout(Duration::from_millis(300)).is_err());
        assert_eq!(state.owner_of(id), None);
        assert!(!state.close(id));
    }

    #[test]
    fn input_resizes_and_acknowledgements_reach_the_session() {
        let state = TerminalState::start();
        let (channel, messages) = channel();
        let id = state.create("main", &waiting_program(), channel).unwrap();
        wait_for_output(&messages, "ready");
        let manager = state.manager().unwrap();

        manager.write(id, b"hello\r").unwrap();
        manager.resize(id, PtySize::new(100, 30)).unwrap();
        manager.acknowledge(id, 1024);

        assert_eq!(state.owner_of(id).as_deref(), Some("main"));
        assert!(state.close(id));
        assert_eq!(state.owner_of(id), None);
        // The session is gone, which the commands do not treat as a failure.
        assert!(session_is_gone(&manager.write(id, b"x").unwrap_err()));
        assert!(session_is_gone(
            &manager.resize(id, PtySize::new(80, 24)).unwrap_err()
        ));
        assert!(!session_is_gone(&PtyError::InvalidSize {
            cols: 0,
            rows: 0
        }));
    }

    #[test]
    fn a_running_terminal_is_read_and_typed_into_for_the_socket() {
        let state = TerminalState::start();
        let (channel, messages) = channel();
        let id = state.create("main", &echoing_program(), channel).unwrap();
        wait_for_output(&messages, "ready");
        let start = state.output(id).unwrap();
        assert!(String::from_utf8_lossy(&start.output).contains("ready"));
        assert!(state.process_id(id).is_some());

        state.type_into(id, b"typed\r").unwrap();
        wait_for_output(&messages, "got typed");
        let (since, total) = state.output_since(id, start.total).unwrap();
        assert!(
            String::from_utf8_lossy(&since).contains("got typed"),
            "{since:?}"
        );
        assert!(total > start.total);

        assert!(state.close(id));
        assert_eq!(state.output(id), None);
        assert_eq!(state.process_id(id), None);
        assert!(state.type_into(id, b"x").is_err());
    }

    /// A program that prints `ready`, then `got <line>` for every line it
    /// reads.
    fn echoing_program() -> SessionOptions {
        let (program, args): (&str, &[&str]) = if cfg!(windows) {
            (
                "powershell.exe",
                &[
                    "-NoLogo",
                    "-NoProfile",
                    "-Command",
                    "Write-Output 'ready'; while ($null -ne ($l = [Console]::ReadLine())) { Write-Output \"got $l\" }",
                ],
            )
        } else {
            (
                "/bin/sh",
                &[
                    "-c",
                    "echo ready; while read line; do echo \"got $line\"; done",
                ],
            )
        };
        SessionOptions::new(PtyCommand::new(program).args(args))
    }

    #[test]
    fn a_reloaded_page_attaches_to_its_running_terminal_again() {
        let state = TerminalState::start();
        let (first, first_messages) = channel();
        let id = state.create("main", &echoing_program(), first).unwrap();
        wait_for_output(&first_messages, "ready");
        let manager = Arc::clone(state.manager().unwrap());
        let process = manager.process_id(id).expect("no process");

        // The page reloads: the terminal keeps running, unseen.
        assert_eq!(state.release_page("main"), 1);
        assert_eq!(state.release_page("other"), 0);
        manager.write(id, b"while-away\r").unwrap();
        // Recorded for the replay, while nothing shows it.
        let deadline = Instant::now() + TIMEOUT;
        while !String::from_utf8_lossy(&replay_of(&state, id)).contains("got while-away") {
            assert!(Instant::now() < deadline, "the output was not kept");
            std::thread::sleep(Duration::from_millis(20));
        }

        let (second, second_messages) = channel();
        state
            .attach("main", id, PtySize::new(100, 30), second)
            .unwrap();

        // The new channel gets the replay first, then what follows.
        let Ok(Message::Output(replay)) = second_messages.recv_timeout(TIMEOUT) else {
            panic!("no replay");
        };
        let replay = String::from_utf8_lossy(&replay).into_owned();
        assert!(replay.contains("ready"), "{replay:?}");
        assert!(replay.contains("got while-away"), "{replay:?}");
        manager.write(id, b"after\r").unwrap();
        wait_for_output(&second_messages, "got after");
        // Nothing reached the channel of the old page after the reload.
        let late: Vec<Message> = first_messages.try_iter().collect();
        assert!(
            late.iter().all(|message| match message {
                Message::Output(bytes) => !String::from_utf8_lossy(bytes).contains("after"),
                Message::Json(_) => false,
            }),
            "{late:?}"
        );
        // The same process: nothing was started again.
        assert_eq!(manager.process_id(id), Some(process));
        assert_eq!(state.owner_of(id).as_deref(), Some("main"));
        assert_eq!(size_of(&state, id), PtySize::new(100, 30));
        state.close(id);
    }

    #[test]
    fn what_is_acknowledged_for_a_replay_is_not_passed_on() {
        let state = TerminalState::start();
        let (first, first_messages) = channel();
        let id = state.create("main", &echoing_program(), first).unwrap();
        wait_for_output(&first_messages, "ready");
        state.release_page("main");
        let (second, _second_messages) = channel();
        state
            .attach("main", id, PtySize::new(80, 24), second)
            .unwrap();
        let replayed = replay_acks_of(&state, id);
        assert!(replayed > 0);

        state.acknowledge(id, replayed - 1).unwrap();
        assert_eq!(replay_acks_of(&state, id), 1);
        state.acknowledge(id, 10).unwrap();
        assert_eq!(replay_acks_of(&state, id), 0);
        state.close(id);
    }

    #[test]
    fn attaching_to_a_terminal_that_is_gone_fails() {
        let state = TerminalState::start();
        let (channel, _messages) = channel();

        let error = state
            .attach(
                "main",
                SessionId::from_raw(987_654),
                PtySize::new(80, 24),
                channel,
            )
            .unwrap_err();

        assert_eq!(error.kind, ErrorKind::NotFound);
    }

    fn replay_of(state: &TerminalState, id: SessionId) -> Vec<u8> {
        let owners = lock(&state.owners);
        lock_attachment(&owners[&id].attachment).replay.replay()
    }

    fn replay_acks_of(state: &TerminalState, id: SessionId) -> u64 {
        let owners = lock(&state.owners);
        lock_attachment(&owners[&id].attachment).replay_acks
    }

    fn size_of(state: &TerminalState, id: SessionId) -> PtySize {
        let owners = lock(&state.owners);
        lock_attachment(&owners[&id].attachment).size
    }

    #[test]
    fn closing_a_window_kills_its_sessions_and_only_those() {
        let state = TerminalState::start();
        let manager = state.manager().unwrap();
        let mut receivers = Vec::new();
        let mut create = |owner: &str| {
            let (channel, messages) = channel();
            let id = state.create(owner, &waiting_program(), channel).unwrap();
            wait_for_output(&messages, "ready");
            receivers.push(messages);
            (id, manager.process_id(id).expect("no process id"))
        };
        let (first, first_pid) = create("main");
        let (second, second_pid) = create("main");
        let (other, other_pid) = create("other");

        assert_eq!(state.close_owned_by("main"), 2);

        wait_until_gone(&[first_pid, second_pid]);
        assert!(is_running(other_pid), "a session of another window died");
        assert_eq!(manager.ids(), [other]);
        assert_eq!(state.owner_of(first), None);
        assert_eq!(state.owner_of(second), None);
        assert_eq!(state.owner_of(other).as_deref(), Some("other"));
        assert_eq!(state.close_owned_by("main"), 0, "nothing is left to close");

        state.shutdown();
        wait_until_gone(&[other_pid]);
    }

    #[test]
    fn shutting_down_leaves_no_shell_behind() {
        let state = TerminalState::start();
        let manager = state.manager().unwrap();
        let mut receivers = Vec::new();
        let mut process_ids = Vec::new();

        // The real thing: the user's login shell, as the application
        // starts it.
        let login_shell = SessionOptions::default();
        for request in [login_shell, waiting_program(), waiting_program()] {
            let (channel, messages) = channel();
            let id = state.create("main", &request, channel).unwrap();
            process_ids.push(manager.process_id(id).expect("no process id"));
            receivers.push(messages);
        }
        assert!(process_ids.iter().all(|&pid| is_running(pid)));

        state.shutdown();

        wait_until_gone(&process_ids);
        assert!(manager.is_empty());
        let (channel, _messages) = channel();
        let error = state
            .create("main", &waiting_program(), channel)
            .unwrap_err();
        assert!(error.contains("shut down"), "{error}");
    }

    /// A workspace that remembers nothing and whose sessions run through
    /// the shell every machine has.
    fn workspace(claude_program: &str) -> Arc<Workspace> {
        let mut config = WorkspaceConfig::in_memory();
        let shell = if cfg!(windows) {
            Shell::of_user()
        } else {
            Shell::new("/bin/sh")
        };
        config.launcher = Launcher::new(shell).claude_program(claude_program);
        Arc::new(Workspace::open(config))
    }

    fn wait_for_state(
        workspace: &Workspace,
        key: &SessionKey,
        what: &str,
        condition: impl Fn(&SessionState) -> bool,
    ) -> SessionState {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let state = workspace.session(key).expect("the session is gone").state;
            if condition(&state) {
                return state;
            }
            assert!(Instant::now() < deadline, "never {what}: {state:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// A command line that prints `ready` and waits, in the user's shell.
    fn waiting_line() -> &'static str {
        if cfg!(windows) {
            "Write-Output 'ready'; while ($null -ne [Console]::ReadLine()) {}"
        } else {
            "echo ready; while read line; do :; done"
        }
    }

    #[test]
    fn a_session_of_the_workspace_follows_its_terminal() {
        let dir = tempfile::tempdir().unwrap();
        let state = TerminalState::start();
        let workspace = workspace("claude");
        let mut new = NewSession::new(SessionKind::Background, dir.path());
        new.command = Some(waiting_line().to_owned());
        let session = workspace.create_session(new).unwrap();
        let (channel, messages) = channel();

        let id = state
            .start_session(
                "main",
                &workspace,
                &session.id,
                LaunchMode::Fresh,
                PtySize::new(80, 24),
                channel,
            )
            .unwrap();

        wait_for_output(&messages, "ready");
        let running = workspace.session(&session.id).unwrap();
        assert_eq!(running.state, SessionState::Running);
        assert_eq!(running.terminal_id, Some(id.as_u64()));
        assert_eq!(state.owner_of(id).as_deref(), Some("main"));

        // Its window goes away: the process is killed, the session stays
        // and can be resumed.
        let process_id = state.manager().unwrap().process_id(id).unwrap();
        assert_eq!(state.close_owned_by("main"), 1);
        wait_until_gone(&[process_id]);
        let after = workspace.session(&session.id).unwrap();
        assert_eq!(after.state, SessionState::Dormant);
        assert_eq!(after.terminal_id, None);
    }

    #[test]
    fn output_counts_as_activity_and_the_exit_ends_the_session() {
        let dir = tempfile::tempdir().unwrap();
        let state = TerminalState::start();
        let workspace = workspace("claude");
        let mut new = NewSession::new(SessionKind::Background, dir.path());
        new.command = Some(
            if cfg!(windows) {
                "Start-Sleep -Milliseconds 300; Write-Output 'bye'; cmd /c 'exit 3'"
            } else {
                "sleep 0.3; echo bye; exit 3"
            }
            .to_owned(),
        );
        let session = workspace.create_session(new).unwrap();
        let (channel, messages) = channel();

        state
            .start_session(
                "main",
                &workspace,
                &session.id,
                LaunchMode::Fresh,
                PtySize::new(80, 24),
                channel,
            )
            .unwrap();

        let exit = loop {
            match messages.recv_timeout(TIMEOUT).expect("no exit was sent") {
                Message::Output(_) => {}
                Message::Json(json) => break json,
            }
        };
        assert_eq!(
            exit,
            serde_json::json!({ "event": "exit", "code": 3, "signal": null })
        );
        let ended = wait_for_state(&workspace, &session.id, "exited", |state| {
            matches!(state, SessionState::Exited { .. })
        });
        assert_eq!(
            ended,
            SessionState::Exited {
                code: Some(3),
                signal: None,
                failure: None
            }
        );
        // What it printed moved its last activity, once the workspace
        // passed it on.
        workspace.flush().unwrap();
        assert!(workspace.session(&session.id).unwrap().last_activity_at > session.created_at);
    }

    #[test]
    fn a_missing_claude_is_told_to_the_terminal_and_to_the_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let state = TerminalState::start();
        let workspace = workspace("termx-test-claude-that-is-not-installed");
        let session = workspace
            .create_session(NewSession::new(SessionKind::Claude, dir.path()))
            .unwrap();
        let (channel, messages) = channel();

        state
            .start_session(
                "main",
                &workspace,
                &session.id,
                LaunchMode::Fresh,
                PtySize::new(80, 24),
                channel,
            )
            .unwrap();

        let exit = loop {
            match messages.recv_timeout(TIMEOUT).expect("no exit was sent") {
                Message::Output(_) => {}
                Message::Json(json) => break json,
            }
        };
        assert_eq!(exit["event"], "exit");
        assert_eq!(exit["code"], CLAUDE_MISSING_EXIT_CODE);
        assert_eq!(exit["failure"]["kind"], "claudeNotFound");
        assert!(
            exit["failure"]["message"]
                .as_str()
                .unwrap()
                .contains("Claude Code is not installed"),
            "{exit}"
        );
        let SessionState::Exited { failure, .. } = workspace.session(&session.id).unwrap().state
        else {
            panic!("the session did not end");
        };
        assert!(matches!(
            failure,
            Some(LaunchFailure::ClaudeNotFound { .. })
        ));
    }

    #[test]
    fn restarting_a_session_replaces_its_terminal() {
        let dir = tempfile::tempdir().unwrap();
        let state = TerminalState::start();
        let workspace = workspace("claude");
        let mut new = NewSession::new(SessionKind::Background, dir.path());
        new.command = Some(waiting_line().to_owned());
        let session = workspace.create_session(new).unwrap();
        let start = |mode| {
            let (channel, messages) = channel();
            let id = state
                .start_session(
                    "main",
                    &workspace,
                    &session.id,
                    mode,
                    PtySize::new(80, 24),
                    channel,
                )
                .unwrap();
            wait_for_output(&messages, "ready");
            (id, messages)
        };
        let (first, _first_messages) = start(LaunchMode::Fresh);
        let first_pid = state.manager().unwrap().process_id(first).unwrap();

        let (second, _second_messages) = start(LaunchMode::Resume);

        assert_ne!(first, second);
        wait_until_gone(&[first_pid]);
        let running = workspace.session(&session.id).unwrap();
        assert_eq!(running.state, SessionState::Running);
        assert_eq!(running.terminal_id, Some(second.as_u64()));
        assert_eq!(state.manager().unwrap().ids(), [second]);
        state.shutdown();
    }

    #[test]
    fn a_session_that_cannot_start_says_why_and_leaves_nothing_running() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("short-lived");
        std::fs::create_dir(&folder).unwrap();
        let state = TerminalState::start();
        let workspace = workspace("claude");
        let session = workspace
            .create_session(NewSession::new(SessionKind::Shell, &folder))
            .unwrap();
        std::fs::remove_dir(&folder).unwrap();
        let (unused, _messages) = channel();

        let error = state
            .start_session(
                "main",
                &workspace,
                &session.id,
                LaunchMode::Resume,
                PtySize::new(80, 24),
                unused,
            )
            .unwrap_err();

        assert!(error.message.contains("does not exist any more"), "{error}");
        assert_eq!(error.kind, ErrorKind::FolderMissing);
        assert!(state.manager().unwrap().is_empty());
        assert_eq!(
            workspace.session(&session.id).unwrap().state,
            SessionState::Exited {
                code: None,
                signal: None,
                failure: Some(LaunchFailure::folder_missing()),
            }
        );

        // An unknown session is an error too, and changes nothing.
        let (unused, _messages) = channel();
        let ghost = SessionKey::from_raw("s-ghost").unwrap();
        let error = state
            .start_session(
                "main",
                &workspace,
                &ghost,
                LaunchMode::Fresh,
                PtySize::new(80, 24),
                unused,
            )
            .unwrap_err();
        assert!(error.message.contains("no session"), "{error}");
        assert_eq!(error.kind, ErrorKind::NotFound);
    }

    #[test]
    fn the_windows_build_number_is_only_reported_on_windows() {
        assert_eq!(windows_build_number().is_some(), cfg!(windows));
    }
}

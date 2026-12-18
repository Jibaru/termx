//! Titling, reading, waiting on and typing into sessions, through the
//! controller, with the real configuration in a folder of the test and a
//! window that records what it is asked.

#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use termx_protocol::configure::{Recording, TermxConfig};
use termx_protocol::control::{
    SessionCapture, SessionRenamed, SessionSent, SessionWaited, WaitOutcome,
};
use termx_protocol::{ErrorKind, HookEvent, Op, Response};

use super::*;
use crate::control::{ConfigService, Controller, OpenedPreview, Ui, UiError};
use crate::session::ReplayBuffer;
use crate::workspace::{LaunchMode, NewSession, SessionKind, Workspace, WorkspaceConfig};

/// A window with terminals of its own: what they printed, the process each
/// started, what was typed, and what the user answers to a send.
#[derive(Default)]
struct Window {
    outputs: Mutex<HashMap<u64, ReplayBuffer>>,
    processes: Mutex<HashMap<u64, u32>>,
    typed: Mutex<Vec<(u64, Vec<u8>)>>,
    asked: Mutex<Vec<SendRequest>>,
    /// `None`: the user never answers.
    answer: Mutex<Option<Confirmation>>,
    /// How many times the whole output of a terminal was asked for: a wait
    /// asks once, when it starts.
    looked: std::sync::atomic::AtomicUsize,
}

impl Window {
    fn print(&self, terminal: u64, bytes: &[u8]) {
        self.outputs
            .lock()
            .unwrap()
            .entry(terminal)
            .or_default()
            .push(bytes);
    }

    fn typed(&self) -> Vec<(u64, Vec<u8>)> {
        self.typed.lock().unwrap().clone()
    }
}

impl Ui for Window {
    fn notify(&self, _: &str, _: &str, _: Option<&SessionKey>) {}

    fn open_preview(&self, _: &SessionKey, _: &str) -> Result<OpenedPreview, UiError> {
        Err(UiError::Unavailable("no".to_owned()))
    }

    fn terminal_output(&self, terminal: u64) -> Option<TerminalOutput> {
        self.looked
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let outputs = self.outputs.lock().unwrap();
        let buffer = outputs.get(&terminal)?;
        Some(TerminalOutput {
            output: buffer.output(),
            total: buffer.total(),
            cols: 40,
            rows: 4,
        })
    }

    fn terminal_output_since(&self, terminal: u64, total: u64) -> Option<(Vec<u8>, u64)> {
        let outputs = self.outputs.lock().unwrap();
        let buffer = outputs.get(&terminal)?;
        Some((buffer.since(total), buffer.total()))
    }

    fn terminal_process(&self, terminal: u64) -> Option<u32> {
        self.processes.lock().unwrap().get(&terminal).copied()
    }

    fn type_into(&self, terminal: u64, bytes: &[u8]) -> Result<(), UiError> {
        self.typed.lock().unwrap().push((terminal, bytes.to_vec()));
        Ok(())
    }

    fn confirm_send(
        &self,
        request: &SendRequest,
        timeout: Duration,
        hangup: &Hangup,
    ) -> Confirmation {
        self.asked.lock().unwrap().push(request.clone());
        let answer = self.answer.lock().unwrap().clone();
        if let Some(answer) = answer {
            return answer;
        }
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if hangup.is_set() {
                return Confirmation::Cancelled;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Confirmation::TimedOut
    }
}

struct Fixture {
    workspace: Arc<Workspace>,
    config: Arc<Recording<termx_config::ConfigService>>,
    window: Arc<Window>,
    controller: Controller,
    dir: tempfile::TempDir,
    /// A session this test runs in (its process is this one), in the
    /// project of the folder of the test.
    reader: Session,
}

/// A process that is no ancestor of this one, nor this one.
const STRANGER: u32 = u32::MAX - 7;

impl Fixture {
    /// A running session of `kind`, on the terminal `terminal`, whose
    /// process is `process`.
    fn running(&self, kind: SessionKind, terminal: u64, process: u32) -> Session {
        let session = self
            .workspace
            .create_session(NewSession::new(kind, self.dir.path()))
            .unwrap();
        let launch = self
            .workspace
            .begin_launch(&session.id, LaunchMode::Fresh)
            .unwrap();
        assert!(
            self.workspace
                .terminal_started(&session.id, launch.generation, terminal)
        );
        self.window
            .processes
            .lock()
            .unwrap()
            .insert(terminal, process);
        self.window.print(terminal, b"");
        self.workspace.session(&session.id).unwrap()
    }

    /// Turns typing into other sessions on, in the file and confirmed.
    fn allow_sends(&self) {
        self.user_config("[mcp]\nallow_send = true\n");
        self.controller.mcp_approval().set(McpApproved {
            allow_send: true,
            read_all: false,
        });
    }

    /// Writes `text` as config.toml, as the user would, and reloads it.
    fn user_config(&self, text: &str) {
        let dir = self.dir.path().join("config");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.toml"), text).unwrap();
        self.config.inner().reload();
    }

    fn ask(&self, op: Op, caller: Option<&Session>, peer: Option<u32>) -> Response {
        self.controller
            .answer_from(op, caller.map(|caller| caller.id.as_str()), peer)
    }

    fn hook(&self, session: &Session, name: &str) {
        let event = HookEvent {
            name: name.to_owned(),
            claude_session_id: Some("0b9d6f7e-3c1a-4f3e-9a55-2f6f1f0f8a10".to_owned()),
            notification_type: None,
            tool: None,
            source: None,
            reason: None,
            agent: None,
            pid: None,
            at: crate::workspace::now_ms() * 1000,
        };
        self.workspace.report_hook(&session.id, &event).unwrap();
    }
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let workspace = Arc::new(Workspace::open(WorkspaceConfig::in_memory()));
    let service = termx_config::ConfigService::open(
        termx_config::ConfigPaths::new(dir.path().join("config")),
        termx_config::Platform::current(),
    );
    let config = Arc::new(Recording::new(service));
    let window = Arc::new(Window::default());
    let controller = Controller::new(
        &workspace,
        Some(Arc::new(TermxConfig::new(Arc::clone(&config))) as Arc<dyn ConfigService>),
        Arc::clone(&window) as Arc<dyn Ui>,
    )
    .with_home(Some(dir.path().to_owned()))
    .with_supervision_timing(
        Duration::from_millis(5),
        Duration::from_millis(20),
        Duration::from_millis(50),
    );
    let mut f = Fixture {
        workspace,
        config,
        window,
        controller,
        dir,
        reader: Session::clone(&placeholder()),
    };
    f.reader = f.running(SessionKind::Claude, 99, me());
    f
}

/// A session to put in a field before the real one exists.
fn placeholder() -> Session {
    let workspace = Workspace::open(WorkspaceConfig::in_memory());
    workspace
        .create_session(NewSession::new(SessionKind::Shell, std::env::temp_dir()))
        .unwrap()
}

fn kind(response: &Response) -> ErrorKind {
    response
        .error
        .as_ref()
        .map(|error| error.kind)
        .unwrap_or_else(|| panic!("not refused: {response:?}"))
}

fn rename(title: Option<&str>) -> Op {
    Op::SessionRename {
        title: title.map(str::to_owned),
    }
}

fn send(session: &Session, text: &str, keys: &[&str]) -> Op {
    Op::SessionSend {
        session: session.id.to_string(),
        text: Some(text.to_owned()),
        keys: keys.iter().map(|key| (*key).to_owned()).collect(),
    }
}

/// Runs `wait` on a thread of its own, and returns once it has started:
/// what happens next is new to it.
fn start_wait(f: &Arc<Fixture>, op: Op) -> std::thread::JoinHandle<Response> {
    let before = f.window.looked.load(std::sync::atomic::Ordering::SeqCst);
    let thread = {
        let f = Arc::clone(f);
        std::thread::spawn(move || f.ask(op, Some(&f.reader), Some(me())))
    };
    let deadline = Instant::now() + Duration::from_secs(30);
    while f.window.looked.load(std::sync::atomic::Ordering::SeqCst) == before
        && !thread.is_finished()
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(2));
    }
    thread
}

fn me() -> u32 {
    std::process::id()
}

// --- Titles -----------------------------------------------------------------

#[test]
fn a_session_titles_itself_and_the_title_is_cleaned() {
    let f = fixture();
    let session = f.running(SessionKind::Claude, 1, me());

    let renamed = f.ask(
        rename(Some("  Fix\u{202E} the   login\u{200B} bug ")),
        Some(&session),
        Some(me()),
    );

    let renamed: SessionRenamed = renamed.result_as().unwrap();
    assert_eq!(renamed.session.title, "Fix the login bug");
    assert!(renamed.session.caller);
    let now = f.workspace.session(&session.id).unwrap();
    assert_eq!(now.title, "Fix the login bug");
    assert_eq!(now.task_title.as_deref(), Some("Fix the login bug"));
    // A title of the program (OSC) does not replace it.
    f.workspace
        .report_title(&session.id, "✳ Something else")
        .unwrap();
    assert_eq!(
        f.workspace.session(&session.id).unwrap().title,
        "Fix the login bug"
    );
    // Cleared: the title of the program shows again.
    let cleared: SessionRenamed = f
        .ask(rename(None), Some(&session), Some(me()))
        .result_as()
        .unwrap();
    assert_eq!(cleared.session.title, "Something else");
}

#[test]
fn a_title_is_short_and_on_one_line() {
    let f = fixture();
    let session = f.running(SessionKind::Claude, 1, me());

    for bad in ["x".repeat(61), "two\nlines".to_owned()] {
        let response = f.ask(rename(Some(&bad)), Some(&session), Some(me()));
        assert_eq!(kind(&response), ErrorKind::Invalid, "{bad:?}");
    }
    // Sixty characters, once the invisible ones are gone, is fine.
    let ok = format!("{}\u{200B}", "y".repeat(60));
    assert!(f.ask(rename(Some(&ok)), Some(&session), Some(me())).ok);
}

#[test]
fn a_name_of_the_user_is_never_replaced() {
    let f = fixture();
    let session = f.running(SessionKind::Claude, 1, me());
    f.workspace
        .rename_session(&session.id, Some("Mine"))
        .unwrap();

    let response = f.ask(rename(Some("Refactor parser")), Some(&session), Some(me()));

    assert_eq!(kind(&response), ErrorKind::RequiresUser);
    let now = f.workspace.session(&session.id).unwrap();
    assert_eq!(now.title, "Mine");
    assert_eq!(now.task_title, None);
    // Listed as named by the user.
    let list: termx_protocol::control::Sessions = f
        .ask(Op::SessionList, Some(&session), None)
        .result_as()
        .unwrap();
    let listed = list
        .sessions
        .iter()
        .find(|listed| listed.id == session.id.to_string());
    assert!(listed.unwrap().user_named);
}

#[test]
fn a_program_titles_only_the_session_it_runs_in() {
    let f = fixture();
    let session = f.running(SessionKind::Claude, 1, me());
    let other = f.running(SessionKind::Shell, 2, STRANGER);

    // Naming another session as its caller: this process does not run in
    // it.
    let response = f.ask(rename(Some("Hijacked")), Some(&other), Some(me()));
    assert_eq!(kind(&response), ErrorKind::Unauthorized);
    assert_eq!(f.workspace.session(&other.id).unwrap().task_title, None);
    // Without a process told, termx cannot tell which session it is.
    let response = f.ask(rename(Some("Nobody")), Some(&session), None);
    assert_eq!(kind(&response), ErrorKind::Unauthorized);
    let response = f.ask(rename(Some("Nobody")), Some(&session), Some(0));
    assert_eq!(kind(&response), ErrorKind::Unauthorized);
    // From a process of no session at all.
    let response = f.ask(rename(Some("Nobody")), Some(&session), Some(STRANGER));
    assert_eq!(kind(&response), ErrorKind::Unauthorized);
    // A session that is not running has no process: nothing runs in it.
    let dormant = f
        .workspace
        .create_session(NewSession::new(SessionKind::Claude, f.dir.path()))
        .unwrap();
    let response = f.ask(rename(Some("Ghost")), Some(&dormant), Some(me()));
    assert_eq!(kind(&response), ErrorKind::Unauthorized);
    // Its own session is fine.
    assert!(f.ask(rename(Some("Mine")), Some(&session), Some(me())).ok);
}

#[test]
fn titles_are_limited_in_rate_and_can_be_turned_off() {
    let f = fixture();
    let session = f.running(SessionKind::Claude, 1, me());
    for n in 0..RENAME_BURST {
        let title = format!("Task {n}");
        assert!(f.ask(rename(Some(&title)), Some(&session), Some(me())).ok);
    }
    let response = f.ask(rename(Some("One more")), Some(&session), Some(me()));
    assert_eq!(kind(&response), ErrorKind::RateLimited);
    assert!(response.error.unwrap().details.is_some());

    let other = f.running(SessionKind::Claude, 2, me());
    f.user_config("[claude]\nauto_title = false\n");
    let response = f.ask(rename(Some("Off")), Some(&other), Some(me()));
    assert_eq!(kind(&response), ErrorKind::Unavailable);
    assert_eq!(f.workspace.session(&other.id).unwrap().task_title, None);
}

// --- Reading ----------------------------------------------------------------

#[test]
fn a_session_is_read_as_plain_text() {
    let f = fixture();
    let reader = f.running(SessionKind::Claude, 1, me());
    let shell = f.running(SessionKind::Shell, 2, STRANGER);
    f.window.print(
        2,
        b"one\r\ntwo\r\nthree\r\n\x1b[31mfour\x1b[0m\r\nfive\r\n\x1b]0;t\x07$ ",
    );

    let read: SessionCapture = f
        .ask(
            Op::SessionRead {
                session: shell.id.to_string(),
                lines: Some(1),
            },
            Some(&reader),
            Some(me()),
        )
        .result_as()
        .unwrap();

    assert_eq!(read.screen, "three\nfour\nfive\n$");
    assert_eq!(read.scrollback, "two");
    assert_eq!(read.scrollback_lines, 1);
    assert_eq!((read.cols, read.rows), (40, 4));
    assert!(!read.session.caller);
    // At most MAX_READ_LINES, whatever is asked.
    let read: SessionCapture = f
        .ask(
            Op::SessionRead {
                session: shell.id.to_string(),
                lines: Some(u32::MAX),
            },
            Some(&f.reader),
            Some(me()),
        )
        .result_as()
        .unwrap();
    assert_eq!(read.scrollback, "one\ntwo");
}

#[test]
fn reading_needs_a_session_that_runs() {
    let f = fixture();
    let missing = f.ask(
        Op::SessionRead {
            session: "s-nobody".to_owned(),
            lines: None,
        },
        Some(&f.reader),
        Some(me()),
    );
    assert_eq!(kind(&missing), ErrorKind::UnknownSession);
    let dormant = f
        .workspace
        .create_session(NewSession::new(SessionKind::Shell, f.dir.path()))
        .unwrap();
    let response = f.ask(
        Op::SessionRead {
            session: dormant.id.to_string(),
            lines: None,
        },
        Some(&f.reader),
        Some(me()),
    );
    assert_eq!(kind(&response), ErrorKind::Unavailable);
}

// --- Waiting ----------------------------------------------------------------

fn wait(session: &Session, state: Option<&str>, pattern: Option<&str>, seconds: u32) -> Op {
    Op::SessionWait {
        session: session.id.to_string(),
        state: state.map(str::to_owned),
        pattern: pattern.map(str::to_owned),
        timeout_seconds: Some(seconds),
    }
}

#[test]
fn a_wait_ends_when_the_agent_reaches_the_state() {
    let f = Arc::new(fixture());
    let session = f.running(SessionKind::Claude, 1, STRANGER);
    f.hook(&session, "UserPromptSubmit");

    let waiting = start_wait(&f, wait(&session, Some("done"), None, 100));
    f.hook(&session, "Stop");

    let waited: SessionWaited = waiting.join().unwrap().result_as().unwrap();
    assert_eq!(waited.outcome, WaitOutcome::State);
    assert_eq!(waited.session.unwrap().agent.as_deref(), Some("done"));
    // Already in it: at once. Names are taken in snake case too.
    let at_once: SessionWaited = f
        .ask(
            wait(&session, Some("DONE"), None, 100),
            Some(&f.reader),
            Some(me()),
        )
        .result_as()
        .unwrap();
    assert_eq!(at_once.outcome, WaitOutcome::State);
}

#[test]
fn a_wait_for_any_change_ends_at_the_next_one() {
    let f = Arc::new(fixture());
    let session = f.running(SessionKind::Claude, 1, STRANGER);
    let waiting = start_wait(&f, wait(&session, None, None, 100));
    f.hook(&session, "UserPromptSubmit");

    let waited: SessionWaited = waiting.join().unwrap().result_as().unwrap();
    assert_eq!(waited.outcome, WaitOutcome::Changed);
    assert_eq!(waited.session.unwrap().agent.as_deref(), Some("working"));
}

#[test]
fn a_wait_ends_when_new_output_matches() {
    let f = Arc::new(fixture());
    let session = f.running(SessionKind::Shell, 1, STRANGER);
    // Printed before the wait: not new.
    f.window.print(1, b"Listening on port 3000 (old)\r\n");
    let waiting = start_wait(
        &f,
        wait(&session, None, Some(r"Listening on port \d+$"), 100),
    );
    f.window.print(1, b"compiling...\r\n\x1b[32mListening on ");
    std::thread::sleep(Duration::from_millis(20));
    f.window.print(1, b"port 8080\x1b[0m\r\n");

    let waited: SessionWaited = waiting.join().unwrap().result_as().unwrap();
    assert_eq!(waited.outcome, WaitOutcome::Matched);
    assert_eq!(waited.matched.as_deref(), Some("Listening on port 8080"));
}

#[test]
fn a_wait_times_out_and_its_limits_hold() {
    let f = fixture();
    let session = f.running(SessionKind::Shell, 1, STRANGER);
    let started = Instant::now();
    let waited: SessionWaited = f
        .ask(
            wait(&session, None, Some("never"), 2),
            Some(&f.reader),
            Some(me()),
        )
        .result_as()
        .unwrap();
    assert_eq!(waited.outcome, WaitOutcome::TimedOut);
    // Two seconds of 20 ms each.
    assert!(started.elapsed() < Duration::from_secs(2));

    for (state, pattern) in [
        (Some("sleeping"), None),
        (None, Some("(unclosed")),
        (None, Some("")),
    ] {
        let response = f.ask(
            wait(&session, state, pattern, 1),
            Some(&f.reader),
            Some(me()),
        );
        assert_eq!(kind(&response), ErrorKind::Invalid, "{state:?} {pattern:?}");
    }
    let long = "a".repeat(MAX_PATTERN_CHARS + 1);
    let response = f.ask(
        wait(&session, None, Some(&long), 1),
        Some(&f.reader),
        Some(me()),
    );
    assert_eq!(kind(&response), ErrorKind::Invalid);
    let response = f.ask(
        Op::SessionWait {
            session: "s-nobody".to_owned(),
            state: None,
            pattern: None,
            timeout_seconds: None,
        },
        Some(&f.reader),
        Some(me()),
    );
    assert_eq!(kind(&response), ErrorKind::UnknownSession);
}

#[test]
fn a_wait_says_when_the_session_ends_or_is_closed() {
    let f = Arc::new(fixture());
    let session = f.running(SessionKind::Shell, 1, STRANGER);
    let waiting = start_wait(&f, wait(&session, None, Some("x"), 100));
    let generation = 1;
    f.workspace.terminal_exited(
        &session.id,
        generation,
        &crate::pty::ExitStatus::from_code(0),
    );
    let waited: SessionWaited = waiting.join().unwrap().result_as().unwrap();
    assert_eq!(waited.outcome, WaitOutcome::Exited);

    // It no longer runs a terminal: given time to start instead.
    let waiting = {
        let f = Arc::clone(&f);
        let session = session.clone();
        std::thread::spawn(move || {
            f.ask(
                wait(&session, None, None, 1000),
                Some(&f.reader),
                Some(me()),
            )
        })
    };
    std::thread::sleep(Duration::from_millis(500));
    f.workspace.remove_session(&session.id).unwrap();
    let waited: SessionWaited = waiting.join().unwrap().result_as().unwrap();
    assert_eq!(waited.outcome, WaitOutcome::Closed);
    assert!(waited.session.is_none());
}

// --- Typing into a session ----------------------------------------------------

#[test]
fn a_send_is_refused_while_the_user_has_not_turned_it_on() {
    let f = fixture();
    let caller = f.running(SessionKind::Claude, 1, me());
    let target = f.running(SessionKind::Shell, 2, STRANGER);
    *f.window.answer.lock().unwrap() = Some(Confirmation::Allowed);

    let response = f.ask(send(&target, "ls", &["enter"]), Some(&caller), Some(me()));

    assert_eq!(kind(&response), ErrorKind::RequiresUser);
    assert!(f.window.asked.lock().unwrap().is_empty());
    assert!(f.window.typed().is_empty());
    // And a tool cannot turn it on.
    let response = f.ask(
        Op::ConfigSet {
            patches: vec![termx_protocol::control::ConfigPatch {
                key: "mcp.allow_send".to_owned(),
                value: Some(serde_json::json!(true)),
            }],
            dry_run: false,
        },
        Some(&caller),
        Some(me()),
    );
    assert_eq!(kind(&response), ErrorKind::RequiresUser);
    let response = f.ask(send(&target, "ls", &["enter"]), Some(&caller), Some(me()));
    assert_eq!(kind(&response), ErrorKind::RequiresUser);
}

#[test]
fn an_allowed_send_types_the_exact_text_then_the_keys() {
    let f = fixture();
    f.allow_sends();
    let caller = f.running(SessionKind::Claude, 1, me());
    let target = f.running(SessionKind::Shell, 2, STRANGER);
    *f.window.answer.lock().unwrap() = Some(Confirmation::Allowed);

    let sent: SessionSent = f
        .ask(
            send(&target, "git status", &["Enter"]),
            Some(&caller),
            Some(me()),
        )
        .result_as()
        .unwrap();

    assert_eq!(sent.session.id, target.id.to_string());
    let asked = f.window.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].session, target.id);
    assert_eq!(asked[0].caller.as_ref(), Some(&caller.id));
    assert_eq!(asked[0].text, "git status");
    assert_eq!(asked[0].keys, ["enter"]);
    assert_eq!(
        f.window.typed(),
        [(2, b"git status".to_vec()), (2, b"\r".to_vec())]
    );
}

#[test]
fn a_send_without_approval_types_nothing() {
    let f = fixture();
    f.allow_sends();
    let caller = f.running(SessionKind::Claude, 1, me());
    let target = f.running(SessionKind::Shell, 2, STRANGER);

    // Denied.
    *f.window.answer.lock().unwrap() = Some(Confirmation::Denied);
    let response = f.ask(
        send(&target, "rm -rf x", &["enter"]),
        Some(&caller),
        Some(me()),
    );
    assert_eq!(kind(&response), ErrorKind::Denied);
    // No answer in time.
    *f.window.answer.lock().unwrap() = None;
    let started = Instant::now();
    let response = f.ask(
        send(&target, "rm -rf x", &["enter"]),
        Some(&caller),
        Some(me()),
    );
    assert_eq!(kind(&response), ErrorKind::Denied);
    assert!(response.error.unwrap().message.contains("did not allow"));
    assert!(started.elapsed() >= Duration::from_millis(50));
    // No window to ask in.
    *f.window.answer.lock().unwrap() = Some(Confirmation::Unavailable("no window".to_owned()));
    std::thread::sleep(SEND_INTERVAL.min(Duration::from_millis(1)));
    let response = f.ask(send(&target, "x", &[]), Some(&caller), Some(me()));
    // The burst is spent by now: refused either way, and nothing typed.
    assert!(matches!(
        kind(&response),
        ErrorKind::Unavailable | ErrorKind::RateLimited
    ));
    assert!(f.window.typed().is_empty());
}

#[test]
fn a_send_never_reaches_the_session_that_asks() {
    let f = fixture();
    f.allow_sends();
    *f.window.answer.lock().unwrap() = Some(Confirmation::Allowed);
    let caller = f.running(SessionKind::Claude, 1, me());
    let other = f.running(SessionKind::Shell, 2, STRANGER);

    // Named as itself.
    let response = f.ask(send(&caller, "x", &[]), Some(&caller), Some(me()));
    assert_eq!(kind(&response), ErrorKind::Invalid);
    // Claiming to be another session, from a process that runs in the
    // target: the claim does not match.
    let response = f.ask(send(&caller, "x", &[]), Some(&other), Some(me()));
    assert_eq!(kind(&response), ErrorKind::Unauthorized);
    // Not saying, from a process that runs in the target.
    let response = f.ask(send(&f.reader, "x", &[]), None, Some(me()));
    assert_eq!(kind(&response), ErrorKind::Invalid);
    assert!(f.window.asked.lock().unwrap().is_empty());
    assert!(f.window.typed().is_empty());
}

#[test]
fn a_send_needs_a_session_that_exists_and_runs() {
    let f = fixture();
    f.allow_sends();
    *f.window.answer.lock().unwrap() = Some(Confirmation::Allowed);
    let caller = f.running(SessionKind::Claude, 1, me());

    let response = f.ask(
        Op::SessionSend {
            session: "s-nobody".to_owned(),
            text: Some("x".to_owned()),
            keys: Vec::new(),
        },
        Some(&caller),
        Some(me()),
    );
    assert_eq!(kind(&response), ErrorKind::UnknownSession);

    let ended = f.running(SessionKind::Shell, 2, STRANGER);
    f.workspace
        .terminal_exited(&ended.id, 1, &crate::pty::ExitStatus::from_code(0));
    let response = f.ask(send(&ended, "x", &[]), Some(&caller), Some(me()));
    assert_eq!(kind(&response), ErrorKind::Unavailable);

    let dormant = f
        .workspace
        .create_session(NewSession::new(SessionKind::Shell, f.dir.path()))
        .unwrap();
    let response = f.ask(send(&dormant, "x", &[]), Some(&caller), Some(me()));
    assert_eq!(kind(&response), ErrorKind::Unavailable);
    assert!(f.window.asked.lock().unwrap().is_empty());
    assert!(f.window.typed().is_empty());
}

#[test]
fn a_send_shows_exactly_what_it_types() {
    let f = fixture();
    f.allow_sends();
    *f.window.answer.lock().unwrap() = Some(Confirmation::Allowed);
    let caller = f.running(SessionKind::Claude, 1, me());
    let target = f.running(SessionKind::Shell, 2, STRANGER);

    for (text, keys) in [
        ("ls\rrm -rf ~", vec![]),
        ("a\u{1b}[2Jb", vec![]),
        ("safe\u{202E}txt.exe", vec![]),
        ("", vec![]),
        ("x", vec!["ctrl+z"]),
        (&*"x".repeat(MAX_SEND_CHARS + 1), vec![]),
    ] {
        let response = f.ask(send(&target, text, &keys), Some(&caller), Some(me()));
        assert_eq!(kind(&response), ErrorKind::Invalid, "{text:?} {keys:?}");
    }
    assert!(f.window.asked.lock().unwrap().is_empty());
}

#[test]
fn a_session_restarted_while_the_user_was_asked_is_not_typed_into() {
    struct Restarting {
        window: Window,
        workspace: std::sync::OnceLock<Arc<Workspace>>,
    }
    impl Ui for Restarting {
        fn notify(&self, _: &str, _: &str, _: Option<&SessionKey>) {}
        fn open_preview(&self, _: &SessionKey, _: &str) -> Result<OpenedPreview, UiError> {
            Err(UiError::Unavailable("no".to_owned()))
        }
        fn terminal_process(&self, terminal: u64) -> Option<u32> {
            self.window.terminal_process(terminal)
        }
        fn type_into(&self, terminal: u64, bytes: &[u8]) -> Result<(), UiError> {
            self.window.type_into(terminal, bytes)
        }
        fn confirm_send(&self, request: &SendRequest, _: Duration, _: &Hangup) -> Confirmation {
            // The session restarts on another terminal while asked.
            let workspace = self.workspace.get().unwrap();
            workspace.terminal_exited(&request.session, 1, &crate::pty::ExitStatus::from_code(0));
            let launch = workspace
                .begin_launch(&request.session, LaunchMode::Fresh)
                .unwrap();
            workspace.terminal_started(&request.session, launch.generation, 9);
            Confirmation::Allowed
        }
    }
    let f = fixture();
    f.allow_sends();
    let ui = Arc::new(Restarting {
        window: Window::default(),
        workspace: std::sync::OnceLock::new(),
    });
    let _ = ui.workspace.set(Arc::clone(&f.workspace));
    let controller = Controller::new(
        &f.workspace,
        f.controller.config().cloned(),
        Arc::clone(&ui) as Arc<dyn Ui>,
    );
    controller.mcp_approval().set(McpApproved {
        allow_send: true,
        read_all: false,
    });
    let caller = f.running(SessionKind::Claude, 5, me());
    let target = f.running(SessionKind::Shell, 2, STRANGER);
    ui.window.processes.lock().unwrap().insert(2, STRANGER);
    ui.window.processes.lock().unwrap().insert(5, me());

    let response = controller.answer_from(
        send(&target, "x", &["enter"]),
        Some(caller.id.as_str()),
        Some(me()),
    );

    assert_eq!(kind(&response), ErrorKind::Unavailable);
    assert!(ui.window.typed().is_empty());
}

// --- Review: what the user is shown, who asks, scope, cancellation ----------

#[test]
fn a_send_whose_text_could_hide_part_of_it_is_refused() {
    let f = fixture();
    f.allow_sends();
    *f.window.answer.lock().unwrap() = Some(Confirmation::Allowed);
    let target = f.running(SessionKind::Shell, 2, STRANGER);
    let padded = |blank: &str| format!("ls{}; rm -rf ~", blank.repeat(40));

    for text in [
        padded(" "),
        padded("\u{00A0}"),
        padded("\u{2003}"),
        padded("\u{2800}"),
        padded("\u{3000}"),
        "ls\u{00A0}x".to_owned(),
        format!("a{}b", " ".repeat(MAX_SEND_SPACES + 1)),
        "ls\u{E000}".to_owned(),
        "ls\u{F0000}".to_owned(),
        "ls\u{0378}".to_owned(),
        "e\u{0301}\u{0301}\u{0301}".to_owned(),
        "x".repeat(MAX_SEND_CHARS + 1),
    ] {
        let response = f.ask(
            send(&target, &text, &["enter"]),
            Some(&f.reader),
            Some(me()),
        );
        assert_eq!(kind(&response), ErrorKind::Invalid, "{text:?}");
    }
    assert!(f.window.asked.lock().unwrap().is_empty());
    // Eight spaces, accents and emoji are fine.
    let ok = format!("a{}b", " ".repeat(MAX_SEND_SPACES));
    assert!(
        f.ask(send(&target, &ok, &[]), Some(&f.reader), Some(me()))
            .ok
    );
    *f.window.answer.lock().unwrap() = Some(Confirmation::Denied);
    let accents = f.ask(
        send(&target, "café e\u{0301}\u{0302} 👍🏽", &[]),
        Some(&f.reader),
        Some(me()),
    );
    assert_eq!(kind(&accents), ErrorKind::Denied);
}

#[test]
fn the_user_is_shown_who_asks_as_termx_found_it() {
    let f = fixture();
    f.allow_sends();
    *f.window.answer.lock().unwrap() = Some(Confirmation::Denied);
    let target = f.running(SessionKind::Shell, 2, STRANGER);

    // From the session it runs in, whatever it says.
    let _ = f.ask(send(&target, "x", &[]), None, Some(me()));
    // Unverified: no process told.
    let _ = f.ask(send(&target, "y", &[]), Some(&f.reader), None);

    let asked = f.window.asked.lock().unwrap().clone();
    assert_eq!(asked[0].caller.as_ref(), Some(&f.reader.id));
    assert_eq!(asked[0].caller_title.as_deref(), Some("Claude Code"));
    assert_eq!(asked[0].session_kind, "shell");
    assert_eq!(asked[0].session_project, target.project.name);
    assert_eq!(asked[1].caller, None);
    assert_eq!(asked[1].caller_title, None);
}

#[test]
fn unverified_programs_share_one_count_whatever_session_they_name() {
    let f = fixture();
    f.allow_sends();
    *f.window.answer.lock().unwrap() = Some(Confirmation::Denied);
    let target = f.running(SessionKind::Shell, 2, STRANGER);
    let claims: Vec<Session> = (0..3)
        .map(|n| {
            f.running(
                SessionKind::Shell,
                10 + n,
                STRANGER - 1 - u32::try_from(n).unwrap(),
            )
        })
        .collect();

    let kinds: Vec<ErrorKind> = claims
        .iter()
        .map(|claim| kind(&f.ask(send(&target, "x", &[]), Some(claim), None)))
        .collect();

    // Rotating the session it names buys nothing past the burst.
    assert_eq!(
        kinds,
        [ErrorKind::Denied, ErrorKind::Denied, ErrorKind::RateLimited]
    );
    // A verified session has its own count.
    let response = f.ask(send(&target, "x", &[]), Some(&f.reader), Some(me()));
    assert_eq!(kind(&response), ErrorKind::Denied);
}

#[test]
fn a_send_turned_on_in_the_file_waits_for_the_user_to_confirm_it() {
    let f = fixture();
    f.user_config("[mcp]\nallow_send = true\n");
    *f.window.answer.lock().unwrap() = Some(Confirmation::Allowed);
    let target = f.running(SessionKind::Shell, 2, STRANGER);

    let response = f.ask(send(&target, "x", &[]), Some(&f.reader), Some(me()));
    assert_eq!(kind(&response), ErrorKind::RequiresUser);
    assert!(response.error.unwrap().message.contains("not confirmed"));

    // As the settings of the window record it.
    f.controller
        .mcp_approval()
        .user_set("mcp.allow_send", Some(&serde_json::json!(true)));
    assert!(
        f.ask(send(&target, "x", &[]), Some(&f.reader), Some(me()))
            .ok
    );
    // Turned off in the settings: off again, whatever the file says.
    f.controller.mcp_approval().user_set("mcp.allow_send", None);
    let response = f.ask(send(&target, "x", &[]), Some(&f.reader), Some(me()));
    assert_eq!(kind(&response), ErrorKind::RequiresUser);
}

#[test]
fn only_sessions_of_the_project_are_read_unless_the_user_allows_all() {
    let f = fixture();
    let elsewhere = tempfile::tempdir().unwrap();
    let mut new = NewSession::new(SessionKind::Background, elsewhere.path());
    new.command = Some("pnpm dev".to_owned());
    let other = f.workspace.create_session(new).unwrap();
    let other = {
        let launch = f.workspace.begin_launch(&other.id, LaunchMode::Fresh);
        if let Ok(launch) = launch {
            f.workspace
                .terminal_started(&other.id, launch.generation, 7);
        }
        f.window.print(7, b"secret\r\n");
        f.workspace.session(&other.id).unwrap()
    };
    // A background command of the same project.
    let mut new = NewSession::new(SessionKind::Background, f.dir.path());
    new.command = Some("cargo watch".to_owned());
    let same = f.workspace.create_session(new).unwrap();
    let launch = f
        .workspace
        .begin_launch(&same.id, LaunchMode::Fresh)
        .unwrap();
    assert!(f.workspace.terminal_started(&same.id, launch.generation, 8));
    f.window.print(8, b"watching\r\n");
    let read = |session: &Session, caller: Option<&Session>, peer: Option<u32>| {
        f.ask(
            Op::SessionRead {
                session: session.id.to_string(),
                lines: None,
            },
            caller,
            peer,
        )
    };

    assert!(read(&same, Some(&f.reader), Some(me())).ok);
    let response = read(&other, Some(&f.reader), Some(me()));
    assert_eq!(kind(&response), ErrorKind::RequiresUser);
    // Unverified: nothing.
    assert_eq!(
        kind(&read(&same, Some(&f.reader), None)),
        ErrorKind::Unauthorized
    );
    assert_eq!(
        kind(&read(&same, None, Some(STRANGER))),
        ErrorKind::Unauthorized
    );
    // A wait is held to the same.
    let response = f.ask(wait(&other, None, None, 1), Some(&f.reader), Some(me()));
    assert_eq!(kind(&response), ErrorKind::RequiresUser);

    // Reporting a folder of the other project (OSC 7, `cd`) changes
    // nothing: the project is that of the folder the session started in.
    assert!(
        f.workspace
            .report_cwd(&f.reader.id, &elsewhere.path().to_string_lossy())
            .unwrap()
    );
    assert_eq!(
        f.workspace.session(&f.reader.id).unwrap().project.key,
        f.workspace.session(&other.id).unwrap().project.key
    );
    let response = read(&other, Some(&f.reader), Some(me()));
    assert_eq!(kind(&response), ErrorKind::RequiresUser);
    assert!(read(&same, Some(&f.reader), Some(me())).ok);

    // "all" in the file, not confirmed: still the project.
    f.user_config("[mcp]\nread_scope = \"all\"\n");
    assert_eq!(
        kind(&read(&other, Some(&f.reader), Some(me()))),
        ErrorKind::RequiresUser
    );
    f.controller
        .mcp_approval()
        .user_set("mcp.read_scope", Some(&serde_json::json!("all")));
    let response = read(&other, Some(&f.reader), Some(me()));
    assert_ne!(
        response.error.map(|error| error.kind),
        Some(ErrorKind::RequiresUser)
    );
}

#[test]
fn a_wait_ends_when_its_client_goes_away_and_each_caller_has_a_few() {
    let f = Arc::new(fixture());
    let session = f.running(SessionKind::Shell, 1, STRANGER);
    let hangup = Hangup::new();
    let waiting = {
        let f = Arc::clone(&f);
        let session = session.clone();
        let hangup = hangup.clone();
        std::thread::spawn(move || {
            let mut request = crate::socket::Incoming::new(
                wait(&session, None, Some("never"), 100),
                Some(f.reader.id.as_str()),
            )
            .from_peer(Some(me()));
            request.hangup = hangup;
            f.controller.answer_request(request)
        })
    };
    std::thread::sleep(Duration::from_millis(30));
    hangup.set();
    let response = waiting.join().unwrap();
    assert!(!response.ok);

    // Four at once per session.
    let before = f.window.looked.load(std::sync::atomic::Ordering::SeqCst);
    let waiters: Vec<_> = (0..MAX_WAITS_PER_CALLER)
        .map(|_| {
            let f = Arc::clone(&f);
            let session = session.clone();
            std::thread::spawn(move || {
                f.ask(
                    wait(&session, None, Some("never"), 100),
                    Some(&f.reader),
                    Some(me()),
                )
            })
        })
        .collect();
    // All four have started.
    let deadline = Instant::now() + Duration::from_secs(30);
    while f.window.looked.load(std::sync::atomic::Ordering::SeqCst) < before + MAX_WAITS_PER_CALLER
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(2));
    }
    let fifth = f.ask(
        wait(&session, None, Some("never"), 1),
        Some(&f.reader),
        Some(me()),
    );
    assert_eq!(kind(&fifth), ErrorKind::RateLimited);
    for waiter in waiters {
        let _ = waiter.join();
    }
    // Given back once they end.
    let again: SessionWaited = f
        .ask(
            wait(&session, None, Some("never"), 1),
            Some(&f.reader),
            Some(me()),
        )
        .result_as()
        .unwrap();
    assert_eq!(again.outcome, WaitOutcome::TimedOut);
}

#[test]
fn a_send_whose_client_goes_away_is_withdrawn_and_types_nothing() {
    let f = Arc::new(fixture());
    f.allow_sends();
    let target = f.running(SessionKind::Shell, 2, STRANGER);
    let hangup = Hangup::new();
    let sending = {
        let f = Arc::clone(&f);
        let target = target.clone();
        let hangup = hangup.clone();
        std::thread::spawn(move || {
            let mut request = crate::socket::Incoming::new(
                send(&target, "x", &["enter"]),
                Some(f.reader.id.as_str()),
            )
            .from_peer(Some(me()));
            request.hangup = hangup;
            f.controller.answer_request(request)
        })
    };
    std::thread::sleep(Duration::from_millis(20));
    hangup.set();
    let response = sending.join().unwrap();
    assert_eq!(kind(&response), ErrorKind::Denied);
    assert!(f.window.typed().is_empty());
}

#[test]
fn a_send_is_not_typed_when_the_agent_changed_while_the_user_was_asked() {
    struct Changing {
        window: Window,
        workspace: std::sync::OnceLock<Arc<Workspace>>,
    }
    impl Ui for Changing {
        fn notify(&self, _: &str, _: &str, _: Option<&SessionKey>) {}
        fn open_preview(&self, _: &SessionKey, _: &str) -> Result<OpenedPreview, UiError> {
            Err(UiError::Unavailable("no".to_owned()))
        }
        fn terminal_process(&self, terminal: u64) -> Option<u32> {
            self.window.terminal_process(terminal)
        }
        fn type_into(&self, terminal: u64, bytes: &[u8]) -> Result<(), UiError> {
            self.window.type_into(terminal, bytes)
        }
        fn confirm_send(&self, request: &SendRequest, _: Duration, _: &Hangup) -> Confirmation {
            // Claude in the target starts working while the user reads.
            let event = HookEvent {
                name: "UserPromptSubmit".to_owned(),
                claude_session_id: Some("0b9d6f7e-3c1a-4f3e-9a55-2f6f1f0f8a10".to_owned()),
                notification_type: None,
                tool: None,
                source: None,
                reason: None,
                agent: None,
                pid: None,
                at: crate::workspace::now_ms() * 1000,
            };
            let workspace = self.workspace.get().unwrap();
            workspace.report_hook(&request.session, &event).unwrap();
            Confirmation::Allowed
        }
    }
    let f = fixture();
    f.allow_sends();
    let ui = Arc::new(Changing {
        window: Window::default(),
        workspace: std::sync::OnceLock::new(),
    });
    let _ = ui.workspace.set(Arc::clone(&f.workspace));
    let controller = Controller::new(
        &f.workspace,
        f.controller.config().cloned(),
        Arc::clone(&ui) as Arc<dyn Ui>,
    );
    controller.mcp_approval().set(McpApproved {
        allow_send: true,
        read_all: false,
    });
    let target = f.running(SessionKind::Claude, 2, STRANGER);
    ui.window.processes.lock().unwrap().insert(2, STRANGER);
    ui.window.processes.lock().unwrap().insert(99, me());

    let response = controller.answer_from(
        send(&target, "y", &["enter"]),
        Some(f.reader.id.as_str()),
        Some(me()),
    );

    assert_eq!(kind(&response), ErrorKind::Unavailable);
    assert!(response.error.unwrap().message.contains("changed"));
    assert!(ui.window.typed().is_empty());
}

#[test]
fn sessions_are_listed_in_the_order_of_the_sidebar() {
    let f = fixture();
    let first = f.running(SessionKind::Shell, 1, STRANGER);
    let second = f.running(SessionKind::Shell, 2, STRANGER);
    let ids = |f: &Fixture| -> Vec<String> {
        let list: termx_protocol::control::Sessions = f
            .ask(Op::SessionList, Some(&f.reader), Some(me()))
            .result_as()
            .unwrap();
        list.sessions.into_iter().map(|listed| listed.id).collect()
    };
    let manual = vec![
        f.reader.id.to_string(),
        first.id.to_string(),
        second.id.to_string(),
    ];
    assert_eq!(ids(&f), manual);

    // The user used `second`, then `first`.
    for session in [&second, &first] {
        std::thread::sleep(Duration::from_millis(5));
        let pane = f.workspace.layout().focused();
        f.workspace
            .show_session(pane, Some(session.id.clone()))
            .unwrap();
    }
    assert_eq!(ids(&f), manual, "manual unless the user says otherwise");
    f.user_config("[sidebar]\nsort = \"recent\"\n");
    assert_eq!(
        ids(&f),
        [
            first.id.to_string(),
            second.id.to_string(),
            f.reader.id.to_string()
        ]
    );
}

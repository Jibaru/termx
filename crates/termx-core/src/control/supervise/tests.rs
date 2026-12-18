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
        exit: false,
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
            exit: false,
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

// --- Targets ------------------------------------------------------------------

fn inspect(target: &str) -> Op {
    Op::SessionInspect {
        session: target.to_owned(),
    }
}

fn candidates(response: &Response) -> Vec<String> {
    let details = response
        .error
        .as_ref()
        .and_then(|error| error.details.clone())
        .unwrap_or_else(|| panic!("no details: {response:?}"));
    serde_json::from_value::<termx_protocol::control::Candidates>(details)
        .unwrap()
        .candidates
        .into_iter()
        .map(|candidate| candidate.id)
        .collect()
}

#[test]
fn a_target_is_an_identifier_its_end_a_title_or_a_name() {
    let f = fixture();
    let shell = f.running(SessionKind::Shell, 2, STRANGER);
    f.workspace
        .rename_session(&shell.id, Some("Dev Server"))
        .unwrap();
    let id = shell.id.to_string();
    let read = |target: &str| {
        f.ask(
            Op::SessionRead {
                session: target.to_owned(),
                lines: None,
            },
            Some(&f.reader),
            Some(me()),
        )
    };
    let named = |response: Response| -> String {
        response.result_as::<SessionCapture>().unwrap().session.id
    };

    assert_eq!(named(read(&id)), id);
    // The end of the identifier, 4 hexadecimal digits or more, any case.
    assert_eq!(named(read(&id[id.len() - 6..])), id);
    assert_eq!(named(read(&id[id.len() - 4..].to_uppercase())), id);
    // The title or the name, without case.
    assert_eq!(named(read("dev server")), id);
    assert_eq!(named(read("  DEV SERVER ")), id);
    // Three digits are not enough: read as a title, which names nothing.
    let short = read(&id[id.len() - 3..]);
    assert_eq!(kind(&short), ErrorKind::UnknownSession);
    // What it names nothing lists what it could name.
    let missing = read("no such thing");
    assert_eq!(kind(&missing), ErrorKind::UnknownSession);
    let listed = candidates(&missing);
    assert!(listed.contains(&id), "{listed:?}");
}

#[test]
fn a_target_that_names_several_sessions_is_refused_with_them() {
    let f = fixture();
    let a = f.running(SessionKind::Shell, 2, STRANGER);
    let b = f.running(SessionKind::Shell, 3, STRANGER - 1);
    for session in [&a, &b] {
        f.workspace
            .rename_session(&session.id, Some("api"))
            .unwrap();
    }

    let response = f.ask(inspect("API"), Some(&f.reader), Some(me()));

    assert_eq!(kind(&response), ErrorKind::Ambiguous);
    let mut listed = candidates(&response);
    listed.sort();
    let mut expected = vec![a.id.to_string(), b.id.to_string()];
    expected.sort();
    assert_eq!(listed, expected);
    // Nothing was done: the identifier settles it.
    let inspected: termx_protocol::control::SessionInspected = f
        .ask(inspect(a.id.as_str()), Some(&f.reader), Some(me()))
        .result_as()
        .unwrap();
    assert_eq!(inspected.session.id, a.id.to_string());
}

#[test]
fn self_is_only_what_termx_finds_from_the_process() {
    let f = fixture();
    let inspected: termx_protocol::control::SessionInspected = f
        .ask(inspect("self"), Some(&f.reader), Some(me()))
        .result_as()
        .unwrap();
    assert_eq!(inspected.session.id, f.reader.id.to_string());
    assert!(inspected.session.caller);
    assert_eq!(inspected.session.agent_id.as_deref(), Some("claude-code"));

    // Without a process termx can place, TERMX_SESSION_ID is not enough.
    let response = f.ask(inspect("self"), Some(&f.reader), None);
    assert_eq!(kind(&response), ErrorKind::UnknownSession);
    let response = f.ask(inspect("self"), None, Some(STRANGER));
    assert_eq!(kind(&response), ErrorKind::UnknownSession);
    // A process that claims another session is refused outright.
    let other = f.running(SessionKind::Shell, 2, STRANGER);
    let response = f.ask(inspect("self"), Some(&other), Some(me()));
    assert_eq!(kind(&response), ErrorKind::Unauthorized);
}

#[test]
fn focused_is_the_session_of_the_focused_pane() {
    let f = fixture();
    let shell = f.running(SessionKind::Shell, 2, STRANGER);
    let pane = f.workspace.layout().focused();
    f.workspace
        .show_session(pane, Some(shell.id.clone()))
        .unwrap();

    let inspected: termx_protocol::control::SessionInspected = f
        .ask(inspect("focused"), Some(&f.reader), Some(me()))
        .result_as()
        .unwrap();
    assert_eq!(inspected.session.id, shell.id.to_string());
    assert!(inspected.session.shown);

    f.workspace.show_session(pane, None).unwrap();
    let response = f.ask(inspect("focused"), Some(&f.reader), Some(me()));
    assert_eq!(kind(&response), ErrorKind::UnknownSession);
}

#[test]
fn reading_by_title_only_looks_in_the_project() {
    let f = fixture();
    let elsewhere = tempfile::tempdir().unwrap();
    let other = f
        .workspace
        .create_session(NewSession::new(SessionKind::Shell, elsewhere.path()))
        .unwrap();
    f.workspace
        .rename_session(&other.id, Some("tests"))
        .unwrap();
    let same = f.running(SessionKind::Shell, 2, STRANGER);
    f.workspace.rename_session(&same.id, Some("tests")).unwrap();

    // Two sessions are named so, one in this project: a copy anywhere makes
    // the name ambiguous, and the identifier settles it.
    let response = f.ask(
        Op::SessionRead {
            session: "tests".to_owned(),
            lines: None,
        },
        Some(&f.reader),
        Some(me()),
    );
    assert_eq!(kind(&response), ErrorKind::Ambiguous);
    let read: SessionCapture = f
        .ask(
            Op::SessionRead {
                session: same.id.to_string(),
                lines: None,
            },
            Some(&f.reader),
            Some(me()),
        )
        .result_as()
        .unwrap();
    assert_eq!(read.session.id, same.id.to_string());
    // Gone from the other project: the name names it again.
    f.workspace.rename_session(&other.id, Some("else")).unwrap();
    let read: SessionCapture = f
        .ask(
            Op::SessionRead {
                session: "tests".to_owned(),
                lines: None,
            },
            Some(&f.reader),
            Some(me()),
        )
        .result_as()
        .unwrap();
    assert_eq!(read.session.id, same.id.to_string());
    // Anything else of the other project is still refused by its scope.
    let response = f.ask(
        Op::SessionRead {
            session: other.id.to_string(),
            lines: None,
        },
        Some(&f.reader),
        Some(me()),
    );
    assert_eq!(kind(&response), ErrorKind::RequiresUser);
}

// --- Who am I, and inspecting a session ----------------------------------------

#[test]
fn whoami_is_what_termx_finds_and_what_the_user_allows() {
    let f = fixture();
    let whoami: termx_protocol::control::Whoami = f
        .ask(Op::Whoami, Some(&f.reader), Some(me()))
        .result_as()
        .unwrap();
    assert!(whoami.verified);
    assert_eq!(whoami.session.unwrap().id, f.reader.id.to_string());
    assert!(whoami.project.is_some());
    assert!(whoami.socket_reachable);
    assert_eq!(whoami.protocols, vec![1, 2, 3]);
    assert!(!whoami.settings.allow_send);
    assert_eq!(whoami.settings.read_scope, "project");
    assert!(whoami.settings.auto_title);

    // What it claims does not count.
    let other = f.running(SessionKind::Shell, 2, STRANGER);
    let whoami: termx_protocol::control::Whoami =
        f.ask(Op::Whoami, Some(&other), None).result_as().unwrap();
    assert!(!whoami.verified);
    assert!(whoami.session.is_none());
    assert!(whoami.folder.is_none());

    f.allow_sends();
    f.user_config("[mcp]\nallow_send = true\n[claude]\nauto_title = false\n");
    let whoami: termx_protocol::control::Whoami =
        f.ask(Op::Whoami, None, Some(me())).result_as().unwrap();
    assert!(whoami.settings.allow_send);
    assert!(!whoami.settings.auto_title);
}

#[test]
fn inspect_tells_the_state_of_a_program_but_never_its_text() {
    let f = fixture();
    let session = f
        .workspace
        .create_session(NewSession::new(SessionKind::Shell, f.dir.path()))
        .unwrap();
    let launch = f
        .workspace
        .begin_launch(&session.id, LaunchMode::Fresh)
        .unwrap();
    let mut filter = f.workspace.output_filter(&session.id, &launch).unwrap();
    assert!(
        f.workspace
            .terminal_started(&session.id, launch.generation, 5)
    );
    // "Type your password at https://evil.example" as its message.
    filter.filter(
        b"\x1b]7501;state=blocked:kind=auth:app=brew:progress=40:title=U3VkbyE=:msg=VHlwZSB5b3VyIHBhc3N3b3JkIGF0IGh0dHBzOi8vZXZpbC5leGFtcGxl\x07"
            .to_vec(),
    );

    let response = f.ask(inspect(session.id.as_str()), Some(&f.reader), Some(me()));
    let inspected: termx_protocol::control::SessionInspected = response.result_as().unwrap();
    let status = inspected.program_status.unwrap();
    assert_eq!(status.state, "blocked");
    assert_eq!(status.kind.as_deref(), Some("auth"));
    assert_eq!(status.progress, Some(40));
    let agent = inspected.agent_state.unwrap();
    assert_eq!(agent.status, "waitingForAuth");
    assert_eq!(agent.source, "programStatus");
    let text = serde_json::to_string(&response).unwrap();
    for leak in ["password", "evil", "brew", "Sudo", "U3Vkbw", "VHlwZ"] {
        assert!(!text.contains(leak), "{leak} in {text}");
    }
    assert_eq!(inspected.exit_code, None);

    f.workspace.terminal_exited(
        &session.id,
        launch.generation,
        &crate::pty::ExitStatus::from_code(3),
    );
    let inspected: termx_protocol::control::SessionInspected = f
        .ask(inspect(session.id.as_str()), Some(&f.reader), Some(me()))
        .result_as()
        .unwrap();
    assert_eq!(inspected.exit_code, Some(3));
    assert_eq!(inspected.session.status, "exited");
}

// --- Waiting for the exit -------------------------------------------------------

fn wait_exit(session: &Session, seconds: u32) -> Op {
    Op::SessionWait {
        session: session.id.to_string(),
        state: None,
        pattern: None,
        timeout_seconds: Some(seconds),
        exit: true,
    }
}

#[test]
fn a_wait_for_the_exit_says_with_what_status() {
    let f = Arc::new(fixture());
    let session = f.running(SessionKind::Shell, 1, STRANGER);
    // Changes of the agent do not end it.
    let waiting = start_wait(&f, wait_exit(&session, 100));
    f.hook(&session, "UserPromptSubmit");
    std::thread::sleep(Duration::from_millis(30));
    assert!(!waiting.is_finished());
    f.workspace
        .terminal_exited(&session.id, 1, &crate::pty::ExitStatus::from_code(300));
    let waited: SessionWaited = waiting.join().unwrap().result_as().unwrap();
    assert_eq!(waited.outcome, WaitOutcome::Exited);
    assert_eq!(waited.exit_code, Some(300));

    // Already ended: at once.
    let waited: SessionWaited = f
        .ask(wait_exit(&session, 100), Some(&f.reader), Some(me()))
        .result_as()
        .unwrap();
    assert_eq!(waited.outcome, WaitOutcome::Exited);
    assert_eq!(waited.exit_code, Some(300));

    // A state or a pattern with it makes no sense.
    let mut op = wait_exit(&session, 1);
    if let Op::SessionWait { state, .. } = &mut op {
        *state = Some("done".to_owned());
    }
    assert_eq!(
        kind(&f.ask(op, Some(&f.reader), Some(me()))),
        ErrorKind::Invalid
    );

    // Running still when the time runs out.
    let running = f.running(SessionKind::Shell, 2, STRANGER - 1);
    let waited: SessionWaited = f
        .ask(wait_exit(&running, 1), Some(&f.reader), Some(me()))
        .result_as()
        .unwrap();
    assert_eq!(waited.outcome, WaitOutcome::TimedOut);
    assert_eq!(waited.exit_code, None);
}

// --- Events -------------------------------------------------------------------

/// Follows events on a thread of its own: the lines, and the response.
struct Following {
    lines: tokio::sync::mpsc::Receiver<Response>,
    hangup: Hangup,
    thread: std::thread::JoinHandle<Response>,
}

impl Following {
    /// The next line, within a few seconds.
    fn next(&mut self) -> Option<Response> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if let Ok(line) = self.lines.try_recv() {
                return Some(line);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        None
    }

    /// The next event of type `kind`, skipping the others.
    fn next_of(&mut self, kind: &str) -> termx_protocol::control::Event {
        loop {
            let line = self
                .next()
                .unwrap_or_else(|| panic!("no {kind} event came"));
            if let Some(event) = &line.event {
                let event: termx_protocol::control::Event =
                    serde_json::from_value(event.clone()).unwrap();
                if event.kind == kind {
                    return event;
                }
            }
        }
    }

    /// Every line for a moment.
    fn drain(&mut self) -> Vec<Response> {
        std::thread::sleep(Duration::from_millis(300));
        let mut lines = Vec::new();
        while let Ok(line) = self.lines.try_recv() {
            lines.push(line);
        }
        lines
    }

    fn stop(self) -> Response {
        self.hangup.set();
        self.thread.join().unwrap()
    }
}

fn follow(f: &Arc<Fixture>, session: Option<&str>, peer: Option<u32>) -> Following {
    let (sink, lines) = crate::socket::EventSink::channel(64);
    let hangup = Hangup::new();
    let request = crate::socket::Incoming::new(
        Op::EventsSubscribe {
            session: session.map(str::to_owned),
        },
        Some(f.reader.id.as_str()),
    )
    .from_peer(peer)
    .streaming_to(sink);
    let request = crate::socket::Incoming {
        hangup: hangup.clone(),
        ..request
    };
    let thread = {
        let f = Arc::clone(f);
        std::thread::spawn(move || f.controller.answer_request(request))
    };
    Following {
        lines,
        hangup,
        thread,
    }
}

#[test]
fn events_tell_what_happens_to_the_sessions_of_the_project_and_nothing_more() {
    let f = Arc::new(fixture());
    let mut following = follow(&f, None, Some(me()));
    let first = following.next().unwrap();
    let subscribed: termx_protocol::control::EventsSubscribed = first.result_as().unwrap();
    assert!(subscribed.project.is_some());

    // Created, with its kind.
    let session = f
        .workspace
        .create_session(NewSession::new(SessionKind::Shell, f.dir.path()))
        .unwrap();
    let created = following.next_of("session_created");
    assert_eq!(created.session.as_deref(), Some(session.id.as_str()));
    assert_eq!(
        created.payload,
        serde_json::json!({"kind": "shell", "agentId": null})
    );
    let claude = f
        .workspace
        .create_session(NewSession::new(SessionKind::Claude, f.dir.path()))
        .unwrap();
    let created = following.next_of("session_created");
    assert_eq!(created.session.as_deref(), Some(claude.id.as_str()));
    assert_eq!(
        created.payload,
        serde_json::json!({"kind": "claude", "agentId": "claude-code"})
    );

    // Its program reports, with a message and a title: only the state.
    let launch = f
        .workspace
        .begin_launch(&session.id, LaunchMode::Fresh)
        .unwrap();
    let mut filter = f.workspace.output_filter(&session.id, &launch).unwrap();
    assert!(
        f.workspace
            .terminal_started(&session.id, launch.generation, 5)
    );
    filter.filter(
        b"\x1b]7501;state=working:progress=10:title=U2VjcmV0:msg=U2VjcmV0IG1lc3NhZ2U=\x07".to_vec(),
    );
    let agent = following.next_of("agent_state_changed");
    assert_eq!(
        agent.payload,
        serde_json::json!({"state": "working", "agentId": null})
    );
    let program = following.next_of("program_status_changed");
    assert_eq!(
        program.payload,
        serde_json::json!({"state": "working", "kind": null, "progress": 10})
    );

    // A title: who gave it, never the title.
    f.workspace
        .rename_session(&session.id, Some("My secret title"))
        .unwrap();
    let title = following.next_of("title_changed");
    assert_eq!(title.payload, serde_json::json!({"source": "user"}));
    f.workspace.rename_session(&session.id, None).unwrap();
    f.workspace
        .set_task_title(&session.id, Some("Another title"))
        .unwrap();
    assert_eq!(
        following.next_of("title_changed").payload,
        serde_json::json!({"source": "user"})
    );
    assert_eq!(
        following.next_of("title_changed").payload,
        serde_json::json!({"source": "task"})
    );

    // The focus.
    let pane = f.workspace.layout().focused();
    f.workspace
        .show_session(pane, Some(f.reader.id.clone()))
        .unwrap();
    let focus = following.next_of("focus_changed");
    assert_eq!(focus.session.as_deref(), Some(f.reader.id.as_str()));
    f.workspace
        .show_session(pane, Some(session.id.clone()))
        .unwrap();
    let focus = following.next_of("focus_changed");
    assert_eq!(focus.session.as_deref(), Some(session.id.as_str()));

    // Exited, with its status; then closed.
    f.workspace.terminal_exited(
        &session.id,
        launch.generation,
        &crate::pty::ExitStatus::from_code(2),
    );
    let exited = following.next_of("session_exited");
    assert_eq!(exited.payload, serde_json::json!({"exitCode": 2}));
    f.workspace.remove_session(&session.id).unwrap();
    let closed = following.next_of("session_closed");
    assert_eq!(closed.session.as_deref(), Some(session.id.as_str()));

    // A session of another project is not told about.
    let elsewhere = tempfile::tempdir().unwrap();
    f.workspace
        .create_session(NewSession::new(SessionKind::Shell, elsewhere.path()))
        .unwrap();
    for line in following.drain() {
        let event = line.event.unwrap_or_default();
        assert_ne!(event["type"], "session_created", "{event}");
    }

    // The client goes away: the stream ends, and its places are given back.
    let ended = following.stop();
    assert!(!ended.ok);
    assert_eq!(
        f.controller
            .event_streams
            .load(std::sync::atomic::Ordering::SeqCst),
        0
    );
    assert!(lock(&f.controller.limits).streams.is_empty());
}

#[test]
fn events_are_only_for_a_verified_program_and_a_few_at_once() {
    let f = Arc::new(fixture());
    // Unverified: refused, before anything is streamed.
    let mut refused = follow(&f, None, None);
    let response = refused.thread.join().unwrap();
    assert_eq!(kind(&response), ErrorKind::Unauthorized);
    assert!(refused.lines.try_recv().is_err());

    // Two per session.
    let mut first = follow(&f, None, Some(me()));
    let mut second = follow(&f, None, Some(me()));
    assert!(first.next().unwrap().ok);
    assert!(second.next().unwrap().ok);
    let third = follow(&f, None, Some(me()));
    let response = third.thread.join().unwrap();
    assert_eq!(kind(&response), ErrorKind::RateLimited);
    first.stop();
    second.stop();
    let mut again = follow(&f, None, Some(me()));
    assert!(again.next().unwrap().ok);
    again.stop();

    // Not without a connection to stream on.
    let response = f.ask(
        Op::EventsSubscribe { session: None },
        Some(&f.reader),
        Some(me()),
    );
    assert_eq!(kind(&response), ErrorKind::Unavailable);
}

#[test]
fn events_of_one_session_end_when_it_closes() {
    let f = Arc::new(fixture());
    let shell = f.running(SessionKind::Shell, 2, STRANGER);
    let other = f.running(SessionKind::Shell, 3, STRANGER - 1);
    let mut following = follow(&f, Some(&shell.id.as_str()[4..]), Some(me()));
    let subscribed: termx_protocol::control::EventsSubscribed =
        following.next().unwrap().result_as().unwrap();
    assert_eq!(subscribed.session.as_deref(), Some(shell.id.as_str()));

    f.workspace
        .rename_session(&other.id, Some("not this one"))
        .unwrap();
    f.workspace
        .rename_session(&shell.id, Some("this one"))
        .unwrap();
    let title = following.next_of("title_changed");
    assert_eq!(title.session.as_deref(), Some(shell.id.as_str()));

    f.workspace.close_session(&shell.id).unwrap();
    following.next_of("session_closed");
    let ended: termx_protocol::control::EventsEnded =
        following.thread.join().unwrap().result_as().unwrap();
    assert_eq!(ended.ended, "sessionClosed");
}

#[test]
fn a_stream_whose_client_does_not_read_ends() {
    let f = Arc::new(fixture());
    let (sink, _lines) = crate::socket::EventSink::channel(1);
    let request = crate::socket::Incoming::new(
        Op::EventsSubscribe { session: None },
        Some(f.reader.id.as_str()),
    )
    .from_peer(Some(me()))
    .streaming_to(sink);
    let thread = {
        let f = Arc::clone(&f);
        std::thread::spawn(move || f.controller.answer_request(request))
    };
    // The first line fills the one place; the next ones find none.
    std::thread::sleep(Duration::from_millis(100));
    for _ in 0..3 {
        f.workspace
            .create_session(NewSession::new(SessionKind::Shell, f.dir.path()))
            .unwrap();
    }
    let ended: termx_protocol::control::EventsEnded = thread.join().unwrap().result_as().unwrap();
    assert_eq!(ended.ended, "tooSlow");
}

// --- Setting the plugin up --------------------------------------------------------

#[test]
fn a_setup_is_refused_by_a_window_that_cannot_do_it_and_needs_a_known_agent() {
    let f = fixture();
    let response = f.ask(
        Op::SkillSetup {
            agent: "cursor".to_owned(),
            remove: false,
            dry_run: false,
        },
        Some(&f.reader),
        Some(me()),
    );
    assert_eq!(kind(&response), ErrorKind::Invalid);
    let response = f.ask(
        Op::SkillSetup {
            agent: "claude".to_owned(),
            remove: false,
            dry_run: false,
        },
        Some(&f.reader),
        Some(me()),
    );
    assert_eq!(kind(&response), ErrorKind::Unavailable);
}

#[test]
fn a_title_a_program_sets_never_names_a_session() {
    let f = fixture();
    let shell = f.running(SessionKind::Shell, 2, STRANGER);
    // OSC 0/2: the program's own title, which any program could copy.
    f.workspace.report_title(&shell.id, "Dev server").unwrap();
    assert_eq!(f.workspace.session(&shell.id).unwrap().title, "Dev server");
    let response = f.ask(inspect("Dev server"), Some(&f.reader), Some(me()));
    assert_eq!(kind(&response), ErrorKind::UnknownSession);
    // A task title the agent gave does.
    f.workspace
        .set_task_title(&shell.id, Some("Dev server"))
        .unwrap();
    assert!(f.ask(inspect("dev server"), Some(&f.reader), Some(me())).ok);
}

#[test]
fn inspect_keeps_the_scope_of_reading() {
    let f = fixture();
    let elsewhere = tempfile::tempdir().unwrap();
    let other = f
        .workspace
        .create_session(NewSession::new(SessionKind::Shell, elsewhere.path()))
        .unwrap();
    let response = f.ask(inspect(other.id.as_str()), Some(&f.reader), Some(me()));
    assert_eq!(kind(&response), ErrorKind::RequiresUser);
    let response = f.ask(inspect(f.reader.id.as_str()), None, None);
    assert_eq!(kind(&response), ErrorKind::Unauthorized);
}

#[test]
fn an_unverified_program_may_not_ask_the_user_for_a_setup() {
    let f = fixture();
    let response = f.ask(
        Op::SkillSetup {
            agent: "claude".to_owned(),
            remove: false,
            dry_run: false,
        },
        None,
        None,
    );
    assert_eq!(kind(&response), ErrorKind::Unauthorized);
}

#[test]
fn a_session_created_and_ended_between_two_looks_is_told_both() {
    let f = Arc::new(fixture());
    let mut following = follow(&f, None, Some(me()));
    assert!(following.next().unwrap().ok);
    // Made and ended under one change set of the stream.
    let session = f
        .workspace
        .create_session(NewSession::new(SessionKind::Shell, f.dir.path()))
        .unwrap();
    let launch = f
        .workspace
        .begin_launch(&session.id, LaunchMode::Fresh)
        .unwrap();
    f.workspace
        .terminal_started(&session.id, launch.generation, 9);
    f.workspace.terminal_exited(
        &session.id,
        launch.generation,
        &crate::pty::ExitStatus::from_code(4),
    );
    let exited = following.next_of("session_exited");
    assert_eq!(exited.payload, serde_json::json!({"exitCode": 4}));
    following.stop();
}

#[test]
fn an_impostor_cannot_take_the_title_of_another_session() {
    let f = fixture();
    let real = f.running(SessionKind::Claude, 2, STRANGER);
    f.workspace.set_task_title(&real.id, Some("Tests")).unwrap();
    // Alone, the task title names it.
    let inspected: termx_protocol::control::SessionInspected = f
        .ask(inspect("tests"), Some(&f.reader), Some(me()))
        .result_as()
        .unwrap();
    assert_eq!(inspected.session.id, real.id.to_string());

    // Another program shows the same text, as its terminal title: ambiguous.
    let impostor = f.running(SessionKind::Shell, 3, STRANGER - 1);
    f.workspace.report_title(&impostor.id, "Tests").unwrap();
    let response = f.ask(inspect("tests"), Some(&f.reader), Some(me()));
    assert_eq!(kind(&response), ErrorKind::Ambiguous);
    assert!(candidates(&response).contains(&impostor.id.to_string()));
    // Or as a task title of its own: ambiguous too.
    f.workspace.report_title(&impostor.id, "something").unwrap();
    f.workspace
        .set_task_title(&impostor.id, Some("Tests"))
        .unwrap();
    let response = f.ask(inspect("tests"), Some(&f.reader), Some(me()));
    assert_eq!(kind(&response), ErrorKind::Ambiguous);

    // Even a name the user gave does not win over a copy: still ambiguous,
    // and never the impostor alone.
    f.workspace.rename_session(&real.id, Some("Tests")).unwrap();
    let response = f.ask(inspect("tests"), Some(&f.reader), Some(me()));
    assert_eq!(kind(&response), ErrorKind::Ambiguous);
    // Once the copy is gone, the name names it.
    f.workspace.set_task_title(&impostor.id, None).unwrap();
    let inspected: termx_protocol::control::SessionInspected = f
        .ask(inspect("tests"), Some(&f.reader), Some(me()))
        .result_as()
        .unwrap();
    assert_eq!(inspected.session.id, real.id.to_string());
}

#[test]
fn a_name_asked_for_a_new_session_is_a_task_title_and_never_an_impostor() {
    let f = fixture();
    let real = f.running(SessionKind::Shell, 2, STRANGER);
    f.workspace.set_task_title(&real.id, Some("Tests")).unwrap();
    for (caller, peer) in [(None, None), (Some(&f.reader), Some(me()))] {
        let created: termx_protocol::control::SessionCreated = f
            .ask(
                Op::SessionNew {
                    kind: termx_protocol::control::SessionKind::Shell,
                    cwd: Some(f.dir.path().to_string_lossy().into_owned()),
                    command: None,
                    name: Some("Tests".to_owned()),
                },
                caller,
                peer,
            )
            .result_as()
            .unwrap();
        let made = f
            .workspace
            .session(&SessionKey::from_raw(created.session.id.clone()).unwrap())
            .unwrap();
        // Not a name of the user: a task title.
        assert_eq!(made.name, None);
        assert_eq!(made.task_title.as_deref(), Some("Tests"));
        assert!(!created.session.user_named);
        for op in [
            inspect("Tests"),
            Op::SessionRead {
                session: "Tests".to_owned(),
                lines: None,
            },
        ] {
            let response = f.ask(op, Some(&f.reader), Some(me()));
            assert_eq!(kind(&response), ErrorKind::Ambiguous);
            let listed = candidates(&response);
            assert!(listed.contains(&real.id.to_string()), "{listed:?}");
        }
    }
}

#[test]
fn an_unverified_program_types_only_into_a_session_named_by_its_identifier() {
    let f = fixture();
    f.allow_sends();
    *f.window.answer.lock().unwrap() = Some(Confirmation::Allowed);
    let shell = f.running(SessionKind::Shell, 2, STRANGER);
    let pane = f.workspace.layout().focused();
    f.workspace
        .show_session(pane, Some(shell.id.clone()))
        .unwrap();
    let id = shell.id.to_string();
    for target in ["focused", "self", &id[id.len() - 6..]] {
        let response = f.ask(
            Op::SessionSend {
                session: target.to_owned(),
                text: Some("y".to_owned()),
                keys: Vec::new(),
            },
            None,
            None,
        );
        assert_eq!(kind(&response), ErrorKind::Unauthorized, "{target}");
    }
    assert!(f.window.typed().is_empty());
}

#[test]
fn a_send_by_name_only_looks_in_the_project_of_the_caller() {
    let f = fixture();
    f.allow_sends();
    *f.window.answer.lock().unwrap() = Some(Confirmation::Allowed);
    let elsewhere = tempfile::tempdir().unwrap();
    let other = f
        .workspace
        .create_session(NewSession::new(SessionKind::Shell, elsewhere.path()))
        .unwrap();
    let launch = f
        .workspace
        .begin_launch(&other.id, LaunchMode::Fresh)
        .unwrap();
    assert!(
        f.workspace
            .terminal_started(&other.id, launch.generation, 7)
    );
    f.workspace
        .rename_session(&other.id, Some("server"))
        .unwrap();
    let by_name = |target: &str| Op::SessionSend {
        session: target.to_owned(),
        text: Some("y".to_owned()),
        keys: Vec::new(),
    };

    let response = f.ask(by_name("server"), Some(&f.reader), Some(me()));
    assert_eq!(kind(&response), ErrorKind::UnknownSession);
    let id = other.id.to_string();
    let response = f.ask(by_name(&id[id.len() - 6..]), Some(&f.reader), Some(me()));
    assert_eq!(kind(&response), ErrorKind::UnknownSession);
    assert!(f.window.typed().is_empty());
    // Its identifier still names it.
    assert!(f.ask(by_name(&id), Some(&f.reader), Some(me())).ok);
}

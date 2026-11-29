//! Quitting without freezing.
//!
//! Tauri reports the end of the event loop (`RunEvent::Exit`) on the main
//! thread, with the window still on screen, and ends the process as soon as
//! the handler returns. Ending the sessions there (up to the grace period
//! of a program that ignores `SIGHUP`, then the jobs they left), closing the
//! socket, saving the workspace and writing the log out froze the window
//! for as long as all of that took, and some of it had no limit.
//!
//! So quitting goes like this instead:
//!
//! 1. When the application is about to exit (`RunEvent::ExitRequested`,
//!    once the question about running sessions is answered, or when
//!    nothing runs), the windows are hidden at once, the exit is held back,
//!    and the work of quitting starts on a thread of its own. The event
//!    loop goes on, so the windows really go away.
//! 2. That thread runs the [steps](Host::steps) side by side, each chain
//!    on a thread, for at most [`QUIT_DEADLINE`] in total, the log
//!    included. The processes of the terminals get at most
//!    [`QUIT_KILL_GRACE`] after `SIGHUP` before `SIGKILL`, whatever grace
//!    period the configuration gives them, so they are gone well within the
//!    deadline. A step still running at the deadline is abandoned, and
//!    named in a warning.
//! 3. It then asks the event loop to exit for good. If the loop has not
//!    ended the process [`EXIT_FALLBACK`] later, the process is ended.
//!
//! An exit that does not ask first (macOS ends an application this way on
//! logout, restart or shutdown) only reaches `RunEvent::Exit`: there the
//! windows are hidden and the same work is waited for, at most
//! [`QUIT_DEADLINE`], since the process ends when the handler returns.
//!
//! A second request to quit while this runs (Cmd+Q again) is held back as
//! well: the work in progress ends the application.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, Runtime};
use termx_core::diagnostics::tracing::{info, warn};

/// The longest quitting takes, from the moment it starts to the log being
/// written out.
pub const QUIT_DEADLINE: Duration = Duration::from_secs(5);

/// The longest grace period the processes of the terminals get when the
/// application quits: the default one.
pub const QUIT_KILL_GRACE: Duration = termx_core::pty::DEFAULT_KILL_GRACE;

/// The part of [`QUIT_DEADLINE`] kept for writing the log out.
const LOG_TIME: Duration = Duration::from_millis(500);

/// How long the event loop has to exit once asked, before the process is
/// ended without it.
pub const EXIT_FALLBACK: Duration = Duration::from_secs(2);

/// One thing to do when quitting.
pub struct Step {
    name: &'static str,
    run: Box<dyn FnOnce() + Send>,
}

impl Step {
    /// A step named `name`, for the warning if it does not finish in time.
    pub fn new(name: &'static str, run: impl FnOnce() + Send + 'static) -> Self {
        Self {
            name,
            run: Box::new(run),
        }
    }
}

/// Steps that run one after the other. Chains run side by side.
pub type Chain = Vec<Step>;

/// What quitting acts on: the application, or a stand-in in the tests.
pub trait Host: Send + Sync + 'static {
    /// Hides every window. Called on the thread of the event loop.
    fn hide_windows(&self);
    /// The work of quitting. Called on the thread that quits.
    fn steps(&self) -> Vec<Chain>;
    /// Writes the log out. The last step.
    fn close_log(&self);
    /// Asks the event loop to exit.
    fn exit(&self);
    /// Ends the process, when the event loop did not.
    fn end_process(&self);
}

/// Where quitting stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Phase {
    #[default]
    Idle,
    /// Started at that moment.
    Running(Instant),
    /// Done: the exit may go ahead.
    Done,
}

/// What [`Shutdown::begin`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Begin {
    /// Quitting starts now, at that moment.
    Started(Instant),
    /// It is running already, since that moment.
    Running(Instant),
    Done,
}

/// The state of quitting, shared by the event loop and the thread that
/// quits. Managed by Tauri.
#[derive(Debug, Default)]
pub struct Shutdown {
    phase: Mutex<Phase>,
    changed: Condvar,
}

impl Shutdown {
    fn phase(&self) -> MutexGuard<'_, Phase> {
        self.phase.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn begin(&self, now: Instant) -> Begin {
        let mut phase = self.phase();
        match *phase {
            Phase::Idle => {
                *phase = Phase::Running(now);
                Begin::Started(now)
            }
            Phase::Running(at) => Begin::Running(at),
            Phase::Done => Begin::Done,
        }
    }

    fn set(&self, next: Phase) {
        *self.phase() = next;
        self.changed.notify_all();
    }

    /// Waits until quitting is done, or until `until`.
    fn wait_done(&self, until: Instant) {
        let mut phase = self.phase();
        while *phase != Phase::Done {
            let remaining = until.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return;
            }
            phase = self
                .changed
                .wait_timeout(phase, remaining)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Whether quitting has started (or is done).
    #[must_use]
    pub fn has_begun(&self) -> bool {
        *self.phase() != Phase::Idle
    }
}

/// Handles an exit that is going ahead (`RunEvent::ExitRequested`, once
/// nothing is to be asked). Returns whether the exit must be held back:
/// until the work of quitting is done, which then asks for the exit again.
///
/// Never blocks: the windows are hidden, and the work runs on another
/// thread.
pub fn on_exit_requested<H: Host>(shutdown: &Arc<Shutdown>, host: &Arc<H>) -> bool {
    match shutdown.begin(Instant::now()) {
        Begin::Done => false,
        Begin::Running(_) => true,
        Begin::Started(started) => {
            host.hide_windows();
            let (shutdown_for_thread, host_for_thread) = (Arc::clone(shutdown), Arc::clone(host));
            let spawned = thread::Builder::new()
                .name("termx-quit".to_owned())
                .spawn(move || {
                    run(&host_for_thread, started);
                    shutdown_for_thread.set(Phase::Done);
                    host_for_thread.exit();
                    // The event loop ends the process; this only runs if it
                    // does not.
                    thread::sleep(EXIT_FALLBACK);
                    host_for_thread.end_process();
                });
            match spawned {
                Ok(_) => true,
                Err(error) => {
                    // The exit goes ahead, and `on_exit` does the work.
                    warn!(error = %error, "could not start the thread that quits");
                    shutdown.set(Phase::Idle);
                    false
                }
            }
        }
    }
}

/// Handles the end of the event loop (`RunEvent::Exit`), after which the
/// process ends: does the work of quitting if nothing started it, or waits
/// for the work in progress, for at most [`QUIT_DEADLINE`] either way.
pub fn on_exit<H: Host>(shutdown: &Arc<Shutdown>, host: &Arc<H>) {
    match shutdown.begin(Instant::now()) {
        Begin::Done => {}
        Begin::Running(started) => {
            shutdown.wait_done(started.checked_add(QUIT_DEADLINE).unwrap_or(started));
        }
        Begin::Started(started) => {
            host.hide_windows();
            run(host, started);
            shutdown.set(Phase::Done);
        }
    }
}

/// Runs the work of quitting, started at `started`, for at most
/// [`QUIT_DEADLINE`] from then.
fn run<H: Host>(host: &Arc<H>, started: Instant) {
    let deadline = started.checked_add(QUIT_DEADLINE).unwrap_or(started);
    let steps_deadline = deadline.checked_sub(LOG_TIME).unwrap_or(deadline);
    let unfinished = run_chains(host.steps(), steps_deadline);
    let elapsed_ms = millis(started.elapsed());
    if !unfinished.is_empty() {
        warn!(
            steps = %unfinished.join(", "),
            deadline_ms = millis(QUIT_DEADLINE),
            "quitting ran out of time; what was left is abandoned"
        );
    }
    info!(elapsed_ms, "termx exited after {elapsed_ms} ms");
    let log_host = Arc::clone(host);
    let log = run_chains(
        vec![vec![Step::new("log", move || log_host.close_log())]],
        deadline.max(Instant::now()),
    );
    if !log.is_empty() {
        // The log is what did not finish: nowhere else to say it.
        eprintln!("termx: the log could not be written out before exiting");
    }
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// Runs `chains` side by side, each on a thread of its own, until they are
/// all done or `deadline` has come. Returns the names of the steps that
/// were still running then, which are left to finish on their own.
pub fn run_chains(chains: Vec<Chain>, deadline: Instant) -> Vec<&'static str> {
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let mut running: Vec<Arc<Mutex<Option<&'static str>>>> = Vec::new();
    for chain in chains {
        let Some(first) = chain.first().map(|step| step.name) else {
            continue;
        };
        let current = Arc::new(Mutex::new(Some(first)));
        running.push(Arc::clone(&current));
        // Kept here as well, to be run on this thread if no thread starts.
        let work = Arc::new(Mutex::new(Some(chain)));
        let (thread_work, done) = (Arc::clone(&work), done_tx.clone());
        let spawned = thread::Builder::new()
            .name("termx-quit-step".to_owned())
            .spawn(move || {
                run_chain(&thread_work, &current);
                let _ = done.send(());
            });
        if let Err(error) = spawned {
            warn!(error = %error, "could not start a thread to quit; running the step here");
            let current = running.last().map(Arc::clone);
            if let Some(current) = current {
                run_chain(&work, &current);
            }
        }
    }
    drop(done_tx);
    loop {
        if running.iter().all(|current| take(current).is_none()) {
            break;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        match done_rx.recv_timeout(remaining) {
            Ok(()) => {}
            // Every thread is done, or one panicked: the names say which.
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
        }
    }
    running.iter().filter_map(|current| take(current)).collect()
}

fn take(current: &Mutex<Option<&'static str>>) -> Option<&'static str> {
    *current.lock().unwrap_or_else(PoisonError::into_inner)
}

fn run_chain(work: &Mutex<Option<Chain>>, current: &Mutex<Option<&'static str>>) {
    let chain = work.lock().unwrap_or_else(PoisonError::into_inner).take();
    for step in chain.into_iter().flatten() {
        *current.lock().unwrap_or_else(PoisonError::into_inner) = Some(step.name);
        (step.run)();
    }
    *current.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

/// The application, as quitting acts on it.
pub struct App<R: Runtime>(pub AppHandle<R>);

impl<R: Runtime> Host for App<R> {
    fn hide_windows(&self) {
        for window in self.0.webview_windows().values() {
            if let Err(error) = window.hide() {
                warn!(error = %error, "could not hide a window while quitting");
            }
        }
    }

    fn steps(&self) -> Vec<Chain> {
        let sessions = self.0.clone();
        let config = self.0.clone();
        let claude = self.0.clone();
        let workspace = self.0.clone();
        vec![
            // No shell may outlive the application.
            vec![Step::new("sessions", move || {
                if let Some(terminal) = sessions.try_state::<crate::terminal::TerminalState>() {
                    terminal.end_sessions(QUIT_KILL_GRACE);
                }
            })],
            // What terminals that ended on their own left running.
            vec![Step::new("leftover processes", || {
                crate::terminal::end_leftover_processes(QUIT_DEADLINE);
            })],
            vec![
                Step::new("configuration", move || {
                    if let Some(config) = config.try_state::<crate::config::ConfigState>() {
                        config.shutdown();
                    }
                }),
                // No more reports from the hooks, then the workspace saves
                // what is to be restored.
                Step::new("socket", move || {
                    if let Some(claude) = claude.try_state::<crate::claude::ClaudeState>() {
                        claude.shutdown();
                    }
                }),
                Step::new("workspace", move || {
                    if let Some(workspace) =
                        workspace.try_state::<crate::workspace::WorkspaceState>()
                    {
                        workspace.shutdown();
                    }
                }),
            ],
        ]
    }

    fn close_log(&self) {
        if let Some(state) = self.0.try_state::<crate::logging::DiagnosticsState>() {
            crate::logging::stop(&state);
        }
    }

    fn exit(&self) {
        self.0.exit(0);
    }

    fn end_process(&self) {
        warn!("the event loop did not exit after quitting; ending the process");
        if let Some(state) = self.0.try_state::<crate::logging::DiagnosticsState>()
            && let Some(diagnostics) = state.diagnostics()
        {
            diagnostics.flush();
        }
        std::process::exit(0);
    }
}

/// [`on_exit_requested`] for the application.
pub fn exit_requested<R: Runtime>(app: &AppHandle<R>) -> bool {
    let Some(shutdown) = app.try_state::<Arc<Shutdown>>() else {
        return false;
    };
    on_exit_requested(&shutdown, &Arc::new(App(app.clone())))
}

/// [`on_exit`] for the application.
pub fn exited<R: Runtime>(app: &AppHandle<R>) {
    if let Some(shutdown) = app.try_state::<Arc<Shutdown>>() {
        on_exit(&shutdown, &Arc::new(App(app.clone())));
    }
}

/// Whether quitting has started: nothing is to be asked any more.
pub fn has_begun<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.try_state::<Arc<Shutdown>>()
        .is_some_and(|shutdown| shutdown.has_begun())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// What a fake event loop saw, in order.
    #[derive(Default)]
    struct Fake {
        events: Mutex<Vec<(String, thread::ThreadId, Instant)>>,
        changed: Condvar,
        /// How long the sessions step takes.
        sessions: Duration,
        /// Whether the workspace step never finishes.
        stuck: bool,
        exits: AtomicUsize,
    }

    impl Fake {
        fn note(&self, what: &str) {
            self.events.lock().unwrap().push((
                what.to_owned(),
                thread::current().id(),
                Instant::now(),
            ));
            self.changed.notify_all();
        }

        fn event(&self, what: &str) -> Option<(thread::ThreadId, Instant)> {
            self.events
                .lock()
                .unwrap()
                .iter()
                .find(|(name, ..)| name == what)
                .map(|(_, thread, at)| (*thread, *at))
        }

        fn names(&self) -> Vec<String> {
            self.events
                .lock()
                .unwrap()
                .iter()
                .map(|(name, ..)| name.clone())
                .collect()
        }

        fn wait_for(&self, what: &str, timeout: Duration) -> (thread::ThreadId, Instant) {
            let deadline = Instant::now() + timeout;
            let mut events = self.events.lock().unwrap();
            loop {
                if let Some((_, thread, at)) = events.iter().find(|(name, ..)| name == what) {
                    return (*thread, *at);
                }
                let remaining = deadline.saturating_duration_since(Instant::now());
                assert!(!remaining.is_zero(), "no {what}: {:?}", self.names());
                events = self.changed.wait_timeout(events, remaining).unwrap().0;
            }
        }
    }

    /// The tests that quit run one at a time: `tracing` can miss the
    /// records of a test's logger while another thread first reaches the
    /// same places that log.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    fn one_at_a_time() -> MutexGuard<'static, ()> {
        ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner)
    }

    struct FakeHost(Arc<Fake>);

    impl Host for FakeHost {
        fn hide_windows(&self) {
            self.0.note("hide");
        }

        fn steps(&self) -> Vec<Chain> {
            let (sessions, workspace) = (Arc::clone(&self.0), Arc::clone(&self.0));
            vec![
                vec![Step::new("sessions", move || {
                    sessions.note("sessions started");
                    thread::sleep(sessions.sessions);
                    sessions.note("sessions");
                })],
                vec![Step::new("workspace", move || {
                    workspace.note("workspace started");
                    if workspace.stuck {
                        thread::sleep(Duration::from_secs(3600));
                    }
                    workspace.note("workspace");
                })],
            ]
        }

        fn close_log(&self) {
            self.0.note("log");
        }

        fn exit(&self) {
            self.0.exits.fetch_add(1, Ordering::SeqCst);
            self.0.note("exit");
        }

        fn end_process(&self) {
            self.0.note("end process");
        }
    }

    fn fake(sessions: Duration, stuck: bool) -> (Arc<Fake>, Arc<FakeHost>) {
        let fake = Arc::new(Fake {
            sessions,
            stuck,
            ..Fake::default()
        });
        (Arc::clone(&fake), Arc::new(FakeHost(fake)))
    }

    #[test]
    fn the_event_loop_hides_the_windows_and_returns_while_quitting_runs_elsewhere() {
        let _serial = one_at_a_time();
        let (fake, host) = fake(Duration::from_millis(800), false);
        let shutdown = Arc::new(Shutdown::default());
        let event_loop = thread::current().id();

        let started = Instant::now();
        let hold = on_exit_requested(&shutdown, &host);
        let returned = started.elapsed();

        assert!(hold, "the exit must wait for the work of quitting");
        assert!(
            returned < Duration::from_millis(100),
            "blocked {returned:?}"
        );
        // Hidden before the handler returned, on the thread of the loop.
        let (hidden_on, _) = fake.event("hide").expect("the windows were not hidden");
        assert_eq!(hidden_on, event_loop);
        assert!(
            fake.event("sessions").is_none(),
            "the work ran in the handler"
        );

        // A second request (Cmd+Q again) is held back, and starts nothing.
        assert!(on_exit_requested(&shutdown, &host));

        let (exit_on, exit_at) = fake.wait_for("exit", Duration::from_secs(5));
        assert_ne!(exit_on, event_loop);
        let (sessions_on, _) = fake.event("sessions").unwrap();
        assert_ne!(sessions_on, event_loop);
        assert!(exit_at.duration_since(started) >= Duration::from_millis(800));
        // In order: hide, the steps, the log, then the exit, once.
        let names = fake.names();
        let position = |what: &str| names.iter().position(|name| name == what).unwrap();
        assert!(position("hide") < position("sessions started"));
        assert!(position("sessions") < position("log"));
        assert!(position("workspace") < position("log"));
        assert!(position("log") < position("exit"));
        assert_eq!(fake.exits.load(Ordering::SeqCst), 1);

        // The exit it asked for goes through, and the end of the loop has
        // nothing left to do.
        assert!(!on_exit_requested(&shutdown, &host));
        let before = Instant::now();
        on_exit(&shutdown, &host);
        assert!(before.elapsed() < Duration::from_millis(50));
    }

    #[test]
    fn a_step_that_never_ends_is_abandoned_at_the_deadline() {
        let _serial = one_at_a_time();
        let (fake, host) = fake(Duration::ZERO, true);
        let shutdown = Arc::new(Shutdown::default());

        let started = Instant::now();
        assert!(on_exit_requested(&shutdown, &host));
        let (_, exit_at) = fake.wait_for("exit", QUIT_DEADLINE + Duration::from_secs(2));

        let took = exit_at.duration_since(started);
        assert!(
            took <= QUIT_DEADLINE + Duration::from_millis(200),
            "{took:?}"
        );
        assert!(took >= QUIT_DEADLINE - LOG_TIME, "{took:?}");
        assert!(fake.event("log").is_some(), "the log was not written out");
        assert!(fake.event("workspace").is_none());
    }

    #[test]
    fn an_exit_that_was_not_asked_for_does_the_work_within_the_deadline() {
        let _serial = one_at_a_time();
        // macOS ending the application on logout: only `RunEvent::Exit`.
        let (fake, host) = fake(Duration::from_millis(100), true);
        let shutdown = Arc::new(Shutdown::default());
        let log = crate::test_support::TestLog::new();

        let started = Instant::now();
        termx_core::diagnostics::tracing::dispatcher::with_default(&log.dispatch, || {
            on_exit(&shutdown, &host);
        });
        let took = started.elapsed();

        assert!(
            took <= QUIT_DEADLINE + Duration::from_millis(200),
            "{took:?}"
        );
        assert!(fake.event("hide").is_some());
        assert!(fake.event("sessions").is_some());
        assert!(fake.event("log").is_some());
        // The event loop is ending already: it is not asked again.
        assert!(fake.event("exit").is_none());
        assert!(shutdown.has_begun());

        let records = log.finish();
        let messages: Vec<&str> = records
            .iter()
            .filter_map(|record| record["msg"].as_str())
            .collect();
        let exited: Vec<&&str> = messages
            .iter()
            .filter(|message| message.starts_with("termx exited after "))
            .collect();
        assert_eq!(exited.len(), 1, "{messages:?}");
        let warning = records
            .iter()
            .find(|record| record["msg"] == "quitting ran out of time; what was left is abandoned")
            .expect("no warning");
        assert_eq!(warning["level"], "WARN");
        assert_eq!(warning["fields"]["steps"], "workspace");
    }

    #[test]
    fn chains_run_side_by_side_and_their_steps_in_order() {
        let order = Arc::new(Mutex::new(Vec::new()));
        let step = |name: &'static str, pause: u64| {
            let order = Arc::clone(&order);
            Step::new(name, move || {
                thread::sleep(Duration::from_millis(pause));
                order.lock().unwrap().push(name);
            })
        };
        let started = Instant::now();
        let unfinished = run_chains(
            vec![
                vec![step("a1", 300), step("a2", 0)],
                vec![step("b", 300)],
                vec![],
            ],
            Instant::now() + Duration::from_secs(5),
        );

        assert!(unfinished.is_empty(), "{unfinished:?}");
        assert!(started.elapsed() < Duration::from_millis(550));
        let order = order.lock().unwrap();
        let position = |what| order.iter().position(|name| *name == what).unwrap();
        assert!(position("a1") < position("a2"));
        assert_eq!(order.len(), 3);
    }
}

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
//!    on a thread, until [`QUIT_DEADLINE`] minus the time kept for the
//!    log. The processes of the terminals get at most [`QUIT_KILL_GRACE`]
//!    after `SIGHUP` before `SIGKILL`, whatever grace period the
//!    configuration gives them. The socket stays open until they are gone
//!    (at most [`SOCKET_GRACE`]), so that the hooks of Claude Code that
//!    report the end of a session still arrive; then the workspace saves
//!    and lets go of the state, so that termx started again at once gets
//!    its sessions. A step still running at the deadline is abandoned, and
//!    named in a warning.
//!    The first step says that termx quits (see
//!    `termx_core::workspace::Workspace::announce_quit`), so that termx
//!    started again meanwhile waits for the state instead of starting
//!    without its sessions.
//! 3. Then the [final steps](Host::final_steps), one after the other, each
//!    with a time of its own that the deadline does not cut short:
//!    installing the update the user chose to install on quit, and, on
//!    macOS, starting termx again when its icon was clicked meanwhile. A
//!    final step that must follow a step which was abandoned (the update
//!    follows the save of the workspace) is skipped, with a warning.
//! 4. The log is written out, and the event loop asked to exit for good,
//!    unless it has reached `RunEvent::Exit` already (a restart into an
//!    update does not wait: Tauri ignores holding back its exit). If it
//!    has not reached it [`EXIT_FALLBACK`] later, the process is ended;
//!    once it has, it is left to end on its own.
//!
//! A panic in that work is caught: the exit and the fallback still follow,
//! so that no process is left running without a window. A step that panics
//! is logged as a panic (not as out of time), counts as not finished, and
//! the rest of its chain still runs; a panic while hiding the windows is
//! caught as well, and the log written out after a panic has a time limit.
//!
//! The restart into an update on Windows does the steps on its own (see
//! [`on_finish_now`]) and installs only if the workspace step finished,
//! like the final step that installs on quit.
//!
//! An exit that does not ask first (macOS ends an application this way on
//! logout, restart or shutdown) only reaches `RunEvent::Exit`: there the
//! windows are hidden and the same work is done on the main thread, since
//! the process ends when the handler returns.
//!
//! A second request to quit while this runs (Cmd+Q again) is held back as
//! well: the work in progress ends the application.

use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, Runtime};
use termx_core::diagnostics::tracing::{error, info, warn};

/// The longest the steps of quitting and the log take together, from the
/// moment quitting starts. The [final steps](Host::final_steps) have times
/// of their own.
pub const QUIT_DEADLINE: Duration = Duration::from_secs(5);

/// The longest grace period the processes of the terminals get when the
/// application quits: the default one.
pub const QUIT_KILL_GRACE: Duration = termx_core::pty::DEFAULT_KILL_GRACE;

/// How long the socket stays open for the hooks of sessions that are
/// ending, before it closes anyway.
pub const SOCKET_GRACE: Duration = Duration::from_secs(1);

/// The time of the final step that installs an update.
pub const UPDATE_INSTALL_TIME: Duration = Duration::from_secs(120);

/// The time of the final step that starts termx again (macOS).
const RELAUNCH_TIME: Duration = Duration::from_secs(2);

/// The name of the step that saves the workspace and lets go of the state.
pub const WORKSPACE_STEP: &str = "workspace";

/// The part of [`QUIT_DEADLINE`] kept for writing the log out.
const LOG_TIME: Duration = Duration::from_millis(500);

/// How long the event loop has to reach `RunEvent::Exit` once asked to
/// exit, before the process is ended without it.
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

/// A step that runs once the state is saved, within `time` of its own,
/// which the deadline of quitting does not cut short.
pub struct FinalStep {
    step: Step,
    time: Duration,
    /// The step it must follow: when that one was abandoned, still running,
    /// this one is skipped.
    after: Option<&'static str>,
}

impl FinalStep {
    /// A final step named `name`, given `time` to finish.
    pub fn new(name: &'static str, time: Duration, run: impl FnOnce() + Send + 'static) -> Self {
        Self {
            step: Step::new(name, run),
            time,
            after: None,
        }
    }

    /// Runs only if the step named `step` finished before the deadline:
    /// never while it may still be running.
    #[must_use]
    pub fn after(mut self, step: &'static str) -> Self {
        self.after = Some(step);
        self
    }
}

/// What quitting acts on: the application, or a stand-in in the tests.
pub trait Host: Send + Sync + 'static {
    /// Hides every window. Called on the thread of the event loop.
    fn hide_windows(&self);
    /// The work of quitting, to be done by `deadline`. Called on the thread
    /// that quits.
    fn steps(&self, deadline: Instant) -> Vec<Chain>;
    /// What is done once the steps are: see [`FinalStep`].
    fn final_steps(&self) -> Vec<FinalStep>;
    /// Writes out what the log has queued, before a final step that may
    /// end the process (the installer of an update on Windows).
    fn flush_log(&self);
    /// Writes the log out and stops it. The last step.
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
    /// The event loop reached `RunEvent::Exit`: it ends the process.
    exit_reached: AtomicBool,
    /// termx was asked to show itself while quitting (macOS).
    relaunch: AtomicBool,
    /// The workspace step finished before the deadline: the state is
    /// saved, and nothing writes it any more.
    saved: AtomicBool,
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

    /// Marks quitting done. Returns whether the event loop has reached
    /// `RunEvent::Exit` already: then it is not asked to exit again. Under
    /// the same lock as [`reach_exit`](Self::reach_exit), so that the two
    /// never miss each other.
    fn set_done(&self) -> bool {
        let mut phase = self.phase();
        *phase = Phase::Done;
        self.changed.notify_all();
        self.exit_reached.load(Ordering::SeqCst)
    }

    /// The event loop has reached `RunEvent::Exit`: it ends the process.
    fn reach_exit(&self) {
        let _phase = self.phase();
        self.exit_reached.store(true, Ordering::SeqCst);
    }

    /// Waits until quitting is done, or until `until` if there is one.
    fn wait_done(&self, until: Option<Instant>) {
        let mut phase = self.phase();
        while *phase != Phase::Done {
            let remaining = until.map_or(Duration::from_secs(1), |until| {
                until.saturating_duration_since(Instant::now())
            });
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

    /// termx was asked to show itself (its icon in the Dock was clicked)
    /// while it quits: it starts again once it has let go of its state.
    /// Returns whether it will; nothing happens before quitting starts.
    pub fn reopened(&self) -> bool {
        let quitting = self.has_begun();
        if quitting {
            self.relaunch.store(true, Ordering::SeqCst);
        }
        quitting
    }

    fn relaunch_requested(&self) -> bool {
        self.relaunch.load(Ordering::SeqCst)
    }

    /// Whether the workspace step finished before the deadline. Meaningful
    /// once quitting is done.
    fn saved(&self) -> bool {
        self.saved.load(Ordering::SeqCst)
    }
}

/// Logs that the final step `step` is skipped, because the step `after`,
/// which it must follow, did not finish in time. Also used by the restart
/// into an update on Windows, which installs outside the final steps.
pub fn warn_skipped(step: &str, after: &str) {
    warn!(
        step,
        after, "a final step of quitting is skipped: what it must follow did not finish in time"
    );
}

/// Hides the windows; a panic there is caught, so that quitting goes on.
fn hide_guarded<H: Host>(host: &Arc<H>) {
    if panic::catch_unwind(AssertUnwindSafe(|| host.hide_windows())).is_err() {
        error!("hiding the windows panicked while quitting; termx quits anyway");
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
            hide_guarded(host);
            let (shutdown_for_thread, host_for_thread) = (Arc::clone(shutdown), Arc::clone(host));
            let spawned = thread::Builder::new()
                .name("termx-quit".to_owned())
                .spawn(move || {
                    let saved = run_guarded(&host_for_thread, started, true);
                    shutdown_for_thread.saved.store(saved, Ordering::SeqCst);
                    if shutdown_for_thread.set_done() {
                        // A restart into an update: Tauri went on to
                        // `RunEvent::Exit` without waiting, and restarts
                        // once that is done. Asking for an exit now could
                        // only end the process in the middle of it.
                        return;
                    }
                    host_for_thread.exit();
                    // The event loop ends the process; this only runs if it
                    // never got to `RunEvent::Exit`. Once it has, what runs
                    // there is not cut short.
                    thread::sleep(EXIT_FALLBACK);
                    if !shutdown_for_thread.exit_reached.load(Ordering::SeqCst) {
                        host_for_thread.end_process();
                    }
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
/// for the work in progress to be done.
pub fn on_exit<H: Host>(shutdown: &Arc<Shutdown>, host: &Arc<H>) {
    shutdown.reach_exit();
    finish(shutdown, host, true);
}

/// Does the work of quitting now, on this thread, without the final steps,
/// unless it was done or is under way (then waits for it): for the restart
/// into an update on Windows, whose installer ends termx right after.
///
/// Returns whether the workspace step finished: when it did not, it may
/// still be writing the state, and nothing that could end termx (the
/// installer) may run.
#[must_use]
pub fn on_finish_now<H: Host>(shutdown: &Arc<Shutdown>, host: &Arc<H>) -> bool {
    finish(shutdown, host, false)
}

/// Returns whether the workspace step finished.
fn finish<H: Host>(shutdown: &Arc<Shutdown>, host: &Arc<H>, final_steps: bool) -> bool {
    match shutdown.begin(Instant::now()) {
        Begin::Done => {}
        // The final steps have no deadline: wait for them too.
        Begin::Running(_) => shutdown.wait_done(None),
        Begin::Started(started) => {
            hide_guarded(host);
            let saved = run_guarded(host, started, final_steps);
            shutdown.saved.store(saved, Ordering::SeqCst);
            shutdown.set(Phase::Done);
        }
    }
    shutdown.saved()
}

/// [`run`], whose panic is caught and logged: what follows (the exit, and
/// the fallback that ends the process) must happen whatever went wrong.
/// Returns whether the workspace step finished; not after a panic.
fn run_guarded<H: Host>(host: &Arc<H>, started: Instant, final_steps: bool) -> bool {
    if let Ok(saved) = panic::catch_unwind(AssertUnwindSafe(|| run(host, started, final_steps))) {
        return saved;
    }
    error!("quitting failed; termx exits anyway");
    // The log may not be written out yet: the last chance to, within the
    // time kept for it, since a log that hangs must not keep termx running.
    let log_host = Arc::clone(host);
    let log_deadline = Instant::now()
        .checked_add(LOG_TIME)
        .unwrap_or_else(Instant::now);
    let log = run_chains_tracked(
        vec![vec![Step::new("log", move || log_host.close_log())]],
        log_deadline,
    );
    if !log.unfinished.is_empty() || !log.panicked.is_empty() {
        eprintln!("termx: the log could not be written out before exiting");
    }
    false
}

/// Runs the work of quitting, started at `started`: the steps within
/// [`QUIT_DEADLINE`] from then, then the final steps within their own time,
/// then the log. Returns whether the workspace step finished.
fn run<H: Host>(host: &Arc<H>, started: Instant, final_steps: bool) -> bool {
    let deadline = started.checked_add(QUIT_DEADLINE).unwrap_or(started);
    let steps_deadline = deadline.checked_sub(LOG_TIME).unwrap_or(deadline);
    let outcome = run_chains_tracked(host.steps(steps_deadline), steps_deadline);
    let steps_ms = millis(started.elapsed());
    let saved = outcome.finished.contains(&WORKSPACE_STEP);
    if !outcome.unfinished.is_empty() {
        warn!(
            steps = %outcome.unfinished.join(", "),
            deadline_ms = millis(QUIT_DEADLINE),
            "quitting ran out of time; what was left is abandoned"
        );
    }
    info!(steps_ms, "the steps of quitting took {steps_ms} ms");
    if final_steps {
        let steps = host.final_steps();
        if !steps.is_empty() {
            host.flush_log();
        }
        for FinalStep { step, time, after } in steps {
            let name = step.name;
            if let Some(after) = after
                && !outcome.finished.contains(&after)
            {
                // Never while it may still be running: an installer could
                // end termx, or replace it, in the middle of the save.
                warn_skipped(name, after);
                continue;
            }
            let until = Instant::now().checked_add(time).unwrap_or(deadline);
            // A panic is logged where it is caught.
            if !run_chains_tracked(vec![vec![step]], until)
                .unfinished
                .is_empty()
            {
                warn!(
                    step = name,
                    time_ms = millis(time),
                    "a final step of quitting ran out of its time"
                );
            }
        }
    }
    // After the final steps: the time termx really took.
    let elapsed_ms = millis(started.elapsed());
    info!(elapsed_ms, steps_ms, "termx exited after {elapsed_ms} ms");
    let log_host = Arc::clone(host);
    let log_deadline = Instant::now()
        .checked_add(LOG_TIME)
        .map_or(deadline, |at| at.max(deadline));
    let log = run_chains_tracked(
        vec![vec![Step::new("log", move || log_host.close_log())]],
        log_deadline,
    );
    if !log.unfinished.is_empty() || !log.panicked.is_empty() {
        // The log is what did not finish: nowhere else to say it.
        eprintln!("termx: the log could not be written out before exiting");
    }
    saved
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// Runs `chains` side by side, each on a thread of its own, until they are
/// all done or `deadline` has come. Returns the names of the steps that
/// were still running then, which are left to finish on their own. A step
/// that panics is logged as such, and the rest of its chain still runs.
pub fn run_chains(chains: Vec<Chain>, deadline: Instant) -> Vec<&'static str> {
    run_chains_tracked(chains, deadline).unfinished
}

/// What [`run_chains_tracked`] found at the deadline.
struct Outcome {
    /// The steps still running, one per chain that was not done.
    unfinished: Vec<&'static str>,
    /// The steps that had finished.
    finished: Vec<&'static str>,
    /// The steps that panicked: neither finished nor out of time.
    panicked: Vec<&'static str>,
}

/// [`run_chains`], telling which steps finished, and which panicked, as
/// well. The steps that panicked are logged here, on the calling thread.
fn run_chains_tracked(chains: Vec<Chain>, deadline: Instant) -> Outcome {
    let finished = Arc::new(Mutex::new(Vec::new()));
    let panicked = Arc::new(Mutex::new(Vec::new()));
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
        let (thread_finished, thread_panicked) = (Arc::clone(&finished), Arc::clone(&panicked));
        let spawned = thread::Builder::new()
            .name("termx-quit-step".to_owned())
            .spawn(move || {
                run_chain(&thread_work, &current, &thread_finished, &thread_panicked);
                let _ = done.send(());
            });
        if let Err(error) = spawned {
            warn!(error = %error, "could not start a thread to quit; running the step here");
            let current = running.last().map(Arc::clone);
            if let Some(current) = current {
                run_chain(&work, &current, &finished, &panicked);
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
            // The deadline has come, or every thread is done.
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
        }
    }
    let finished = finished
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let panicked = panicked
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    if !panicked.is_empty() {
        error!(steps = %panicked.join(", "), "a step of quitting panicked");
    }
    Outcome {
        unfinished: running.iter().filter_map(|current| take(current)).collect(),
        finished,
        panicked,
    }
}

fn take(current: &Mutex<Option<&'static str>>) -> Option<&'static str> {
    *current.lock().unwrap_or_else(PoisonError::into_inner)
}

fn run_chain(
    work: &Mutex<Option<Chain>>,
    current: &Mutex<Option<&'static str>>,
    finished: &Mutex<Vec<&'static str>>,
    panicked: &Mutex<Vec<&'static str>>,
) {
    let chain = work.lock().unwrap_or_else(PoisonError::into_inner).take();
    for step in chain.into_iter().flatten() {
        let name = step.name;
        *current.lock().unwrap_or_else(PoisonError::into_inner) = Some(name);
        let outcome = if panic::catch_unwind(AssertUnwindSafe(step.run)).is_ok() {
            finished
        } else {
            // Not out of time: reported as a panic by `run_chains_tracked`.
            // The rest of the chain is still to be done.
            panicked
        };
        outcome
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(name);
    }
    *current.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

/// Opens once, and lets wait for that: the sessions have ended.
#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    opened: Condvar,
}

impl Gate {
    fn open(&self) {
        *self.open.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.opened.notify_all();
    }

    /// Waits until it is open, for at most `wait`.
    fn wait(&self, wait: Duration) {
        let open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = self
            .opened
            .wait_timeout_while(open, wait, |open| !*open)
            .unwrap_or_else(PoisonError::into_inner);
    }
}

/// How long the sweep of leftover processes may wait so as to finish, and
/// log what it could not end, before `deadline`.
fn leftover_wait(deadline: Instant, now: Instant) -> Duration {
    deadline
        .saturating_duration_since(now)
        .saturating_sub(Duration::from_millis(100))
}

/// The application bundle (`termx.app`) the executable `exe` belongs to, if
/// it runs from one: `termx.app/Contents/MacOS/termx`.
#[must_use]
pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let is_bundle = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension()? == "app";
    is_bundle.then(|| bundle.to_owned())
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
        let since_confirm_ms = self
            .0
            .try_state::<crate::quit::QuitState>()
            .and_then(|quit| quit.confirmed_at())
            .map(|at| millis(at.elapsed()));
        info!(since_confirm_ms, "the windows are hidden while termx quits");
    }

    fn steps(&self, deadline: Instant) -> Vec<Chain> {
        let sessions_ended = Arc::new(Gate::default());
        let (sessions, ended) = (self.0.clone(), Arc::clone(&sessions_ended));
        let config = self.0.clone();
        let claude = self.0.clone();
        let workspace = self.0.clone();
        let announce = self.0.clone();
        vec![
            // No shell may outlive the application.
            vec![Step::new("sessions", move || {
                if let Some(terminal) = sessions.try_state::<crate::terminal::TerminalState>() {
                    terminal.end_sessions(QUIT_KILL_GRACE);
                }
                ended.open();
            })],
            // What terminals that ended on their own left running; warns
            // itself, before the deadline, about what it could not end.
            vec![Step::new("leftover processes", move || {
                crate::terminal::end_leftover_processes(leftover_wait(deadline, Instant::now()));
            })],
            vec![Step::new("configuration", move || {
                if let Some(config) = config.try_state::<crate::config::ConfigState>() {
                    config.shutdown();
                }
            })],
            vec![
                // First of all: termx started again meanwhile waits for the
                // state, which is let go of below, instead of starting
                // without its sessions.
                Step::new("announce quit", move || {
                    if let Some(workspace) =
                        announce.try_state::<crate::workspace::WorkspaceState>()
                    {
                        workspace.announce_quit();
                    }
                }),
                // The hooks of the sessions that are ending, then no more
                // reports: the workspace saves what is to be restored, and
                // lets go of the state.
                Step::new("socket", move || {
                    sessions_ended.wait(SOCKET_GRACE);
                    if let Some(claude) = claude.try_state::<crate::claude::ClaudeState>() {
                        claude.shutdown();
                    }
                }),
                Step::new(WORKSPACE_STEP, move || {
                    if let Some(workspace) =
                        workspace.try_state::<crate::workspace::WorkspaceState>()
                    {
                        workspace.shutdown();
                    }
                }),
            ],
        ]
    }

    fn final_steps(&self) -> Vec<FinalStep> {
        let mut steps = Vec::new();
        let updates = self.0.clone();
        if self.0.try_state::<crate::updates::UpdatesState>().is_some() {
            // Only does something when the user chose Update on quit. On
            // Windows its installer ends termx here. Never while the save
            // may still be under way: skipped, with a warning, when it was
            // abandoned at the deadline. The update is found again, and
            // offered, the next time termx runs.
            steps.push(
                FinalStep::new("update", UPDATE_INSTALL_TIME, move || {
                    if let Some(state) = updates.try_state::<crate::updates::UpdatesState>() {
                        state.0.install_on_exit();
                    }
                })
                .after(WORKSPACE_STEP),
            );
        }
        let relaunch = self
            .0
            .try_state::<Arc<Shutdown>>()
            .is_some_and(|shutdown| shutdown.relaunch_requested());
        if relaunch {
            // After the update: the new version starts.
            steps.push(FinalStep::new("relaunch", RELAUNCH_TIME, start_again));
        }
        steps
    }

    fn flush_log(&self) {
        if let Some(state) = self.0.try_state::<crate::logging::DiagnosticsState>()
            && let Some(diagnostics) = state.diagnostics()
        {
            diagnostics.flush();
        }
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
        self.flush_log();
        std::process::exit(0);
    }
}

/// Starts termx again from its bundle, as a new instance: this one is
/// about to exit, and has let go of its state.
fn start_again() {
    let Some(bundle) = std::env::current_exe().ok().as_deref().and_then(bundle_of) else {
        return;
    };
    info!("starting termx again, as asked while it quit");
    if let Err(error) = std::process::Command::new("/usr/bin/open")
        .arg("-n")
        .arg(&bundle)
        .spawn()
    {
        warn!(error = %error, "could not start termx again");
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

/// [`on_finish_now`] for the application. Returns whether the workspace
/// step finished; `true` when there is nothing to quit.
#[must_use]
pub fn finish_now<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.try_state::<Arc<Shutdown>>()
        .is_none_or(|shutdown| on_finish_now(&shutdown, &Arc::new(App(app.clone()))))
}

/// termx was asked to show itself (macOS, `RunEvent::Reopen`): see
/// [`Shutdown::reopened`].
pub fn reopened<R: Runtime>(app: &AppHandle<R>) {
    if let Some(shutdown) = app.try_state::<Arc<Shutdown>>()
        && shutdown.reopened()
    {
        info!("asked to show termx while it quits: it starts again once it has quit");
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
        /// How long the workspace step takes, when it finishes.
        save: Duration,
        /// Whether the steps cannot even be listed: a panic.
        panics: bool,
        /// How long the fake installer of an update takes, if there is one.
        install: Option<Duration>,
        /// Whether hiding the windows panics.
        hide_panics: bool,
        /// Whether the workspace step panics.
        workspace_panics: bool,
        /// Whether writing the log out never ends.
        log_hangs: bool,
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
            assert!(!self.0.hide_panics, "hiding the windows panicked");
        }

        fn steps(&self, _deadline: Instant) -> Vec<Chain> {
            assert!(!self.0.panics, "the steps of quitting panicked");
            let (sessions, workspace) = (Arc::clone(&self.0), Arc::clone(&self.0));
            vec![
                vec![Step::new("sessions", move || {
                    sessions.note("sessions started");
                    thread::sleep(sessions.sessions);
                    sessions.note("sessions");
                })],
                vec![Step::new("workspace", move || {
                    workspace.note("workspace started");
                    assert!(!workspace.workspace_panics, "the save panicked");
                    if workspace.stuck {
                        thread::sleep(Duration::from_secs(3600));
                    }
                    thread::sleep(workspace.save);
                    workspace.note("workspace");
                })],
            ]
        }

        fn final_steps(&self) -> Vec<FinalStep> {
            let Some(time) = self.0.install else {
                return Vec::new();
            };
            let fake = Arc::clone(&self.0);
            vec![
                FinalStep::new("update", time + Duration::from_secs(5), move || {
                    fake.note("install started");
                    thread::sleep(time);
                    fake.note("install");
                })
                .after("workspace"),
            ]
        }

        fn flush_log(&self) {
            self.0.note("flush");
        }

        fn close_log(&self) {
            self.0.note("log");
            if self.0.log_hangs {
                thread::sleep(Duration::from_secs(3600));
            }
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
        installing(sessions, stuck, None)
    }

    fn installing(
        sessions: Duration,
        stuck: bool,
        install: Option<Duration>,
    ) -> (Arc<Fake>, Arc<FakeHost>) {
        let fake = Arc::new(Fake {
            sessions,
            stuck,
            install,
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

    /// The one record of `records` whose message starts with `message`.
    fn record<'a>(records: &'a [serde_json::Value], message: &str) -> &'a serde_json::Value {
        let found: Vec<&serde_json::Value> = records
            .iter()
            .filter(|record| {
                record["msg"]
                    .as_str()
                    .is_some_and(|msg| msg.starts_with(message))
            })
            .collect();
        assert_eq!(found.len(), 1, "{message}: {records:?}");
        found[0]
    }

    #[test]
    fn an_update_installs_after_the_state_is_saved_and_is_never_cut_short() {
        let _serial = one_at_a_time();
        // The save finishes just before the deadline of the steps, and the
        // installer takes longer than what is left of the deadline, and
        // than the fallback.
        let install = EXIT_FALLBACK + Duration::from_millis(500);
        let save = QUIT_DEADLINE - LOG_TIME - Duration::from_millis(700);
        let fake = Arc::new(Fake {
            sessions: Duration::from_millis(100),
            save,
            install: Some(install),
            ..Fake::default()
        });
        let host = Arc::new(FakeHost(Arc::clone(&fake)));
        let shutdown = Arc::new(Shutdown::default());

        let started = Instant::now();
        assert!(on_exit_requested(&shutdown, &host));
        let (_, exit_at) = fake.wait_for("exit", QUIT_DEADLINE + install + Duration::from_secs(3));

        let names = fake.names();
        let position = |what: &str| {
            names
                .iter()
                .position(|name| name == what)
                .unwrap_or_else(|| panic!("no {what}: {names:?}"))
        };
        // Saved, completely, before the installer starts.
        assert!(position("sessions") < position("install started"));
        assert!(position("workspace") < position("install started"));
        let (_, saved_at) = fake.event("workspace").unwrap();
        let (_, install_started_at) = fake.event("install started").unwrap();
        assert!(saved_at <= install_started_at);
        assert!(saved_at.duration_since(started) >= save);
        // The log is written out before the installer, which may end termx
        // on Windows.
        assert!(position("flush") < position("install started"));
        assert!(position("install") < position("log"));
        assert!(position("log") < position("exit"));
        assert!(fake.event("end process").is_none(), "{names:?}");
        // Past the deadline, and not cut short.
        let (_, installed_at) = fake.event("install").unwrap();
        assert!(installed_at.duration_since(started) > QUIT_DEADLINE);
        assert!(installed_at.duration_since(install_started_at) >= install);
        assert!(exit_at >= installed_at);

        // The event loop reaches `RunEvent::Exit`: the fallback stands down,
        // so that nothing there is cut short.
        on_exit(&shutdown, &host);
        thread::sleep(EXIT_FALLBACK + Duration::from_millis(300));
        assert!(fake.event("end process").is_none());
    }

    #[test]
    fn an_update_is_not_installed_while_the_save_is_still_running() {
        let _serial = one_at_a_time();
        // The save never finishes: it is abandoned at the deadline, and
        // still running when the final steps come.
        let (fake, host) = installing(Duration::ZERO, true, Some(Duration::ZERO));
        let shutdown = Arc::new(Shutdown::default());
        let log = crate::test_support::TestLog::new();

        let started = Instant::now();
        termx_core::diagnostics::tracing::dispatcher::with_default(&log.dispatch, || {
            on_exit(&shutdown, &host);
        });
        let took = started.elapsed();

        assert!(fake.event("workspace started").is_some());
        assert!(fake.event("workspace").is_none());
        assert!(
            fake.event("install started").is_none(),
            "{:?}",
            fake.names()
        );
        assert!(fake.event("log").is_some());
        assert!(
            took <= QUIT_DEADLINE + Duration::from_millis(200),
            "{took:?}"
        );
        let records = log.finish();
        let skipped = record(&records, "a final step of quitting is skipped");
        assert_eq!(skipped["level"], "WARN");
        assert_eq!(skipped["fields"]["step"], "update");
        assert_eq!(skipped["fields"]["after"], "workspace");
    }

    #[test]
    fn the_exit_is_logged_with_the_time_of_the_final_steps() {
        let _serial = one_at_a_time();
        let install = Duration::from_millis(400);
        let (fake, host) = installing(Duration::ZERO, false, Some(install));
        let shutdown = Arc::new(Shutdown::default());
        let log = crate::test_support::TestLog::new();

        termx_core::diagnostics::tracing::dispatcher::with_default(&log.dispatch, || {
            on_exit(&shutdown, &host);
        });

        assert!(fake.event("install").is_some());
        let records = log.finish();
        let steps = record(&records, "the steps of quitting took ");
        let exited = record(&records, "termx exited after ");
        let steps_ms = steps["fields"]["steps_ms"].as_u64().unwrap();
        let elapsed_ms = exited["fields"]["elapsed_ms"].as_u64().unwrap();
        assert_eq!(exited["fields"]["steps_ms"].as_u64(), Some(steps_ms));
        assert!(
            elapsed_ms >= steps_ms + millis(install),
            "{elapsed_ms} {steps_ms}"
        );
    }

    #[test]
    fn a_restart_that_did_not_wait_is_not_asked_to_exit_again() {
        let _serial = one_at_a_time();
        // A restart into an update: Tauri ignores holding back its exit,
        // and goes on to `RunEvent::Exit` while quitting runs elsewhere.
        let (fake, host) = fake(Duration::from_millis(300), false);
        let shutdown = Arc::new(Shutdown::default());

        assert!(on_exit_requested(&shutdown, &host));
        on_exit(&shutdown, &host);

        // `RunEvent::Exit` waited for the work, which is all done.
        assert!(fake.event("sessions").is_some());
        assert!(fake.event("log").is_some());
        // The quitting thread neither asks for an exit (Tauri could end the
        // process in the middle of the restart) nor ends the process.
        thread::sleep(EXIT_FALLBACK + Duration::from_millis(300));
        assert_eq!(fake.exits.load(Ordering::SeqCst), 0, "{:?}", fake.names());
        assert!(fake.event("end process").is_none());
    }

    #[test]
    fn a_panic_while_quitting_still_ends_in_the_exit_and_the_fallback() {
        let _serial = one_at_a_time();
        let fake = Arc::new(Fake {
            panics: true,
            ..Fake::default()
        });
        let host = Arc::new(FakeHost(Arc::clone(&fake)));
        let shutdown = Arc::new(Shutdown::default());

        assert!(on_exit_requested(&shutdown, &host));

        let (_, exit_at) = fake.wait_for("exit", Duration::from_secs(5));
        let (_, ended_at) = fake.wait_for("end process", EXIT_FALLBACK + Duration::from_secs(2));
        assert!(ended_at.duration_since(exit_at) >= EXIT_FALLBACK);
        // The log is written out all the same.
        assert!(fake.event("log").is_some());
        assert!(!on_exit_requested(&shutdown, &host));
    }

    #[test]
    fn a_panic_while_quitting_at_the_end_of_the_event_loop_is_caught() {
        let _serial = one_at_a_time();
        let fake = Arc::new(Fake {
            panics: true,
            ..Fake::default()
        });
        let host = Arc::new(FakeHost(Arc::clone(&fake)));
        let shutdown = Arc::new(Shutdown::default());

        on_exit(&shutdown, &host);

        assert!(fake.event("log").is_some());
        assert!(!on_exit_requested(&shutdown, &host));
    }

    #[test]
    fn the_process_is_ended_if_the_event_loop_never_exits() {
        let _serial = one_at_a_time();
        let (fake, host) = fake(Duration::ZERO, false);
        let shutdown = Arc::new(Shutdown::default());

        assert!(on_exit_requested(&shutdown, &host));
        let (_, exit_at) = fake.wait_for("exit", Duration::from_secs(5));
        let (_, ended_at) = fake.wait_for("end process", EXIT_FALLBACK + Duration::from_secs(2));

        assert!(ended_at.duration_since(exit_at) >= EXIT_FALLBACK);
    }

    #[test]
    fn finishing_before_an_installer_skips_the_final_steps() {
        let _serial = one_at_a_time();
        let (fake, host) = installing(Duration::ZERO, false, Some(Duration::ZERO));
        let shutdown = Arc::new(Shutdown::default());

        assert!(on_finish_now(&shutdown, &host), "the workspace was saved");

        assert!(fake.event("sessions").is_some());
        assert!(fake.event("log").is_some());
        assert!(fake.event("install started").is_none());
        // What follows does it all again for nothing.
        assert!(!on_exit_requested(&shutdown, &host));
    }

    #[test]
    fn finishing_before_an_installer_says_when_the_save_was_abandoned() {
        let _serial = one_at_a_time();
        // The restart into an update on Windows: the save never finishes,
        // so the installer, which ends termx, must not run.
        let (fake, host) = fake(Duration::ZERO, true);
        let shutdown = Arc::new(Shutdown::default());

        assert!(!on_finish_now(&shutdown, &host));
        assert!(fake.event("workspace started").is_some());
        assert!(fake.event("log").is_some());
        // Asked again (the work is done): the same answer.
        assert!(!on_finish_now(&shutdown, &host));
    }

    #[test]
    fn finishing_while_quitting_runs_waits_and_tells_whether_it_saved() {
        let _serial = one_at_a_time();
        let (fake, host) = fake(Duration::from_millis(300), false);
        let shutdown = Arc::new(Shutdown::default());

        assert!(on_exit_requested(&shutdown, &host));
        assert!(on_finish_now(&shutdown, &host));
        assert!(fake.event("workspace").is_some());
        // Let the quitting thread end, so that it does not outlive the test.
        fake.wait_for("exit", Duration::from_secs(5));
    }

    #[test]
    fn a_step_that_panics_is_reported_as_a_panic_and_its_final_step_skipped() {
        let _serial = one_at_a_time();
        let fake = Arc::new(Fake {
            workspace_panics: true,
            install: Some(Duration::ZERO),
            ..Fake::default()
        });
        let host = Arc::new(FakeHost(Arc::clone(&fake)));
        let shutdown = Arc::new(Shutdown::default());
        let log = crate::test_support::TestLog::new();

        let started = Instant::now();
        termx_core::diagnostics::tracing::dispatcher::with_default(&log.dispatch, || {
            on_exit(&shutdown, &host);
        });

        // At once, not at the deadline.
        assert!(started.elapsed() < Duration::from_secs(2));
        assert!(fake.event("sessions").is_some());
        assert!(fake.event("install started").is_none());
        assert!(fake.event("log").is_some());
        assert!(!shutdown.saved());
        let records = log.finish();
        let panicked = record(&records, "a step of quitting panicked");
        assert_eq!(panicked["level"], "ERROR");
        assert_eq!(panicked["fields"]["steps"], "workspace");
        assert!(
            !records
                .iter()
                .any(|record| record["msg"]
                    == "quitting ran out of time; what was left is abandoned"),
            "{records:?}"
        );
        let skipped = record(&records, "a final step of quitting is skipped");
        assert_eq!(skipped["fields"]["after"], "workspace");
    }

    #[test]
    fn a_chain_goes_on_after_a_step_that_panics() {
        let ran = Arc::new(AtomicBool::new(false));
        let after = Arc::clone(&ran);
        let outcome = run_chains_tracked(
            vec![vec![
                Step::new("first", || panic!("the first step panicked")),
                Step::new("second", move || after.store(true, Ordering::SeqCst)),
            ]],
            Instant::now() + Duration::from_secs(5),
        );

        assert!(ran.load(Ordering::SeqCst));
        assert!(outcome.unfinished.is_empty(), "{:?}", outcome.unfinished);
        assert_eq!(outcome.panicked, ["first"]);
        assert_eq!(outcome.finished, ["second"]);
    }

    #[test]
    fn a_panic_while_hiding_the_windows_does_not_stop_quitting() {
        let _serial = one_at_a_time();
        let fake = Arc::new(Fake {
            hide_panics: true,
            ..Fake::default()
        });
        let host = Arc::new(FakeHost(Arc::clone(&fake)));

        // On the thread of the event loop: the handler returns.
        let shutdown = Arc::new(Shutdown::default());
        assert!(on_exit_requested(&shutdown, &host));
        fake.wait_for("exit", Duration::from_secs(5));
        assert!(fake.event("workspace").is_some());

        // At the end of the event loop.
        let (fake, host) = (Arc::clone(&fake), Arc::clone(&host));
        let shutdown = Arc::new(Shutdown::default());
        assert!(on_finish_now(&shutdown, &host));
        assert_eq!(
            fake.names().iter().filter(|name| *name == "hide").count(),
            2
        );
    }

    #[test]
    fn the_log_after_a_panic_has_a_time_limit() {
        let _serial = one_at_a_time();
        let fake = Arc::new(Fake {
            panics: true,
            log_hangs: true,
            ..Fake::default()
        });
        let host = Arc::new(FakeHost(Arc::clone(&fake)));
        let shutdown = Arc::new(Shutdown::default());

        let started = Instant::now();
        on_exit(&shutdown, &host);
        let took = started.elapsed();

        assert!(fake.event("log").is_some());
        assert!(took < LOG_TIME + Duration::from_millis(300), "{took:?}");
    }

    #[test]
    fn a_click_on_the_icon_while_quitting_starts_termx_again() {
        let shutdown = Shutdown::default();
        assert!(!shutdown.reopened(), "nothing to do before quitting");
        assert!(!shutdown.relaunch_requested());
        shutdown.begin(Instant::now());
        assert!(shutdown.reopened());
        assert!(shutdown.relaunch_requested());
    }

    #[test]
    fn only_an_executable_inside_a_bundle_is_started_again() {
        let exe = Path::new("/Applications/termx.app/Contents/MacOS/termx-desktop");
        assert_eq!(
            bundle_of(exe),
            Some(PathBuf::from("/Applications/termx.app"))
        );
        for exe in [
            "/Users/someone/termx/target/debug/termx-desktop",
            "/Applications/termx.app/Contents/Resources/termx-desktop",
            "termx-desktop",
        ] {
            assert_eq!(bundle_of(Path::new(exe)), None, "{exe}");
        }
    }

    #[test]
    fn the_leftover_sweep_ends_before_the_deadline() {
        let now = Instant::now();
        let deadline = now + Duration::from_secs(4);
        assert_eq!(leftover_wait(deadline, now), Duration::from_millis(3900));
        assert_eq!(
            leftover_wait(now, now + Duration::from_secs(1)),
            Duration::ZERO
        );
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

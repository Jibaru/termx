//! The configuration of a running termx: read once at start, read again
//! whenever its files change, and never lost to a bad edit.
//!
//! - **Hot reload.** A thread checks `config.toml` and the theme files in
//!   use every [`POLL_INTERVAL`], by their content. A change is read once
//!   the files have stayed the same for [`DEBOUNCE`], so that an editor
//!   that saves in several writes is read once, complete. Polling one small
//!   file costs nothing, sees an editor that saves by renaming a new file
//!   over the old one, and works on every file system.
//! - **Last good.** A file with an error is not used: the configuration in
//!   effect stays the one of the last good read (the defaults if there was
//!   none), and the snapshot carries the errors, so that the window can
//!   show them. A `WARN` record says so, with where the first error is and
//!   never what the file says.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Serialize;

use super::edit::{self, Applied, Caller, PatchError, PatchOp};
use super::files::read_bounded;
use super::keys::Platform;
use super::load::{Effective, load, load_text};
use super::paths::ConfigPaths;
use super::validate::{Diagnostic, Severity};
use tracing::{info, warn};

/// How often the files are checked.
pub const POLL_INTERVAL: Duration = Duration::from_millis(250);

/// How long the files must stay the same before a change is read.
pub const DEBOUNCE: Duration = Duration::from_millis(150);

/// How long `config.toml` must stay empty, or missing, after it had
/// options before that is read. Editors and tools that save by truncating
/// the file and writing it again, or by deleting it and creating it again,
/// can leave it empty for a while; reading it then would apply the
/// defaults for a moment.
pub const EMPTY_GRACE: Duration = Duration::from_secs(2);

/// The longest [`ConfigService::shutdown`] waits for the watcher thread.
pub const SHUTDOWN_WAIT: Duration = Duration::from_secs(1);

/// The configuration, and what is wrong with its files.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// What is in effect: the last good read.
    pub effective: Arc<Effective>,
    /// The errors of the latest read, which was then not used. Empty when
    /// it was.
    pub errors: Vec<Diagnostic>,
    /// The warnings of the latest read.
    pub warnings: Vec<Diagnostic>,
    /// The keys `config.toml` sets, dotted, in the last good read.
    pub set_keys: Vec<String>,
    /// Whether `config.toml` exists.
    pub file_exists: bool,
    /// Counts the reads that changed something.
    pub generation: u64,
    /// Whether a preview ([`ConfigService::preview`]) is shown: the
    /// configuration in effect is the file with changes that are not
    /// written.
    pub previewing: bool,
}

type Listener = Box<dyn Fn(&Snapshot) + Send + Sync>;

struct State {
    snapshot: Snapshot,
    /// The content the latest read saw.
    fingerprint: u64,
    files: Vec<PathBuf>,
    stopped: bool,
    /// The changes shown over the file and not written, if any, and who
    /// asked for them.
    preview: Option<(Vec<PatchOp>, Caller)>,
    /// Whether `config.toml` had something in it at the latest read.
    had_content: bool,
}

struct Shared {
    paths: ConfigPaths,
    platform: Platform,
    state: Mutex<State>,
    wake: Condvar,
    listeners: Mutex<Vec<Listener>>,
    /// One change at a time.
    writing: Mutex<()>,
}

/// The configuration of a running termx. Cheap to clone.
#[derive(Clone)]
pub struct ConfigService {
    shared: Arc<Shared>,
    thread: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl std::fmt::Debug for ConfigService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfigService")
            .field("dir", &self.shared.paths.dir())
            .finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the files hold now, as one number, and whether the first of them
/// (`config.toml`) is missing or empty. Read as termx reads them: a file
/// that is not a regular file, or too large, is its error.
fn fingerprint(files: &[PathBuf]) -> (u64, bool) {
    let mut hasher = DefaultHasher::new();
    let mut blank = false;
    for (index, file) in files.iter().enumerate() {
        file.hash(&mut hasher);
        match read_bounded(file) {
            Ok(text) => {
                if index == 0 {
                    blank = text.as_deref().is_none_or(|text| text.trim().is_empty());
                }
                text.hash(&mut hasher);
            }
            Err(error) => error.to_string().hash(&mut hasher),
        }
    }
    (hasher.finish(), blank)
}

/// The dotted keys `text` sets.
fn set_keys(text: &str) -> Vec<String> {
    fn walk(table: &dyn toml_edit::TableLike, path: &str, depth: usize, out: &mut Vec<String>) {
        for (key, item) in table.iter() {
            let full = super::validate::join(path, key);
            match item.as_table_like() {
                Some(inner) if depth == 0 => walk(inner, &full, depth + 1, out),
                _ => out.push(full),
            }
        }
    }
    let mut out = Vec::new();
    if let Ok(doc) = text.parse::<toml_edit::DocumentMut>() {
        walk(doc.as_table(), "", 0, &mut out);
    }
    // A deprecated key sets the keys that replaced it.
    for (old, new_keys) in super::schema::DEPRECATED_KEYS {
        if out.iter().any(|key| key == old) {
            for key in *new_keys {
                if !out.iter().any(|set| set == key) {
                    out.push((*key).to_owned());
                }
            }
        }
    }
    out
}

/// Decides when a change of the files is read: once they have stayed the
/// same for the debounce.
#[derive(Debug, Clone)]
pub struct Debouncer {
    debounce: Duration,
    /// The content seen last, and since when.
    seen: Option<(u64, Instant)>,
}

impl Debouncer {
    /// A debouncer that waits `debounce`.
    #[must_use]
    pub fn new(debounce: Duration) -> Self {
        Self {
            debounce,
            seen: None,
        }
    }

    /// Takes in what the files hold at `now`, `read` being what the last
    /// read saw. Returns whether to read them now.
    pub fn observe(&mut self, current: u64, read: u64, now: Instant) -> bool {
        self.observe_waiting(current, read, now, self.debounce)
    }

    /// [`observe`](Self::observe), waiting `wait` instead of the debounce:
    /// [`EMPTY_GRACE`] for a file that was emptied.
    pub fn observe_waiting(
        &mut self,
        current: u64,
        read: u64,
        now: Instant,
        wait: Duration,
    ) -> bool {
        if current == read {
            self.seen = None;
            return false;
        }
        match self.seen {
            Some((seen, since)) if seen == current => {
                if now.duration_since(since) >= wait {
                    self.seen = None;
                    true
                } else {
                    false
                }
            }
            _ => {
                self.seen = Some((current, now));
                wait.is_zero()
            }
        }
    }
}

impl ConfigService {
    /// Reads the configuration in `paths` for `platform`. Never fails: a
    /// missing file is the defaults, an invalid one the defaults with its
    /// errors.
    #[must_use]
    pub fn open(paths: ConfigPaths, platform: Platform) -> Self {
        let defaults = Snapshot {
            effective: Arc::new(Effective::defaults(platform)),
            errors: Vec::new(),
            warnings: Vec::new(),
            set_keys: Vec::new(),
            file_exists: false,
            generation: 0,
            previewing: false,
        };
        let service = Self {
            shared: Arc::new(Shared {
                paths,
                platform,
                state: Mutex::new(State {
                    snapshot: defaults,
                    fingerprint: 0,
                    files: Vec::new(),
                    stopped: false,
                    preview: None,
                    had_content: false,
                }),
                wake: Condvar::new(),
                listeners: Mutex::new(Vec::new()),
                writing: Mutex::new(()),
            }),
            thread: Arc::new(Mutex::new(None)),
        };
        service.reload();
        service
    }

    /// The folder of the configuration.
    #[must_use]
    pub fn paths(&self) -> &ConfigPaths {
        &self.shared.paths
    }

    /// The platform the key bindings are resolved for.
    #[must_use]
    pub fn platform(&self) -> Platform {
        self.shared.platform
    }

    /// The configuration now.
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        lock(&self.shared.state).snapshot.clone()
    }

    /// Calls `listener` with every new snapshot, on the thread that read it.
    pub fn subscribe(&self, listener: impl Fn(&Snapshot) + Send + Sync + 'static) {
        lock(&self.shared.listeners).push(Box::new(listener));
    }

    /// Reads the files again now, and tells the listeners if anything
    /// changed. Returns the snapshot.
    pub fn reload(&self) -> Snapshot {
        let preview = lock(&self.shared.state).preview.clone();
        let read = read_bounded(&self.shared.paths.file()).ok().flatten();
        let shown = preview.as_ref().and_then(|(ops, caller)| {
            // A preview the file no longer takes (it was edited meanwhile)
            // ends: the file wins.
            edit::checked_text(
                &self.shared.paths,
                read.as_deref().unwrap_or(""),
                ops,
                self.shared.platform,
                *caller,
            )
            .ok()
        });
        let previewing = shown.is_some();
        if preview.is_some() && !previewing {
            lock(&self.shared.state).preview = None;
        }
        let outcome = match &shown {
            Some(text) => load_text(&self.shared.paths, Some(text), self.shared.platform),
            None => load(&self.shared.paths, self.shared.platform),
        };
        let read_exists = read.is_some();
        let had_content = read.as_deref().is_some_and(|text| !text.trim().is_empty());
        let text = read.unwrap_or_default();
        let print = fingerprint(&outcome.files);
        let (errors, warnings): (Vec<Diagnostic>, Vec<Diagnostic>) = outcome
            .diagnostics
            .into_iter()
            .partition(|d| d.severity == Severity::Error);
        let changed;
        let snapshot = {
            let mut state = lock(&self.shared.state);
            state.fingerprint = print.0;
            state.files.clone_from(&outcome.files);
            state.had_content = had_content;
            let previous = &state.snapshot;
            let mut next = previous.clone();
            if let Some(effective) = outcome.effective {
                next.effective = Arc::new(effective);
                next.set_keys = set_keys(&text);
            }
            next.errors = errors;
            next.warnings = warnings;
            next.file_exists = if previewing {
                read_exists
            } else {
                outcome.file_exists
            };
            next.previewing = previewing;
            changed = *next.effective != *previous.effective
                || next.errors != previous.errors
                || next.warnings != previous.warnings
                || next.set_keys != previous.set_keys
                || next.file_exists != previous.file_exists
                || next.previewing != previous.previewing;
            if changed {
                next.generation = previous.generation + 1;
                state.snapshot = next;
            }
            state.snapshot.clone()
        };
        if changed {
            log_outcome(&snapshot);
            for listener in lock(&self.shared.listeners).iter() {
                listener(&snapshot);
            }
        }
        snapshot
    }

    /// Applies `ops` to `config.toml`, then reads it again.
    ///
    /// # Errors
    ///
    /// See [`edit::apply_patch`]: nothing is written then.
    pub fn apply(
        &self,
        ops: &[PatchOp],
        caller: Caller,
    ) -> Result<(Applied, Snapshot), PatchError> {
        let applied = {
            let _writing = lock(&self.shared.writing);
            edit::apply_patch(&self.shared.paths, ops, self.shared.platform, caller)?
        };
        // What is written is what is shown.
        lock(&self.shared.state).preview = None;
        let keys: Vec<&str> = ops.iter().map(PatchOp::key).collect();
        info!(keys = ?keys, caller = ?caller, created = applied.created, "configuration changed from termx");
        Ok((applied, self.reload()))
    }

    /// Shows the configuration as if `ops` were applied to the file, without
    /// writing anything: a theme tried out, for instance. The listeners get
    /// it as any other change; [`end_preview`](Self::end_preview), a change
    /// written with [`apply`](Self::apply), or an edit of the file that no
    /// longer takes `ops` ends it. A new preview replaces the previous one.
    ///
    /// # Errors
    ///
    /// The problems the file would have with `ops`: nothing is shown then.
    pub fn preview(&self, ops: &[PatchOp], caller: Caller) -> Result<Snapshot, Vec<Diagnostic>> {
        let text = read_bounded(&self.shared.paths.file())
            .ok()
            .flatten()
            .unwrap_or_default();
        edit::checked_text(&self.shared.paths, &text, ops, self.shared.platform, caller)?;
        lock(&self.shared.state).preview = Some((ops.to_vec(), caller));
        Ok(self.reload())
    }

    /// Ends a preview: the configuration is the file again.
    pub fn end_preview(&self) -> Snapshot {
        lock(&self.shared.state).preview = None;
        self.reload()
    }

    /// Creates `config.toml` with the commented default if it does not
    /// exist. Returns its path.
    ///
    /// # Errors
    ///
    /// When it cannot be written.
    pub fn ensure_file(&self) -> std::io::Result<PathBuf> {
        let path = self.shared.paths.file();
        let _writing = lock(&self.shared.writing);
        if !path.exists() {
            edit::write_atomic(&path, &super::default_file(self.shared.platform))?;
            drop(_writing);
            self.reload();
        }
        Ok(path)
    }

    /// Starts watching the files: every change is read once they have
    /// stayed the same for `debounce`.
    ///
    /// # Errors
    ///
    /// When the thread cannot be started.
    pub fn watch(&self, poll: Duration, debounce: Duration) -> std::io::Result<()> {
        let mut thread = lock(&self.thread);
        if thread.is_some() {
            return Ok(());
        }
        let service = self.clone();
        *thread = Some(
            std::thread::Builder::new()
                .name("termx-config-watch".to_owned())
                .spawn(move || service.watch_loop(poll, debounce))?,
        );
        Ok(())
    }

    fn watch_loop(&self, poll: Duration, debounce: Duration) {
        let mut debouncer = Debouncer::new(debounce);
        loop {
            let (files, read, had_content) = {
                let state = lock(&self.shared.state);
                let (state, _) = self
                    .shared
                    .wake
                    .wait_timeout_while(state, poll, |state| !state.stopped)
                    .unwrap_or_else(PoisonError::into_inner);
                if state.stopped {
                    return;
                }
                (state.files.clone(), state.fingerprint, state.had_content)
            };
            let (current, blank) = fingerprint(&files);
            let wait = if blank && had_content {
                EMPTY_GRACE.max(debounce)
            } else {
                debounce
            };
            if debouncer.observe_waiting(current, read, Instant::now(), wait) {
                self.reload();
            }
        }
    }

    /// Stops watching. Waits for the thread, for at most
    /// [`SHUTDOWN_WAIT`]: a read of the files or a listener that does not
    /// return (a disk that does not answer) must not keep the application
    /// from quitting. Such a thread is left to end on its own.
    pub fn shutdown(&self) {
        lock(&self.shared.state).stopped = true;
        self.shared.wake.notify_all();
        let Some(thread) = lock(&self.thread).take() else {
            return;
        };
        let deadline = Instant::now() + SHUTDOWN_WAIT;
        while !thread.is_finished() {
            if Instant::now() >= deadline {
                warn!("the configuration watcher did not stop in time; it is left behind");
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = thread.join();
    }
}

fn log_outcome(snapshot: &Snapshot) {
    if let Some(first) = snapshot.errors.first() {
        // Where, and what kind: never the message, which can quote the file.
        warn!(
            errors = snapshot.errors.len(),
            file = %first.file,
            line = first.line,
            column = first.column,
            kind = ?first.kind,
            "the configuration has an error; the last good configuration stays in effect"
        );
    } else {
        info!(
            warnings = snapshot.warnings.len(),
            file_exists = snapshot.file_exists,
            "configuration read"
        );
    }
}

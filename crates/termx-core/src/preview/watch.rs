//! Telling the frontend when the file of an open preview changes, so that
//! it shows the file as Claude Code just wrote it.
//!
//! The folder of the file is watched, not the file: editors and tools save
//! by writing a new file and renaming it over the old one, which a watch
//! of the file itself would lose. Changes are debounced: a burst of writes
//! is one notification, [`DEBOUNCE`] after the last of them.
//!
//! At most [`MAX_WATCHES`] previews are watched at once; watching one more
//! stops watching the one watched longest. Each folder is watched once,
//! however many previews are in it, and no longer once none is.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use notify::{RecursiveMode, Watcher as _};

use crate::diagnostics::tracing::{debug, warn};

/// How long after the last change of a burst the preview is told.
pub const DEBOUNCE: Duration = Duration::from_millis(150);

/// Most previews watched at once.
pub const MAX_WATCHES: usize = 32;

/// What a token watches: a file in a folder, or a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Target {
    dir: PathBuf,
    name: Option<OsString>,
    since: Instant,
}

#[derive(Default)]
struct State {
    targets: HashMap<String, Target>,
    /// How many targets are in each watched folder.
    dirs: HashMap<PathBuf, usize>,
    /// The tokens to tell, and when.
    pending: HashMap<String, Instant>,
    stopped: bool,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

/// Watches the files of open previews. Dropping it stops everything.
pub struct Watcher {
    shared: Arc<Shared>,
    watcher: Mutex<Option<notify::RecommendedWatcher>>,
    debounce: Duration,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl std::fmt::Debug for Watcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watcher").finish_non_exhaustive()
    }
}

impl Watcher {
    /// A watcher that calls `on_change` with the token of a preview whose
    /// file changed, on a thread of its own, at most once per burst.
    #[must_use]
    pub fn new(on_change: impl Fn(&str) + Send + 'static) -> Self {
        Self::with_debounce(DEBOUNCE, on_change)
    }

    /// [`new`](Self::new) with another debounce time.
    #[must_use]
    pub fn with_debounce(debounce: Duration, on_change: impl Fn(&str) + Send + 'static) -> Self {
        Self::build(debounce, on_change, true)
    }

    fn build(debounce: Duration, on_change: impl Fn(&str) + Send + 'static, system: bool) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            wake: Condvar::new(),
        });
        let events = Arc::clone(&shared);
        let watcher = if system {
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| match event {
                Ok(event) => record(&events, &event, debounce),
                Err(error) => debug!(
                    error = %crate::diagnostics::redact::text(&error.to_string()),
                    "a file watch reported an error"
                ),
            })
            .map_err(|error| {
                warn!(
                    error = %crate::diagnostics::redact::text(&error.to_string()),
                    "files cannot be watched: previews will not refresh"
                );
            })
            .ok()
        } else {
            None
        };
        let debouncer = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("termx-preview-watch".to_owned())
            .spawn(move || deliver(&debouncer, &on_change))
            .ok();
        Self {
            shared,
            watcher: Mutex::new(watcher),
            debounce,
            thread,
        }
    }

    /// Starts telling about changes of `path` (a file, or a folder when
    /// `is_dir`) under `token`. Watching a token again changes nothing.
    ///
    /// # Errors
    ///
    /// When the system refuses to watch the folder.
    pub fn watch(&self, token: &str, path: &Path, is_dir: bool) -> notify::Result<Option<String>> {
        let (dir, name) = if is_dir {
            (path.to_owned(), None)
        } else {
            match (path.parent(), path.file_name()) {
                (Some(dir), Some(name)) => (dir.to_owned(), Some(name.to_owned())),
                _ => return Ok(None),
            }
        };
        // The count, the eviction and the insertion under one lock, so that
        // two watches at once can never go past the bound.
        let (evicted, released, first_in_dir) = {
            let mut state = lock(&self.shared.state);
            if state.targets.contains_key(token) {
                return Ok(None);
            }
            let mut evicted = None;
            let mut released = None;
            if state.targets.len() >= MAX_WATCHES
                && let Some(oldest) = state
                    .targets
                    .iter()
                    .min_by_key(|(_, target)| target.since)
                    .map(|(token, _)| token.clone())
            {
                released = remove_target(&mut state, &oldest);
                evicted = Some(oldest);
            }
            let first_in_dir = !state.dirs.contains_key(&dir);
            *state.dirs.entry(dir.clone()).or_insert(0) += 1;
            state.targets.insert(
                token.to_owned(),
                Target {
                    dir: dir.clone(),
                    name,
                    since: Instant::now(),
                },
            );
            (evicted, released, first_in_dir)
        };
        if let Some(watcher) = lock(&self.watcher).as_mut() {
            if let Some(released) = released.filter(|released| *released != dir) {
                let _ = watcher.unwatch(&released);
            }
            if first_in_dir && let Err(error) = watcher.watch(&dir, RecursiveMode::NonRecursive) {
                drop(remove_target(&mut lock(&self.shared.state), token));
                return Err(error);
            }
        }
        Ok(evicted)
    }

    /// Stops telling about `token`. Returns whether it was watched.
    pub fn unwatch(&self, token: &str) -> bool {
        let released = {
            let mut state = lock(&self.shared.state);
            if !state.targets.contains_key(token) {
                return false;
            }
            remove_target(&mut state, token)
        };
        if let Some(dir) = released
            && let Some(watcher) = lock(&self.watcher).as_mut()
        {
            // The folder may be gone already, which ended its watch.
            let _ = watcher.unwatch(&dir);
        }
        true
    }

    /// The tokens watched now.
    #[must_use]
    pub fn watched(&self) -> Vec<String> {
        lock(&self.shared.state).targets.keys().cloned().collect()
    }

    /// The folders watched now.
    #[must_use]
    pub fn watched_dirs(&self) -> Vec<PathBuf> {
        lock(&self.shared.state).dirs.keys().cloned().collect()
    }

    /// How long a burst of changes is waited out.
    #[must_use]
    pub fn debounce(&self) -> Duration {
        self.debounce
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        lock(&self.shared.state).stopped = true;
        self.shared.wake.notify_all();
        lock(&self.watcher).take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Removes the target of `token`, and returns its folder when no other
/// target is in it any more: that folder is to be unwatched.
fn remove_target(state: &mut State, token: &str) -> Option<PathBuf> {
    let target = state.targets.remove(token)?;
    state.pending.remove(token);
    let count = state.dirs.entry(target.dir.clone()).or_insert(1);
    *count -= 1;
    if *count == 0 {
        state.dirs.remove(&target.dir);
        Some(target.dir)
    } else {
        None
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Notes the tokens an event of the system concerns, to tell them once it
/// has been quiet for `debounce`.
fn record(shared: &Shared, event: &notify::Event, debounce: Duration) {
    if event.kind.is_access() {
        return;
    }
    let rescan = event.need_rescan();
    let mut state = lock(&shared.state);
    let due = Instant::now() + debounce;
    let mut touched = Vec::new();
    for (token, target) in &state.targets {
        let concerned = rescan || event.paths.iter().any(|path| concerns(target, path));
        if concerned {
            touched.push(token.clone());
        }
    }
    if touched.is_empty() {
        return;
    }
    for token in touched {
        state.pending.insert(token, due);
    }
    drop(state);
    shared.wake.notify_all();
}

/// Whether a change of `path` concerns `target`.
fn concerns(target: &Target, path: &Path) -> bool {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return false;
    };
    match &target.name {
        // A folder: anything in it, or the folder itself.
        None => same_path(dir, &target.dir) || same_path(path, &target.dir),
        Some(wanted) => same_name(name, wanted) && same_path(dir, &target.dir),
    }
}

/// Paths as the system reports them can differ from those that were
/// watched by case (macOS, Windows) or by a link on the way (`/var` and
/// `/private/var` on macOS).
fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    if cfg!(any(windows, target_os = "macos"))
        && a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    {
        return true;
    }
    // Resolved one part at a time, never following a link to a refused
    // place.
    match (super::guard::walk(a), super::guard::walk(b)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

fn same_name(a: &std::ffi::OsStr, b: &std::ffi::OsStr) -> bool {
    a == b
        || (cfg!(any(windows, target_os = "macos"))
            && a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase())
}

/// Tells each token whose burst is over, until the watcher stops.
fn deliver(shared: &Shared, on_change: &dyn Fn(&str)) {
    let mut state = lock(&shared.state);
    loop {
        if state.stopped {
            return;
        }
        let now = Instant::now();
        let due: Vec<String> = state
            .pending
            .iter()
            .filter(|(_, at)| **at <= now)
            .map(|(token, _)| token.clone())
            .collect();
        if !due.is_empty() {
            for token in &due {
                state.pending.remove(token);
            }
            drop(state);
            for token in &due {
                on_change(token);
            }
            state = lock(&shared.state);
            continue;
        }
        let next = state.pending.values().min().copied();
        state = match next {
            Some(at) => {
                shared
                    .wake
                    .wait_timeout(state, at.saturating_duration_since(now))
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .0
            }
            None => shared
                .wake
                .wait(state)
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn watcher(debounce: Duration) -> (Watcher, mpsc::Receiver<String>) {
        let (tx, rx) = mpsc::channel();
        let watcher = Watcher::with_debounce(debounce, move |token| {
            let _ = tx.send(token.to_owned());
        });
        (watcher, rx)
    }

    /// A watcher that the system tells nothing: only the events a test
    /// records reach it.
    fn detached(debounce: Duration) -> (Watcher, mpsc::Receiver<String>) {
        let (tx, rx) = mpsc::channel();
        let watcher = Watcher::build(
            debounce,
            move |token| {
                let _ = tx.send(token.to_owned());
            },
            false,
        );
        (watcher, rx)
    }

    fn event(path: &Path) -> notify::Event {
        notify::Event::new(notify::EventKind::Modify(notify::event::ModifyKind::Any))
            .add_path(path.to_owned())
    }

    #[test]
    fn a_burst_of_changes_is_told_once_after_it_ends() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.md");
        let debounce = Duration::from_millis(100);
        let (watcher, rx) = detached(debounce);
        watcher.watch("t1", &file, false).unwrap();

        // Changes quicker than the debounce: one notification, a debounce
        // after the last of them.
        let mut last = Instant::now();
        for _ in 0..10 {
            record(&watcher.shared, &event(&file), debounce);
            last = Instant::now();
            std::thread::sleep(Duration::from_millis(10));
        }
        let told = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(told, "t1");
        assert!(last.elapsed() + Duration::from_millis(5) >= debounce);
        std::thread::sleep(debounce * 3);
        assert!(rx.try_recv().is_err(), "told once");

        // A change after the burst is told again.
        record(&watcher.shared, &event(&file), debounce);
        assert_eq!(rx.recv_timeout(Duration::from_secs(10)).unwrap(), "t1");
    }

    #[test]
    fn other_files_of_the_folder_are_not_told() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.md");
        let (watcher, rx) = detached(Duration::from_millis(20));
        watcher.watch("t1", &file, false).unwrap();
        watcher.watch("dir", dir.path(), true).unwrap();

        record(
            &watcher.shared,
            &event(&dir.path().join("b.md")),
            Duration::from_millis(20),
        );

        assert_eq!(rx.recv_timeout(Duration::from_secs(10)).unwrap(), "dir");
        std::thread::sleep(Duration::from_millis(100));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_real_change_of_the_file_is_told() {
        let dir = tempfile::tempdir().unwrap();
        let dir_path = crate::workspace::project::normalize(dir.path());
        let file = dir_path.join("notes.md");
        std::fs::write(&file, b"before").unwrap();
        let (watcher, rx) = watcher(Duration::from_millis(50));
        watcher.watch("t1", &file, false).unwrap();
        // Some systems start watching a moment after they are asked.
        std::thread::sleep(Duration::from_millis(200));

        // As an editor saves: a new file renamed over the old one.
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut told = None;
        while told.is_none() && Instant::now() < deadline {
            let temporary = dir_path.join(".notes.md.tmp");
            std::fs::write(&temporary, b"after").unwrap();
            std::fs::rename(&temporary, &file).unwrap();
            told = rx.recv_timeout(Duration::from_secs(2)).ok();
        }
        assert_eq!(told.as_deref(), Some("t1"));
    }

    #[test]
    fn unwatching_releases_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.md");
        let b = dir.path().join("b.md");
        std::fs::write(&a, b"").unwrap();
        std::fs::write(&b, b"").unwrap();
        let (watcher, rx) = watcher(Duration::from_millis(20));
        watcher.watch("a", &a, false).unwrap();
        watcher.watch("b", &b, false).unwrap();
        assert_eq!(watcher.watched_dirs().len(), 1);

        assert!(watcher.unwatch("a"));
        assert_eq!(watcher.watched_dirs().len(), 1);
        assert!(watcher.unwatch("b"));
        assert!(!watcher.unwatch("b"));
        assert!(watcher.watched_dirs().is_empty());
        assert!(watcher.watched().is_empty());

        record(&watcher.shared, &event(&a), Duration::from_millis(20));
        std::thread::sleep(Duration::from_millis(100));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn the_number_of_watches_is_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let (watcher, _rx) = watcher(Duration::from_millis(20));
        let mut evicted = Vec::new();
        for i in 0..MAX_WATCHES + 5 {
            let file = dir.path().join(format!("{i}.md"));
            std::fs::write(&file, b"").unwrap();
            evicted.extend(watcher.watch(&format!("t{i}"), &file, false).unwrap());
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(
            evicted,
            ["t0", "t1", "t2", "t3", "t4"],
            "told which ones stopped"
        );
        let watched = watcher.watched();
        assert_eq!(watched.len(), MAX_WATCHES);
        assert!(!watched.contains(&"t0".to_owned()), "the oldest went");
        assert!(watched.contains(&format!("t{}", MAX_WATCHES + 4)));
    }

    #[test]
    fn dropping_the_watcher_stops_its_thread() {
        let (watcher, _rx) = watcher(Duration::from_millis(20));
        drop(watcher);
    }
}

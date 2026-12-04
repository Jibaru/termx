//! Links to files in the output of a session, and their read-only preview.
//!
//! A program prints a path (`src/main.rs:42:7`); the frontend finds it in
//! the terminal and asks [`Previews::resolve`] whether it names a file,
//! looking in the folders of the session. A path that exists comes back
//! with a token, which is all the frontend can name afterwards: to read the
//! file for its preview ([`Previews::read`]) or for the card shown on
//! hover ([`Previews::peek`]), to show an image ([`Previews::image`]) or a
//! PDF document ([`Previews::pdf`]), to see what changed in it
//! ([`Previews::file_diff`]), to open it in the user's editor
//! ([`Previews::open_external`]), and to be told when it changes
//! ([`Previews::watch`]).
//!
//! # What protects the files
//!
//! The webview can name no path: there is no command that reads a path it
//! gives. A token stands for one path, found from what a session printed,
//! in that session, and only while the session exists and for
//! [`GRANT_TTL`] after its last use (for ever while its preview is
//! watched). It is 128 bits from the random generator of the system.
//!
//! That is a protection against content shown in the webview, not
//! against the user: the paths are what the user's own programs printed,
//! so any file the user can read may be previewed, inside the home
//! directory or not, through symbolic links or not. A symbolic link is
//! resolved when the path is found, and the token stands for the file it
//! pointed to then; a path that resolves elsewhere later (a folder on the
//! way replaced by a link) is refused. Only regular files and folders are
//! resolved and read: never a device, a pipe or a socket, which could
//! block or never end. Reads are bounded ([`read::MAX_TEXT_BYTES`],
//! [`read::MAX_IMAGE_BYTES`], [`read::MAX_PDF_BYTES`],
//! [`read::MAX_ENTRIES`]). A path outside the folders of the session is
//! never read for the hover card ([`Previews::peek`]): only once the user
//! clicks it. On Windows, paths on
//! other machines (`\\server\share`) are never looked at: merely asking
//! for one sends the user's credentials to that machine.
//!
//! The webview can still ask to resolve any text it likes, as a session
//! would print it: it drives the terminals anyway, so it could print the
//! path itself. What the tokens rule out is a preview, or a rendered
//! Markdown file, that names files of its own choosing.
//!
//! # Never blocking
//!
//! Resolving only asks the system about paths (`stat`), never opens them,
//! and remembers the answers for [`RESOLVE_CACHE_TTL`]. A batch is at most
//! [`MAX_BATCH`] texts and stops after [`RESOLVE_BUDGET`]: what is left is
//! answered as not found, and not remembered. Callers run all of this on a
//! thread of their own, never on the thread of a window or a terminal.
//!
//! Nothing here logs the content of a file.

pub mod editor;
pub mod git;
mod grants;
pub mod guard;
pub mod language;
pub mod media;
pub mod parse;
pub mod program;
pub mod read;
pub mod watch;

use std::collections::HashMap;
use std::ffi::OsString;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;

pub use grants::{GRANT_TTL, GitChange, Grant, MAX_GRANTS, display_path, is_token};
pub use guard::{is_refused_path, is_sensitive};
pub use media::Dimensions;
pub use read::{DirEntry, EntryKind, Limits, Preview, PreviewKind, TextEncoding};

use crate::workspace::SessionKey;
use git::{ChangeStatus, FileDiff, Git, Unavailable};
use grants::Grants;
use language::ImageFormat;

/// Most texts resolved in one batch. The rest are answered as not found.
pub const MAX_BATCH: usize = 64;

/// Longest a batch of [`Previews::resolve`] works.
pub const RESOLVE_BUDGET: Duration = Duration::from_millis(250);

/// How long an answer of [`Previews::resolve`] is remembered, found or not.
pub const RESOLVE_CACHE_TTL: Duration = Duration::from_secs(3);

/// Most answers remembered.
const MAX_CACHED: usize = 4096;

/// How often the tokens of closed sessions are looked for.
const SWEEP_INTERVAL: Duration = Duration::from_secs(1);

/// What the card shown on hover reads ([`Previews::peek`]): enough text
/// for its first lines, and the first entries of a folder.
pub const PEEK_LIMITS: Limits = Limits {
    text_bytes: 32 * 1024,
    entries: 50,
};

/// Largest image the card shown on hover loads. A larger one shows its
/// size and dimensions only: the preview pane shows it.
pub const MAX_PEEK_IMAGE_BYTES: u64 = 10 * 1024 * 1024;

/// Most pixels of an image the card shown on hover loads: a small file
/// can decode to an image of gigabytes.
pub const MAX_PEEK_IMAGE_PIXELS: u64 = 40_000_000;

/// Largest SVG or AVIF the card shown on hover loads: their size in pixels
/// is not read from their header.
pub const MAX_PEEK_UNSIZED_IMAGE_BYTES: u64 = 1024 * 1024;

/// Why a preview cannot be given.
#[derive(Debug, thiserror::Error)]
pub enum PreviewError {
    /// The token is not, or no longer, valid: it expired, or its session
    /// was closed.
    #[error("This link has expired: open it again from the terminal.")]
    TokenExpired,
    /// The token was not given for this: another session, or not a token.
    #[error("termx cannot open this: {0}")]
    NotPermitted(&'static str),
    /// The file is gone.
    #[error("The file is not there any more.")]
    NotFound,
    /// The file is too large to be shown.
    #[error("The file is too large to preview ({size} bytes).")]
    TooLarge {
        /// Its size, in bytes.
        size: u64,
    },
    /// The system refused to read it.
    #[error("The file cannot be read: {0}")]
    Io(#[source] std::io::Error),
}

impl PreviewError {
    pub(crate) fn from_io(error: std::io::Error) -> Self {
        match error.kind() {
            std::io::ErrorKind::NotFound => Self::NotFound,
            _ => Self::Io(error),
        }
    }
}

/// The folders of a session that relative paths are looked for in, in
/// this order: where its program last said it is (OSC 7), where it was
/// started, the root of its working tree and the root of its project.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Places {
    /// The folder the program last reported (OSC 7).
    pub live_cwd: Option<PathBuf>,
    /// The folder the session was started in.
    pub cwd: Option<PathBuf>,
    /// The root of the working tree of the session's folder: the
    /// repository, linked worktree or submodule.
    pub work_tree: Option<PathBuf>,
    /// The root of the project of the session.
    pub project_root: Option<PathBuf>,
    /// The home directory, for `~`.
    pub home: Option<PathBuf>,
}

/// The folders, resolved once per batch.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Bases {
    /// Where relative paths are looked for, in order.
    search: Vec<PathBuf>,
    /// What paths are shown relative to.
    roots: Vec<PathBuf>,
    home: Option<PathBuf>,
}

impl Places {
    fn bases(&self) -> Bases {
        let existing = |path: &Option<PathBuf>| {
            path.as_deref()
                .and_then(guard::walk)
                .filter(|path| std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()))
        };
        let mut search: Vec<PathBuf> = Vec::new();
        for place in [
            &self.live_cwd,
            &self.cwd,
            &self.work_tree,
            &self.project_root,
        ] {
            if let Some(dir) = existing(place)
                && !search.contains(&dir)
            {
                search.push(dir);
            }
        }
        let roots = [&self.work_tree, &self.project_root]
            .into_iter()
            .filter_map(existing)
            .collect();
        Bases {
            search,
            roots,
            home: existing(&self.home),
        }
    }
}

/// What a found path is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FoundKind {
    /// A regular file.
    File,
    /// A folder.
    Directory,
}

/// A path that was found, with its token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resolved {
    /// The absolute path, symbolic links resolved.
    pub path: String,
    /// The path as it is shown: relative to the project, or with `~`.
    pub display_path: String,
    /// A file or a folder.
    pub kind: FoundKind,
    /// The path is outside the folders of the session, its working tree,
    /// its project and the home directory (`/etc/hosts`, `C:\Windows\...`,
    /// or a symbolic link that points out of the project). It can be
    /// previewed, but only on an explicit click and with a warning: a
    /// program or a repository should not be able to nudge the user into
    /// opening system files without noticing.
    pub outside: bool,
    /// The line the text pointed at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// The column the text pointed at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    /// What the frontend names the path with afterwards.
    pub token: String,
}

/// The answer for one text of [`Previews::resolve`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resolution {
    /// The text, as it was given.
    pub candidate: String,
    /// What it names, or `None` when it names nothing that exists.
    pub resolved: Option<Resolved>,
}

/// One changed file of [`RepoChanges`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    /// Its path relative to the root, with `/`.
    pub path: String,
    /// How it changed.
    pub status: ChangeStatus,
    /// Where it was renamed from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_path: Option<String>,
    /// For [`Previews::file_diff`] and [`Previews::read`].
    pub token: String,
}

/// What changed in the working tree of a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoChanges {
    /// Whether Git could tell. When not, [`reason`](Self::reason) says why.
    pub available: bool,
    /// Why not, for the user.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Why not, for the frontend.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason_kind: Option<Unavailable>,
    /// The root of the working tree. Empty when not available.
    pub root: String,
    /// The changed files.
    pub files: Vec<ChangedFile>,
    /// More files changed than are listed.
    pub truncated: bool,
}

impl RepoChanges {
    fn unavailable(why: Unavailable) -> Self {
        Self {
            available: false,
            reason: Some(why.message().to_owned()),
            reason_kind: Some(why),
            root: String::new(),
            files: Vec::new(),
            truncated: false,
        }
    }
}

/// How [`Previews::open_external`] opened a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Opened {
    /// In the editor of `editor.command` in the configuration.
    Editor,
    /// In Visual Studio Code, at the line.
    Vscode,
    /// With the application of the system.
    Default,
    /// Shown in the file manager: opening it would have run it.
    Revealed,
}

/// How the system is asked to open a path, for [`Previews::open_external`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SystemOpen {
    /// With its default application.
    Open,
    /// Selected in the file manager.
    Reveal,
}

/// Settings of [`Previews`].
pub struct PreviewConfig {
    /// How long an unused token lives.
    pub grant_ttl: Duration,
    /// What the address of an image starts with: the token follows.
    pub image_url_base: String,
    /// Whether a session still exists. Its tokens die with it.
    pub session_exists: Box<dyn Fn(&SessionKey) -> bool + Send + Sync>,
    /// Called with the token of a watched preview whose file changed.
    pub on_change: Box<dyn Fn(&str) + Send + Sync>,
    /// Called with the token of a preview that is no longer watched
    /// although nobody asked: one more was watched past the bound, or its
    /// session closed. The frontend says that it no longer follows the file.
    pub on_unwatched: Box<dyn Fn(&str) + Send + Sync>,
}

impl std::fmt::Debug for PreviewConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewConfig")
            .field("grant_ttl", &self.grant_ttl)
            .field("image_url_base", &self.image_url_base)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Found {
    path: PathBuf,
    kind: FoundKind,
    line: Option<u32>,
    column: Option<u32>,
}

type CacheKey = (SessionKey, u64, String);

/// The links and previews of the application. Thread-safe.
pub struct Previews {
    grants: Mutex<Grants>,
    cache: Mutex<HashMap<CacheKey, (Option<Found>, Instant)>>,
    watcher: watch::Watcher,
    image_url_base: String,
    session_exists: Box<dyn Fn(&SessionKey) -> bool + Send + Sync>,
    on_unwatched: Box<dyn Fn(&str) + Send + Sync>,
    search_path: Mutex<Option<OsString>>,
    /// Which VS Code to use instead of looking for one, in tests.
    editor: Mutex<Option<Option<PathBuf>>>,
    /// The editor of `editor.command` in the configuration: the program,
    /// then its arguments. Empty: VS Code, then the system.
    editor_command: Mutex<Vec<String>>,
    last_sweep: Mutex<Instant>,
}

impl std::fmt::Debug for Previews {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Previews").finish_non_exhaustive()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Previews {
    /// Starts the service, with its watcher.
    #[must_use]
    pub fn new(config: PreviewConfig) -> Self {
        let on_change = config.on_change;
        Self {
            grants: Mutex::new(Grants::new(config.grant_ttl, MAX_GRANTS)),
            cache: Mutex::new(HashMap::new()),
            watcher: watch::Watcher::new(move |token| on_change(token)),
            image_url_base: config.image_url_base,
            session_exists: config.session_exists,
            on_unwatched: config.on_unwatched,
            search_path: Mutex::new(std::env::var_os("PATH")),
            editor: Mutex::new(None),
            editor_command: Mutex::new(Vec::new()),
            last_sweep: Mutex::new(Instant::now()),
        }
    }

    /// Sets the `PATH` that `git` and `code` are looked for on: that of
    /// the user's login shell (see
    /// [`Shell::search_path`](crate::workspace::launch::Shell::search_path)).
    /// Until then, the `PATH` of termx.
    pub fn set_search_path(&self, search_path: Option<OsString>) {
        *lock(&self.search_path) = search_path;
    }

    /// Uses `vscode` as VS Code (`None`: as if it were not installed)
    /// instead of looking for it. For tests, which must never start the
    /// editor of whoever runs them.
    #[doc(hidden)]
    pub fn set_editor(&self, vscode: Option<PathBuf>) {
        *lock(&self.editor) = Some(vscode);
    }

    /// Opens files with `command` (`editor.command` of the configuration:
    /// a program and its arguments, with `{file}`, `{line}` and
    /// `{column}`). Empty: VS Code when it is installed, else the system.
    pub fn set_editor_command(&self, command: Vec<String>) {
        *lock(&self.editor_command) = command;
    }

    fn search_path(&self) -> Option<OsString> {
        lock(&self.search_path).clone()
    }

    /// Which of `candidates`, texts found in the output of `session`, name
    /// a file or a folder that exists, looked for in `places`. One answer
    /// per text, in order. See the [module documentation](self) for the
    /// limits.
    pub fn resolve(
        &self,
        session: &SessionKey,
        places: &Places,
        candidates: &[String],
    ) -> Vec<Resolution> {
        self.sweep();
        let started = Instant::now();
        let bases = places.bases();
        let fingerprint = {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            bases.hash(&mut hasher);
            hasher.finish()
        };
        let mut answers = Vec::with_capacity(candidates.len());
        for (index, candidate) in candidates.iter().enumerate() {
            let in_time = index < MAX_BATCH && started.elapsed() < RESOLVE_BUDGET;
            let found = if in_time {
                self.find_cached(session, fingerprint, candidate, &bases)
            } else {
                None
            };
            let resolved = found.map(|found| self.issue(session, &bases, found));
            answers.push(Resolution {
                candidate: candidate.clone(),
                resolved,
            });
        }
        answers
    }

    fn find_cached(
        &self,
        session: &SessionKey,
        fingerprint: u64,
        candidate: &str,
        bases: &Bases,
    ) -> Option<Found> {
        let key = (session.clone(), fingerprint, candidate.to_owned());
        let now = Instant::now();
        if let Some((found, at)) = lock(&self.cache).get(&key)
            && now.duration_since(*at) < RESOLVE_CACHE_TTL
        {
            return found.clone();
        }
        let found = find(candidate, bases);
        let mut cache = lock(&self.cache);
        if cache.len() >= MAX_CACHED {
            cache.retain(|_, (_, at)| now.duration_since(*at) < RESOLVE_CACHE_TTL);
            if cache.len() >= MAX_CACHED {
                cache.clear();
            }
        }
        cache.insert(key, (found.clone(), now));
        found
    }

    fn issue(&self, session: &SessionKey, bases: &Bases, found: Found) -> Resolved {
        let roots: Vec<&Path> = bases.roots.iter().map(PathBuf::as_path).collect();
        let shown = display_path(&found.path, &roots, bases.home.as_deref());
        let outside = guard::is_sensitive(&found.path, bases.home.as_deref())
            || !bases
                .search
                .iter()
                .chain(&bases.roots)
                .chain(&bases.home)
                .any(|root| found.path.starts_with(root));
        let token = lock(&self.grants).issue(
            Grant {
                session: session.clone(),
                path: found.path.clone(),
                display_path: shown.clone(),
                git: None,
                identity: guard::FileId::of_path(&found.path),
                outside,
            },
            Instant::now(),
        );
        Resolved {
            path: found.path.to_string_lossy().into_owned(),
            display_path: shown,
            kind: found.kind,
            outside,
            line: found.line,
            column: found.column,
            token,
        }
    }

    /// The grant behind `token`, if it is valid, and for `session` when
    /// one is given.
    ///
    /// # Errors
    ///
    /// [`PreviewError::TokenExpired`] for a token that expired or whose
    /// session is gone, [`PreviewError::NotPermitted`] for one of another
    /// session or a text that is no token.
    pub fn grant(&self, token: &str, session: Option<&SessionKey>) -> Result<Grant, PreviewError> {
        if !is_token(token) {
            return Err(PreviewError::NotPermitted("this is not a link termx gave"));
        }
        self.sweep();
        let grant = lock(&self.grants)
            .use_token(token, Instant::now())
            .ok_or(PreviewError::TokenExpired)?;
        if is_refused_path(&grant.path) {
            return Err(PreviewError::NotPermitted(
                "termx never reads devices or other machines",
            ));
        }
        if !(self.session_exists)(&grant.session) {
            self.forget(token);
            return Err(PreviewError::TokenExpired);
        }
        if let Some(session) = session
            && *session != grant.session
        {
            return Err(PreviewError::NotPermitted(
                "this link belongs to another session",
            ));
        }
        Ok(grant)
    }

    fn forget(&self, token: &str) {
        lock(&self.grants).remove(token);
        if self.watcher.unwatch(token) {
            (self.on_unwatched)(token);
        }
    }

    /// Removes the tokens of closed sessions and those that expired, at
    /// most once per second, and stops watching them.
    fn sweep(&self) {
        {
            let mut last = lock(&self.last_sweep);
            if last.elapsed() < SWEEP_INTERVAL {
                return;
            }
            *last = Instant::now();
        }
        let gone = {
            let mut grants = lock(&self.grants);
            let mut gone = grants.retain_sessions(|key| (self.session_exists)(key));
            gone.extend(grants.expire(Instant::now()));
            gone
        };
        for token in gone {
            if self.watcher.unwatch(&token) {
                (self.on_unwatched)(&token);
            }
        }
    }

    /// The preview of the path behind `token`.
    ///
    /// # Errors
    ///
    /// [`PreviewError`] when the token is not valid, or the path cannot be
    /// read.
    pub fn read(&self, token: &str, session: Option<&SessionKey>) -> Result<Preview, PreviewError> {
        let grant = self.grant(token, session)?;
        let outcome = read::read(
            &grant.path,
            grant.display_path,
            grant.identity,
            Limits::FULL,
        )?;
        let mut preview = outcome.preview;
        if outcome.image.is_some() {
            preview.image_url = Some(self.image_url(token, preview.modified_at));
        }
        Ok(preview)
    }

    /// What the card shown when the pointer rests on a link says about the
    /// path behind `token`: the preview of [`read`](Self::read), cut to
    /// [`PEEK_LIMITS`]. An image is given an address only up to
    /// [`MAX_PEEK_IMAGE_BYTES`] and [`MAX_PEEK_IMAGE_PIXELS`]; past them
    /// it is [`truncated`](Preview::truncated), and the card shows its size.
    ///
    /// # Errors
    ///
    /// As [`read`](Self::read), and [`PreviewError::NotPermitted`] for a
    /// path outside the folders of its session: such a path is shown only
    /// on a click, never on hover.
    pub fn peek(&self, token: &str, session: Option<&SessionKey>) -> Result<Preview, PreviewError> {
        let grant = self.grant(token, session)?;
        if grant.outside {
            return Err(PreviewError::NotPermitted(
                "a file outside the project is shown only when you click it",
            ));
        }
        let outcome = read::read(&grant.path, grant.display_path, grant.identity, PEEK_LIMITS)?;
        let mut preview = outcome.preview;
        if let Some(format) = outcome.image {
            let small = match preview.dimensions {
                Some(size) => {
                    preview.size_bytes <= MAX_PEEK_IMAGE_BYTES
                        && size.pixels() <= MAX_PEEK_IMAGE_PIXELS
                }
                // An SVG and an AVIF say their size late or not at all: only
                // a small file. Any other image whose size its header did not
                // give (a frame header past the bytes read, a broken header)
                // could decode to anything: never.
                None => {
                    matches!(format, ImageFormat::Svg | ImageFormat::Avif)
                        && preview.size_bytes <= MAX_PEEK_UNSIZED_IMAGE_BYTES
                }
            };
            if small {
                preview.image_url = Some(self.image_url(token, preview.modified_at));
            } else {
                preview.truncated = true;
            }
        }
        Ok(preview)
    }

    fn image_url(&self, token: &str, modified_at: u64) -> String {
        format!("{}{token}?v={modified_at}", self.image_url_base)
    }

    /// The bytes of the PDF document behind `token`, for the webview to
    /// draw. With `session`, only a token of that session. A path outside
    /// the folders of the session (or a secret) is served only with
    /// `allow_outside`: the preview pane, after a click on it, which shows
    /// a warning; never the card shown on hover.
    ///
    /// # Errors
    ///
    /// [`PreviewError`] when the token is not valid, the path is outside and
    /// `allow_outside` is not set, the path is not a PDF document (by its
    /// name and its bytes), or it is larger than [`read::MAX_PDF_BYTES`].
    pub fn pdf(
        &self,
        token: &str,
        session: Option<&SessionKey>,
        allow_outside: bool,
    ) -> Result<Vec<u8>, PreviewError> {
        let grant = self.grant(token, session)?;
        if grant.outside && !allow_outside {
            return Err(PreviewError::NotPermitted(
                "a file outside the project is shown only when you click it",
            ));
        }
        read::read_pdf(&grant.path, grant.identity)
    }

    /// The bytes and the media type of the image behind `token`, for the
    /// webview to show.
    ///
    /// # Errors
    ///
    /// [`PreviewError`] when the token is not valid, or the path is not an
    /// image that can be shown.
    pub fn image(&self, token: &str) -> Result<(Vec<u8>, &'static str), PreviewError> {
        let grant = self.grant(token, None)?;
        let (bytes, format) = read::read_image(&grant.path, grant.identity)?;
        Ok((bytes, format.mime()))
    }

    /// What changed in the file behind `token` since the last commit.
    ///
    /// # Errors
    ///
    /// [`PreviewError`] when the token is not valid. When Git cannot tell,
    /// the diff says why instead.
    pub fn file_diff(
        &self,
        token: &str,
        session: Option<&SessionKey>,
    ) -> Result<FileDiff, PreviewError> {
        let grant = self.grant(token, session)?;
        let Some(git) = Git::find(self.search_path().as_deref()) else {
            return Ok(FileDiff::unavailable(Unavailable::GitMissing));
        };
        if let Some(change) = &grant.git {
            return Ok(git.file_diff(
                &change.root,
                &change.relative,
                change.old_relative.as_deref(),
            ));
        }
        if is_dir(&grant.path) {
            return Ok(FileDiff::unavailable(Unavailable::Directory));
        }
        let Some(dir) = grant.path.parent().filter(|dir| is_dir(dir)) else {
            return Ok(FileDiff::unavailable(Unavailable::NotARepository));
        };
        let root = match git.work_tree(dir) {
            Ok(root) => root,
            Err(why) => return Ok(FileDiff::unavailable(why)),
        };
        let Some(relative) = relative_to(&grant.path, &root) else {
            return Ok(FileDiff::unavailable(Unavailable::NotARepository));
        };
        Ok(git.file_diff(&root, &relative, None))
    }

    /// The changed files of the working tree `places` of `session` is in.
    #[must_use]
    pub fn repo_changes(&self, session: &SessionKey, places: &Places) -> RepoChanges {
        self.sweep();
        let Some(git) = Git::find(self.search_path().as_deref()) else {
            return RepoChanges::unavailable(Unavailable::GitMissing);
        };
        let folder = [&places.live_cwd, &places.cwd]
            .into_iter()
            .flatten()
            .filter_map(|folder| guard::walk(folder))
            .find(|folder| is_dir(folder));
        let Some(folder) = folder else {
            return RepoChanges::unavailable(Unavailable::NotARepository);
        };
        let root = match git.work_tree(&folder) {
            Ok(root) => root,
            Err(why) => return RepoChanges::unavailable(why),
        };
        let changes = match git.changes(&root, &[]) {
            Ok(changes) => changes,
            Err(why) => return RepoChanges::unavailable(why),
        };
        let now = Instant::now();
        let mut grants = lock(&self.grants);
        let files = changes
            .files
            .into_iter()
            .map(|change| {
                let path = root.join(&change.path);
                let identity = guard::walk(&path)
                    .filter(|walked| *walked == path)
                    .and_then(|walked| guard::FileId::of_path(&walked));
                // In the working tree of the session, but maybe a secret.
                let outside = guard::is_sensitive(&path, places.home.as_deref());
                let token = grants.issue(
                    Grant {
                        session: session.clone(),
                        path,
                        identity,
                        outside,
                        display_path: change.path.clone(),
                        git: Some(GitChange {
                            root: root.clone(),
                            relative: change.path.clone(),
                            old_relative: change.old_path.clone(),
                        }),
                    },
                    now,
                );
                ChangedFile {
                    path: change.path,
                    status: change.status,
                    old_path: change.old_path,
                    token,
                }
            })
            .collect();
        RepoChanges {
            available: true,
            reason: None,
            reason_kind: None,
            root: root.to_string_lossy().into_owned(),
            files,
            truncated: changes.truncated,
        }
    }

    /// Opens the path behind `token` in the editor of the configuration
    /// ([`set_editor_command`](Self::set_editor_command)) when one is set
    /// and can be started, else in VS Code at `line` and `column`, or
    /// with `system` when VS Code is not installed: with its application
    /// ([`SystemOpen::Open`]), or selected in the file manager when opening
    /// it would run it ([`SystemOpen::Reveal`]).
    ///
    /// # Errors
    ///
    /// [`PreviewError`] when the token is not valid, the path is gone, or
    /// nothing could open it.
    pub fn open_external(
        &self,
        token: &str,
        session: Option<&SessionKey>,
        line: Option<u32>,
        column: Option<u32>,
        system: impl FnOnce(&Path, SystemOpen) -> std::io::Result<()>,
    ) -> Result<Opened, PreviewError> {
        let grant = self.grant(token, session)?;
        if guard::walk(&grant.path).as_deref() != Some(grant.path.as_path()) {
            return Err(PreviewError::NotPermitted(
                "the file was moved or replaced since its link was found",
            ));
        }
        let metadata = std::fs::symlink_metadata(&grant.path).map_err(PreviewError::from_io)?;
        if !metadata.is_file() && !metadata.is_dir() {
            return Err(PreviewError::NotPermitted(
                "termx only opens regular files and folders",
            ));
        }
        let search_path = self.search_path();
        let command = lock(&self.editor_command).clone();
        if !command.is_empty() {
            match editor::configured(&command, &grant.path, line, column, search_path.as_deref()) {
                Some((program, args)) => {
                    match editor::start(&program, &args, search_path.as_deref()) {
                        Ok(()) => return Ok(Opened::Editor),
                        Err(error) => crate::diagnostics::tracing::warn!(
                            error = %error,
                            "the editor of the configuration could not be started; opening another way"
                        ),
                    }
                }
                None => crate::diagnostics::tracing::warn!(
                    "the editor of the configuration was not found; opening another way"
                ),
            }
        }
        let chosen = lock(&self.editor).clone();
        let vscode = chosen.unwrap_or_else(|| {
            editor::find_vscode(search_path.as_deref(), std::env::home_dir().as_deref())
        });
        match editor::opening(
            vscode.as_deref(),
            &grant.path,
            metadata.is_dir(),
            line,
            column,
        ) {
            editor::Opening::VsCode { program, args } => {
                match editor::start(&program, &args, search_path.as_deref()) {
                    Ok(()) => return Ok(Opened::Vscode),
                    Err(error) => {
                        crate::diagnostics::tracing::warn!(
                            error = %error,
                            "visual studio code could not be started; opening with the system"
                        );
                    }
                }
                let how = if editor::is_risky_to_open(&grant.path, metadata.is_dir()) {
                    SystemOpen::Reveal
                } else {
                    SystemOpen::Open
                };
                open_with_system(&grant.path, how, system)
            }
            editor::Opening::Default => open_with_system(&grant.path, SystemOpen::Open, system),
            editor::Opening::Reveal => open_with_system(&grant.path, SystemOpen::Reveal, system),
        }
    }

    /// Starts telling about changes of the path behind `token`, through
    /// the `on_change` of the configuration. The token does not expire
    /// while it is watched.
    ///
    /// # Errors
    ///
    /// [`PreviewError`] when the token is not valid, or the system refuses
    /// to watch the folder.
    pub fn watch(&self, token: &str, session: Option<&SessionKey>) -> Result<(), PreviewError> {
        let grant = self.grant(token, session)?;
        if guard::walk(&grant.path).as_deref() != Some(grant.path.as_path()) && grant.git.is_none()
        {
            return Err(PreviewError::NotPermitted(
                "the file was moved or replaced since its link was found",
            ));
        }
        let is_dir = is_dir(&grant.path);
        let evicted = self
            .watcher
            .watch(token, &grant.path, is_dir)
            .map_err(|error| PreviewError::Io(std::io::Error::other(error.to_string())))?;
        {
            let mut grants = lock(&self.grants);
            grants.set_watched(token, true, Instant::now());
            if let Some(evicted) = &evicted {
                grants.set_watched(evicted, false, Instant::now());
            }
        }
        if let Some(evicted) = evicted {
            (self.on_unwatched)(&evicted);
        }
        Ok(())
    }

    /// Stops telling about `token`. Not an error when it was not watched
    /// or is no longer valid.
    pub fn unwatch(&self, token: &str) {
        self.watcher.unwatch(token);
        lock(&self.grants).set_watched(token, false, Instant::now());
    }

    /// The tokens watched now.
    #[must_use]
    pub fn watched(&self) -> Vec<String> {
        self.watcher.watched()
    }
}

fn open_with_system(
    path: &Path,
    how: SystemOpen,
    system: impl FnOnce(&Path, SystemOpen) -> std::io::Result<()>,
) -> Result<Opened, PreviewError> {
    system(path, how).map_err(PreviewError::Io)?;
    Ok(match how {
        SystemOpen::Open => Opened::Default,
        SystemOpen::Reveal => Opened::Revealed,
    })
}

/// Whether `path`, a resolved path, is a folder. Follows no link.
fn is_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
}

/// `path` relative to `root`, with `/` between its parts, as Git takes it.
fn relative_to(path: &Path, root: &Path) -> Option<String> {
    let rest = path.strip_prefix(root).ok()?;
    let parts: Vec<String> = rest
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The first path `raw` may name that exists in `bases`.
fn find(raw: &str, bases: &Bases) -> Option<Found> {
    parse::parse(raw).into_iter().find_map(|candidate| {
        let (path, kind) = locate(&candidate.path, bases)?;
        Some(Found {
            path,
            kind,
            line: candidate.line,
            column: candidate.column,
        })
    })
}

/// Where `text`, a path as printed, is: absolute, under the home directory
/// for `~`, else in the first of the folders it exists in.
fn locate(text: &str, bases: &Bases) -> Option<(PathBuf, FoundKind)> {
    if is_refused_path(Path::new(text)) {
        return None;
    }
    let path = if text == "~" {
        bases.home.clone()?
    } else if let Some(rest) = text
        .strip_prefix("~/")
        .or_else(|| cfg!(windows).then(|| text.strip_prefix("~\\")).flatten())
    {
        bases.home.as_ref()?.join(rest)
    } else {
        PathBuf::from(text)
    };
    if path.is_absolute() {
        return examine(&path);
    }
    if path.has_root()
        || matches!(
            path.components().next(),
            Some(std::path::Component::Prefix(_))
        )
    {
        // `\x` and `C:x` are relative to a drive, not to a folder.
        return None;
    }
    bases
        .search
        .iter()
        .find_map(|base| examine(&base.join(&path)))
}

/// What `path` is, if it is a regular file or a folder: its path resolved
/// by [`guard::walk`], which never lets the system follow a link to a
/// refused place, and its kind.
fn examine(path: &Path) -> Option<(PathBuf, FoundKind)> {
    let resolved = guard::walk(path)?;
    let metadata = std::fs::symlink_metadata(&resolved).ok()?;
    let kind = if metadata.is_file() {
        FoundKind::File
    } else if metadata.is_dir() {
        FoundKind::Directory
    } else {
        return None;
    };
    Some((resolved, kind))
}

#[cfg(test)]
mod tests;

//! What changed in a repository, from the `git` the user has installed.
//!
//! # Why `git` itself
//!
//! termx reads the branch from the metadata of Git directly (see
//! [`project`](crate::workspace::project)), but a diff needs the index, the
//! objects (packed and compressed), rename detection, `.gitattributes`,
//! `core.autocrlf` and the rules of worktrees and submodules. The `git`
//! the user runs already does all of that exactly as they expect, costs
//! nothing in the size of termx, and is fast on large repositories (it
//! uses the untracked cache and the split index the user set up). A
//! library would add megabytes (`gix`) or a C build and the GPL with the
//! linking exception (`git2`), for answers that could differ from the
//! user's `git status`. Claude Code needs `git`, so it is there where
//! termx is used; without it the views say so instead of failing.
//!
//! # How it is run
//!
//! Found on the `PATH` of the user's login shell, never through a shell,
//! with the arguments as data, nothing on its input, a timeout, and a cap
//! on what is read of its output (see [`program::run`]).
//!
//! A repository can name programs in its configuration, and a folder the
//! user previews may come from anywhere (an archive with its `.git`). So
//! `git` is run such that **a repository can never make it run a program,
//! nor connect anywhere**:
//!
//! - every filter the configuration defines is turned off from the command
//!   line (`-c filter.<name>.clean=` and `smudge`, `process`, `required`),
//!   which wins over every file, included ones; Git LFS is turned off with
//!   them, and its pointer files are compared as text;
//! - `core.fsmonitor`, `core.hooksPath`, `diff.external`, the pager,
//!   external diff programs and text conversion filters are off;
//! - no transport is allowed (`protocol.allow=never`), lazy fetching of a
//!   partial clone is off (`GIT_NO_LAZY_FETCH=1`), and `core.sshCommand`,
//!   `core.askPass` and the credential helpers are emptied;
//! - no `GIT_*` variable of termx's environment reaches it (they could
//!   name a repository, a configuration or a program), nor `SSH_ASKPASS`,
//!   `PAGER` or an editor;
//! - the work trees of submodules are not looked into
//!   (`--ignore-submodules=dirty`): `git` would run there under their own
//!   configuration. A file inside a submodule is diffed in the submodule,
//!   with its filters turned off the same way.
//!
//! It also never takes the lock of the index (`GIT_OPTIONAL_LOCKS=0`) from
//! a `git` the user runs at the same time, and reads path specifications
//! literally, so that a name with `*` in it is only that name.
//!
//! Nothing of what `git` prints is logged.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde::Serialize;

use super::program::{self, Output, RunError};
use super::read::{self, MAX_TEXT_BYTES};

/// Longest a `git` command may take.
pub const GIT_TIMEOUT: Duration = Duration::from_secs(10);

/// Most of a diff that is read. Past that it is cut and marked truncated.
pub const MAX_DIFF_BYTES: u64 = 2 * 1024 * 1024;

/// Most lines of a diff that are kept.
pub const MAX_DIFF_LINES: usize = 20_000;

/// Most of the output of `git status` that is read.
pub const MAX_STATUS_BYTES: u64 = 8 * 1024 * 1024;

/// Most changed files that are listed.
pub const MAX_CHANGES: usize = 5000;

/// Why there is no diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Unavailable {
    /// `git` is not installed, or not on the `PATH` of the user's shell.
    GitMissing,
    /// The file or the folder is in no repository.
    NotARepository,
    /// The path is a folder: only files have a diff.
    Directory,
    /// `git` did not answer in time.
    TimedOut,
    /// `git` failed: the repository is not the user's (`safe.directory`),
    /// or is broken.
    Failed,
    /// The repository names a place on another machine (its alternates,
    /// an included configuration file, its Git directory...), or more
    /// filters than termx can turn off: termx does not run `git` there.
    UnsafeRepository,
}

impl Unavailable {
    /// What to tell the user.
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::GitMissing => "Git is not installed, or termx cannot find it on your PATH.",
            Self::NotARepository => "This is not in a Git repository.",
            Self::Directory => "A folder has no diff of its own.",
            Self::TimedOut => "Git did not answer in time.",
            Self::Failed => "Git could not read this repository.",
            Self::UnsafeRepository => {
                "termx won't run git in this repository because it points outside to a network location."
            }
        }
    }
}

/// What kind of line of a diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LineKind {
    /// The same on both sides.
    Context,
    /// Only in the new version.
    Add,
    /// Only in the old version.
    Del,
}

/// One line of a hunk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    /// What it is.
    pub kind: LineKind,
    /// Its number in the old version, for context and removed lines.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_line: Option<u32>,
    /// Its number in the new version, for context and added lines.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_line: Option<u32>,
    /// The text, without its line ending (`\r\n` included).
    pub text: String,
}

/// One hunk of a diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hunk {
    /// Its header: `@@ -1,3 +1,4 @@ fn main`.
    pub header: String,
    /// Its lines.
    pub lines: Vec<DiffLine>,
}

/// The changes of a file against the last commit: what is staged and what
/// is not, together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDiff {
    /// Whether there is a diff to show. When not, [`reason`](Self::reason)
    /// says why.
    pub available: bool,
    /// Why not, for the user.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Why not, for the frontend.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason_kind: Option<Unavailable>,
    /// What changed. Empty when nothing did.
    pub hunks: Vec<Hunk>,
    /// The diff is longer than what is shown.
    pub truncated: bool,
    /// The file is binary: Git shows no lines for it.
    pub binary: bool,
    /// The status of the file, when it changed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<ChangeStatus>,
}

impl FileDiff {
    pub(crate) fn unavailable(why: Unavailable) -> Self {
        Self {
            available: false,
            reason: Some(why.message().to_owned()),
            reason_kind: Some(why),
            hunks: Vec::new(),
            truncated: false,
            binary: false,
            status: None,
        }
    }
}

/// How a file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeStatus {
    /// Its content or its mode changed.
    Modified,
    /// It is new in the index.
    Added,
    /// It was removed.
    Deleted,
    /// It was moved, maybe with changes.
    Renamed,
    /// Git does not track it.
    Untracked,
}

/// One changed file, as `git status` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// Its path relative to the root of the working tree, with `/`.
    pub path: String,
    /// How it changed.
    pub status: ChangeStatus,
    /// Where it was renamed from.
    pub old_path: Option<String>,
}

/// The changed files of a working tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changes {
    /// The root of the working tree.
    pub root: PathBuf,
    /// The files, in the order of `git status`.
    pub files: Vec<Change>,
    /// More files changed than [`MAX_CHANGES`].
    pub truncated: bool,
}

/// Runs the user's `git`.
#[derive(Debug, Clone)]
pub struct Git {
    program: PathBuf,
    path_value: Option<OsString>,
    /// The `-c` options that turn off the filters of the repository being
    /// looked at: see [`Git::in_repository`].
    overrides: Vec<OsString>,
}

/// The options given to every `git`, which command-line `-c` makes win
/// over every configuration file, included ones (`include.path`,
/// `includeIf`) too.
const HARDENING: &[&str] = &[
    "--no-pager",
    "-c",
    "core.quotepath=off",
    "-c",
    "color.ui=never",
    // A program the repository names, run by `status` and `diff`.
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "diff.external=",
    "-c",
    "core.pager=",
    // No network: no transport at all (a partial clone would fetch what
    // it misses), no SSH command, no credential or password helper.
    "-c",
    "protocol.allow=never",
    "-c",
    "core.sshCommand=",
    "-c",
    "core.askPass=",
    "-c",
    "credential.helper=",
];

/// Variables of the environment of termx that are not passed on to `git`,
/// besides every `GIT_*`: they choose programs or a repository.
const REMOVED_VARIABLES: &[&str] = &["SSH_ASKPASS", "PAGER", "EDITOR", "VISUAL"];

impl Git {
    /// The `git` on `search_path`, if there is one.
    #[must_use]
    pub fn find(search_path: Option<&OsStr>) -> Option<Self> {
        let program = program::find_program("git", search_path)?;
        Some(Self {
            program,
            path_value: program::path_value(search_path),
            overrides: Vec::new(),
        })
    }

    /// This `git`, for the working tree `root`, with every filter its
    /// configuration defines (`filter.<name>.clean`, `smudge`, `process`,
    /// from any file, included ones too) turned off: a repository can name
    /// a program there and mark every file with it in `.gitattributes` or
    /// `.git/info/attributes`, which `status` and `diff` would run. That
    /// also turns off Git LFS: its pointer files are compared as text.
    ///
    /// # Errors
    ///
    /// When the configuration cannot be read, or names a filter that
    /// cannot be turned off from the command line.
    pub fn in_repository(&self, root: &Path) -> Result<Self, Unavailable> {
        self.check_repository(root)?;
        let output = self.run(
            root,
            &[
                OsStr::new("config"),
                OsStr::new("--show-scope"),
                OsStr::new("-z"),
                OsStr::new("--get-regexp"),
                OsStr::new(r"^filter\."),
            ],
            1024 * 1024,
        )?;
        if output.truncated {
            return Err(Unavailable::Failed);
        }
        let names = filter_names(&output.stdout)?;
        if names.len() > MAX_FILTERS {
            // Each takes four options: past this, the command line of
            // Windows (32 KiB) could not hold them.
            return Err(Unavailable::UnsafeRepository);
        }
        let mut overrides = Vec::new();
        for name in names {
            for setting in ["clean=", "smudge=", "process=", "required=false"] {
                overrides.push(OsString::from("-c"));
                overrides.push(OsString::from(format!("filter.{name}.{setting}")));
            }
        }
        Ok(Self {
            overrides,
            ..self.clone()
        })
    }

    fn command(&self, dir: &Path) -> Command {
        let mut command = Command::new(&self.program);
        for (name, _) in std::env::vars_os() {
            if name
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("GIT_")
            {
                command.env_remove(&name);
            }
        }
        for name in REMOVED_VARIABLES {
            command.env_remove(name);
        }
        command
            .current_dir(dir)
            .args(HARDENING)
            .args(&self.overrides)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_LITERAL_PATHSPECS", "1")
            .env("GIT_NO_LAZY_FETCH", "1")
            .env("LC_ALL", "C");
        if let Some(path) = &self.path_value {
            command.env("PATH", path);
        }
        command
    }

    fn run(&self, dir: &Path, args: &[&OsStr], limit: u64) -> Result<Output, Unavailable> {
        let mut command = self.command(dir);
        command.args(args);
        match program::run(command, GIT_TIMEOUT, limit) {
            Ok(output) => Ok(output),
            Err(RunError::TimedOut) => Err(Unavailable::TimedOut),
            Err(RunError::Spawn(error)) if error.kind() == std::io::ErrorKind::NotFound => {
                Err(Unavailable::GitMissing)
            }
            // The command line too long (thousands of filters), no memory...
            Err(RunError::Spawn(_)) => Err(Unavailable::Failed),
        }
    }

    /// Refuses the repository `dir` is in when it names a place on another
    /// machine, before `git` is run there: `git` would open it to read it.
    /// What is checked, without `git` and then with `git config
    /// --no-includes` (which reads no included file):
    ///
    /// - the `.git` of the working tree, and the `gitdir:` of a `.git`
    ///   file (a linked worktree, a submodule);
    /// - `commondir`, and `objects/info/alternates`, alternates of the
    ///   alternates included;
    /// - `include.path` and `includeIf.*.path`, in every configuration
    ///   file and in every file they include, and `core.attributesFile`,
    ///   `core.excludesFile`, `core.worktree` and `core.hooksPath`.
    ///
    /// # Errors
    ///
    /// [`Unavailable::UnsafeRepository`] when one of them is refused by
    /// [`is_refused_path`](super::guard::is_refused_path), or leads to a
    /// refused place through a link.
    pub fn check_repository(&self, dir: &Path) -> Result<(), Unavailable> {
        let Some(git_dir) = find_git_dir(dir)? else {
            return Ok(());
        };
        let common = match read_small(&git_dir.join("commondir"))? {
            Some(text) => checked(&join_text(&git_dir, text.trim()))?.unwrap_or(git_dir.clone()),
            None => git_dir.clone(),
        };
        check_alternates(&common.join("objects"), 0)?;
        if common != git_dir {
            check_alternates(&git_dir.join("objects"), 0)?;
        }
        // Each file on its own (`--file`), so that `git` sets up no
        // repository (which would follow `core.worktree`) to read them;
        // the user's own files from outside any repository.
        let mut seen = 0;
        let outside = std::env::temp_dir();
        let mut files = vec![common.join("config"), common.join("config.worktree")];
        if common != git_dir {
            files.push(git_dir.join("config"));
            files.push(git_dir.join("config.worktree"));
        }
        for file in files {
            if let Some(file) = checked(&file)? {
                let output = self.run(
                    &outside,
                    &config_query(ConfigSource::File(&file)),
                    1024 * 1024,
                )?;
                self.check_config_paths(dir, &output.stdout, &mut seen)?;
            }
        }
        for scope in ["--global", "--system"] {
            let output = self.run(
                &outside,
                &config_query(ConfigSource::Scope(scope)),
                1024 * 1024,
            )?;
            self.check_config_paths(&outside, &output.stdout, &mut seen)?;
        }
        Ok(())
    }

    fn check_config_paths(
        &self,
        dir: &Path,
        output: &[u8],
        seen: &mut usize,
    ) -> Result<(), Unavailable> {
        let fields: Vec<&[u8]> = output.split(|&b| b == 0).collect();
        for pair in fields.chunks(2) {
            let [origin, entry] = pair else { continue };
            let origin = String::from_utf8_lossy(origin);
            let entry = String::from_utf8_lossy(entry);
            let Some((key, value)) = entry.split_once('\n') else {
                continue;
            };
            let value = value.trim();
            if value.is_empty() || value.starts_with("%(prefix)/") {
                continue;
            }
            // Only what files say: the command line is termx's own.
            let Some(file) = origin
                .strip_prefix("file:")
                .map(|file| join_text(dir, file))
            else {
                continue;
            };
            let file = Some(file);
            let base = match (&file, key.starts_with("include")) {
                (Some(file), true) => file.parent().map_or_else(|| dir.to_owned(), Path::to_owned),
                _ => dir.to_owned(),
            };
            let path = match value.strip_prefix("~/") {
                Some(rest) => match std::env::home_dir() {
                    Some(home) => home.join(rest),
                    None => continue,
                },
                None => join_text(&base, value),
            };
            let Some(path) = checked(&path)? else {
                continue;
            };
            if key.starts_with("include") && path.is_file() {
                *seen += 1;
                if *seen > MAX_INCLUDES {
                    return Err(Unavailable::UnsafeRepository);
                }
                let included = self.run(
                    &std::env::temp_dir(),
                    &config_query(ConfigSource::File(&path)),
                    1024 * 1024,
                )?;
                self.check_config_paths(dir, &included.stdout, seen)?;
            }
        }
        Ok(())
    }

    /// The root of the working tree `dir` is in: the repository, linked
    /// worktree or submodule.
    ///
    /// # Errors
    ///
    /// [`Unavailable::NotARepository`] outside one.
    pub fn work_tree(&self, dir: &Path) -> Result<PathBuf, Unavailable> {
        self.check_repository(dir)?;
        let output = self.run(
            dir,
            &[OsStr::new("rev-parse"), OsStr::new("--show-toplevel")],
            64 * 1024,
        )?;
        if !output.success {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(if stderr.contains("not a git repository") {
                Unavailable::NotARepository
            } else {
                Unavailable::Failed
            });
        }
        let text = String::from_utf8_lossy(&output.stdout);
        let root = text.trim_end_matches(['\r', '\n']);
        if root.is_empty() {
            // Inside the `.git` folder, or a bare repository.
            return Err(Unavailable::NotARepository);
        }
        // `core.worktree` can name any folder: it is resolved like any
        // other path, and refused when it leads to another machine.
        super::guard::walk(Path::new(root)).ok_or(Unavailable::Failed)
    }

    /// What to compare with: `HEAD`, or the empty tree in a repository
    /// with no commit yet.
    fn base(&self, root: &Path) -> Result<String, Unavailable> {
        let head = self.run(
            root,
            &[
                OsStr::new("rev-parse"),
                OsStr::new("--verify"),
                OsStr::new("-q"),
                OsStr::new("HEAD^{commit}"),
            ],
            1024,
        )?;
        if head.success {
            return Ok("HEAD".to_owned());
        }
        let empty = self.run(
            root,
            &[
                OsStr::new("hash-object"),
                OsStr::new("-t"),
                OsStr::new("tree"),
                OsStr::new("--stdin"),
            ],
            1024,
        )?;
        let hash = String::from_utf8_lossy(&empty.stdout).trim().to_owned();
        if !empty.success || hash.is_empty() {
            return Err(Unavailable::Failed);
        }
        Ok(hash)
    }

    /// The changed files of the working tree `root`.
    ///
    /// # Errors
    ///
    /// [`Unavailable`] when `git` cannot tell.
    pub fn changes(&self, root: &Path, paths: &[&str]) -> Result<Changes, Unavailable> {
        self.in_repository(root)?.changes_here(root, paths)
    }

    fn changes_here(&self, root: &Path, paths: &[&str]) -> Result<Changes, Unavailable> {
        let mut args: Vec<&OsStr> = [
            "status",
            "--porcelain=v2",
            "-z",
            "--untracked-files=all",
            "--find-renames",
            // Not the work trees of submodules: `git` would run there with
            // their own configuration, and its filters.
            "--ignore-submodules=dirty",
        ]
        .iter()
        .map(OsStr::new)
        .collect();
        if !paths.is_empty() {
            args.push(OsStr::new("--"));
            args.extend(paths.iter().map(OsStr::new));
        }
        let output = self.run(root, &args, MAX_STATUS_BYTES)?;
        if !output.success && !output.truncated {
            return Err(Unavailable::Failed);
        }
        let (files, truncated) = parse_status(&output.stdout, MAX_CHANGES);
        Ok(Changes {
            root: root.to_owned(),
            files,
            truncated: truncated || output.truncated,
        })
    }

    /// The diff of the file `relative` in the working tree `root` against
    /// the last commit, staged and unstaged changes together.
    #[must_use]
    pub fn file_diff(&self, root: &Path, relative: &str, old_relative: Option<&str>) -> FileDiff {
        match self.try_file_diff(root, relative, old_relative) {
            Ok(diff) => diff,
            Err(why) => FileDiff::unavailable(why),
        }
    }

    fn try_file_diff(
        &self,
        root: &Path,
        relative: &str,
        old_relative: Option<&str>,
    ) -> Result<FileDiff, Unavailable> {
        let git = self.in_repository(root)?;
        let mut paths = vec![relative];
        paths.extend(old_relative);
        let changes = git.changes_here(root, &paths)?;
        let status = changes
            .files
            .iter()
            .find(|change| change.path == relative)
            .or_else(|| changes.files.first());
        let Some(change) = status else {
            return Ok(FileDiff {
                available: true,
                reason: None,
                reason_kind: None,
                hunks: Vec::new(),
                truncated: false,
                binary: false,
                status: None,
            });
        };
        if change.status == ChangeStatus::Untracked {
            let mut diff = untracked_diff(&root.join(relative));
            diff.status = Some(ChangeStatus::Untracked);
            return Ok(diff);
        }
        let status = change.status;
        let old = change.old_path.clone().or(old_relative.map(str::to_owned));
        let base = git.base(root)?;
        let words = [
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--find-renames",
            "--ignore-submodules=dirty",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            base.as_str(),
            "--",
            relative,
        ];
        let mut args: Vec<&OsStr> = words.iter().map(OsStr::new).collect();
        if let Some(old) = &old {
            args.push(OsStr::new(old.as_str()));
        }
        let output = git.run(root, &args, MAX_DIFF_BYTES)?;
        if !output.success && !output.truncated {
            return Err(Unavailable::Failed);
        }
        let mut diff = parse_diff(&output.stdout, MAX_DIFF_LINES);
        diff.truncated |= output.truncated;
        diff.status = Some(status);
        Ok(diff)
    }
}

/// Most filters turned off; a repository with more is refused.
pub const MAX_FILTERS: usize = 200;

/// Most configuration files included, all of them together, that are
/// checked; a repository with more is refused.
const MAX_INCLUDES: usize = 64;

/// Where [`config_query`] reads.
enum ConfigSource<'a> {
    /// One file.
    File(&'a Path),
    /// `--global` or `--system`.
    Scope(&'static str),
}

/// The configuration that names files: what `git config --no-includes
/// --show-origin -z --get-regexp` is asked, of one file or one scope.
fn config_query<'a>(source: ConfigSource<'a>) -> Vec<&'a OsStr> {
    let mut args = vec![OsStr::new("config"), OsStr::new("--no-includes")];
    match source {
        ConfigSource::File(file) => {
            args.push(OsStr::new("--file"));
            args.push(file.as_os_str());
        }
        ConfigSource::Scope(scope) => args.push(OsStr::new(scope)),
    }
    args.extend(
        [
            "--show-origin",
            "-z",
            "--get-regexp",
            r"^(include\.path|includeif\..*\.path|core\.(attributesfile|excludesfile|worktree|hookspath))$",
        ]
        .map(OsStr::new),
    );
    args
}

/// `text`, a path as Git stores it, relative to `base` unless absolute.
fn join_text(base: &Path, text: &str) -> PathBuf {
    let text = text.trim().trim_matches('"');
    let path = Path::new(text);
    if path.is_absolute() || path.has_root() {
        path.to_owned()
    } else {
        base.join(path)
    }
}

/// `path`, resolved, when it exists; `None` when it does not.
///
/// # Errors
///
/// [`Unavailable::UnsafeRepository`] when it is, or leads to, a refused
/// place.
fn checked(path: &Path) -> Result<Option<PathBuf>, Unavailable> {
    use super::guard::{Walked, resolve};
    if super::guard::is_refused_path(path) {
        return Err(Unavailable::UnsafeRepository);
    }
    match resolve(path) {
        Walked::Found(path) => Ok(Some(path)),
        Walked::Missing => Ok(None),
        Walked::Refused => Err(Unavailable::UnsafeRepository),
    }
}

/// Most of a small file of Git (`.git`, `commondir`, `alternates`) that
/// is read. A larger one is refused: what it names past that would not be
/// checked.
const MAX_SMALL_FILE: u64 = 64 * 1024;

/// The regular file `path`, if it is one.
///
/// # Errors
///
/// [`Unavailable::UnsafeRepository`] when it leads to a refused place or
/// is larger than [`MAX_SMALL_FILE`].
fn read_small(path: &Path) -> Result<Option<String>, Unavailable> {
    let Some(path) = checked(path)? else {
        return Ok(None);
    };
    let Ok(metadata) = std::fs::symlink_metadata(&path) else {
        return Ok(None);
    };
    if !metadata.is_file() {
        return Ok(None);
    }
    if metadata.len() > MAX_SMALL_FILE {
        return Err(Unavailable::UnsafeRepository);
    }
    let bytes = std::fs::read(&path).map_err(|_| Unavailable::Failed)?;
    Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
}

/// The Git directory of the working tree `dir` is in, as `git` would find
/// it: the first `.git` above it, a folder or a file naming one.
fn find_git_dir(dir: &Path) -> Result<Option<PathBuf>, Unavailable> {
    for folder in dir.ancestors() {
        let dot_git = folder.join(".git");
        let Some(found) = checked(&dot_git)? else {
            continue;
        };
        if found.is_dir() {
            return Ok(Some(found));
        }
        let Some(text) = read_small(&found)? else {
            continue;
        };
        let Some(target) = text.trim().strip_prefix("gitdir:") else {
            continue;
        };
        return checked(&join_text(folder, target.trim()));
    }
    Ok(None)
}

/// Checks the alternates of the object store `objects`, and theirs, to the
/// depth `git` follows them.
fn check_alternates(objects: &Path, depth: usize) -> Result<(), Unavailable> {
    if depth > 5 {
        return Ok(());
    }
    let Some(text) = read_small(&objects.join("info").join("alternates"))? else {
        return Ok(());
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(alternate) = checked(&join_text(objects, line))? {
            check_alternates(&alternate, depth + 1)?;
        }
    }
    Ok(())
}

/// The names of the filters in the output of
/// `git config --show-scope -z --get-regexp '^filter\.'`: entries of
/// `<scope> NUL <key> LF <value> NUL`.
///
/// # Errors
///
/// [`Unavailable::Failed`] for a name `-c` cannot carry (with `=` in it).
fn filter_names(output: &[u8]) -> Result<std::collections::BTreeSet<String>, Unavailable> {
    let mut names = std::collections::BTreeSet::new();
    for entry in output.split(|&b| b == 0) {
        let text = String::from_utf8_lossy(entry);
        let key = text.split('\n').next().unwrap_or_default();
        let Some(rest) = key.strip_prefix("filter.") else {
            continue;
        };
        let Some((name, _)) = rest.rsplit_once('.') else {
            continue;
        };
        if name.contains('=') || name.is_empty() {
            return Err(Unavailable::Failed);
        }
        names.insert(name.to_owned());
    }
    Ok(names)
}

/// The diff of a file Git does not track: all of it, added.
fn untracked_diff(path: &Path) -> FileDiff {
    let mut diff = FileDiff {
        available: true,
        reason: None,
        reason_kind: None,
        hunks: Vec::new(),
        truncated: false,
        binary: false,
        status: None,
    };
    let Ok((file, metadata)) = read::open_regular(path, None) else {
        return diff;
    };
    let mut bytes = Vec::new();
    let _ = std::io::Read::read_to_end(
        &mut std::io::Read::take(file, MAX_TEXT_BYTES + 1),
        &mut bytes,
    );
    let cut = bytes.len() as u64 > MAX_TEXT_BYTES || metadata.len() > MAX_TEXT_BYTES;
    bytes.truncate(usize::try_from(MAX_TEXT_BYTES).unwrap_or(usize::MAX));
    let Some(decoded) = read::decode(&bytes, cut) else {
        diff.binary = true;
        return diff;
    };
    let mut lines = Vec::new();
    for (index, text) in decoded.text.lines().enumerate() {
        if lines.len() == MAX_DIFF_LINES {
            diff.truncated = true;
            break;
        }
        lines.push(DiffLine {
            kind: LineKind::Add,
            old_line: None,
            new_line: u32::try_from(index + 1).ok(),
            text: text.trim_end_matches('\r').to_owned(),
        });
    }
    diff.truncated |= cut;
    if !lines.is_empty() {
        diff.hunks.push(Hunk {
            header: format!("@@ -0,0 +1,{} @@", lines.len()),
            lines,
        });
    }
    diff
}

/// Reads the output of `git status --porcelain=v2 -z`. Returns at most
/// `limit` files, and whether there were more.
fn parse_status(output: &[u8], limit: usize) -> (Vec<Change>, bool) {
    let mut files = Vec::new();
    let mut fields = output.split(|&b| b == 0);
    while let Some(field) = fields.next() {
        let entry = String::from_utf8_lossy(field);
        let mut parts = entry.splitn(2, ' ');
        let (Some(kind), Some(rest)) = (parts.next(), parts.next()) else {
            continue;
        };
        let change = match kind {
            "1" => after_fields(rest, 7).map(|(xy, path)| Change {
                status: status_of(xy),
                path: path.to_owned(),
                old_path: None,
            }),
            "2" => after_fields(rest, 8).map(|(_, path)| Change {
                status: ChangeStatus::Renamed,
                path: path.to_owned(),
                old_path: fields
                    .next()
                    .map(|old| String::from_utf8_lossy(old).into_owned()),
            }),
            "u" => after_fields(rest, 9).map(|(_, path)| Change {
                status: ChangeStatus::Modified,
                path: path.to_owned(),
                old_path: None,
            }),
            "?" => Some(Change {
                status: ChangeStatus::Untracked,
                path: rest.to_owned(),
                old_path: None,
            }),
            _ => None,
        };
        if let Some(change) = change {
            if files.len() == limit {
                return (files, true);
            }
            files.push(change);
        }
    }
    (files, false)
}

/// Skips `count` space-separated fields of an entry of `git status`, and
/// returns the first (`XY`) and what follows them: the path, which may
/// contain spaces.
fn after_fields(rest: &str, count: usize) -> Option<(&str, &str)> {
    let mut parts = rest.splitn(count + 1, ' ');
    let xy = parts.next()?;
    let path = parts.nth(count - 1)?;
    (!path.is_empty()).then_some((xy, path))
}

/// How a file changed, from the `XY` of `git status` (index, then working
/// tree).
fn status_of(xy: &str) -> ChangeStatus {
    let mut letters = xy.chars();
    let (x, y) = (letters.next().unwrap_or('.'), letters.next().unwrap_or('.'));
    if x == 'D' || y == 'D' {
        ChangeStatus::Deleted
    } else if x == 'A' || y == 'A' {
        ChangeStatus::Added
    } else {
        ChangeStatus::Modified
    }
}

/// Reads a unified diff as `git diff` prints it, keeping at most `limit`
/// lines.
fn parse_diff(output: &[u8], limit: usize) -> FileDiff {
    let mut diff = FileDiff {
        available: true,
        reason: None,
        reason_kind: None,
        hunks: Vec::new(),
        truncated: false,
        binary: false,
        status: None,
    };
    let mut old_line = 0u32;
    let mut new_line = 0u32;
    let mut count = 0usize;
    let mut in_hunk = false;
    for raw in output.split(|&b| b == b'\n') {
        let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
        if raw.starts_with(b"diff --git ") {
            in_hunk = false;
            continue;
        }
        if !in_hunk {
            if raw.starts_with(b"Binary files ") || raw.starts_with(b"GIT binary patch") {
                diff.binary = true;
            }
            if !raw.starts_with(b"@@ ") {
                continue;
            }
        }
        if raw.starts_with(b"@@ ") {
            let header = String::from_utf8_lossy(raw).into_owned();
            let Some((old_start, new_start)) = hunk_starts(&header) else {
                in_hunk = false;
                continue;
            };
            old_line = old_start;
            new_line = new_start;
            in_hunk = true;
            diff.hunks.push(Hunk {
                header,
                lines: Vec::new(),
            });
            continue;
        }
        let Some(hunk) = diff.hunks.last_mut() else {
            continue;
        };
        let (kind, text) = match raw.first() {
            Some(b' ') => (LineKind::Context, &raw[1..]),
            Some(b'+') => (LineKind::Add, &raw[1..]),
            Some(b'-') => (LineKind::Del, &raw[1..]),
            // `\ No newline at end of file`.
            Some(b'\\') => continue,
            // The empty piece after the last line ending.
            None => continue,
            Some(_) => {
                in_hunk = false;
                continue;
            }
        };
        if count == limit {
            diff.truncated = true;
            break;
        }
        count += 1;
        let (old, new) = match kind {
            LineKind::Context => (Some(old_line), Some(new_line)),
            LineKind::Add => (None, Some(new_line)),
            LineKind::Del => (Some(old_line), None),
        };
        if old.is_some() {
            old_line = old_line.saturating_add(1);
        }
        if new.is_some() {
            new_line = new_line.saturating_add(1);
        }
        hunk.lines.push(DiffLine {
            kind,
            old_line: old,
            new_line: new,
            text: String::from_utf8_lossy(text)
                .trim_end_matches('\r')
                .to_owned(),
        });
    }
    diff
}

/// The first old and new line numbers of a hunk header
/// (`@@ -12,3 +14,5 @@`).
fn hunk_starts(header: &str) -> Option<(u32, u32)> {
    let mut parts = header.split(' ');
    parts.next()?;
    let old = parts.next()?.strip_prefix('-')?;
    let new = parts.next()?.strip_prefix('+')?;
    let start = |range: &str| range.split(',').next()?.parse::<u32>().ok();
    Some((start(old)?, start(new)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unified_diffs_are_read_into_hunks() {
        let output = b"diff --git a/x.txt b/x.txt\n\
index 1..2 100644\n\
--- a/x.txt\n\
+++ b/x.txt\n\
@@ -1,3 +1,3 @@ fn main\n \
one\n\
-two\r\n\
+deux\r\n \
three\n\
\\ No newline at end of file\n\
@@ -10 +10,2 @@\n\
+ten\n \
eleven\n";
        let diff = parse_diff(output, 100);
        assert!(!diff.binary && !diff.truncated);
        assert_eq!(diff.hunks.len(), 2);
        assert_eq!(diff.hunks[0].header, "@@ -1,3 +1,3 @@ fn main");
        let lines: Vec<_> = diff.hunks[0]
            .lines
            .iter()
            .map(|l| (l.kind, l.old_line, l.new_line, l.text.as_str()))
            .collect();
        assert_eq!(
            lines,
            [
                (LineKind::Context, Some(1), Some(1), "one"),
                (LineKind::Del, Some(2), None, "two"),
                (LineKind::Add, None, Some(2), "deux"),
                (LineKind::Context, Some(3), Some(3), "three"),
            ]
        );
        assert_eq!(diff.hunks[1].lines[0].new_line, Some(10));
        assert_eq!(diff.hunks[1].lines[1].old_line, Some(10));
        assert_eq!(diff.hunks[1].lines[1].new_line, Some(11));
    }

    #[test]
    fn long_diffs_are_cut() {
        let mut output = b"@@ -1,100 +1,100 @@\n".to_vec();
        for i in 0..100 {
            output.extend_from_slice(format!("+line {i}\n").as_bytes());
        }
        let diff = parse_diff(&output, 10);
        assert!(diff.truncated);
        assert_eq!(diff.hunks[0].lines.len(), 10);
    }

    #[test]
    fn binary_diffs_have_no_lines() {
        let diff = parse_diff(
            b"diff --git a/x.png b/x.png\nindex 1..2\nBinary files a/x.png and b/x.png differ\n",
            100,
        );
        assert!(diff.binary);
        assert!(diff.hunks.is_empty());
    }

    #[test]
    fn statuses_are_read_from_the_porcelain_format() {
        let output = b"1 .M N... 100644 100644 100644 abc abc src/main.rs\0\
1 A. N... 000000 100644 100644 000 abc new file.txt\0\
1 .D N... 100644 100644 000000 abc abc gone.txt\0\
2 R. N... 100644 100644 100644 abc abc R100 to.txt\0from.txt\0\
u UU N... 100644 100644 100644 100644 a b c conflict.txt\0\
? untracked dir/x.md\0\
1 .M S.M. 160000 160000 160000 abc abc sub\0";
        let (files, truncated) = parse_status(output, 100);
        assert!(!truncated);
        let got: Vec<_> = files
            .iter()
            .map(|c| (c.path.as_str(), c.status, c.old_path.as_deref()))
            .collect();
        assert_eq!(
            got,
            [
                ("src/main.rs", ChangeStatus::Modified, None),
                ("new file.txt", ChangeStatus::Added, None),
                ("gone.txt", ChangeStatus::Deleted, None),
                ("to.txt", ChangeStatus::Renamed, Some("from.txt")),
                ("conflict.txt", ChangeStatus::Modified, None),
                ("untracked dir/x.md", ChangeStatus::Untracked, None),
                ("sub", ChangeStatus::Modified, None),
            ]
        );
        let (files, truncated) = parse_status(output, 2);
        assert!(truncated);
        assert_eq!(files.len(), 2);
    }
}

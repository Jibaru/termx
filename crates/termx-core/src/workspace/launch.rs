//! What to run for each kind of session, and how.
//!
//! # Through the user's shell
//!
//! A desktop application started from the Finder, the Dock or a launcher
//! does not have the environment of a terminal: its `PATH` is the minimal
//! one of the system, without what the user's shell profile adds (Homebrew,
//! `~/.local/bin`, a Node version manager). `claude` and most development
//! tools are only found through those additions.
//!
//! So Claude Code and background commands are not started directly: the
//! user's shell starts them, after reading its profile exactly as it does
//! for a terminal.
//!
//! | Shell                          | Started as                                  |
//! | ------------------------------ | ------------------------------------------- |
//! | sh, bash, zsh, dash, ksh, fish | `<shell> -l -i -c <script>`                 |
//! | PowerShell (Windows default)   | `<shell> -NoLogo -EncodedCommand <script>`  |
//! | any other, on Unix             | `/bin/sh -c <script>`, `PATH` of the shell  |
//! | any other, on Windows          | not supported: a typed failure              |
//!
//! `-l` makes the shell read its login files and `-i` its interactive ones,
//! which is where a `PATH` is set up, and where aliases and functions are
//! defined. PowerShell reads its profile unless told otherwise, and on
//! Windows the `PATH` of a desktop application is already the user's. The
//! script is passed to PowerShell encoded (UTF-16, Base64), which spares it
//! every quoting rule of the Windows command line.
//!
//! A [`SessionKind::Shell`] session is the login shell itself, with no
//! script.
//!
//! A shell termx does not know (tcsh, nushell, xonsh, elvish...) has its
//! own syntax, so the scripts are not written for it. On Unix they run in
//! `/bin/sh` instead, with the `PATH` the user's shell has: it is asked
//! once (`<shell> -c 'printenv PATH'`, within [`PATH_CAPTURE_TIMEOUT`]) and
//! remembered for the life of the application. When that fails, `/bin/sh`
//! reads the login files of the system and of the user (`-l`). Aliases and
//! functions of the user's shell are not available that way: `claude` has
//! to be a program on `PATH`. On Windows such a shell is refused with a
//! [`LaunchFailure::SpawnFailed`] that says so.
//!
//! # Knowing that the command ran
//!
//! Going through the user's shell means running whatever its profile does
//! first, and a profile can do anything: `exec` another shell (the session
//! then shows a bare prompt and the command never runs), stop with an
//! error, or wait for an answer. An exit code cannot tell those apart from
//! the program's own exit codes. So the script tells termx itself, in the
//! output of the terminal, with private escape sequences ([`marker`]):
//!
//! - right before it runs the command (`exec`),
//! - or that the shell cannot find `claude`, as a program, an alias or a
//!   function (`missing`).
//!
//! Each start of a session has a [`LaunchToken`] of its own, drawn at
//! random, which the sequences carry: a program that prints something that
//! looks like them cannot forge them without knowing it. [`MarkerFilter`]
//! takes them out of the output before it reaches the terminal, and the
//! workspace turns them into the state of the session:
//! [`LaunchFailure::ClaudeNotFound`] when `claude` is missing, and
//! [`LaunchFailure::LaunchUnconfirmed`] when the command was not reached in
//! time, which a frontend can explain ("your shell profile did not run the
//! command"). A marker can only improve the state: one that arrives late
//! still clears the warning.
//!
//! # Privacy
//!
//! Nothing here logs. Command lines and arguments must never be logged:
//! they can hold tokens.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::model::{SessionKind, is_valid_claude_session_id};
use crate::pty::{PtyCommand, default_shell};

/// The program a [`SessionKind::Claude`] session runs.
pub const CLAUDE_PROGRAM: &str = "claude";

/// Longest wait for a shell termx does not know to tell its `PATH`. See
/// the [module documentation](self).
pub const PATH_CAPTURE_TIMEOUT: Duration = Duration::from_secs(5);

/// The shell that runs the scripts on behalf of one termx does not know.
#[cfg(unix)]
const FALLBACK_SHELL: &str = "/bin/sh";

/// The exit code of the launch script when the shell cannot find `claude`:
/// that of a command that was not found. It is the marker, not this code,
/// that tells termx (see the [module documentation](self)).
pub const CLAUDE_MISSING_EXIT_CODE: u32 = 127;

/// The start of the private escape sequences of the launch scripts: an
/// operating system command (OSC) with a number no terminal uses. See
/// [`marker`].
const MARKER_PREFIX: &str = "\x1b]7703;termx;";

/// Identifies one start of a session in the [markers](marker) of its
/// script: 16 hexadecimal digits drawn at random.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct LaunchToken(String);

impl LaunchToken {
    /// A token no other start has.
    #[must_use]
    pub fn generate() -> Self {
        Self(super::model::random_hex())
    }

    /// The token as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for LaunchToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Not a secret worth hiding from the log, but nothing needs it.
        f.write_str("LaunchToken(..)")
    }
}

/// What a launch script tells termx.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LaunchMarker {
    /// The script is about to run the command.
    Exec,
    /// The shell cannot find `claude`.
    ClaudeMissing,
}

impl LaunchMarker {
    fn word(self) -> &'static str {
        match self {
            Self::Exec => "exec",
            Self::ClaudeMissing => "missing",
        }
    }
}

/// The bytes a launch script prints for `marker`: `ESC ] 7703 ; termx ;
/// <token> ; <word> BEL`. A terminal ignores an OSC it does not know, but
/// [`MarkerFilter`] takes these out before they get there.
#[must_use]
pub fn marker(token: &LaunchToken, marker: LaunchMarker) -> String {
    format!("{MARKER_PREFIX}{};{}\x07", token.as_str(), marker.word())
}

/// Takes the [markers](marker) of one start of a session out of its
/// output, and reports them.
///
/// Output is passed through unchanged otherwise. A chunk that ends with
/// the beginning of a marker keeps that beginning until the next chunk
/// tells whether it is one, for at most [`MARKER_HOLD_MAX`] (a prompt that
/// ends with an escape character must not wait for the next output), or
/// until [`finish`](Self::finish). A script prints a marker in one write,
/// so it arrives whole well within that time. Once the script has said it
/// runs the command, nothing more is looked for and nothing is held back.
#[derive(Debug)]
pub struct MarkerFilter {
    /// The sequences looked for, with what each one means. Both endings of
    /// an OSC are accepted: BEL, and `ESC \`, which the Windows console
    /// may use when it passes the sequence on.
    patterns: Vec<(Vec<u8>, LaunchMarker)>,
    held: Vec<u8>,
    /// Since when `held` is held.
    held_since: Option<std::time::Instant>,
    done: bool,
}

/// Longest time [`MarkerFilter`] keeps back the beginning of what may be a
/// marker.
pub const MARKER_HOLD_MAX: Duration = Duration::from_millis(5);

impl MarkerFilter {
    /// A filter for the markers carrying `token`.
    #[must_use]
    pub fn new(token: &LaunchToken) -> Self {
        let mut patterns = Vec::new();
        for kind in [LaunchMarker::Exec, LaunchMarker::ClaudeMissing] {
            let bel = marker(token, kind).into_bytes();
            let mut st = bel[..bel.len() - 1].to_vec();
            st.extend_from_slice(b"\x1b\\");
            patterns.push((bel, kind));
            patterns.push((st, kind));
        }
        Self {
            patterns,
            held: Vec::new(),
            held_since: None,
            done: false,
        }
    }

    /// Returns `bytes` without the markers, and the markers found.
    pub fn filter(&mut self, bytes: Vec<u8>) -> (Vec<u8>, Vec<LaunchMarker>) {
        if self.done && self.held.is_empty() {
            return (bytes, Vec::new());
        }
        let mut input = std::mem::take(&mut self.held);
        let held_since = self.held_since.take();
        input.extend_from_slice(&bytes);
        let mut output = Vec::with_capacity(input.len());
        let mut found = Vec::new();
        let mut index = 0;
        while index < input.len() {
            if self.done {
                output.extend_from_slice(&input[index..]);
                break;
            }
            let Some(escape) = input[index..].iter().position(|&b| b == 0x1b) else {
                output.extend_from_slice(&input[index..]);
                break;
            };
            let at = index + escape;
            output.extend_from_slice(&input[index..at]);
            let rest = &input[at..];
            if let Some((pattern, kind)) = self
                .patterns
                .iter()
                .find(|(pattern, _)| rest.starts_with(pattern))
            {
                found.push(*kind);
                index = at + pattern.len();
                // The script prints nothing after it.
                self.done = true;
            } else if self
                .patterns
                .iter()
                .any(|(pattern, _)| rest.len() < pattern.len() && pattern.starts_with(rest))
            {
                // The rest of the chunk may be the start of a marker. It
                // started being held when the first of it was.
                self.held = rest.to_vec();
                self.held_since = Some(held_since.unwrap_or_else(std::time::Instant::now));
                break;
            } else {
                output.push(0x1b);
                index = at + 1;
            }
        }
        (output, found)
    }

    /// The output ended, or [`release_at`](Self::release_at) has come:
    /// returns what was held back.
    pub fn finish(&mut self) -> Vec<u8> {
        self.held_since = None;
        std::mem::take(&mut self.held)
    }

    /// When what is held back must be let out as it is: [`MARKER_HOLD_MAX`]
    /// after it started being held. `None` while nothing is.
    #[must_use]
    pub fn release_at(&self) -> Option<std::time::Instant> {
        self.held_since
            .and_then(|since| since.checked_add(MARKER_HOLD_MAX))
    }
}

/// How a session is started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LaunchMode {
    /// From scratch. Claude Code starts a new conversation.
    #[default]
    Fresh,
    /// Carrying on where the session was. Claude Code resumes its
    /// conversation: `claude --resume <id>` when the identifier of the
    /// conversation is known, else `claude --continue`, which resumes the
    /// most recent conversation of the folder. Shells and background
    /// commands have nothing to resume and start as with
    /// [`Fresh`](Self::Fresh).
    Resume,
}

/// Why a session could not do its job. It is part of the state of the
/// session ([`SessionState::Exited`](super::SessionState::Exited)), with a
/// message that can be shown to the user as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[non_exhaustive]
pub enum LaunchFailure {
    /// The shell could not find the `claude` command.
    #[error("{message}")]
    ClaudeNotFound {
        /// What to tell the user.
        message: String,
    },
    /// The folder of the session does not exist any more, or is not a
    /// folder.
    #[error("{message}")]
    FolderMissing {
        /// What to tell the user.
        message: String,
    },
    /// The session has no command to run.
    #[error("{message}")]
    InvalidCommand {
        /// What to tell the user.
        message: String,
    },
    /// The system refused to start the process.
    #[error("{message}")]
    SpawnFailed {
        /// What to tell the user.
        message: String,
    },
    /// The shell did not get to the command in time, or ended before it:
    /// typically a shell profile that starts another shell (`exec bash` in
    /// `.zshrc`), stops with an error, or waits for an answer. While the
    /// session runs, this is a warning ([`Session::warning`](super::Session::warning));
    /// it is cleared if the command starts after all.
    #[error("{message}")]
    LaunchUnconfirmed {
        /// What to tell the user.
        message: String,
    },
}

impl LaunchFailure {
    /// The failure for a `claude` that the shell could not find.
    #[must_use]
    pub fn claude_not_found(program: &str) -> Self {
        Self::ClaudeNotFound {
            message: format!(
                "Claude Code is not installed, or your shell cannot find it: the \
                 `{program}` command was not found. Install Claude Code, check that \
                 `{program}` works in a terminal, and start the session again."
            ),
        }
    }

    /// The failure for a folder that is gone.
    #[must_use]
    pub fn folder_missing() -> Self {
        Self::FolderMissing {
            message: "The folder of this session does not exist any more.".to_owned(),
        }
    }

    /// The failure for a shell that did not get to the command.
    #[must_use]
    pub fn launch_unconfirmed() -> Self {
        Self::LaunchUnconfirmed {
            message: "Your shell profile did not run the command: a file your shell reads \
                      when it starts (such as ~/.zshrc or ~/.bashrc) may start another \
                      shell, stop with an error or wait for an answer."
                .to_owned(),
        }
    }

    /// The failure for a process the system refused to start. `reason` is
    /// shown to the user: it must not contain a command line.
    #[must_use]
    pub fn spawn_failed(reason: impl std::fmt::Display) -> Self {
        Self::SpawnFailed {
            message: format!("The session could not be started: {reason}."),
        }
    }

    /// The message for the user.
    #[must_use]
    pub fn message(&self) -> &str {
        match self {
            Self::ClaudeNotFound { message }
            | Self::FolderMissing { message }
            | Self::InvalidCommand { message }
            | Self::SpawnFailed { message }
            | Self::LaunchUnconfirmed { message } => message,
        }
    }
}

/// The families of shells a script is written for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShellFamily {
    /// sh and the shells that understand its syntax: bash, zsh, dash, ksh.
    Posix,
    /// fish.
    Fish,
    /// PowerShell: `pwsh` and Windows PowerShell.
    PowerShell,
    /// Anything else. Only `-c` is assumed to work.
    Other,
}

/// The shell that starts the programs of the sessions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shell {
    program: PathBuf,
    family: ShellFamily,
}

impl Shell {
    /// The shell at `program`. Its family is told from its file name.
    #[must_use]
    pub fn new(program: impl Into<PathBuf>) -> Self {
        let program = program.into();
        let family = family_of(&program);
        Self { program, family }
    }

    /// The user's default shell, as resolved by
    /// [`default_shell`].
    #[must_use]
    pub fn of_user() -> Self {
        Self::new(default_shell())
    }

    /// The path of the shell.
    #[must_use]
    pub fn program(&self) -> &Path {
        &self.program
    }

    /// The family of the shell.
    #[must_use]
    pub fn family(&self) -> ShellFamily {
        self.family
    }

    /// The `PATH` to look for the user's programs on (`git`, `code`), as
    /// the user's terminals have it: on Unix, what this shell reports as a
    /// login shell (`<shell> -l -c 'printenv PATH'`, asked once and
    /// remembered, within [`PATH_CAPTURE_TIMEOUT`]), since a desktop
    /// application is started with the bare `PATH` of the system. On
    /// Windows, and when the shell does not answer, the `PATH` of termx.
    ///
    /// This can wait for the shell: do not call it on a thread that must
    /// stay responsive.
    #[must_use]
    pub fn search_path(&self) -> Option<std::ffi::OsString> {
        #[cfg(unix)]
        {
            let asked = match self.family {
                ShellFamily::Posix | ShellFamily::Fish => path_of(&self.program, true),
                ShellFamily::Other => path_of(&self.program, false),
                ShellFamily::PowerShell => None,
            };
            asked.or_else(|| std::env::var_os("PATH"))
        }
        #[cfg(not(unix))]
        {
            std::env::var_os("PATH")
        }
    }

    /// The configuration directory of Claude Code as the sessions see it:
    /// `$CLAUDE_CONFIG_DIR` in the environment this shell gives the
    /// programs it starts, else `home/.claude`. On Unix the shell is asked
    /// once, as the sessions start it (`<shell> -l -i -c 'printenv
    /// CLAUDE_CONFIG_DIR'`, within
    /// [`PATH_CAPTURE_TIMEOUT`]) and the answer remembered: a desktop
    /// application does not have what the shell profile exports. On
    /// Windows the environment of termx is the user's.
    ///
    /// `None` when it cannot be told: the shell does not answer, or
    /// answers something that is not a folder, or there is no home.
    ///
    /// This can wait for the shell: do not call it on a thread that must
    /// stay responsive.
    #[must_use]
    pub fn claude_config_dir(&self, home: Option<&Path>) -> Option<PathBuf> {
        let from = |value: Option<std::ffi::OsString>| match value.filter(|value| !value.is_empty())
        {
            Some(dir) => Some(PathBuf::from(dir)).filter(|dir| dir.is_absolute()),
            None => home.map(|home| home.join(".claude")),
        };
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            let login = matches!(self.family, ShellFamily::Posix | ShellFamily::Fish);
            let program = match self.family {
                ShellFamily::Other | ShellFamily::PowerShell => Path::new(FALLBACK_SHELL),
                ShellFamily::Posix | ShellFamily::Fish => self.program.as_path(),
            };
            // Asked the way the sessions start it (`-l -i`, see
            // `Shell::run`): zsh reads `.zshrc` only when interactive. What
            // an interactive shell prints of its own (a banner, a prompt)
            // falls outside the marks.
            let args: &[&str] = if login {
                &[
                    "-l",
                    "-i",
                    "-c",
                    "echo termx-start; printenv CLAUDE_CONFIG_DIR; echo termx-end",
                ]
            } else {
                &[
                    "-c",
                    "echo termx-start; printenv CLAUDE_CONFIG_DIR; echo termx-end",
                ]
            };
            let output = ask_for_path(program, args, PATH_CAPTURE_TIMEOUT)?;
            // What the start-up files print comes first; the variable, if
            // set, is the one line between the marks.
            let lines: Vec<&[u8]> = output
                .split(|&b| b == b'\n')
                .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
                .collect();
            let end = lines.iter().rposition(|line| *line == b"termx-end")?;
            let start = lines[..end]
                .iter()
                .rposition(|line| *line == b"termx-start")?;
            let value = match &lines[start + 1..end] {
                [] => None,
                [line] if line.first() == Some(&b'/') => {
                    Some(std::ffi::OsString::from_vec(line.to_vec()))
                }
                // Something else came between the marks: not trusted.
                _ => return None,
            };
            from(value)
        }
        #[cfg(not(unix))]
        {
            from(std::env::var_os("CLAUDE_CONFIG_DIR"))
        }
    }

    /// The family the scripts are written for: that of the shell, except
    /// for one termx does not know, whose scripts `/bin/sh` runs.
    fn script_family(&self) -> ShellFamily {
        match self.family {
            ShellFamily::Other if cfg!(unix) => ShellFamily::Posix,
            family => family,
        }
    }

    /// The command that makes this shell run `script` with the user's
    /// environment. See the [module documentation](self).
    ///
    /// # Errors
    ///
    /// [`LaunchFailure::SpawnFailed`] for a shell termx does not know, on
    /// Windows.
    fn run(&self, script: &str) -> Result<PtyCommand, LaunchFailure> {
        let command = PtyCommand::new(&self.program);
        Ok(match self.family {
            ShellFamily::Posix | ShellFamily::Fish => command.args(["-l", "-i", "-c", script]),
            ShellFamily::PowerShell => {
                command.args(["-NoLogo", "-EncodedCommand", &encode_powershell(script)])
            }
            #[cfg(unix)]
            ShellFamily::Other => match path_of(&self.program, false) {
                Some(path) => PtyCommand::new(FALLBACK_SHELL)
                    .args(["-c", script])
                    .env("PATH", path),
                None => PtyCommand::new(FALLBACK_SHELL).args(["-l", "-c", script]),
            },
            #[cfg(windows)]
            ShellFamily::Other => {
                let name = self
                    .program
                    .file_name()
                    .unwrap_or(self.program.as_os_str())
                    .to_string_lossy();
                return Err(LaunchFailure::SpawnFailed {
                    message: format!(
                        "termx cannot run commands through {name}: it only knows \
                         PowerShell on Windows."
                    ),
                });
            }
        })
    }
}

fn family_of(program: &Path) -> ShellFamily {
    let name = program
        .file_name()
        .unwrap_or(OsStr::new(""))
        .to_string_lossy()
        .to_ascii_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    match name {
        "sh" | "bash" | "zsh" | "dash" | "ksh" | "ksh93" | "mksh" | "ash" => ShellFamily::Posix,
        "fish" => ShellFamily::Fish,
        "pwsh" | "powershell" | "pwsh-preview" => ShellFamily::PowerShell,
        _ => ShellFamily::Other,
    }
}

/// What is needed to start one session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaunchRequest<'a> {
    /// What the session runs.
    pub kind: SessionKind,
    /// The folder to start it in.
    pub cwd: &'a Path,
    /// The command line of a background session.
    pub command: Option<&'a str>,
    /// The identifier of the Claude Code conversation, when it is known.
    pub claude_session_id: Option<&'a str>,
    /// The launch flags of Claude Code, before `--resume` or `--continue`.
    /// Each is quoted for the shell: they can be anything. Ignored for the
    /// other kinds.
    pub claude_args: &'a [String],
    /// From scratch, or carrying on.
    pub mode: LaunchMode,
    /// The token of this start, for the script to print its markers with
    /// (see the [module documentation](self)). Without one the script
    /// prints none, and a missing `claude` is only an exit code of
    /// [`CLAUDE_MISSING_EXIT_CODE`].
    pub token: Option<&'a LaunchToken>,
}

/// Builds the commands of the sessions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launcher {
    shell: Shell,
    claude_program: String,
    /// The arguments of the shell of a [`SessionKind::Shell`] session.
    shell_args: Vec<String>,
    /// How long a program has to end once its session is closed.
    kill_grace: Duration,
}

impl Default for Launcher {
    /// The user's default shell, running `claude`.
    fn default() -> Self {
        Self::new(Shell::of_user())
    }
}

impl Launcher {
    /// A launcher that starts programs through `shell`.
    #[must_use]
    pub fn new(shell: Shell) -> Self {
        Self {
            shell,
            claude_program: CLAUDE_PROGRAM.to_owned(),
            shell_args: Vec::new(),
            kill_grace: crate::pty::DEFAULT_KILL_GRACE,
        }
    }

    /// Starts the shell of a shell session with `args` (after it is made a
    /// login shell, on Unix). Empty by default.
    #[must_use]
    pub fn shell_args(mut self, args: Vec<String>) -> Self {
        self.shell_args = args;
        self
    }

    /// Gives every program `grace` to end once its session is closed,
    /// before it is killed. [`crate::pty::DEFAULT_KILL_GRACE`] by default.
    #[must_use]
    pub fn kill_grace(mut self, grace: Duration) -> Self {
        self.kill_grace = grace;
        self
    }

    /// Runs another program in place of `claude`. Meant for tests, which
    /// must not depend on Claude Code being installed, or absent.
    ///
    /// `program` is a bare command name of letters, digits, `.`, `-` and
    /// `_`; anything else is ignored, since the name is written into a
    /// shell script.
    #[must_use]
    pub fn claude_program(mut self, program: &str) -> Self {
        let valid = !program.is_empty()
            && program
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
        if valid {
            program.clone_into(&mut self.claude_program);
        }
        self
    }

    /// The shell programs are started through.
    #[must_use]
    pub fn shell(&self) -> &Shell {
        &self.shell
    }

    /// The command that starts the session described by `request`.
    ///
    /// # Errors
    ///
    /// [`LaunchFailure::FolderMissing`] when the folder is not an existing
    /// directory, and [`LaunchFailure::InvalidCommand`] for a background
    /// session without a command.
    pub fn command(&self, request: &LaunchRequest<'_>) -> Result<PtyCommand, LaunchFailure> {
        if !request.cwd.is_dir() {
            return Err(LaunchFailure::folder_missing());
        }
        let command = match request.kind {
            SessionKind::Shell => {
                PtyCommand::login_shell(&self.shell.program).args(&self.shell_args)
            }
            SessionKind::Claude => self.shell.run(&self.claude_script(request))?,
            SessionKind::Background => {
                let line = request.command.map(str::trim).unwrap_or_default();
                if line.is_empty() {
                    return Err(LaunchFailure::InvalidCommand {
                        message: "This background session has no command to run.".to_owned(),
                    });
                }
                self.shell
                    .run(&self.background_script(line, request.token))?
            }
        };
        // Claude Code and background commands are ended with what they
        // left running (Claude Code's background shells, a server started
        // with `&`): nobody can reach those once the session has ended. A
        // shell session keeps its jobs, as other terminals do.
        let command = match request.kind {
            SessionKind::Shell => command,
            SessionKind::Claude | SessionKind::Background => command.end_leftovers_on_exit(true),
        };
        Ok(command.cwd(request.cwd).kill_grace(self.kill_grace))
    }

    /// The name of the program that runs as Claude Code.
    #[must_use]
    pub fn claude_program_name(&self) -> &str {
        &self.claude_program
    }

    /// Whether the scripts of this launcher print [markers](marker). Only
    /// a shell session, which runs no script, does without.
    #[must_use]
    pub fn uses_markers(&self, kind: SessionKind) -> bool {
        kind != SessionKind::Shell
    }

    /// The arguments of `claude` for this request, each preceded by a
    /// space.
    fn claude_arguments(&self, request: &LaunchRequest<'_>) -> String {
        let family = self.shell.script_family();
        let mut arguments: String = request
            .claude_args
            .iter()
            .map(|arg| format!(" {}", super::resume::quote(arg, family)))
            .collect();
        match (request.mode, request.claude_session_id) {
            (LaunchMode::Fresh, _) => {}
            // The identifier is written into a script: one that is not
            // plainly an identifier is not used.
            (LaunchMode::Resume, Some(id)) if is_valid_claude_session_id(id) => {
                arguments.push_str(&format!(" --resume {id}"));
            }
            (LaunchMode::Resume, _) => arguments.push_str(" --continue"),
        }
        arguments
    }

    fn claude_script(&self, request: &LaunchRequest<'_>) -> String {
        let program = &self.claude_program;
        let arguments = self.claude_arguments(request);
        let say = |kind| self.print_marker(request.token, kind);
        let exec = say(LaunchMarker::Exec);
        let missing = say(LaunchMarker::ClaudeMissing);
        match self.shell.script_family() {
            // A program on PATH replaces the shell (`exec`), so that no
            // extra process stays around. An alias or a function can only
            // be run by the shell itself.
            ShellFamily::Posix => format!(
                "case \"$(command -v {program} 2>/dev/null)\" in \
                 /*) {exec}exec {program}{arguments} ;; \
                 '') {missing}exit {CLAUDE_MISSING_EXIT_CODE} ;; \
                 *) {exec}{program}{arguments} ;; \
                 esac"
            ),
            ShellFamily::Fish => format!(
                "if command -sq {program}; {exec}exec {program}{arguments}; \
                 else if type -q {program}; {exec}{program}{arguments}; \
                 else; {missing}exit {CLAUDE_MISSING_EXIT_CODE}; end"
            ),
            ShellFamily::PowerShell => format!(
                "if (-not (Get-Command {program} -ErrorAction SilentlyContinue)) \
                 {{ {missing}exit {CLAUDE_MISSING_EXIT_CODE} }}\n\
                 {exec}& {program}{arguments}\n\
                 exit $LASTEXITCODE"
            ),
            ShellFamily::Other => format!("{exec}{program}{arguments}"),
        }
    }

    /// The command of the shell that prints `kind`, followed by the
    /// separator of commands; nothing without a token.
    fn print_marker(&self, token: Option<&LaunchToken>, kind: LaunchMarker) -> String {
        let Some(token) = token else {
            return String::new();
        };
        // The token is hexadecimal and the word a constant: nothing in it
        // needs quoting.
        let (token, word) = (token.as_str(), kind.word());
        match self.shell.script_family() {
            ShellFamily::Posix | ShellFamily::Other => {
                format!("printf '\\033]7703;termx;{token};{word}\\007'; ")
            }
            ShellFamily::Fish => format!("printf '\\e]7703;termx;{token};{word}\\a'; "),
            ShellFamily::PowerShell => {
                format!("[Console]::Write(\"$([char]27)]7703;termx;{token};{word}$([char]7)\"); ")
            }
        }
    }

    fn background_script(&self, line: &str, token: Option<&LaunchToken>) -> String {
        // On a line of its own before the command, which can then be
        // anything the shell understands, comments included.
        let exec = self.print_marker(token, LaunchMarker::Exec);
        let exec = exec.trim_end().trim_end_matches(';');
        let exec = if exec.is_empty() {
            String::new()
        } else {
            format!("{exec}\n")
        };
        match self.shell.script_family() {
            // PowerShell does not end with the exit code of the last
            // program on its own.
            ShellFamily::PowerShell => format!("{exec}{line}\nexit $LASTEXITCODE"),
            _ => format!("{exec}{line}"),
        }
    }
}

/// The `PATH` of `shell` as it reports it to `printenv` when it runs a
/// command: as a login shell (`-l`) when `login`, which only the shells of
/// the sh family and fish are asked, else as a plain `-c`. Asked once per
/// shell and remembered; `None` when the shell does not answer within
/// [`PATH_CAPTURE_TIMEOUT`] or answers something that is not a `PATH`.
/// Never logged.
///
/// The whole question is bounded in time, reading included: the shell runs
/// in a process group of its own, and once it has exited, or the time is
/// up, that group is killed, so a job its start-up files left holding the
/// output cannot keep termx waiting.
#[cfg(unix)]
fn path_of(shell: &Path, login: bool) -> Option<std::ffi::OsString> {
    use std::collections::HashMap;
    use std::os::unix::ffi::OsStringExt;
    use std::sync::Mutex;

    type Known = HashMap<(PathBuf, bool), Option<std::ffi::OsString>>;
    static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
    let key = (shell.to_owned(), login);
    if let Some(known) = crate::pty::lock(&KNOWN)
        .as_ref()
        .and_then(|known| known.get(&key))
    {
        return known.clone();
    }

    let args: &[&str] = if login {
        &["-l", "-c", "printenv PATH"]
    } else {
        &["-c", "printenv PATH"]
    };
    let output = ask_for_path(shell, args, PATH_CAPTURE_TIMEOUT);
    if output.is_none() {
        crate::diagnostics::tracing::warn!(
            shell = %shell.display(),
            "the shell did not tell its PATH in time; sessions start with the login PATH of sh"
        );
    }
    // What the shell's start-up files print comes first: the `PATH` is the
    // last line.
    let asked = output.and_then(|output| {
        let line = output
            .split(|&b| b == b'\n')
            .rev()
            .find(|line| !line.is_empty())?
            .to_vec();
        let valid = line.first() == Some(&b'/') && !line.contains(&0) && !line.contains(&b'\r');
        valid.then(|| std::ffi::OsString::from_vec(line))
    });

    crate::pty::lock(&KNOWN)
        .get_or_insert_with(HashMap::new)
        .insert(key, asked.clone());
    asked
}

/// Runs `<shell> <args>` (`-c 'printenv PATH'`) and returns what it printed, or
/// `None` if it did not exit within `timeout`. Never waits longer than
/// `timeout`, plus a moment for the output once the shell has exited.
#[cfg(unix)]
fn ask_for_path(shell: &Path, args: &[&str], timeout: Duration) -> Option<Vec<u8>> {
    use std::io::Read;
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    /// How long the output may still take once the shell has exited.
    const AFTER_EXIT: Duration = Duration::from_millis(200);
    /// Most of the output that is kept.
    const MAX_OUTPUT: u64 = 64 * 1024;

    let mut child = Command::new(shell)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()?;
    let group = i32::try_from(child.id())
        .ok()
        .and_then(rustix::process::Pid::from_raw);
    let end_group = || {
        if let Some(group) = group {
            let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
        }
    };

    // Read on a thread of its own, which may stay blocked if something
    // outside the group holds the output: it is not waited for.
    let output = Arc::new(Mutex::new(Vec::new()));
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    if let Some(stdout) = child.stdout.take() {
        let output = Arc::clone(&output);
        let spawned = std::thread::Builder::new()
            .name("termx-path-probe".to_owned())
            .spawn(move || {
                let mut bytes = Vec::new();
                let _ = stdout.take(MAX_OUTPUT).read_to_end(&mut bytes);
                *crate::pty::lock(&output) = bytes;
                let _ = done_tx.send(());
            });
        if spawned.is_err() {
            end_group();
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
    }

    let deadline = Instant::now() + timeout;
    let exited = loop {
        match child.try_wait() {
            Ok(Some(_)) => break true,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            _ => break false,
        }
    };
    if exited {
        let wait = AFTER_EXIT.min(deadline.saturating_duration_since(Instant::now()) + AFTER_EXIT);
        let _ = done_rx.recv_timeout(wait);
    }
    // Ends what the start-up files left running in the group, which also
    // closes the output they held.
    end_group();
    if !exited {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    let _ = done_rx.recv_timeout(AFTER_EXIT);
    let bytes = crate::pty::lock(&output).clone();
    Some(bytes)
}

/// Encodes a script for the `-EncodedCommand` option of PowerShell: its
/// UTF-16 (little endian) bytes in Base64.
fn encode_powershell(script: &str) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = u32::from(chunk[0]) << 16
            | u32::from(chunk.get(1).copied().unwrap_or(0)) << 8
            | u32::from(chunk.get(2).copied().unwrap_or(0));
        for position in 0..4 {
            if position <= chunk.len() {
                let index = (group >> (18 - 6 * position)) & 0x3f;
                encoded.push(char::from(ALPHABET[index as usize]));
            } else {
                encoded.push('=');
            }
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request<'a>(kind: SessionKind, cwd: &'a Path) -> LaunchRequest<'a> {
        LaunchRequest {
            claude_args: &[],
            kind,
            cwd,
            command: None,
            claude_session_id: None,
            mode: LaunchMode::Fresh,
            token: None,
        }
    }

    fn launcher(shell: &str) -> Launcher {
        Launcher::new(Shell::new(shell))
    }

    /// The arguments a command was built with, read back from its debug
    /// form: `PtyCommand` does not expose them.
    fn described(command: &PtyCommand) -> String {
        format!("{command:?}")
    }

    #[test]
    fn shells_are_told_apart_by_their_file_name() {
        for (program, family) in [
            ("/bin/zsh", ShellFamily::Posix),
            ("/bin/bash", ShellFamily::Posix),
            ("/bin/sh", ShellFamily::Posix),
            ("/usr/bin/dash", ShellFamily::Posix),
            ("/opt/homebrew/bin/fish", ShellFamily::Fish),
            ("pwsh.exe", ShellFamily::PowerShell),
            (
                r"C:\Windows\System32\WindowsPowerShell\v1.0\PowerShell.EXE",
                ShellFamily::PowerShell,
            ),
            ("/usr/local/bin/pwsh", ShellFamily::PowerShell),
            ("/bin/tcsh", ShellFamily::Other),
            ("/usr/bin/nu", ShellFamily::Other),
            ("", ShellFamily::Other),
        ] {
            // A Windows path only has a file name on Windows.
            if program.contains('\\') && !cfg!(windows) {
                continue;
            }
            assert_eq!(Shell::new(program).family(), family, "{program}");
        }
    }

    #[test]
    fn a_shell_session_is_the_login_shell_in_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = launcher("/bin/zsh");

        let command = launcher
            .command(&request(SessionKind::Shell, dir.path()))
            .unwrap();

        assert_eq!(command, PtyCommand::login_shell("/bin/zsh").cwd(dir.path()));
    }

    #[test]
    fn the_configuration_gives_the_shell_its_arguments_and_every_program_its_grace() {
        let dir = tempfile::tempdir().unwrap();
        let grace = Duration::from_millis(40);
        let launcher = launcher("/bin/zsh")
            .shell_args(vec!["-o".to_owned(), "vi".to_owned()])
            .kill_grace(grace);

        let shell = launcher
            .command(&request(SessionKind::Shell, dir.path()))
            .unwrap();
        assert_eq!(
            shell,
            PtyCommand::login_shell("/bin/zsh")
                .args(["-o", "vi"])
                .cwd(dir.path())
                .kill_grace(grace)
        );
        // The scripts of Claude Code keep their own arguments.
        let claude = launcher
            .command(&request(SessionKind::Claude, dir.path()))
            .unwrap();
        let plain = self::launcher("/bin/zsh")
            .command(&request(SessionKind::Claude, dir.path()))
            .unwrap();
        assert_eq!(claude, plain.kill_grace(grace));
    }

    #[test]
    fn claude_is_started_through_the_login_shell() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = launcher("/bin/zsh");

        let command = launcher
            .command(&request(SessionKind::Claude, dir.path()))
            .unwrap();

        let script = "case \"$(command -v claude 2>/dev/null)\" in \
                      /*) exec claude ;; '') exit 127 ;; *) claude ;; esac";
        assert_eq!(
            command,
            PtyCommand::new("/bin/zsh")
                .args(["-l", "-i", "-c", script])
                .end_leftovers_on_exit(true)
                .cwd(dir.path())
        );
        assert!(!command.is_login_shell());
    }

    #[test]
    fn resuming_claude_uses_the_conversation_when_it_is_known() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = launcher("/bin/bash");
        let mut resume = request(SessionKind::Claude, dir.path());
        resume.mode = LaunchMode::Resume;

        let continued = described(&launcher.command(&resume).unwrap());
        assert!(
            continued.contains("exec claude --continue ;;"),
            "{continued}"
        );
        assert!(!continued.contains("--resume"), "{continued}");

        resume.claude_session_id = Some("0b9d6f7e-3c1a-4f3e-9a55-2f6f1f0f8a10");
        let resumed = described(&launcher.command(&resume).unwrap());
        assert!(
            resumed.contains("exec claude --resume 0b9d6f7e-3c1a-4f3e-9a55-2f6f1f0f8a10 ;;"),
            "{resumed}"
        );

        // A fresh start ignores the conversation.
        resume.mode = LaunchMode::Fresh;
        let fresh = described(&launcher.command(&resume).unwrap());
        assert!(fresh.contains("exec claude ;;"), "{fresh}");
    }

    #[cfg(unix)]
    #[test]
    fn the_configuration_folder_of_claude_code_is_asked_of_the_shell() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        // A shell named `sh`, whose profile prints things of its own.
        let shell_with = |name: &str, script: &str| {
            let folder = dir.path().join(name);
            std::fs::create_dir_all(&folder).unwrap();
            let path = folder.join("sh");
            std::fs::write(&path, format!("#!/bin/sh\necho welcome\n{script}")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            Shell::new(path)
        };

        let set = shell_with(
            "set",
            "echo termx-start\necho /custom/claude\necho termx-end\n",
        );
        assert_eq!(
            set.claude_config_dir(Some(&home)),
            Some(PathBuf::from("/custom/claude"))
        );
        let unset = shell_with("unset", "echo termx-start\necho termx-end\n");
        assert_eq!(
            unset.claude_config_dir(Some(&home)),
            Some(home.join(".claude"))
        );
        // An answer that cannot be trusted tells nothing.
        let noisy = shell_with(
            "noisy",
            "echo termx-start\necho noise\necho /x\necho termx-end\n",
        );
        assert_eq!(noisy.claude_config_dir(Some(&home)), None);
        // Like zsh, which reads `.zshrc` only when interactive: the
        // variable is only set with `-i`, and a banner comes first.
        let interactive = shell_with(
            "interactive",
            "case \" $* \" in *\" -i \"*) echo banner; echo termx-start; \
             echo /from/zshrc; echo termx-end ;; \
             *) echo termx-start; echo termx-end ;; esac\n",
        );
        assert_eq!(
            interactive.claude_config_dir(Some(&home)),
            Some(PathBuf::from("/from/zshrc"))
        );
        let silent = shell_with("silent", "exit 0\n");
        assert_eq!(silent.claude_config_dir(Some(&home)), None);
        assert_eq!(unset.claude_config_dir(None), None);
    }

    #[test]
    fn launch_flags_come_before_the_resume_and_are_quoted() {
        let dir = tempfile::tempdir().unwrap();
        let args = vec![
            "--model".to_owned(),
            "opus".to_owned(),
            "--add-dir".to_owned(),
            "it's $(here)".to_owned(),
        ];
        let mut resume = request(SessionKind::Claude, dir.path());
        resume.mode = LaunchMode::Resume;
        resume.claude_args = &args;
        resume.claude_session_id = Some("conv-1");

        let flags = r"'--model' 'opus' '--add-dir' 'it'\''s $(here)'";
        let script = format!(
            "case \"$(command -v claude 2>/dev/null)\" in \
             /*) exec claude {flags} --resume conv-1 ;; '') exit 127 ;; \
             *) claude {flags} --resume conv-1 ;; esac"
        );
        assert_eq!(
            launcher("/bin/bash").command(&resume).unwrap(),
            PtyCommand::new("/bin/bash")
                .args(["-l", "-i", "-c", &script])
                .end_leftovers_on_exit(true)
                .cwd(dir.path())
        );

        resume.mode = LaunchMode::Fresh;
        let fresh = described(&launcher("/bin/bash").command(&resume).unwrap());
        assert!(fresh.contains("exec claude '--model' 'opus'"), "{fresh}");
        assert!(!fresh.contains("--resume"), "{fresh}");
    }

    #[test]
    fn a_conversation_identifier_that_is_not_one_never_reaches_the_script() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = launcher("/bin/sh");
        let mut resume = request(SessionKind::Claude, dir.path());
        resume.mode = LaunchMode::Resume;
        resume.claude_session_id = Some("x; rm -rf ~");

        let script = described(&launcher.command(&resume).unwrap());

        assert!(!script.contains("rm -rf"), "{script}");
        assert!(script.contains("claude --continue"), "{script}");
    }

    #[test]
    fn each_family_of_shells_gets_its_own_script() {
        let dir = tempfile::tempdir().unwrap();
        let claude = request(SessionKind::Claude, dir.path());

        let fish = described(&launcher("/usr/bin/fish").command(&claude).unwrap());
        assert!(fish.contains("\"-l\", \"-i\", \"-c\""), "{fish}");
        assert!(
            fish.contains("if command -sq claude; exec claude;"),
            "{fish}"
        );
        assert!(fish.contains("exit 127; end"), "{fish}");

        // A shell that is not there cannot tell its `PATH`: `/bin/sh` reads
        // the login files instead.
        let other = launcher("/nonexistent/tcsh").command(&claude);
        if cfg!(unix) {
            let script = "case \"$(command -v claude 2>/dev/null)\" in \
                          /*) exec claude ;; '') exit 127 ;; *) claude ;; esac";
            assert_eq!(
                other.unwrap(),
                PtyCommand::new("/bin/sh")
                    .args(["-l", "-c", script])
                    .end_leftovers_on_exit(true)
                    .cwd(dir.path())
            );
        } else {
            assert!(
                matches!(other, Err(LaunchFailure::SpawnFailed { .. })),
                "{other:?}"
            );
        }

        let powershell = launcher("pwsh").command(&claude).unwrap();
        let script = "if (-not (Get-Command claude -ErrorAction SilentlyContinue)) { exit 127 }\n\
                      & claude\nexit $LASTEXITCODE";
        assert_eq!(
            powershell,
            PtyCommand::new("pwsh")
                .args(["-NoLogo", "-EncodedCommand", &encode_powershell(script)])
                .end_leftovers_on_exit(true)
                .cwd(dir.path())
        );
    }

    #[test]
    fn a_background_command_is_given_to_the_shell_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let mut background = request(SessionKind::Background, dir.path());
        background.command = Some("  ngrok http 3000 --log \"a b\" | tee 'x y'  ");

        let command = launcher("/bin/zsh").command(&background).unwrap();

        assert_eq!(
            command,
            PtyCommand::new("/bin/zsh")
                .args([
                    "-l",
                    "-i",
                    "-c",
                    "ngrok http 3000 --log \"a b\" | tee 'x y'"
                ])
                .end_leftovers_on_exit(true)
                .cwd(dir.path())
        );

        let powershell = launcher("powershell.exe").command(&background).unwrap();
        assert_eq!(
            powershell,
            PtyCommand::new("powershell.exe")
                .args([
                    "-NoLogo",
                    "-EncodedCommand",
                    &encode_powershell(
                        "ngrok http 3000 --log \"a b\" | tee 'x y'\nexit $LASTEXITCODE"
                    ),
                ])
                .end_leftovers_on_exit(true)
                .cwd(dir.path())
        );
    }

    #[test]
    fn a_background_session_needs_a_command() {
        let dir = tempfile::tempdir().unwrap();
        for command in [None, Some(""), Some("  \t ")] {
            let mut background = request(SessionKind::Background, dir.path());
            background.command = command;

            let failure = launcher("/bin/sh").command(&background).unwrap_err();

            assert!(
                matches!(failure, LaunchFailure::InvalidCommand { .. }),
                "{failure:?}"
            );
        }
    }

    #[test]
    fn a_folder_that_is_gone_is_a_typed_failure_for_every_kind() {
        let dir = tempfile::tempdir().unwrap();
        let gone = dir.path().join("gone");
        let file = dir.path().join("file");
        std::fs::write(&file, b"").unwrap();

        for kind in [
            SessionKind::Claude,
            SessionKind::Shell,
            SessionKind::Background,
        ] {
            for cwd in [&gone, &file] {
                let mut request = request(kind, cwd);
                request.command = Some("true");

                let failure = launcher("/bin/sh").command(&request).unwrap_err();

                assert_eq!(failure, LaunchFailure::folder_missing());
                assert!(!failure.message().is_empty());
            }
        }
    }

    #[test]
    fn scripts_with_a_token_say_what_they_do() {
        let dir = tempfile::tempdir().unwrap();
        let token = LaunchToken::generate();
        let mut claude = request(SessionKind::Claude, dir.path());
        claude.token = Some(&token);
        let exec = format!("printf '\\033]7703;termx;{};exec\\007'; ", token.as_str());
        let missing = format!(
            "printf '\\033]7703;termx;{};missing\\007'; ",
            token.as_str()
        );

        assert_eq!(
            launcher("/bin/zsh").command(&claude).unwrap(),
            PtyCommand::new("/bin/zsh")
                .args([
                    "-l",
                    "-i",
                    "-c",
                    &format!(
                        "case \"$(command -v claude 2>/dev/null)\" in \
                         /*) {exec}exec claude ;; '') {missing}exit 127 ;; \
                         *) {exec}claude ;; esac"
                    ),
                ])
                .end_leftovers_on_exit(true)
                .cwd(dir.path())
        );

        let mut background = request(SessionKind::Background, dir.path());
        background.command = Some("pnpm dev # a comment");
        background.token = Some(&token);
        let command = launcher("/bin/bash").command(&background).unwrap();
        assert_eq!(
            command,
            PtyCommand::new("/bin/bash")
                .args([
                    "-l",
                    "-i",
                    "-c",
                    &format!(
                        "{}\npnpm dev # a comment",
                        exec.trim_end().trim_end_matches(';')
                    ),
                ])
                .end_leftovers_on_exit(true)
                .cwd(dir.path())
        );
    }

    #[test]
    fn markers_are_taken_out_of_the_output() {
        let token = LaunchToken::generate();
        let exec = marker(&token, LaunchMarker::Exec);
        let mut filter = MarkerFilter::new(&token);

        let (out, found) =
            filter.filter(format!("profile says hi\r\n{exec}claude starts").into_bytes());

        assert_eq!(out, b"profile says hi\r\nclaude starts");
        assert_eq!(found, [LaunchMarker::Exec]);
        // Nothing is looked for afterwards.
        let (out, found) = filter.filter(exec.clone().into_bytes());
        assert_eq!(out, exec.as_bytes());
        assert!(found.is_empty());
    }

    #[test]
    fn a_marker_split_between_chunks_is_still_found() {
        let token = LaunchToken::generate();
        let missing = marker(&token, LaunchMarker::ClaudeMissing).into_bytes();
        for cut in 1..missing.len() {
            let mut filter = MarkerFilter::new(&token);
            let mut first = b"\x1b[1mbold".to_vec();
            first.extend_from_slice(&missing[..cut]);
            let mut second = missing[cut..].to_vec();
            second.extend_from_slice(b"after");

            let (a, found_a) = filter.filter(first);
            let (b, found_b) = filter.filter(second);

            assert_eq!([a, b].concat(), b"\x1b[1mboldafter", "cut at {cut}");
            assert_eq!([found_a, found_b].concat(), [LaunchMarker::ClaudeMissing]);
        }
    }

    #[test]
    fn what_may_start_a_marker_is_held_back_only_briefly() {
        let token = LaunchToken::generate();
        let mut filter = MarkerFilter::new(&token);
        assert_eq!(filter.release_at(), None);

        let before = std::time::Instant::now();
        let (out, _) = filter.filter(b"Password: \x1b".to_vec());
        assert_eq!(out, b"Password: ");
        let release = filter.release_at().expect("the escape is held");
        assert!(release >= before + MARKER_HOLD_MAX);
        assert!(release <= std::time::Instant::now() + MARKER_HOLD_MAX);

        // More of a prefix keeps the time it started being held.
        let (out, _) = filter.filter(b"]7703".to_vec());
        assert!(out.is_empty());
        assert_eq!(filter.release_at(), Some(release));
        assert_eq!(filter.finish(), b"\x1b]7703");
        assert_eq!(filter.release_at(), None);
    }

    #[test]
    fn markers_with_another_token_and_lookalikes_pass_through() {
        let token = LaunchToken::generate();
        let forged = marker(&LaunchToken::generate(), LaunchMarker::Exec);
        let mut filter = MarkerFilter::new(&token);

        for text in [
            forged.as_str(),
            "\x1b]7703;termx;",
            "\x1b]0;a title\x07",
            "\x1b",
            "plain",
        ] {
            let (out, found) = filter.filter(text.as_bytes().to_vec());
            let out = [out, filter.finish()].concat();
            assert_eq!(out, text.as_bytes(), "{text:?}");
            assert!(found.is_empty(), "{text:?}");
        }
        // The other ending of an OSC is understood too.
        let st = marker(&token, LaunchMarker::Exec).replace('\x07', "\x1b\\");
        assert_eq!(
            filter.filter(st.into_bytes()),
            (Vec::new(), vec![LaunchMarker::Exec])
        );
    }

    #[test]
    fn the_name_of_the_claude_program_cannot_carry_a_script() {
        let launcher = launcher("/bin/sh").claude_program("x; rm -rf ~");

        assert_eq!(launcher, Launcher::new(Shell::new("/bin/sh")));
        assert_eq!(
            Launcher::new(Shell::new("/bin/sh")).claude_program(""),
            launcher
        );
    }

    #[test]
    fn failures_are_tagged_with_their_kind() {
        assert_eq!(
            serde_json::to_value(LaunchFailure::launch_unconfirmed()).unwrap()["kind"],
            "launchUnconfirmed"
        );
        assert_eq!(
            serde_json::to_value(LaunchFailure::folder_missing()).unwrap(),
            serde_json::json!({
                "kind": "folderMissing",
                "message": "The folder of this session does not exist any more.",
            })
        );
        let not_found = serde_json::to_value(LaunchFailure::claude_not_found("claude")).unwrap();
        assert_eq!(not_found["kind"], "claudeNotFound");
        assert_eq!(
            serde_json::to_value(LaunchFailure::spawn_failed("no more processes")).unwrap(),
            serde_json::json!({
                "kind": "spawnFailed",
                "message": "The session could not be started: no more processes.",
            })
        );
    }

    #[test]
    fn scripts_for_powershell_are_utf16_in_base64() {
        // Known answers, as produced by
        // [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes(...)).
        assert_eq!(encode_powershell(""), "");
        assert_eq!(encode_powershell("a"), "YQA=");
        assert_eq!(encode_powershell("ab"), "YQBiAA==");
        assert_eq!(encode_powershell("dir"), "ZABpAHIA");
        assert_eq!(encode_powershell("exit 3"), "ZQB4AGkAdAAgADMA");
        assert_eq!(encode_powershell("é"), "6QA=");
    }
}

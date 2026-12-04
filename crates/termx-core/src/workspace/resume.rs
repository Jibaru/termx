//! What is replayed when a session is started again, and what never is.
//!
//! A session restored from the previous run is started again only when the
//! user asks (see [`SessionState::Dormant`](super::SessionState::Dormant)).
//! Even then, termx refuses to replay some of what the first start had, and
//! the session says why ([`ResumeBlock`]):
//!
//! - **Launch flags.** A Claude Code session can be created with flags
//!   (`--model opus --add-dir ../lib`). Only those of [`REPLAYED_FLAGS`]
//!   are used again, after the first start: every later start, in this
//!   run or after a restart, uses [`filter_resume_args`]. Anything else is
//!   dropped and its name recorded, never its value: a flag that skips the
//!   permission prompts (`--dangerously-skip-permissions`,
//!   `--permission-mode bypassPermissions`, `--allowedTools`), a flag that
//!   may carry a secret (`--mcp-config '{"env":{"TOKEN":...}}'`,
//!   `--settings`), a prompt, and every flag termx does not know. Only
//!   the kept flags are saved in the state file.
//! - **A resume that failed.** When `claude --resume` (or `--continue`)
//!   exits with an error before anything shows it worked, the session is
//!   marked [`ResumeBlock::ResumeFailed`] and is never resumed again: the
//!   user can start a new conversation in the folder instead. When the
//!   conversation is known not to exist any more, the session is marked
//!   [`ResumeBlock::ConversationNotFound`] without even trying.
//! - **Elevated commands.** A background command run through `sudo`,
//!   `doas`, `su`, `pkexec`, `run0`, `gsudo`, `runas`, PowerShell's
//!   `Start-Process -Verb RunAs` or the like ([`elevation_of`]), and any
//!   session of a termx that runs as root or as an elevated administrator
//!   ([`process_is_elevated`]), is started once, when the user creates it,
//!   and never again by termx: [`ResumeBlock::Elevated`].
//!
//! # Trusted folders
//!
//! Claude Code keeps whether the user trusted a folder in `~/.claude.json`,
//! the same file that holds the account, the OAuth details, possibly an API
//! key and the environment of MCP servers. termx does not read that file,
//! so it does not know which folders are trusted: Claude Code asks again
//! itself when it needs to.
//!
//! # Privacy
//!
//! Nothing here logs: command lines and arguments can hold tokens.

use std::path::Path;

use serde::{Deserialize, Deserializer, Serialize};

use super::model::{MAX_COMMAND_BYTES, is_valid_claude_session_id};

/// Most arguments a Claude Code session can be created with.
pub const MAX_LAUNCH_ARGS: usize = 64;

/// Longest single argument, in bytes.
pub const MAX_LAUNCH_ARG_BYTES: usize = 4096;

/// How many values a flag takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Arity {
    /// None: a switch.
    Switch,
    /// Exactly one.
    One,
    /// One or more, up to the next flag.
    Many,
}

/// The flags of Claude Code that are replayed when a session is started
/// again, with how many values each takes. Everything else is dropped.
///
/// Each is either about what the session works on (`--add-dir`), which
/// model it uses, or restricts it (`--disallowedTools`). None of them
/// skips a permission prompt: `--permission-mode` is only kept with the
/// values of [`REPLAYED_PERMISSION_MODES`].
pub const REPLAYED_FLAGS: &[&str] = &[
    "--model",
    "--fallback-model",
    "--permission-mode",
    "--add-dir",
    "--disallowedTools",
    "--disallowed-tools",
    "--verbose",
];

/// The values of `--permission-mode` that are replayed. `bypassPermissions`
/// skips every prompt and is never replayed.
pub const REPLAYED_PERMISSION_MODES: &[&str] = &["default", "acceptEdits", "plan", "dontAsk"];

/// What a dropped prompt (an argument that is not a flag) is recorded as.
pub const DROPPED_PROMPT: &str = "<prompt>";

/// What a dropped flag whose name may hold a value is recorded as.
pub const DROPPED_FLAG: &str = "<flag>";

/// Whether `name` is a bare flag name: `-x` or `--some-flag`, at most 64
/// characters. Only those are ever recorded or shown.
#[must_use]
pub fn is_flag_name(name: &str) -> bool {
    let bare = name.strip_prefix("--").or_else(|| name.strip_prefix('-'));
    bare.is_some_and(|bare| {
        name.len() <= 64
            && bare.starts_with(|c: char| c.is_ascii_alphabetic())
            && bare.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            // A single dash takes one letter: `-psecret` is `-p secret`.
            && (name.starts_with("--") || bare.len() == 1)
    })
}

fn arity_of(flag: &str) -> Option<Arity> {
    Some(match flag {
        "--model" | "--fallback-model" | "--permission-mode" => Arity::One,
        "--add-dir" | "--disallowedTools" | "--disallowed-tools" => Arity::Many,
        "--verbose" => Arity::Switch,
        _ => return None,
    })
}

/// Whether `value` may follow `flag`.
///
/// Besides its own rules, a value must survive the trip to `claude` on
/// every platform. On Windows it goes through PowerShell to a native
/// program, an npm `.ps1` shim or a `.cmd` file, none of which escape an
/// embedded double quote, and cmd.exe gives `&`, `|`, `<`, `>`, `^` and
/// `%` a meaning of their own; a trailing backslash would escape the
/// closing quote. A value with any of these is not replayed: real models,
/// folders and tool names do not need them.
fn value_is_valid(flag: &str, value: &str) -> bool {
    let plain = !value.is_empty()
        && value.len() <= MAX_LAUNCH_ARG_BYTES
        && !value.starts_with('-')
        && !value.chars().any(char::is_control)
        && !breaks_out_on_windows(value);
    plain
        && match flag {
            "--permission-mode" => REPLAYED_PERMISSION_MODES.contains(&value),
            "--model" | "--fallback-model" => !value.chars().any(char::is_whitespace),
            _ => true,
        }
}

/// Whether `arg` could change the command line Claude Code receives on
/// Windows, where it goes through PowerShell to a native program, an npm
/// `.ps1` shim or a `.cmd` file: an embedded double quote, the characters
/// cmd.exe gives a meaning of their own (`&`, `|`, `<`, `>`, `^`, `%`), a
/// backquote, or a trailing backslash, which escapes the closing quote.
#[must_use]
pub fn breaks_out_on_windows(arg: &str) -> bool {
    arg.ends_with('\\')
        || arg
            .chars()
            .any(|c| matches!(c, '"' | '%' | '`' | '&' | '|' | '<' | '>' | '^'))
}

/// The launch flags that are replayed, and the names of those that are not.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FilteredArgs {
    /// The arguments that are replayed, in their order.
    pub kept: Vec<String>,
    /// The names of the flags that are not, each once, in their order:
    /// never their values. [`DROPPED_PROMPT`] for a prompt.
    pub dropped: Vec<String>,
}

impl FilteredArgs {
    /// Records a dropped flag by its name only: `-x=secret`, `-psecret` or
    /// anything else that does not look like a bare flag name is recorded
    /// as [`DROPPED_FLAG`], since it may hold a value.
    fn drop_name(&mut self, name: &str) {
        let name = if is_flag_name(name) || name == DROPPED_PROMPT {
            name
        } else {
            DROPPED_FLAG
        };
        if !self.dropped.iter().any(|known| known == name) {
            self.dropped.push(name.to_owned());
        }
    }
}

/// Splits the launch arguments of Claude Code into those that are replayed
/// when the session starts again and those that are not. See the
/// [module documentation](self).
///
/// A flag termx does not know is dropped with the words that follow it up
/// to the next flag: they may be its values, which may be secret. A flag
/// it knows with a value it does not accept is dropped the same way.
#[must_use]
pub fn filter_resume_args(args: &[String]) -> FilteredArgs {
    let mut filtered = FilteredArgs::default();
    let is_value = |arg: &String| !arg.starts_with('-');
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        index += 1;
        if arg == "--" {
            // Everything after is a prompt.
            if index < args.len() {
                filtered.drop_name(DROPPED_PROMPT);
            }
            break;
        }
        if is_value(arg) || arg == "-" {
            filtered.drop_name(DROPPED_PROMPT);
            continue;
        }
        let (name, inline) = match arg.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name, Some(value)),
            _ => (arg.as_str(), None),
        };
        // The words that follow, up to the next flag.
        let following = args[index..].iter().take_while(|arg| is_value(arg)).count();
        match arity_of(name) {
            Some(Arity::Switch) if inline.is_none() => filtered.kept.push(name.to_owned()),
            Some(Arity::One) => {
                let (value, used) = match inline {
                    Some(value) => (Some(value), 0),
                    None => (
                        args.get(index)
                            .filter(|arg| is_value(arg))
                            .map(String::as_str),
                        1,
                    ),
                };
                match value {
                    Some(value) if value_is_valid(name, value) => {
                        filtered.kept.push(name.to_owned());
                        filtered.kept.push(value.to_owned());
                        index += used;
                    }
                    _ => {
                        filtered.drop_name(name);
                        index += following;
                    }
                }
            }
            Some(Arity::Many) => {
                let mut values: Vec<&str> = inline.into_iter().collect();
                values.extend(args[index..index + following].iter().map(String::as_str));
                index += following;
                if !values.is_empty() && values.iter().all(|value| value_is_valid(name, value)) {
                    filtered.kept.push(name.to_owned());
                    filtered.kept.extend(values.into_iter().map(str::to_owned));
                } else {
                    filtered.drop_name(name);
                }
            }
            _ => {
                filtered.drop_name(name);
                index += following;
            }
        }
    }
    filtered
}

/// Why the launch arguments of a new session are refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InvalidArguments {
    /// A quote is not closed.
    #[error("a quote is not closed")]
    UnclosedQuote,
    /// Too many arguments, or too long, or with control characters.
    #[error(
        "at most {MAX_LAUNCH_ARGS} arguments of at most {MAX_LAUNCH_ARG_BYTES} bytes each, \
         {MAX_COMMAND_BYTES} in all, without control characters"
    )]
    Invalid,
    /// An argument has a character that would change the command line on
    /// Windows: see [`breaks_out_on_windows`].
    #[error(
        "on Windows a flag cannot contain a double quote, %, &, |, <, >, ^ or a backquote, \
         nor end with a backslash: {0} does"
    )]
    UnsafeOnWindows(String),
}

/// Checks the launch arguments of a new Claude Code session, for this
/// platform.
///
/// # Errors
///
/// [`InvalidArguments::Invalid`] for too many or too long arguments, or
/// arguments with control characters; on Windows,
/// [`InvalidArguments::UnsafeOnWindows`] for one that
/// [`breaks_out_on_windows`].
pub fn check_arguments(args: &[String]) -> Result<(), InvalidArguments> {
    check_arguments_for(args, cfg!(windows))
}

/// [`check_arguments`], for Windows when `windows`.
///
/// # Errors
///
/// As [`check_arguments`].
pub fn check_arguments_for(args: &[String], windows: bool) -> Result<(), InvalidArguments> {
    if windows && let Some(arg) = args.iter().find(|arg| breaks_out_on_windows(arg)) {
        let shown: String = arg.chars().take(40).collect();
        return Err(InvalidArguments::UnsafeOnWindows(shown));
    }
    let total: usize = args.iter().map(String::len).sum();
    let valid = args.len() <= MAX_LAUNCH_ARGS
        && total <= MAX_COMMAND_BYTES
        && args.iter().all(|arg| {
            !arg.is_empty()
                && arg.len() <= MAX_LAUNCH_ARG_BYTES
                && !arg.chars().any(char::is_control)
        });
    if valid {
        Ok(())
    } else {
        Err(InvalidArguments::Invalid)
    }
}

/// Splits the flags typed for a new Claude Code session into arguments, as
/// a shell would: words are separated by white space; single quotes keep
/// everything as it is; double quotes keep white space and single quotes,
/// and a backslash in them escapes a double quote or a backslash; outside
/// quotes, a backslash escapes a quote, a backslash or white space, and is
/// kept before anything else, so that a Windows path keeps its separators.
/// Nothing is expanded: no variables, no `~`, no globs.
///
/// # Errors
///
/// [`InvalidArguments`] for an unclosed quote and for what
/// [`check_arguments`] refuses on every platform.
pub fn split_arguments(text: &str) -> Result<Vec<String>, InvalidArguments> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut started = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                started = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => current.push(c),
                        None => return Err(InvalidArguments::UnclosedQuote),
                    }
                }
            }
            '"' => {
                started = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') if matches!(chars.peek(), Some('"' | '\\')) => {
                            current.extend(chars.next());
                        }
                        Some(c) => current.push(c),
                        None => return Err(InvalidArguments::UnclosedQuote),
                    }
                }
            }
            '\\' if chars
                .peek()
                .is_some_and(|next| matches!(next, '"' | '\'' | '\\') || next.is_whitespace()) =>
            {
                started = true;
                current.extend(chars.next());
            }
            c if c.is_whitespace() => {
                if started {
                    args.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            c => {
                started = true;
                current.push(c);
            }
        }
    }
    if started {
        args.push(current);
    }
    // What the platform refuses is told when the session is created.
    check_arguments_for(&args, false)?;
    Ok(args)
}

/// Programs that run a command as another user, usually root.
const ELEVATORS: &[&str] = &[
    "sudo",
    "sudoedit",
    "sudo-rs",
    "doas",
    "su",
    "pkexec",
    "run0",
    "gsudo",
    "runas",
    "dzdo",
    "pbrun",
    "pfexec",
    "ksu",
    "calife",
    "systemd-run",
    "machinectl",
];

/// Programs and keywords that run the command that follows them, so that
/// what follows is still in the position of a command.
const PREFIXES: &[&str] = &[
    "env",
    "command",
    "builtin",
    "exec",
    "eval",
    "nohup",
    "time",
    "nice",
    "ionice",
    "chrt",
    "taskset",
    "stdbuf",
    "timeout",
    "caffeinate",
    "xargs",
    "watch",
    "unbuffer",
    "noglob",
    "nocorrect",
    "setsid",
    "cmd",
    "start",
    "if",
    "then",
    "else",
    "elif",
    "while",
    "until",
    "do",
    "!",
    "{",
];

/// A word of a command line, or what separates two commands.
#[derive(Debug, PartialEq, Eq)]
enum Token {
    Word { text: String, quoted: bool },
    Separator,
}

/// Splits a command line into words and separators of commands: `;`,
/// `&`, `|`, new lines, parentheses, backquotes and `$(`. Quotes are
/// honoured roughly: this is for finding commands, not for running them.
fn tokens(line: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    let flush = |word: &mut String, quoted: &mut bool, tokens: &mut Vec<Token>| {
        if !word.is_empty() || *quoted {
            tokens.push(Token::Word {
                text: std::mem::take(word),
                quoted: *quoted,
            });
        }
        *quoted = false;
    };
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' => {
                quoted = true;
                for inner in chars.by_ref() {
                    if inner == c {
                        break;
                    }
                    word.push(inner);
                }
            }
            // An escape before what would mean something else; a path
            // separator on Windows otherwise.
            '\\' => match chars.peek() {
                Some(&next)
                    if next.is_whitespace()
                        || matches!(
                            next,
                            '\'' | '"' | '\\' | ';' | '&' | '|' | '(' | ')' | '`' | '$'
                        ) =>
                {
                    word.push(next);
                    chars.next();
                }
                _ => word.push('\\'),
            },
            ';' | '&' | '|' | '\n' | '\r' | '(' | ')' | '`' => {
                flush(&mut word, &mut quoted, &mut tokens);
                tokens.push(Token::Separator);
            }
            '$' if chars.peek() == Some(&'(') => {
                chars.next();
                flush(&mut word, &mut quoted, &mut tokens);
                tokens.push(Token::Separator);
            }
            c if c.is_whitespace() => flush(&mut word, &mut quoted, &mut tokens),
            c => word.push(c),
        }
    }
    flush(&mut word, &mut quoted, &mut tokens);
    tokens
}

/// The name of a program as typed: its file name, in lower case, without
/// `.exe`.
fn program_name(word: &str) -> String {
    let name = word
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(word)
        .to_lowercase();
    match name.strip_suffix(".exe") {
        Some(stem) => stem.to_owned(),
        None => name,
    }
}

/// Whether `word` sets a variable for the command (`NAME=value`).
fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty()
            && !name.starts_with(|c: char| c.is_ascii_digit())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// Whether `word`, after a prefix such as `nice` or `timeout`, is one of
/// its options or values rather than the command.
fn is_prefix_operand(word: &str) -> bool {
    let switch = word.starts_with('-') && word.len() > 1;
    let core = word.trim_end_matches(['s', 'm', 'h', 'd']);
    let number = core.starts_with(|c: char| c.is_ascii_digit())
        && core
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == ',');
    let cmd_switch = word.len() == 2
        && word.starts_with('/')
        && matches!(
            word.as_bytes()[1].to_ascii_lowercase(),
            b'c' | b'k' | b's' | b'q' | b'd' | b'b'
        );
    switch || number || cmd_switch || is_assignment(word)
}

/// The words that follow the word `word` (compared by address) up to the
/// end of its command.
fn rest_of_command<'a>(tokens: &'a [Token], word: &'a str) -> impl Iterator<Item = &'a str> {
    tokens
        .iter()
        .skip_while(move |token| !matches!(token, Token::Word { text, .. } if std::ptr::eq(text.as_str(), word)))
        .skip(1)
        .take_while(|token| matches!(token, Token::Word { .. }))
        .filter_map(|token| match token {
            Token::Word { text, .. } => Some(text.as_str()),
            Token::Separator => None,
        })
}

/// How deep [`elevation_of`] looks into quoted commands (`sh -c "..."`).
const MAX_NESTING: usize = 3;

/// The program through which `line` gains elevated privileges, if it does:
/// `sudo`, `doas`, `su`, `pkexec`, `run0`, `gsudo`, `runas` and their
/// kind in the position of a command (at the start of the line, after `;`,
/// `&&`, `|`, `(` or `$(`, after variables set for the command and after
/// programs that run the rest of the line, such as `env`, `nohup` or
/// `timeout 10`); PowerShell's `Start-Process` with `-Verb RunAs`; and
/// `osascript` asking for administrator privileges. Quoted text with white
/// space is looked into as a command line of its own, so `sh -c "sudo x"`
/// counts as well.
///
/// This errs on the side of caution: `echo "sudo is great"` counts too. An
/// elevated command only loses being started again by termx.
#[must_use]
pub fn elevation_of(line: &str) -> Option<String> {
    elevation_within(line, 0)
}

fn elevation_within(line: &str, depth: usize) -> Option<String> {
    let tokens = tokens(line);
    let words = || {
        tokens.iter().filter_map(|token| match token {
            Token::Word { text, .. } => Some(text.as_str()),
            Token::Separator => None,
        })
    };
    let lower: Vec<String> = words().map(str::to_lowercase).collect();
    if lower
        .windows(2)
        .any(|pair| pair[0] == "-verb" && pair[1] == "runas")
        || lower.iter().any(|word| word == "-verb:runas")
    {
        return Some("Start-Process -Verb RunAs".to_owned());
    }
    if lower.iter().any(|word| word == "osascript")
        && lower
            .iter()
            .any(|word| word.contains("administrator privileges"))
    {
        return Some("osascript".to_owned());
    }

    let mut command_position = true;
    let mut after_prefix = false;
    for token in &tokens {
        let Token::Word { text, quoted } = token else {
            command_position = true;
            after_prefix = false;
            continue;
        };
        if depth < MAX_NESTING
            && *quoted
            && text.contains(char::is_whitespace)
            && let Some(found) = elevation_within(text, depth + 1)
        {
            return Some(found);
        }
        if !command_position {
            continue;
        }
        if is_assignment(text) || (after_prefix && is_prefix_operand(text)) {
            continue;
        }
        let name = program_name(text);
        // A unit of the user's own service manager is not elevated.
        if name == "systemd-run" && rest_of_command(&tokens, text).any(|word| word == "--user") {
            after_prefix = true;
            continue;
        }
        if ELEVATORS.contains(&name.as_str()) {
            return Some(name);
        }
        if PREFIXES.contains(&name.as_str()) {
            after_prefix = true;
            continue;
        }
        command_position = false;
        after_prefix = false;
    }
    None
}

/// Whether termx itself runs with elevated privileges: as root (an
/// effective user id of 0) on Unix, started with "Run as administrator"
/// on Windows (see `windows_token_is_elevated`). Everything it starts is
/// then elevated too.
#[must_use]
pub fn process_is_elevated() -> bool {
    #[cfg(unix)]
    {
        rustix::process::geteuid().is_root()
    }
    #[cfg(windows)]
    {
        windows_token_is_elevated()
    }
    #[cfg(not(any(unix, windows)))]
    {
        false
    }
}

/// Whether this process was elevated on purpose ("Run as administrator"):
/// its token is the full one of a split (UAC) token. With UAC turned off
/// every process of an administrator holds a full token without anyone
/// asking for it, as on CI machines: that is not counted, or nothing would
/// ever be resumed there.
#[cfg(windows)]
#[allow(unsafe_code)]
fn windows_token_is_elevated() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION_TYPE, TOKEN_QUERY, TokenElevationType,
        TokenElevationTypeFull,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: plain call; the handle is closed below.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) } == 0 {
        return false;
    }
    let mut kind: TOKEN_ELEVATION_TYPE = 0;
    let mut size = 0u32;
    // SAFETY: the buffer is a TOKEN_ELEVATION_TYPE of the size given.
    let read = unsafe {
        GetTokenInformation(
            token,
            TokenElevationType,
            (&raw mut kind).cast(),
            u32::try_from(std::mem::size_of::<TOKEN_ELEVATION_TYPE>()).unwrap_or(0),
            &raw mut size,
        )
    };
    // SAFETY: opened above.
    unsafe { CloseHandle(token) };
    read != 0 && kind == TokenElevationTypeFull
}

/// Most folders of `projects` looked at by [`conversation_on_disk`].
const MAX_PROJECT_FOLDERS: usize = 10_000;

/// The name of the folder of `projects` in which Claude Code keeps the
/// conversations started in `cwd`: the path with every character other
/// than an ASCII letter or digit replaced by `-`.
#[must_use]
pub fn claude_project_folder(cwd: &Path) -> String {
    cwd.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// Whether Claude Code still has the conversation `id`, started in `cwd`:
/// whether a `projects/<folder>/<id>.jsonl` exists in its configuration
/// directory `claude_dir`. Only names are looked at: no file is opened.
///
/// `Some(false)` only when Claude Code clearly keeps the conversations of
/// `cwd` there (its folder of `projects` exists) and none of its folders
/// has this one. `None` when it cannot be told: the identifier is not one,
/// there is no such folder (Claude Code may have been given another
/// configuration directory than termx sees, or keep its conversations
/// elsewhere), or there were too many folders to look at.
#[must_use]
pub fn conversation_on_disk(claude_dir: &Path, cwd: &Path, id: &str) -> Option<bool> {
    match find_conversation(claude_dir, cwd, id) {
        Conversation::Found(_) => Some(true),
        Conversation::Missing => Some(false),
        Conversation::Unknown => None,
    }
}

/// What [`find_conversation`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Conversation {
    /// The file of the conversation.
    Found(std::path::PathBuf),
    /// Claude Code keeps the conversations of the folder there, and not
    /// this one.
    Missing,
    /// It cannot be told.
    Unknown,
}

/// Looks for the file of the conversation `id`: see
/// [`conversation_on_disk`].
#[must_use]
pub fn find_conversation(claude_dir: &Path, cwd: &Path, id: &str) -> Conversation {
    if !is_valid_claude_session_id(id) {
        return Conversation::Unknown;
    }
    let projects = claude_dir.join("projects");
    let Ok(entries) = std::fs::read_dir(&projects) else {
        return Conversation::Unknown;
    };
    let file = format!("{id}.jsonl");
    for (looked, entry) in entries.filter_map(Result::ok).enumerate() {
        if looked >= MAX_PROJECT_FOLDERS {
            return Conversation::Unknown;
        }
        let path = entry.path().join(&file);
        if path.is_file() {
            return Conversation::Found(path);
        }
    }
    if projects.join(claude_project_folder(cwd)).is_dir() {
        Conversation::Missing
    } else {
        Conversation::Unknown
    }
}

/// Why a session will not be resumed, with a message for the user. Part of
/// a [`Session`](super::Session) while it lasts; a frontend shows it on the
/// session instead of offering to resume it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[non_exhaustive]
pub enum ResumeBlock {
    /// The folder of the session does not exist any more. Cleared once it
    /// does again.
    FolderMissing {
        /// What to tell the user.
        message: String,
    },
    /// Claude Code no longer has the conversation of the session. A new
    /// one can be started in the folder.
    ConversationNotFound {
        /// What to tell the user.
        message: String,
    },
    /// Resuming the conversation failed: Claude Code exited with an error
    /// right away. It is not tried again; a new conversation can be
    /// started in the folder.
    ResumeFailed {
        /// What to tell the user, with the reason.
        message: String,
    },
    /// The session runs an elevated command, or termx ran elevated: it is
    /// never started again by termx.
    Elevated {
        /// What to tell the user.
        message: String,
    },
}

impl ResumeBlock {
    /// For a folder that is gone.
    #[must_use]
    pub fn folder_missing() -> Self {
        Self::FolderMissing {
            message: "The folder of this session does not exist any more.".to_owned(),
        }
    }

    /// For a conversation Claude Code no longer has.
    #[must_use]
    pub fn conversation_not_found() -> Self {
        Self::ConversationNotFound {
            message: "Claude Code no longer has the conversation of this session.".to_owned(),
        }
    }

    /// For a resume that failed: `reason` says how.
    #[must_use]
    pub fn resume_failed(reason: impl std::fmt::Display) -> Self {
        Self::ResumeFailed {
            message: format!(
                "Resuming the conversation failed ({reason}); termx will not try again."
            ),
        }
    }

    /// For an elevated command. `through` is the program that elevates it,
    /// or `None` when termx itself ran elevated.
    #[must_use]
    pub fn elevated(through: Option<&str>) -> Self {
        let message = match through {
            Some(program) => format!(
                "This command runs with elevated privileges (through {program}): termx never \
                 starts it again. Run it yourself from a shell."
            ),
            None => "termx ran as root or as an administrator when this session was started: \
                     it is not resumed."
                .to_owned(),
        };
        Self::Elevated { message }
    }

    /// For a session of another run, while termx runs elevated.
    #[must_use]
    pub fn elevated_now() -> Self {
        Self::Elevated {
            message: "termx runs as root or as an administrator: this session is not resumed \
                      while it does."
                .to_owned(),
        }
    }

    /// The message for the user.
    #[must_use]
    pub fn message(&self) -> &str {
        match self {
            Self::FolderMissing { message }
            | Self::ConversationNotFound { message }
            | Self::ResumeFailed { message }
            | Self::Elevated { message } => message,
        }
    }

    /// Whether this is remembered in the state file: what termx cannot see
    /// again by looking, a resume that failed. The others are looked at
    /// again at every start, so that one seen by mistake (a conversation
    /// looked for in the wrong place) does not last.
    #[must_use]
    pub fn is_remembered(&self) -> bool {
        matches!(self, Self::ResumeFailed { .. })
    }
}

/// Reads an optional [`ResumeBlock`] from the state file, as `None` when it
/// is one this version does not know: the session itself must not be lost
/// over it.
pub(crate) fn lenient_block<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<ResumeBlock>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

/// Reads a list of texts from the state file, as empty when it is not one.
pub(crate) fn lenient_texts<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<String>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// Quotes `arg` for a script of `family`, so that the shell passes it on
/// as one argument, as it is.
pub(crate) fn quote(arg: &str, family: super::launch::ShellFamily) -> String {
    use super::launch::ShellFamily;
    match family {
        ShellFamily::Posix | ShellFamily::Other => format!("'{}'", arg.replace('\'', r"'\''")),
        ShellFamily::Fish => format!("'{}'", arg.replace('\\', r"\\").replace('\'', r"\'")),
        ShellFamily::PowerShell => {
            // Typographic quotes close a string in PowerShell too.
            let escaped: String = arg
                .chars()
                .flat_map(|c| {
                    let doubled =
                        matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}');
                    std::iter::once(c).chain(doubled.then_some(c))
                })
                .collect();
            format!("'{escaped}'")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(text: &str) -> Vec<String> {
        split_arguments(text).unwrap()
    }

    fn filtered(text: &str) -> (String, Vec<String>) {
        let filtered = filter_resume_args(&args(text));
        (filtered.kept.join(" "), filtered.dropped)
    }

    #[test]
    fn known_flags_are_replayed() {
        assert_eq!(
            filtered("--model opus --permission-mode plan --add-dir ../lib /tmp/x --verbose"),
            (
                "--model opus --permission-mode plan --add-dir ../lib /tmp/x --verbose".to_owned(),
                vec![]
            )
        );
        assert_eq!(
            filtered("--model=sonnet --add-dir=../lib --disallowedTools Bash Edit"),
            (
                "--model sonnet --add-dir ../lib --disallowedTools Bash Edit".to_owned(),
                vec![]
            )
        );
        for mode in REPLAYED_PERMISSION_MODES {
            assert_eq!(
                filtered(&format!("--permission-mode {mode}")).0,
                format!("--permission-mode {mode}")
            );
        }
    }

    #[test]
    fn flags_that_skip_permissions_are_never_replayed() {
        assert_eq!(
            filtered("--dangerously-skip-permissions --model opus"),
            (
                "--model opus".to_owned(),
                vec!["--dangerously-skip-permissions".to_owned()]
            )
        );
        assert_eq!(
            filtered("--permission-mode bypassPermissions --add-dir src"),
            (
                "--add-dir src".to_owned(),
                vec!["--permission-mode".to_owned()]
            )
        );
        assert_eq!(
            filtered("--permission-mode=bypassPermissions").1,
            vec!["--permission-mode".to_owned()]
        );
        for flag in [
            "--allow-dangerously-skip-permissions",
            "--allowedTools Bash",
            "--allowed-tools Bash",
            "--settings ./s.json",
            "--permission-prompt-tool mcp__x",
        ] {
            let (kept, dropped) = filtered(flag);
            assert_eq!(kept, "", "{flag}");
            assert_eq!(dropped.len(), 1, "{flag}");
        }
    }

    #[test]
    fn values_of_dropped_flags_are_never_recorded() {
        let (kept, dropped) =
            filtered(r#"--mcp-config '{"env":{"TOKEN":"sk-secret"}}' --api-key sk-2 --model opus"#);
        assert_eq!(kept, "--model opus");
        assert_eq!(dropped, ["--mcp-config", "--api-key"]);
        let (kept, dropped) = filtered("--api-key=sk-secret");
        assert_eq!(kept, "");
        assert_eq!(dropped, ["--api-key"]);
        assert!(!format!("{dropped:?}").contains("sk-"));
    }

    #[test]
    fn prompts_and_session_flags_are_dropped() {
        assert_eq!(
            filtered("'fix the bug' --model opus"),
            ("--model opus".to_owned(), vec![DROPPED_PROMPT.to_owned()])
        );
        assert_eq!(
            filtered("--verbose -- delete everything"),
            ("--verbose".to_owned(), vec![DROPPED_PROMPT.to_owned()])
        );
        for flag in [
            "--resume abc",
            "-r abc",
            "--continue",
            "-c",
            "--session-id abc",
            "-p hello",
            "--print",
            "--fork-session",
        ] {
            assert_eq!(filtered(flag).0, "", "{flag}");
        }
    }

    #[test]
    fn known_flags_with_bad_values_are_dropped() {
        assert_eq!(filtered("--model").1, ["--model"]);
        assert_eq!(
            filtered("--model --verbose"),
            ("--verbose".to_owned(), vec!["--model".to_owned()])
        );
        assert_eq!(filtered("--add-dir").1, ["--add-dir"]);
        assert_eq!(filtered("--verbose=yes").1, ["--verbose"]);
        assert_eq!(filtered("--model 'two words'").1, ["--model"]);
        assert_eq!(filtered("--permission-mode yolo").1, ["--permission-mode"]);
    }

    #[test]
    fn dropped_names_are_listed_once() {
        assert_eq!(filtered("--foo 1 --foo 2 x").1, ["--foo"],);
    }

    #[test]
    fn filtering_what_was_kept_keeps_it() {
        let once = filter_resume_args(&args(
            "--model opus --dangerously-skip-permissions --add-dir a b --permission-mode plan",
        ));
        assert_eq!(filter_resume_args(&once.kept).kept, once.kept);
        assert!(filter_resume_args(&once.kept).dropped.is_empty());
    }

    #[test]
    fn arguments_are_split_like_a_shell_does() {
        assert_eq!(args("  --model  opus "), ["--model", "opus"]);
        assert_eq!(
            args(r#"--add-dir "my dir" 'it''s'"#),
            ["--add-dir", "my dir", "its"]
        );
        assert_eq!(args(r#""a \"b\" \\ c""#), [r#"a "b" \ c"#]);
        assert_eq!(args(r"a\ b"), ["a b"]);
        assert_eq!(
            args(r"--add-dir C:\work\lib"),
            ["--add-dir", r"C:\work\lib"]
        );
        assert_eq!(split_arguments("''"), Err(InvalidArguments::Invalid));
        assert_eq!(args("$HOME ~ *"), ["$HOME", "~", "*"]);
        assert_eq!(
            split_arguments("'open"),
            Err(InvalidArguments::UnclosedQuote)
        );
        assert_eq!(
            split_arguments("\"open"),
            Err(InvalidArguments::UnclosedQuote)
        );
        assert_eq!(split_arguments("a\u{7}b"), Err(InvalidArguments::Invalid));
        let many = vec!["x"; MAX_LAUNCH_ARGS + 1].join(" ");
        assert_eq!(split_arguments(&many), Err(InvalidArguments::Invalid));
        assert_eq!(split_arguments(""), Ok(vec![]));
    }

    #[test]
    fn elevated_commands_are_recognised() {
        for line in [
            "sudo systemctl restart nginx",
            "/usr/bin/sudo -E make install",
            "doas pkg_add vim",
            "su -c 'make install'",
            "pkexec apt upgrade",
            "run0 journalctl -f",
            "gsudo choco upgrade all",
            "runas /user:Administrator cmd",
            "RUNAS.EXE /user:admin x",
            "cd /srv && sudo ./deploy.sh",
            "make; sudo make install",
            "echo hi | sudo tee /etc/x",
            "FOO=1 BAR=2 sudo env",
            "env -i PATH=/bin sudo ls",
            "nohup sudo ./server &",
            "timeout 10s sudo ls",
            "nice -n 5 doas ls",
            "(sudo ls)",
            "echo $(sudo cat /etc/shadow)",
            "echo `sudo id`",
            "sh -c \"sudo tail -f /var/log/syslog\"",
            "bash -lc 'cd /x && doas ./run'",
            "Start-Process pwsh -Verb RunAs",
            "start-process -verb runas notepad",
            "cmd /c runas /user:admin x",
            "osascript -e 'do shell script \"ls\" with administrator privileges'",
            "if true; then sudo ls; fi",
            "xargs sudo rm",
            "Start-Process notepad -Verb:RunAs",
            "systemd-run --pty bash",
            "machinectl shell root@",
            "systemd-run --pty bash -c 'apt upgrade'",
            "setsid sudo ./daemon",
        ] {
            assert!(elevation_of(line).is_some(), "{line}");
        }
        assert_eq!(elevation_of("sudo ls").as_deref(), Some("sudo"));
        assert_eq!(
            elevation_of("C:\\Tools\\gsudo.exe x").as_deref(),
            Some("gsudo")
        );
    }

    #[test]
    fn ordinary_commands_are_not_elevated() {
        for line in [
            "pnpm dev",
            "ssh -N -L 8080:localhost:80 host",
            "cargo watch -x test",
            "echo sudo",
            "grep sudo /var/log/auth.log",
            "./sudoku",
            "sudoers-lint",
            "docker run --rm -it ubuntu",
            "npm run su",
            "systemd-run --user --unit=x pnpm dev",
            "please check",
            "ls /usr/bin/sudo",
            "kubectl port-forward svc/x 8080",
        ] {
            assert_eq!(elevation_of(line), None, "{line}");
        }
    }

    #[test]
    fn a_conversation_is_looked_for_by_name_only() {
        let dir = tempfile::tempdir().unwrap();
        let id = "0b9d6f7e-3c1a-4f3e-9a55-2f6f1f0f8a10";
        let cwd = Path::new("/work/my app.v2");
        assert_eq!(claude_project_folder(cwd), "-work-my-app-v2");
        assert_eq!(conversation_on_disk(dir.path(), cwd, id), None);
        // Conversations of other folders only: this one cannot be told.
        let other = dir.path().join("projects").join("-work-other");
        std::fs::create_dir_all(&other).unwrap();
        assert_eq!(conversation_on_disk(dir.path(), cwd, id), None);
        // The folder of the session is there, without the conversation.
        let project = dir.path().join("projects").join("-work-my-app-v2");
        std::fs::create_dir_all(&project).unwrap();
        assert_eq!(conversation_on_disk(dir.path(), cwd, id), Some(false));
        // Found wherever it is.
        std::fs::write(other.join(format!("{id}.jsonl")), "").unwrap();
        assert_eq!(conversation_on_disk(dir.path(), cwd, id), Some(true));
        assert_eq!(conversation_on_disk(dir.path(), cwd, "../x"), None);
    }

    #[test]
    fn values_that_would_break_out_on_windows_are_not_replayed() {
        for value in [
            r#"x" --dangerously-skip-permissions "y"#,
            "a&calc",
            "a|b",
            "%PATH%",
            "a^b",
            "a<b",
            "a`b",
            r"C:\my dir\",
        ] {
            let args = vec!["--add-dir".to_owned(), value.to_owned()];
            let filtered = filter_resume_args(&args);
            assert!(filtered.kept.is_empty(), "{value}");
            assert_eq!(filtered.dropped, ["--add-dir"], "{value}");
        }
        let fine = vec!["--add-dir".to_owned(), r"C:\work\lib".to_owned()];
        assert_eq!(filter_resume_args(&fine).kept, fine);
    }

    #[test]
    fn the_first_start_refuses_on_windows_what_could_break_out() {
        let args = |list: &[&str]| list.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
        let quote = args(&["--add-dir", "x\" --dangerously-skip-permissions \"y"]);
        assert!(matches!(
            check_arguments_for(&quote, true),
            Err(InvalidArguments::UnsafeOnWindows(_))
        ));
        for bad in [
            "a&b", "%PATH%", "a^b", "a|b", "a<b", "a>b", "a`b", r"C:\dir\",
        ] {
            assert!(
                matches!(
                    check_arguments_for(&args(&["--add-dir", bad]), true),
                    Err(InvalidArguments::UnsafeOnWindows(_))
                ),
                "{bad}"
            );
            // Elsewhere every argument is quoted for the shell.
            assert_eq!(
                check_arguments_for(&args(&["--add-dir", bad]), false),
                Ok(())
            );
        }
        assert_eq!(
            check_arguments_for(
                &args(&["--add-dir", r"C:\work\lib", "--model", "opus"]),
                true
            ),
            Ok(())
        );
    }

    #[test]
    fn only_bare_flag_names_are_recorded() {
        let dropped = |arg: &str| filter_resume_args(&[arg.to_owned()]).dropped;
        assert_eq!(dropped("-x=secret"), [DROPPED_FLAG]);
        assert_eq!(dropped("-psecret"), [DROPPED_FLAG]);
        assert_eq!(dropped("--token=sk-1"), ["--token"]);
        assert_eq!(dropped("-p"), ["-p"]);
        assert_eq!(dropped(&format!("--{}", "a".repeat(80))), [DROPPED_FLAG]);
        assert!(is_flag_name("--mcp-config"));
        assert!(!is_flag_name("--"));
        assert!(!is_flag_name("--1x"));
    }

    #[test]
    fn blocks_are_tagged_and_unknown_ones_are_ignored() {
        let json = serde_json::to_value(ResumeBlock::resume_failed("exit code 1")).unwrap();
        assert_eq!(json["kind"], "resumeFailed");
        assert!(json["message"].as_str().unwrap().contains("exit code 1"));
        assert!(ResumeBlock::resume_failed("x").is_remembered());
        assert!(!ResumeBlock::conversation_not_found().is_remembered());
        assert!(!ResumeBlock::folder_missing().is_remembered());
        assert!(!ResumeBlock::elevated(None).is_remembered());

        #[derive(Deserialize)]
        struct Holder {
            #[serde(default, deserialize_with = "lenient_block")]
            block: Option<ResumeBlock>,
        }
        let read = |text: &str| serde_json::from_str::<Holder>(text).unwrap().block;
        assert_eq!(
            read(r#"{"block":{"kind":"fromTheFuture","message":"x"}}"#),
            None
        );
        assert_eq!(read("{}"), None);
        assert_eq!(read(r#"{"block":null}"#), None);
        assert_eq!(
            read(r#"{"block":{"kind":"resumeFailed","message":"m"}}"#),
            Some(ResumeBlock::ResumeFailed {
                message: "m".to_owned()
            })
        );
    }

    #[test]
    fn arguments_are_quoted_for_each_shell() {
        use super::super::launch::ShellFamily;
        assert_eq!(quote("it's", ShellFamily::Posix), r"'it'\''s'");
        assert_eq!(quote(r"a\'b", ShellFamily::Fish), r"'a\\\'b'");
        assert_eq!(quote("it's", ShellFamily::PowerShell), "'it''s'");
        assert_eq!(
            quote("a\u{2019}b", ShellFamily::PowerShell),
            "'a\u{2019}\u{2019}b'"
        );
        assert_eq!(quote("$(x) `y`", ShellFamily::Posix), "'$(x) `y`'");
    }
}

//! What each command of `termx` does, and what it prints.
//!
//! Inside termx every command goes through its socket, so that the change
//! is validated and applied by the running termx exactly as an edit in its
//! settings would be. Outside termx there is no window to talk to (and no
//! ticket: nothing outside termx may drive it), so:
//!
//! - the configuration commands work on the file directly, validating
//!   every change with the same code termx uses, and as a tool
//!   (`Caller::Tool`) like through the socket, so the settings only the user
//!   changes are refused there too; a running termx picks the change up
//!   with its hot reload;
//! - the others say they need termx, with exit status 3.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};
use termx_protocol::control::{
    ConfigChange, ConfigPatch, ConfigValue, Keybindings, Problem, Schema, SessionCapture,
    SessionCreated, SessionRenamed, SessionSent, SessionWaited, Sessions, Severity, ThemePreview,
    Themes, Validation, WaitOutcome,
};
use termx_protocol::service::{ConfigError, ConfigService};
use termx_protocol::{ErrorKind, Op, Response, WireError};

use crate::cli::{Cli, Command, ConfigCommand, KeysCommand, Kind, SessionCommand, ThemeCommand};
use crate::connect::{Failure, Termx};

/// Exit status: refused or failed.
pub const EXIT_FAILED: u8 = 1;
/// Exit status: not inside termx, or termx cannot be reached.
pub const EXIT_OUTSIDE: u8 = 3;
/// Exit status: the configuration would not be valid.
pub const EXIT_INVALID: u8 = 4;
/// Exit status: asked too often.
pub const EXIT_RATE_LIMITED: u8 = 5;
/// Exit status: only the user may change it, in the settings of termx.
pub const EXIT_REQUIRES_USER: u8 = 6;

/// What a command printed, and its exit status.
pub struct Outcome {
    pub status: u8,
}

/// Where a command reads and prints.
pub struct Io<'a> {
    pub env: &'a dyn Fn(&str) -> Option<String>,
    pub out: &'a mut dyn Write,
    pub err: &'a mut dyn Write,
    pub cwd: Option<PathBuf>,
    /// The configuration outside termx, when this build has one.
    pub direct: Option<Arc<dyn ConfigService>>,
}

/// The answer of a command: a result to print, or why not.
type Answer = Result<Printed, Failure>;

/// A result, as JSON and as text.
struct Printed {
    json: Value,
    text: String,
    /// Warnings, printed on the standard error in text mode.
    notes: Vec<String>,
    status: u8,
}

impl Printed {
    fn new(json: Value, text: impl Into<String>) -> Self {
        Self {
            json,
            text: text.into(),
            notes: Vec::new(),
            status: 0,
        }
    }
}

/// Runs `cli`.
pub fn run(cli: Cli, io: &mut Io<'_>) -> Outcome {
    let termx = Termx::from_env(io.env);
    let answer = match cli.command {
        Command::Config(command) => config(command, termx.as_ref(), io),
        Command::Theme(command) => theme(command, termx.as_ref(), io),
        Command::Keys(command) => keys(command, termx.as_ref(), io),
        Command::Session(command) => session(command, termx.as_ref()),
        Command::Open { path } => open(&path, termx.as_ref()),
        Command::Notify { title, body } => {
            ask(termx.as_ref(), Op::Notify { title, body }).map(|_| Printed::new(json!({}), ""))
        }
        Command::Mcp => {
            let stdin = std::io::stdin().lock();
            // Only the variables of termx, read once, shared by the calls.
            let vars: std::collections::HashMap<&str, String> = termx_protocol::ENV_VARIABLES
                .iter()
                .filter_map(|name| (io.env)(name).map(|value| (*name, value)))
                .collect();
            let env = move |name: &str| vars.get(name).cloned();
            let status = match crate::mcp::serve(stdin, std::io::stdout(), &env) {
                Ok(()) => 0,
                Err(_) => EXIT_FAILED,
            };
            return Outcome { status };
        }
    };
    print(answer, cli.json, io)
}

fn print(answer: Answer, json: bool, io: &mut Io<'_>) -> Outcome {
    match answer {
        Ok(printed) => {
            if json {
                let _ = writeln!(io.out, "{}", printed.json);
            } else {
                if !printed.text.is_empty() {
                    let _ = writeln!(io.out, "{}", printed.text.trim_end());
                }
                for note in &printed.notes {
                    let _ = writeln!(io.err, "termx: {note}");
                }
            }
            Outcome {
                status: printed.status,
            }
        }
        Err(failure) => {
            let status = match &failure {
                Failure::OutsideTermx | Failure::Unreachable(_) => EXIT_OUTSIDE,
                Failure::Refused(error) => match error.kind {
                    ErrorKind::Invalid => EXIT_INVALID,
                    ErrorKind::RateLimited => EXIT_RATE_LIMITED,
                    ErrorKind::RequiresUser => EXIT_REQUIRES_USER,
                    _ => EXIT_FAILED,
                },
            };
            if json {
                let details = match &failure {
                    Failure::Refused(error) => error.details.clone(),
                    _ => None,
                };
                let mut error = json!({ "kind": failure.kind(), "message": failure.message() });
                if let Some(details) = details {
                    error["details"] = details;
                }
                let _ = writeln!(io.out, "{}", json!({ "error": error }));
            } else {
                let _ = writeln!(io.err, "termx: {}", failure.message());
                if let Failure::Refused(WireError {
                    details: Some(details),
                    ..
                }) = &failure
                    && let Ok(problems) = serde_json::from_value::<Vec<Problem>>(details.clone())
                {
                    for problem in problems {
                        let _ = writeln!(io.err, "  {}", describe_problem(&problem));
                    }
                }
            }
            Outcome { status }
        }
    }
}

fn ask(termx: Option<&Termx>, op: Op) -> Result<Response, Failure> {
    termx.ok_or(Failure::OutsideTermx)?.ask(op)
}

fn result<T: serde::de::DeserializeOwned>(response: &Response) -> Result<(T, Value), Failure> {
    let value = response.result.clone().unwrap_or(Value::Null);
    let typed = response.result_as::<T>().map_err(|_| {
        Failure::Unreachable("termx answered something this command does not understand".to_owned())
    })?;
    Ok((typed, value))
}

/// The configuration outside termx, or why there is none.
fn direct(io: &Io<'_>) -> Result<Arc<dyn ConfigService>, Failure> {
    io.direct.clone().ok_or_else(|| {
        Failure::Unreachable(
            "not running inside termx, and no configuration folder could be found (set TERMX_CONFIG_DIR)".to_owned(),
        )
    })
}

fn refused(kind: ErrorKind, message: String, details: Option<Value>) -> Failure {
    Failure::Refused(WireError {
        kind,
        message,
        details,
    })
}

impl From<ConfigError> for Failure {
    fn from(error: ConfigError) -> Self {
        match error {
            ConfigError::Invalid(problems) => refused(
                ErrorKind::Invalid,
                "nothing was changed: the configuration would not be valid".to_owned(),
                serde_json::to_value(problems).ok(),
            ),
            ConfigError::NotFound(message) => refused(ErrorKind::NotFound, message, None),
            ConfigError::Io(message) => refused(ErrorKind::Internal, message, None),
            ConfigError::Unavailable(message) => refused(ErrorKind::Unavailable, message, None),
            ConfigError::RequiresUser { keys, message } => refused(
                ErrorKind::RequiresUser,
                message,
                Some(serde_json::json!({ "keys": keys })),
            ),
        }
    }
}

fn config(command: ConfigCommand, termx: Option<&Termx>, io: &Io<'_>) -> Answer {
    match command {
        ConfigCommand::Get { key } => {
            let value = match termx {
                Some(termx) => result::<ConfigValue>(&termx.ask(Op::ConfigGet { key })?)?.0,
                None => {
                    let config = direct(io)?;
                    let (value, set_in_file) = config.get(key.as_deref())?;
                    ConfigValue {
                        key,
                        value,
                        set_in_file,
                        path: config.path().display().to_string(),
                        problems: config.problems(),
                    }
                }
            };
            let mut printed = Printed::new(
                serde_json::to_value(&value).unwrap_or_default(),
                describe_value(value.key.as_deref(), &value.value),
            );
            if !value.problems.is_empty() {
                printed.notes.push(format!(
                    "{} has problems; its last good version is in effect:",
                    value.path
                ));
                printed
                    .notes
                    .extend(value.problems.iter().map(describe_problem));
            }
            Ok(printed)
        }
        ConfigCommand::Set {
            key,
            value,
            dry_run,
        } => change(
            vec![ConfigPatch {
                key,
                value: Some(parse_value(&value)),
            }],
            dry_run,
            termx,
            io,
        ),
        ConfigCommand::Unset { key, dry_run } => {
            change(vec![ConfigPatch { key, value: None }], dry_run, termx, io)
        }
        ConfigCommand::Path => {
            let path = match termx {
                Some(termx) => {
                    let (value, _) =
                        result::<ConfigValue>(&termx.ask(Op::ConfigGet { key: None })?)?;
                    expand_home(&value.path, io.env)
                }
                None => direct(io)?.path(),
            };
            Ok(Printed::new(
                json!({ "path": path.display().to_string() }),
                path.display().to_string(),
            ))
        }
        ConfigCommand::Validate { file } => {
            let (text, shown) = match file {
                Some(file) => {
                    let file = match &io.cwd {
                        Some(cwd) if file.is_relative() => cwd.join(file),
                        _ => file,
                    };
                    let text = std::fs::read_to_string(&file).map_err(|error| {
                        refused(
                            ErrorKind::NotFound,
                            format!("could not read {}: {error}", file.display()),
                            None,
                        )
                    })?;
                    (Some(text), file.display().to_string())
                }
                None => (None, String::new()),
            };
            let validation = match termx {
                Some(termx) => {
                    let text = match text {
                        Some(text) => text,
                        None => {
                            let (value, _) =
                                result::<ConfigValue>(&termx.ask(Op::ConfigGet { key: None })?)?;
                            let path = expand_home(&value.path, io.env);
                            read_or_empty(&path)?
                        }
                    };
                    if text.len() > termx_protocol::MAX_MESSAGE_BYTES - 1024 {
                        match &io.direct {
                            Some(config) => validate_here(config.as_ref(), &text),
                            None => {
                                return Err(refused(
                                    ErrorKind::Invalid,
                                    "the file is too large to check through termx".to_owned(),
                                    None,
                                ));
                            }
                        }
                    } else {
                        result::<Validation>(&termx.ask(Op::ConfigValidate { text })?)?.0
                    }
                }
                None => {
                    let config = direct(io)?;
                    let text = match text {
                        Some(text) => text,
                        None => read_or_empty(&config.path())?,
                    };
                    validate_here(config.as_ref(), &text)
                }
            };
            let mut text = if validation.valid {
                if shown.is_empty() {
                    "The configuration is valid.".to_owned()
                } else {
                    format!("{shown} is valid.")
                }
            } else {
                "The configuration is not valid:".to_owned()
            };
            for problem in &validation.problems {
                text.push_str("\n  ");
                text.push_str(&describe_problem(problem));
            }
            let mut printed =
                Printed::new(serde_json::to_value(&validation).unwrap_or_default(), text);
            if !validation.valid {
                printed.status = EXIT_INVALID;
            }
            Ok(printed)
        }
        ConfigCommand::Schema => {
            let schema = match termx {
                Some(termx) => result::<Schema>(&termx.ask(Op::ConfigSchema)?)?.0.schema,
                None => direct(io)?.schema(),
            };
            let text = serde_json::to_string_pretty(&schema).unwrap_or_default();
            Ok(Printed::new(schema, text))
        }
    }
}

fn validate_here(config: &dyn ConfigService, text: &str) -> Validation {
    let problems = config.validate(text);
    Validation {
        valid: !problems.iter().any(|p| p.severity == Severity::Error),
        problems,
    }
}

fn read_or_empty(path: &Path) -> Result<String, Failure> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(refused(
            ErrorKind::Internal,
            format!("could not read {}: {error}", path.display()),
            None,
        )),
    }
}

fn change(patches: Vec<ConfigPatch>, dry_run: bool, termx: Option<&Termx>, io: &Io<'_>) -> Answer {
    let change = match termx {
        Some(termx) => result::<ConfigChange>(&termx.ask(Op::ConfigSet { patches, dry_run })?)?.0,
        None => {
            let config = direct(io)?;
            let applied = config.apply(&patches, dry_run)?;
            ConfigChange {
                applied: !dry_run && !applied.diff.is_empty(),
                diff: applied.diff,
                warnings: applied.warnings,
                path: config.path().display().to_string(),
            }
        }
    };
    Ok(describe_change(&change, dry_run))
}

fn describe_change(change: &ConfigChange, dry_run: bool) -> Printed {
    let mut lines: Vec<String> = change
        .diff
        .iter()
        .map(|entry| {
            format!(
                "{}: {} -> {}",
                entry.key,
                entry.before.as_ref().map_or("(none)".to_owned(), short),
                entry.after.as_ref().map_or("(none)".to_owned(), short)
            )
        })
        .collect();
    lines.push(if change.diff.is_empty() {
        "Nothing changes.".to_owned()
    } else if dry_run {
        "Nothing was saved (--dry-run).".to_owned()
    } else {
        format!("Saved to {}.", change.path)
    });
    let mut printed = Printed::new(
        serde_json::to_value(change).unwrap_or_default(),
        lines.join("\n"),
    );
    printed.notes.clone_from(&change.warnings);
    printed
}

fn theme(command: ThemeCommand, termx: Option<&Termx>, io: &Io<'_>) -> Answer {
    match command {
        ThemeCommand::List => {
            let themes = match termx {
                Some(termx) => result::<Themes>(&termx.ask(Op::ThemeList)?)?.0,
                None => Themes {
                    themes: direct(io)?.themes(),
                },
            };
            let text = themes
                .themes
                .iter()
                .map(|theme| {
                    format!(
                        "{} {}{}",
                        if theme.current { "*" } else { " " },
                        theme.name,
                        theme
                            .appearance
                            .as_ref()
                            .map(|a| format!(" ({a})"))
                            .unwrap_or_default()
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            Ok(Printed::new(
                serde_json::to_value(&themes).unwrap_or_default(),
                text,
            ))
        }
        ThemeCommand::Preview { name, seconds } => {
            let (preview, json) = result::<ThemePreview>(&ask(
                termx,
                Op::ThemePreview {
                    name,
                    seconds: Some(seconds),
                },
            )?)?;
            Ok(Printed::new(
                json,
                format!(
                    "Showing {} for {} s. `termx theme keep` saves it, `termx theme revert` goes back now.",
                    preview.name, preview.reverts_in_seconds
                ),
            ))
        }
        ThemeCommand::Keep => {
            let response = ask(termx, Op::ThemePreviewEnd { keep: true })?;
            Ok(describe_change(
                &result::<ConfigChange>(&response)?.0,
                false,
            ))
        }
        ThemeCommand::Revert => {
            ask(termx, Op::ThemePreviewEnd { keep: false })?;
            Ok(Printed::new(
                json!({}),
                "Back to the theme of the configuration.",
            ))
        }
        ThemeCommand::Set { name } => match termx {
            Some(termx) => Ok(describe_change(
                &result::<ConfigChange>(&termx.ask(Op::ThemeSet { name })?)?.0,
                false,
            )),
            None => {
                let patch = direct(io)?.theme_patch(&name)?;
                change(vec![patch], false, None, io)
            }
        },
    }
}

fn keys(command: KeysCommand, termx: Option<&Termx>, io: &Io<'_>) -> Answer {
    let set = |action: String, key: Option<String>| -> Answer {
        match termx {
            Some(termx) => Ok(describe_change(
                &result::<ConfigChange>(&termx.ask(Op::KeybindingSet { action, key })?)?.0,
                false,
            )),
            None => {
                let patch = direct(io)?.keybinding_patch(&action, key.as_deref())?;
                change(vec![patch], false, None, io)
            }
        }
    };
    match command {
        KeysCommand::List => {
            let bindings = match termx {
                Some(termx) => result::<Keybindings>(&termx.ask(Op::KeybindingList)?)?.0,
                None => direct(io)?.keybindings(),
            };
            let width = bindings
                .bindings
                .iter()
                .map(|binding| binding.action.len())
                .max()
                .unwrap_or(0);
            let mut lines: Vec<String> = bindings
                .bindings
                .iter()
                .map(|binding| {
                    format!(
                        "{:width$}  {}{}",
                        binding.action,
                        binding.key.as_deref().unwrap_or("(none)"),
                        binding
                            .description
                            .as_ref()
                            .map(|d| format!("  {d}"))
                            .unwrap_or_default()
                    )
                })
                .collect();
            if !bindings.reserved.is_empty() {
                lines.push(format!("Reserved: {}", bindings.reserved.join(", ")));
            }
            Ok(Printed::new(
                serde_json::to_value(&bindings).unwrap_or_default(),
                lines.join("\n"),
            ))
        }
        KeysCommand::Set { action, key } => set(action, Some(key)),
        KeysCommand::Reset { action } => set(action, None),
    }
}

fn session(command: SessionCommand, termx: Option<&Termx>) -> Answer {
    match command {
        SessionCommand::List => {
            let (sessions, json) = result::<Sessions>(&ask(termx, Op::SessionList)?)?;
            let text = sessions
                .sessions
                .iter()
                .map(|session| {
                    let state = match &session.agent {
                        Some(agent) => format!("{} ({agent})", session.status),
                        None => session.status.clone(),
                    };
                    let agent = termx_protocol::control::agent_id_text(session.agent_id.as_deref())
                        .unwrap_or("-");
                    format!(
                        "{} {}  {:10}  {:28}  {:11}  {}  {}",
                        if session.caller { "*" } else { " " },
                        session.id,
                        session.kind.as_str(),
                        state,
                        agent,
                        session.title,
                        session.folder
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            Ok(Printed::new(json, text))
        }
        SessionCommand::New(new) => {
            let kind = match new.kind {
                Kind::Claude => termx_protocol::control::SessionKind::Claude,
                Kind::Shell => termx_protocol::control::SessionKind::Shell,
            };
            let (created, json) = result::<SessionCreated>(&ask(
                termx,
                Op::SessionNew {
                    kind,
                    cwd: new.cwd,
                    command: None,
                    name: new.name,
                },
            )?)?;
            Ok(Printed::new(json, created.session.id))
        }
        SessionCommand::Rename { title } => {
            let (renamed, json) =
                result::<SessionRenamed>(&ask(termx, Op::SessionRename { title })?)?;
            Ok(Printed::new(json, renamed.session.title))
        }
        SessionCommand::Read { session, lines } => {
            let (read, json) = result::<SessionCapture>(&ask(
                termx,
                Op::SessionRead {
                    session,
                    lines: Some(lines),
                },
            )?)?;
            let mut text = read.scrollback;
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&read.screen);
            Ok(Printed::new(json, text))
        }
        SessionCommand::Wait {
            session,
            state,
            pattern,
            timeout,
        } => {
            let (waited, json) = result::<SessionWaited>(&ask(
                termx,
                Op::SessionWait {
                    session,
                    state,
                    pattern,
                    timeout_seconds: Some(timeout),
                    exit: false,
                },
            )?)?;
            let mut printed = Printed::new(json, describe_wait(&waited));
            if waited.outcome == WaitOutcome::TimedOut {
                printed.status = EXIT_FAILED;
            }
            Ok(printed)
        }
        SessionCommand::Send {
            session,
            text,
            keys,
        } => {
            let (sent, json) = result::<SessionSent>(&ask(
                termx,
                Op::SessionSend {
                    session,
                    text,
                    keys,
                },
            )?)?;
            Ok(Printed::new(
                json,
                format!("typed into {}", sent.session.id),
            ))
        }
    }
}

/// What a wait saw, in a few words.
#[must_use]
pub fn describe_wait(waited: &SessionWaited) -> String {
    let agent = waited
        .session
        .as_ref()
        .and_then(|session| session.agent.clone());
    match waited.outcome {
        WaitOutcome::State => format!(
            "the agent is {}",
            agent.unwrap_or_else(|| "in that state".to_owned())
        ),
        WaitOutcome::Changed => format!(
            "the session changed: {}{}",
            waited
                .session
                .as_ref()
                .map_or("closed", |session| session.status.as_str()),
            agent
                .map(|agent| format!(", agent {agent}"))
                .unwrap_or_default()
        ),
        WaitOutcome::Matched => {
            format!("matched: {}", waited.matched.as_deref().unwrap_or_default())
        }
        WaitOutcome::Exited => "the program of the session ended".to_owned(),
        WaitOutcome::Closed => "the session was closed".to_owned(),
        WaitOutcome::TimedOut => {
            format!("nothing happened in {} s", waited.waited_ms.div_ceil(1000))
        }
    }
}

fn open(path: &str, termx: Option<&Termx>) -> Answer {
    let termx = termx.ok_or(Failure::OutsideTermx)?;
    let (path, line, column) = split_position(path);
    let (opened, json) =
        result::<termx_protocol::control::OpenedPreview>(&termx.ask(Op::Open {
            path,
            line,
            column,
        })?)?;
    let mut printed = Printed::new(json, "");
    if opened.outside {
        printed.notes.push(format!(
            "{} is outside the project: termx shows such a file only when you click it in the terminal",
            opened.display_path
        ));
    }
    Ok(printed)
}

/// `path:line` and `path:line:column` taken apart. A drive letter
/// (`C:\x`) is part of the path.
#[must_use]
pub fn split_position(text: &str) -> (String, Option<u32>, Option<u32>) {
    let number = |part: &str| {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        part.parse::<u32>().ok()
    };
    // `C` of `C:12` is a drive, not a file.
    let is_path = |path: &str| {
        !path.is_empty() && !(path.len() == 1 && path.chars().all(|c| c.is_ascii_alphabetic()))
    };
    if let Some((rest, last)) = text.rsplit_once(':')
        && let Some(last) = number(last)
        && is_path(rest)
    {
        if let Some((path, middle)) = rest.rsplit_once(':')
            && let Some(line) = number(middle)
            && is_path(path)
        {
            return (path.to_owned(), Some(line), Some(last));
        }
        return (rest.to_owned(), Some(last), None);
    }
    (text.to_owned(), None, None)
}

/// A value given on the command line: JSON when it reads as JSON, text
/// otherwise.
#[must_use]
pub fn parse_value(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_owned()))
}

/// A value as `key = value` lines, one per leaf.
fn describe_value(key: Option<&str>, value: &Value) -> String {
    let mut lines = Vec::new();
    flatten(key.unwrap_or(""), value, &mut lines);
    if lines.len() == 1 && key.is_some() && !value.is_object() {
        return match value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        };
    }
    lines.join("\n")
}

fn flatten(prefix: &str, value: &Value, lines: &mut Vec<String>) {
    match value {
        Value::Object(map) if !map.is_empty() => {
            for (key, value) in map {
                let key = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten(&key, value, lines);
            }
        }
        other => lines.push(format!("{prefix} = {other}")),
    }
}

fn short(value: &Value) -> String {
    value.to_string()
}

/// One problem, as a line for the user.
#[must_use]
pub fn describe_problem(problem: &Problem) -> String {
    let mut line = String::new();
    if let Some(number) = problem.line {
        line.push_str(&format!("line {number}: "));
    }
    if problem.severity == Severity::Warning {
        line.push_str("warning: ");
    }
    if let Some(key) = &problem.key
        && !problem.message.starts_with(key.as_str())
    {
        line.push_str(key);
        line.push_str(": ");
    }
    line.push_str(&problem.message);
    line
}

/// A path termx showed with `~` for the home directory, as a real path.
fn expand_home(shown: &str, env: &dyn Fn(&str) -> Option<String>) -> PathBuf {
    let home = env("HOME").or_else(|| env("USERPROFILE"));
    match (shown.strip_prefix('~'), home) {
        (Some(""), Some(home)) => PathBuf::from(home),
        (Some(rest), Some(home)) if rest.starts_with(['/', '\\']) => {
            PathBuf::from(home).join(&rest[1..])
        }
        _ => PathBuf::from(shown),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_are_taken_off_paths() {
        assert_eq!(split_position("a.rs"), ("a.rs".to_owned(), None, None));
        assert_eq!(
            split_position("a.rs:12"),
            ("a.rs".to_owned(), Some(12), None)
        );
        assert_eq!(
            split_position("a.rs:12:3"),
            ("a.rs".to_owned(), Some(12), Some(3))
        );
        assert_eq!(
            split_position(r"C:\x\a.rs:12"),
            (r"C:\x\a.rs".to_owned(), Some(12), None)
        );
        assert_eq!(
            split_position(r"C:\x\a.rs"),
            (r"C:\x\a.rs".to_owned(), None, None)
        );
        assert_eq!(split_position("a:b"), ("a:b".to_owned(), None, None));
    }

    #[test]
    fn values_are_json_when_they_read_as_json() {
        assert_eq!(parse_value("16"), json!(16));
        assert_eq!(parse_value("false"), json!(false));
        assert_eq!(parse_value("Solarized Light"), json!("Solarized Light"));
        assert_eq!(parse_value("\"16\""), json!("16"));
        assert_eq!(parse_value("[1,2]"), json!([1, 2]));
    }

    #[test]
    fn values_print_as_lines_of_keys() {
        assert_eq!(describe_value(Some("font.size"), &json!(16)), "16");
        assert_eq!(describe_value(Some("theme"), &json!("Dracula")), "Dracula");
        assert_eq!(
            describe_value(Some("font"), &json!({"size": 16, "family": "Menlo"})),
            "font.family = \"Menlo\"\nfont.size = 16"
        );
    }
}

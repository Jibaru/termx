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
//! - `skill` works on the files of the user, asking on the terminal;
//! - `guide` needs nothing;
//! - the others say they need termx, with exit status 3.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};
use termx_protocol::control::{
    ConfigChange, ConfigPatch, ConfigValue, Event, EventsEnded, Keybindings, Problem, Schema,
    SessionCapture, SessionCreated, SessionInspected, SessionRenamed, SessionSent, SessionWaited,
    Sessions, Severity, ThemePreview, Themes, Validation, WaitOutcome, Whoami, WhoamiSettings,
};
use termx_protocol::service::{ConfigError, ConfigService};
use termx_protocol::{ErrorKind, Op, Response, WireError};

use crate::cli::{
    Agent, Cli, Command, ConfigCommand, KeysCommand, Kind, SessionCommand, SkillCommand,
    ThemeCommand,
};
use crate::connect::{Failure, Termx};

use crate::exit::{FAILED as EXIT_FAILED, INVALID as EXIT_INVALID, OUTSIDE as EXIT_OUTSIDE};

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
    /// What the user types, for a setup outside termx.
    pub input: &'a mut dyn std::io::BufRead,
    /// Whether the standard input is a terminal a person types on.
    pub interactive: bool,
    /// Set when the user presses Ctrl+C, for the commands that wait.
    pub cancel: &'a std::sync::atomic::AtomicBool,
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
        Command::Session(command) => session(command, termx.as_ref(), io.cancel),
        Command::Whoami => return whoami(termx.as_ref(), cli.json, io),
        Command::Events { session } => return events(session, termx.as_ref(), cli.json, io),
        Command::Guide => Ok(Printed::new(
            json!({ "guide": crate::guide::guide() }),
            crate::guide::guide(),
        )),
        Command::Skill(command) => skill(command, termx.as_ref(), io),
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
                Failure::Refused(error) => crate::exit::of(error.kind),
                Failure::Interrupted => crate::exit::INTERRUPTED,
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
                {
                    if let Ok(problems) = serde_json::from_value::<Vec<Problem>>(details.clone()) {
                        for problem in problems {
                            let _ = writeln!(io.err, "  {}", describe_problem(&problem));
                        }
                    }
                    for candidate in details["candidates"].as_array().into_iter().flatten() {
                        let _ = writeln!(
                            io.err,
                            "  {}  {}  ({})",
                            candidate["id"].as_str().unwrap_or_default(),
                            candidate["title"].as_str().unwrap_or_default(),
                            candidate["project"].as_str().unwrap_or_default()
                        );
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

fn session(
    command: SessionCommand,
    termx: Option<&Termx>,
    cancel: &std::sync::atomic::AtomicBool,
) -> Answer {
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
        SessionCommand::Inspect { session } => {
            let (inspected, json) =
                result::<SessionInspected>(&ask(termx, Op::SessionInspect { session })?)?;
            Ok(Printed::new(json, describe_inspected(&inspected)))
        }
        SessionCommand::Wait {
            session,
            state,
            pattern,
            timeout,
            exit,
        } => {
            let termx = termx.ok_or(Failure::OutsideTermx)?;
            crate::interrupt::catch();
            let response = termx.ask_until(
                Op::SessionWait {
                    session,
                    state,
                    pattern,
                    timeout_seconds: Some(timeout),
                    exit,
                },
                cancel,
            )?;
            let (waited, json) = result::<SessionWaited>(&response)?;
            let mut printed = Printed::new(json, describe_wait(&waited));
            printed.status = match waited.outcome {
                WaitOutcome::TimedOut => EXIT_FAILED,
                // The status of the program, as a shell gives it.
                WaitOutcome::Exited if exit => waited.exit_code.map_or(EXIT_FAILED, exit_status),
                WaitOutcome::Closed if exit => EXIT_FAILED,
                _ => 0,
            };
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
        WaitOutcome::Exited => match waited.exit_code {
            Some(code) => format!("the program of the session ended with status {code}"),
            None => "the program of the session ended".to_owned(),
        },
        WaitOutcome::Closed => "the session was closed".to_owned(),
        WaitOutcome::TimedOut => {
            format!("nothing happened in {} s", waited.waited_ms.div_ceil(1000))
        }
    }
}

/// The exit status for a program that ended with `code`, as a shell gives
/// it (modulo 256), except that a failure is never 0: a code that is a
/// multiple of 256 (and not 0) is 1.
#[must_use]
pub fn exit_status(code: u32) -> u8 {
    match u8::try_from(code % 256) {
        Ok(0) if code != 0 => EXIT_FAILED,
        Ok(status) => status,
        Err(_) => EXIT_FAILED,
    }
}

/// What `inspect` found, as lines.
fn describe_inspected(inspected: &SessionInspected) -> String {
    let session = &inspected.session;
    let mut lines = vec![
        format!("{}  {}", session.id, session.title),
        format!(
            "kind      {}{}",
            session.kind.as_str(),
            termx_protocol::control::agent_id_text(session.agent_id.as_deref())
                .map(|id| format!(" ({id})"))
                .unwrap_or_default()
        ),
        format!("status    {}", session.status),
        format!("project   {}", session.project),
        format!("folder    {}", session.folder),
    ];
    if let Some(agent) = &inspected.agent_state {
        lines.push(format!(
            "agent     {} (from {}{})",
            agent.status,
            agent.source,
            if agent.stale { ", stale" } else { "" }
        ));
    }
    if let Some(status) = &inspected.program_status {
        let mut line = format!("program   {}", status.state);
        if let Some(kind) = &status.kind {
            line.push_str(&format!(" ({kind})"));
        }
        if let Some(progress) = status.progress {
            line.push_str(&format!(" {progress}%"));
        }
        lines.push(line);
    }
    if let Some(code) = inspected.exit_code {
        lines.push(format!("exit code {code}"));
    }
    lines.join("\n")
}

/// `termx whoami`: printed even when termx cannot be reached
/// (`socketReachable: false`, exit status 3).
fn whoami(termx: Option<&Termx>, json: bool, io: &mut Io<'_>) -> Outcome {
    let answer = termx
        .ok_or(Failure::OutsideTermx)
        .and_then(|termx| termx.ask(Op::Whoami))
        .and_then(|response| result::<Whoami>(&response));
    let (whoami, status) = match answer {
        Ok((whoami, _)) => (whoami, 0),
        Err(failure @ Failure::Refused(_)) => return print(Err(failure), json, io),
        Err(failure) => {
            if !json {
                let _ = writeln!(io.err, "termx: {}", failure.message());
            }
            (
                Whoami {
                    session: None,
                    verified: false,
                    project: None,
                    folder: None,
                    termx_version: env!("CARGO_PKG_VERSION").to_owned(),
                    protocols: termx_protocol::SUPPORTED_VERSIONS.to_vec(),
                    socket_reachable: false,
                    settings: WhoamiSettings {
                        allow_send: false,
                        read_scope: "project".to_owned(),
                        auto_title: true,
                    },
                },
                EXIT_OUTSIDE,
            )
        }
    };
    let text = match &whoami.session {
        Some(session) => format!(
            "{}  {}\nproject   {}\nfolder    {}\nsend      {}\nread      {}",
            session.id,
            session.title,
            whoami.project.as_deref().unwrap_or_default(),
            whoami.folder.as_deref().unwrap_or_default(),
            if whoami.settings.allow_send {
                "allowed, asked each time"
            } else {
                "off"
            },
            whoami.settings.read_scope
        ),
        None if whoami.socket_reachable => {
            "unverified: termx cannot tell which session runs this program (no `self`)".to_owned()
        }
        None => String::new(),
    };
    let mut printed = Printed::new(serde_json::to_value(&whoami).unwrap_or_default(), text);
    printed.status = status;
    print(Ok(printed), json, io)
}

/// `termx events`: one line per event until Ctrl+C or the end of the
/// stream.
fn events(session: Option<String>, termx: Option<&Termx>, json: bool, io: &mut Io<'_>) -> Outcome {
    let Some(termx) = termx else {
        return print(Err(Failure::OutsideTermx), json, io);
    };
    crate::interrupt::catch();
    let mut ended: Option<String> = None;
    let mut first = true;
    let out = &mut *io.out;
    let streamed = termx.stream(Op::EventsSubscribe { session }, io.cancel, |line| {
        if first {
            first = false;
            return true;
        }
        if let Some(event) = &line.event {
            if json {
                let _ = writeln!(out, "{event}");
            } else if let Ok(event) = serde_json::from_value::<Event>(event.clone()) {
                let _ = writeln!(
                    out,
                    "{}  {}  {}",
                    event.kind,
                    event.session.as_deref().unwrap_or("-"),
                    event.payload
                );
            }
            let _ = out.flush();
            return true;
        }
        if let Ok(end) = line.result_as::<EventsEnded>() {
            ended = Some(end.ended);
        }
        false
    });
    match streamed {
        Err(failure) => print(Err(failure), json, io),
        Ok(()) => Outcome {
            status: match ended.as_deref() {
                Some("sessionClosed") => 0,
                // The user narrowed what may be read.
                Some("scopeChanged") => crate::exit::REQUIRES_USER,
                // termx quit, closed the connection, or the client was slow.
                _ => EXIT_FAILED,
            },
        },
    }
}

/// `termx skill ...`.
fn skill(command: SkillCommand, termx: Option<&Termx>, io: &mut Io<'_>) -> Answer {
    let paths = crate::skill::paths(io.env);
    match command {
        SkillCommand::Show => Ok(Printed::new(
            json!({ "guide": crate::guide::guide() }),
            crate::guide::guide(),
        )),
        SkillCommand::Status => {
            let status = crate::skill::status_of(termx, paths.as_ref());
            let text = crate::skill::describe_status(&status);
            Ok(Printed::new(status, text))
        }
        SkillCommand::Setup(target) => skill_setup(termx, paths.as_ref(), target, false, io),
        SkillCommand::Remove(target) => skill_setup(termx, paths.as_ref(), target, true, io),
    }
}

fn skill_setup(
    termx: Option<&Termx>,
    paths: Option<&termx_claude::Paths>,
    target: crate::cli::SkillTarget,
    remove: bool,
    io: &mut Io<'_>,
) -> Answer {
    let agent = match target.agent {
        Agent::Claude => "claude",
    };
    // Only while the window is asked: on a terminal, Ctrl+C must still end
    // the prompt at once.
    if !target.dry_run && termx.is_some() {
        crate::interrupt::catch();
    }
    let mut terminal = crate::skill::Terminal {
        interactive: io.interactive,
        input: &mut *io.input,
        prompt: &mut *io.err,
    };
    let changed = crate::skill::setup(
        termx,
        paths,
        agent,
        remove,
        target.dry_run,
        &mut terminal,
        io.cancel,
    )?;
    Ok(Printed::new(
        serde_json::to_value(&changed).unwrap_or_default(),
        crate::skill::describe_change(&changed),
    ))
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
    fn a_failure_of_the_program_never_exits_0() {
        assert_eq!(exit_status(0), 0);
        assert_eq!(exit_status(3), 3);
        assert_eq!(exit_status(300), 44);
        assert_eq!(exit_status(256), 1);
        assert_eq!(exit_status(512), 1);
        assert_eq!(exit_status(0xC000_0005), 5);
    }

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

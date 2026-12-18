//! `termx skill status`, `setup` and `remove`: the termx plugin of a coding
//! agent (Claude Code for now), checked, installed or removed.
//!
//! - Inside termx, setup and remove go through the window
//!   (`skillSetup`): it shows the user who asks and every change, and does
//!   it with its own installer only once they say yes. A no is exit 8.
//! - Outside termx, this program does it with the same installer
//!   ([`termx_claude::Integration`]), once the user types `yes` on the
//!   terminal. Without a terminal to ask on, it is refused (exit 6): there
//!   is no option to skip the question.
//!
//! `status` reads files only, and needs no answer.

use std::io::{BufRead, Write};
use std::path::PathBuf;

use serde_json::{Value, json};
use termx_claude::{Integration, Paths};
use termx_protocol::control::{SkillChange, SkillChanged};
use termx_protocol::{ErrorKind, Op, WireError};

use crate::connect::{Failure, Termx};

/// What a coding agent is called in `harnesses[].id`.
pub const CLAUDE_CODE: &str = "claude-code";

/// The paths of the plugin of this user, from the environment `env`:
/// Claude Code's from `CLAUDE_CONFIG_DIR` (else `~/.claude`), termx's in
/// its state folder (`TERMX_STATE_DIR`, else the place of the platform),
/// and this program as the copy to install. `None` without a home.
#[must_use]
pub fn paths(env: &dyn Fn(&str) -> Option<String>) -> Option<Paths> {
    let home = env("HOME")
        .or_else(|| env("USERPROFILE"))
        .filter(|home| !home.is_empty())
        .map(PathBuf::from);
    let os_env = |name: &str| env(name).map(std::ffi::OsString::from);
    let state =
        termx_claude::state::state_dir_from_env(std::env::consts::OS, os_env, home.as_deref())?;
    let mut paths = Paths::of_user(&state);
    paths.config_dir =
        termx_claude::config_dir_from(env("CLAUDE_CONFIG_DIR").map(Into::into), home.as_deref());
    paths.home = home;
    paths.search_path = env("PATH").map(Into::into);
    // This very program is the copy the plugin gets.
    if let Ok(me) = std::env::current_exe() {
        paths.sender = me;
    }
    Some(paths)
}

/// `termx skill status`: as the termx window sees it when this runs inside
/// termx (the folders of Claude Code are then the window's), else from the
/// folders of this environment; also when the window is too old to tell.
#[must_use]
pub fn status_of(termx: Option<&Termx>, paths: Option<&Paths>) -> Value {
    if let Some(termx) = termx
        && let Ok(response) = termx.ask(Op::SkillStatus)
        && let Some(mut status) = response.result
    {
        if let Some(status) = status.as_object_mut() {
            status
                .entry("source")
                .or_insert_with(|| Value::String("window".to_owned()));
        }
        return status;
    }
    status(paths)
}

/// What is installed for each coding agent, from `paths`.
#[must_use]
pub fn status(paths: Option<&Paths>) -> Value {
    let harness = match paths {
        Some(paths) => {
            let integration = Integration::new(paths.clone());
            let detected = integration.status().claude_installed;
            json!({ "id": CLAUDE_CODE, "detected": detected, "items": integration.items() })
        }
        None => json!({
            "id": CLAUDE_CODE,
            "detected": false,
            "items": [{
                "kind": "plugin",
                "path": "",
                "state": "unsupported",
                "message": "no home folder: termx cannot tell where the configuration of Claude Code is",
            }],
        }),
    };
    json!({ "source": "local", "harnesses": [harness] })
}

/// `status` as text.
#[must_use]
pub fn describe_status(status: &Value) -> String {
    let mut lines = vec![match status["source"].as_str() {
        Some("window") => "As the termx window sees it:".to_owned(),
        _ => "From the folders of this environment (not asked to the termx window):".to_owned(),
    }];
    for harness in status["harnesses"].as_array().into_iter().flatten() {
        lines.push(format!(
            "{} ({})",
            harness["id"].as_str().unwrap_or_default(),
            if harness["detected"] == true {
                "found"
            } else {
                "not found"
            }
        ));
        for item in harness["items"].as_array().into_iter().flatten() {
            let mut line = format!(
                "  {:7} {:11} {}",
                item["kind"].as_str().unwrap_or_default(),
                item["state"].as_str().unwrap_or_default(),
                item["path"].as_str().unwrap_or_default()
            );
            if let Some(message) = item["message"].as_str() {
                line.push_str(&format!("\n          {message}"));
            }
            lines.push(line);
        }
    }
    lines.join("\n")
}

/// Where a setup asks the user, outside termx.
pub struct Terminal<'a> {
    /// Whether the standard input is a terminal a person types on.
    pub interactive: bool,
    /// What the user types.
    pub input: &'a mut dyn BufRead,
    /// Where the question is written.
    pub prompt: &'a mut dyn Write,
}

/// A refusal of this command.
fn refused(kind: ErrorKind, message: impl Into<String>) -> Failure {
    Failure::Refused(WireError {
        kind,
        message: message.into(),
        details: None,
    })
}

/// `termx skill setup` or `remove`, for `agent`.
///
/// # Errors
///
/// Those of the window inside termx; outside, `requiresUser` without a
/// terminal, `denied` for any answer but yes, and the installer's own.
pub fn setup(
    termx: Option<&Termx>,
    paths: Option<&Paths>,
    agent: &str,
    remove: bool,
    dry_run: bool,
    terminal: &mut Terminal<'_>,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<SkillChanged, Failure> {
    if let Some(termx) = termx {
        let response = termx.ask_until(
            Op::SkillSetup {
                agent: agent.to_owned(),
                remove,
                dry_run,
            },
            cancel,
        )?;
        return response.result_as::<SkillChanged>().map_err(|_| {
            Failure::Unreachable(
                "termx answered something this command does not understand".to_owned(),
            )
        });
    }
    let paths = paths.ok_or_else(|| {
        refused(
            ErrorKind::Unavailable,
            "no home folder: termx cannot tell where the configuration of Claude Code is",
        )
    })?;
    let integration = Integration::new(paths.clone());
    let fail = |error: termx_claude::IntegrationError| refused(ErrorKind::Internal, error.message);
    let changes: Vec<SkillChange> = if remove {
        integration.removal_preview()
    } else {
        integration.preview()
    }
    .map_err(fail)?
    .into_iter()
    .map(|change| SkillChange {
        path: change.path,
        description: change.description,
    })
    .collect();
    let action = if remove { "remove" } else { "setup" };
    let answer = |applied: bool, changes: Vec<SkillChange>| SkillChanged {
        agent: agent.to_owned(),
        action: action.to_owned(),
        applied,
        changes,
    };
    if dry_run || changes.is_empty() {
        return Ok(answer(false, changes));
    }
    if !terminal.interactive {
        return Err(refused(
            ErrorKind::RequiresUser,
            format!(
                "nothing was changed: {} the termx plugin needs your yes, and there is no terminal to ask it on. Run `termx skill {action} --agent {agent}` yourself in a terminal, or from inside termx",
                if remove { "removing" } else { "installing" }
            ),
        ));
    }
    let _ = writeln!(
        terminal.prompt,
        "termx would {} the termx plugin {} Claude Code:",
        if remove { "remove" } else { "install" },
        if remove { "from" } else { "for" }
    );
    for change in &changes {
        let _ = writeln!(
            terminal.prompt,
            "  {}\n    {}",
            change.path, change.description
        );
    }
    let _ = write!(
        terminal.prompt,
        "Type yes (the whole word) to go on, anything else to stop: "
    );
    let _ = terminal.prompt.flush();
    let mut typed = String::new();
    if terminal.input.read_line(&mut typed).is_err() || crate::interrupt::interrupted() {
        return Err(Failure::Interrupted);
    }
    // The whole word: a stray key is never a yes.
    if typed.trim() != "yes" {
        return Err(refused(
            ErrorKind::Denied,
            "you said no: nothing was changed",
        ));
    }
    // Only what the user read: looked at again now.
    let now: Vec<SkillChange> = if remove {
        integration.removal_preview()
    } else {
        integration.preview()
    }
    .map_err(fail)?
    .into_iter()
    .map(|change| SkillChange {
        path: change.path,
        description: change.description,
    })
    .collect();
    if now != changes {
        return Err(refused(
            ErrorKind::Internal,
            "what would change is not what you were shown any more (the files changed meanwhile): nothing was done. Run it again",
        ));
    }
    let done = if remove {
        integration
            .uninstall()
            .and_then(|()| integration.set_consent(termx_claude::Consent::Declined))
    } else {
        integration
            .install()
            .and_then(|()| integration.set_consent(termx_claude::Consent::Accepted))
    };
    done.map_err(fail)?;
    Ok(answer(true, changes))
}

/// What a setup did, as text.
#[must_use]
pub fn describe_change(changed: &SkillChanged) -> String {
    if changed.changes.is_empty() {
        return "Nothing to change: it is already as termx would leave it.".to_owned();
    }
    let mut lines = vec![if changed.applied {
        "Done:".to_owned()
    } else {
        "Would change (--dry-run, nothing was written):".to_owned()
    }];
    for change in &changed.changes {
        lines.push(format!("  {}\n    {}", change.path, change.description));
    }
    if changed.applied && changed.action == "setup" {
        lines.push("Start a new Claude Code session to load it.".to_owned());
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use super::*;

    /// The paths of a home of the test, with a copy of termx-cli to
    /// install.
    fn temp_paths(home: &std::path::Path) -> Paths {
        let sender = home.join("app").join(termx_claude::SENDER);
        std::fs::create_dir_all(sender.parent().unwrap()).unwrap();
        std::fs::write(&sender, b"sender").unwrap();
        Paths {
            config_dir: home.join("claude"),
            plugin_dir: home.join("state").join(termx_claude::PLUGIN_DIR),
            consent_file: Some(home.join("state").join(termx_claude::CONSENT_FILE)),
            sender,
            home: Some(home.to_owned()),
            search_path: None,
            managed_settings: Vec::new(),
        }
    }

    fn ask(
        paths: &Paths,
        remove: bool,
        typed: &str,
        interactive: bool,
    ) -> (Result<SkillChanged, Failure>, String) {
        let mut input = std::io::Cursor::new(typed.as_bytes().to_vec());
        let mut prompt = Vec::new();
        let mut terminal = Terminal {
            interactive,
            input: &mut input,
            prompt: &mut prompt,
        };
        let answer = setup(
            None,
            Some(paths),
            "claude",
            remove,
            false,
            &mut terminal,
            &AtomicBool::new(false),
        );
        (answer, String::from_utf8(prompt).unwrap())
    }

    fn kind(answer: &Result<SkillChanged, Failure>) -> ErrorKind {
        match answer {
            Err(Failure::Refused(error)) => error.kind,
            other => panic!("not refused: {other:?}"),
        }
    }

    #[test]
    fn on_a_terminal_only_yes_installs_and_removes() {
        let home = tempfile::tempdir().unwrap();
        let paths = temp_paths(home.path());
        let settings = paths.settings();
        std::fs::create_dir_all(&paths.config_dir).unwrap();
        let before = "{\n  \"theme\": \"dark\"\n}\n";
        std::fs::write(&settings, before).unwrap();

        // Anything but the whole word yes is a no.
        for typed in ["no\n", "\n", "yess\n", "y\n", "Y\n", "YES\n", ""] {
            let (answer, prompt) = ask(&paths, false, typed, true);
            assert_eq!(kind(&answer), ErrorKind::Denied, "{typed:?}");
            assert!(prompt.contains("settings.json"), "{prompt}");
            assert!(prompt.contains("Type yes"), "{prompt}");
            assert_eq!(std::fs::read_to_string(&settings).unwrap(), before);
        }

        let (answer, _) = ask(&paths, false, "yes\n", true);
        let changed = answer.unwrap();
        assert!(changed.applied);
        assert!(
            std::fs::read_to_string(&settings)
                .unwrap()
                .contains("termx@termx")
        );
        assert_eq!(
            Integration::new(paths.clone()).consent(),
            termx_claude::Consent::Accepted
        );

        // Removing asks the same, and gives the file back byte for byte.
        let (answer, _) = ask(&paths, true, "nope\n", true);
        assert_eq!(kind(&answer), ErrorKind::Denied);
        let (answer, prompt) = ask(&paths, true, " yes \n", true);
        assert!(answer.unwrap().applied, "{prompt}");
        assert_eq!(std::fs::read_to_string(&settings).unwrap(), before);
    }

    #[test]
    fn without_a_terminal_nothing_is_asked_or_written() {
        let home = tempfile::tempdir().unwrap();
        let paths = temp_paths(home.path());
        let (answer, prompt) = ask(&paths, false, "yes\n", false);
        assert_eq!(kind(&answer), ErrorKind::RequiresUser);
        assert!(prompt.is_empty());
        assert!(!paths.settings().exists());
        assert!(!paths.plugin_dir.exists());
    }

    #[test]
    fn the_folders_come_from_the_environment() {
        let env = |name: &str| match name {
            "HOME" => Some("/home/ana".to_owned()),
            "CLAUDE_CONFIG_DIR" => Some("/elsewhere/claude".to_owned()),
            "TERMX_STATE_DIR" => Some("/state/termx".to_owned()),
            _ => None,
        };
        let found = paths(&env).unwrap();
        assert_eq!(found.config_dir, PathBuf::from("/elsewhere/claude"));
        assert_eq!(
            found.plugin_dir,
            PathBuf::from("/state/termx").join(termx_claude::PLUGIN_DIR)
        );
        let env = |name: &str| (name == "HOME").then(|| "/home/ana".to_owned());
        assert_eq!(
            paths(&env).unwrap().config_dir,
            PathBuf::from("/home/ana").join(".claude")
        );
        assert!(super::paths(&|_: &str| None).is_none());
    }
}

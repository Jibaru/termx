//! What the version 2 operations of the protocol answer: the `result` of a
//! [`Response`](crate::Response), and the arguments they share.
//!
//! These are the operations of the `termx` command and of its MCP server:
//! reading and changing the configuration, themes and key bindings,
//! listing and opening sessions, showing a file, notifying. Nothing here
//! carries what a terminal printed, what was typed in one, the content of a
//! file or a secret: a session is its identifier, title, kind and state.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The longest preview of a theme, in seconds.
pub const MAX_PREVIEW_SECONDS: u32 = 120;

/// The preview of a theme when no length is given, in seconds.
pub const DEFAULT_PREVIEW_SECONDS: u32 = 20;

/// The longest title of a notification, in characters.
pub const MAX_TITLE_CHARS: usize = 120;

/// The longest body of a notification, in characters.
pub const MAX_BODY_CHARS: usize = 500;

/// The most patches in one [`Op::ConfigSet`](crate::Op::ConfigSet).
pub const MAX_PATCHES: usize = 64;

/// One change to the configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigPatch {
    /// The dotted key (`font.size`).
    pub key: String,
    /// The new value, as JSON (`16`, `"Dracula"`, `true`). `None` (absent
    /// or `null`) removes the key from the file, which gives it its default
    /// back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
}

/// The answer to `configGet`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigValue {
    /// The key asked for, `None` for the whole configuration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// Its value in effect: from the file, else the default.
    pub value: Value,
    /// Whether the file sets it; `false` for a default.
    #[serde(default)]
    pub set_in_file: bool,
    /// The configuration file, with the home directory as `~`.
    pub path: String,
    /// What the file has that is not used: its last good version is in
    /// effect while it has errors.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<Problem>,
}

/// The answer to `configSchema`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Schema {
    /// The JSON Schema (draft 2020-12) of the configuration file, as
    /// `docs/config.schema.json` has it.
    pub schema: Value,
}

/// What a change did, or would do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigChange {
    /// One entry per key whose value changes. Empty when nothing changes.
    pub diff: Vec<DiffEntry>,
    /// What the user should know, the change being valid: a key that only
    /// applies to new sessions, a font that is not installed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// Whether the file was written: `false` for a dry run, or when
    /// nothing changed.
    pub applied: bool,
    /// The configuration file, with the home directory as `~`.
    pub path: String,
}

/// One key that changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiffEntry {
    /// The dotted key.
    pub key: String,
    /// The value in effect before, `None` when it had none.
    #[serde(default)]
    pub before: Option<Value>,
    /// The value in effect after, `None` when it has none.
    #[serde(default)]
    pub after: Option<Value>,
}

/// The answer to `configValidate`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Validation {
    /// Whether termx would use the file as it is.
    pub valid: bool,
    /// What is wrong, or worth a warning.
    pub problems: Vec<Problem>,
}

/// One thing wrong in a configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Problem {
    /// The dotted key it is about, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// The file, relative to the configuration folder (`config.toml`,
    /// `themes/x.toml`), when it is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The line of the file, from 1, when it is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// The column, from 1, when it is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    /// For the user.
    pub message: String,
    /// Whether termx ignores the file for it (`error`) or uses it anyway
    /// (`warning`).
    #[serde(default)]
    pub severity: Severity,
}

/// How serious a [`Problem`] is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    /// The value is not used.
    #[default]
    Error,
    /// The value is used.
    Warning,
}

/// The answer to `themeList`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Themes {
    /// Every theme, built in or the user's.
    pub themes: Vec<Theme>,
}

/// One theme.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Theme {
    /// What `theme` takes.
    pub name: String,
    /// `light` or `dark`, when it is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appearance: Option<String>,
    /// Whether it is the theme in effect.
    #[serde(default)]
    pub current: bool,
}

/// The answer to `themePreview`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemePreview {
    /// The theme shown.
    pub name: String,
    /// When termx goes back to the theme of the configuration, unless the
    /// preview is kept.
    pub reverts_in_seconds: u32,
}

/// The answer to `keybindingList`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Keybindings {
    /// Every action that can be bound.
    pub bindings: Vec<Binding>,
    /// Keys that cannot be bound, because the terminal needs them (Ctrl+C,
    /// Escape...) or the system takes them.
    #[serde(default)]
    pub reserved: Vec<String>,
}

/// One action and its key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Binding {
    /// The action.
    pub action: String,
    /// The key now, `None` when it has none.
    #[serde(default)]
    pub key: Option<String>,
    /// The key it has by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_key: Option<String>,
    /// What it does, for the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// What a session runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionKind {
    /// Claude Code.
    Claude,
    /// The login shell.
    Shell,
    /// A long-running command.
    Background,
}

impl SessionKind {
    /// As the command line writes it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Shell => "shell",
            Self::Background => "background",
        }
    }
}

/// The answer to `sessionList`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sessions {
    /// In the order of the sidebar.
    pub sessions: Vec<SessionInfo>,
}

/// The answer to `sessionNew`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionCreated {
    /// The new session.
    pub session: SessionInfo,
}

/// A session, as a program may know it: never what it printed or the
/// command line it runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    /// Its identifier (`s-...`).
    pub id: String,
    /// Its title, as the sidebar shows it.
    pub title: String,
    /// What it runs.
    pub kind: SessionKind,
    /// `dormant`, `starting`, `running` or `exited`.
    pub status: String,
    /// What Claude Code in it is doing, when it reports: `working`,
    /// `waitingForPermission`, `waitingForInput`, `done`, `unknown`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// Its folder, with the home directory as `~`.
    pub folder: String,
    /// The project it is grouped under.
    pub project: String,
    /// Whether a pane shows it.
    #[serde(default)]
    pub shown: bool,
    /// Whether it is the session that asked.
    #[serde(default)]
    pub caller: bool,
}

/// The answer to `open`: what the preview pane shows. Nothing of the file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedPreview {
    /// The path as the pane shows it: relative to the project, or with `~`.
    pub display_path: String,
    /// The file is outside the folders of the session, its project and
    /// home, or is a secret (`~/.ssh`...): the window asks before it shows
    /// it.
    pub outside: bool,
    /// The line it is scrolled to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
}

/// The details of `requiresUser`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RequiresUserKeys {
    /// The keys only the user may change.
    pub keys: Vec<String>,
}

/// The details of `rateLimited`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetryAfter {
    /// Seconds to wait before trying again.
    pub retry_after_seconds: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Op, Request, Response};

    #[test]
    fn version_2_requests_say_so_and_carry_their_caller() {
        let request = Request::new(
            "t",
            Op::ConfigSet {
                patches: vec![ConfigPatch {
                    key: "font.size".to_owned(),
                    value: Some(serde_json::json!(16)),
                }],
                dry_run: false,
            },
        )
        .from_session("s-1");

        assert_eq!(
            serde_json::to_value(&request).unwrap(),
            serde_json::json!({
                "v": 2, "ticket": "t", "caller": "s-1", "op": "configSet",
                "patches": [{"key": "font.size", "value": 16}]
            })
        );
        // The hook sender keeps speaking version 1.
        assert_eq!(Request::new("t", Op::Ping).v, 1);
    }

    #[test]
    fn operations_read_back_with_their_fields_in_camel_case() {
        let op: Op = serde_json::from_value(serde_json::json!({
            "op": "themePreviewEnd", "keep": true
        }))
        .unwrap();
        assert_eq!(op, Op::ThemePreviewEnd { keep: true });
        let op: Op = serde_json::from_value(serde_json::json!({
            "op": "configSet", "patches": [{"key": "a"}], "dryRun": true
        }))
        .unwrap();
        assert_eq!(
            op,
            Op::ConfigSet {
                patches: vec![ConfigPatch {
                    key: "a".to_owned(),
                    value: None
                }],
                dry_run: true
            }
        );
        // Every name of version 2 is an operation.
        for name in Op::names(2) {
            let known = serde_json::from_value::<Op>(serde_json::json!({ "op": name }));
            // Fields may be missing; the tag must not be unknown.
            if let Err(error) = known {
                assert!(
                    !error.to_string().contains("unknown variant"),
                    "{name}: {error}"
                );
            }
        }
    }

    #[test]
    fn results_round_trip() {
        let change = ConfigChange {
            diff: vec![DiffEntry {
                key: "font.size".to_owned(),
                before: Some(serde_json::json!(13)),
                after: Some(serde_json::json!(16)),
            }],
            warnings: Vec::new(),
            applied: true,
            path: "~/.config/termx/config.toml".to_owned(),
        };
        let response = Response::with_result(&change);
        assert_eq!(response.v, 2);
        let line = response.to_line();
        let read: Response = serde_json::from_slice(&line).unwrap();
        assert_eq!(read.result_as::<ConfigChange>().unwrap(), change);
    }
}

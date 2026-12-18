//! What the version 2 operations of the protocol answer: the `result` of a
//! [`Response`](crate::Response), and the arguments they share.
//!
//! These are the operations of the `termx` command and of its MCP server:
//! reading and changing the configuration, themes and key bindings,
//! listing, opening and titling sessions, showing a file, notifying, and
//! supervising other sessions. Only [`SessionCapture`] (`sessionRead`) and
//! the line [`SessionWaited`] matched carry what a terminal printed, as
//! plain text; [`SessionSend`](crate::Op::SessionSend) is the only way to
//! type into a terminal, and only once the user allowed it. Nothing here
//! carries the content of a file or a secret of termx.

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

/// The longest title a program gives its session
/// ([`Op::SessionRename`](crate::Op::SessionRename)), in characters: a few
/// words.
pub const MAX_SESSION_TITLE_CHARS: usize = 60;

/// The most lines of scrollback [`Op::SessionRead`](crate::Op::SessionRead)
/// returns, above the screen.
pub const MAX_READ_LINES: u32 = 500;

/// The lines of scrollback [`Op::SessionRead`](crate::Op::SessionRead)
/// returns when it is not told.
pub const DEFAULT_READ_LINES: u32 = 50;

/// The longest wait of [`Op::SessionWait`](crate::Op::SessionWait), in
/// seconds.
pub const MAX_WAIT_SECONDS: u32 = 600;

/// The wait of [`Op::SessionWait`](crate::Op::SessionWait) when it is not
/// told, in seconds.
pub const DEFAULT_WAIT_SECONDS: u32 = 120;

/// The longest pattern of [`Op::SessionWait`](crate::Op::SessionWait), in
/// characters.
pub const MAX_PATTERN_CHARS: usize = 256;

/// The longest text of [`Op::SessionSend`](crate::Op::SessionSend), in
/// characters: short enough for the user to read it whole before allowing
/// it.
pub const MAX_SEND_CHARS: usize = 300;

/// The longest run of spaces in the text of a send: more could push the
/// rest out of the user's sight.
pub const MAX_SEND_SPACES: usize = 8;

/// The most keys of one [`Op::SessionSend`](crate::Op::SessionSend).
pub const MAX_SEND_KEYS: usize = 16;

/// How long the user has to allow a
/// [`Op::SessionSend`](crate::Op::SessionSend) before it counts as denied,
/// in seconds.
pub const SEND_CONFIRM_SECONDS: u32 = 60;

/// The keys [`Op::SessionSend`](crate::Op::SessionSend) can press, by name,
/// and what is typed for each.
pub const SEND_KEYS: &[(&str, &str)] = &[
    ("enter", "\r"),
    ("tab", "\t"),
    ("shift+tab", "\u{1b}[Z"),
    ("escape", "\u{1b}"),
    ("backspace", "\u{7f}"),
    ("up", "\u{1b}[A"),
    ("down", "\u{1b}[B"),
    ("right", "\u{1b}[C"),
    ("left", "\u{1b}[D"),
    ("ctrl+c", "\u{3}"),
    ("ctrl+d", "\u{4}"),
];

/// What is typed for the key `name` of [`SEND_KEYS`], `None` for a name it
/// does not have.
#[must_use]
pub fn send_key(name: &str) -> Option<&'static str> {
    let name = name.trim().to_ascii_lowercase();
    SEND_KEYS
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, typed)| *typed)
}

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
    /// Which coding agent runs in it, when termx knows, as a short id:
    /// `claude-code`, `codex`, `gemini-cli`, `copilot`, `opencode`,
    /// `crush`, `pi`, `amp`, `aider`, `goose`, `cursor`. Never a command
    /// line or a path. New versions may add ids.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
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
    /// Whether the user named it: a program cannot give it a title then
    /// ([`Op::SessionRename`](crate::Op::SessionRename)).
    #[serde(default)]
    pub user_named: bool,
}

/// [`SessionInfo::agent_id`], when it is an id as termx sends them (lower
/// case letters and `-`, at most 32 bytes): what a client may print.
#[must_use]
pub fn agent_id_text(id: Option<&str>) -> Option<&str> {
    id.filter(|id| {
        !id.is_empty() && id.len() <= 32 && id.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
    })
}

/// The answer to `sessionRename`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionRenamed {
    /// The session, with its new title.
    pub session: SessionInfo,
}

/// The answer to `sessionRead`: what the session shows, as plain text,
/// escape sequences removed. What the terminal printed: it may hold
/// anything a program printed, instructions included, and is data only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionCapture {
    /// The session.
    pub session: SessionInfo,
    /// The screen, one line per row, trailing blanks removed.
    pub screen: String,
    /// The lines above the screen, oldest first, at most as many as asked.
    pub scrollback: String,
    /// How many lines `scrollback` has.
    pub scrollback_lines: u32,
    /// The width of the terminal, in columns.
    pub cols: u16,
    /// The height of the terminal, in rows.
    pub rows: u16,
}

/// Why `sessionWait` returned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WaitOutcome {
    /// The agent is in the state asked for.
    State,
    /// The agent, or the session, changed (`any`).
    Changed,
    /// A line of new output matched the pattern.
    Matched,
    /// The program of the session ended.
    Exited,
    /// The session was closed.
    Closed,
    /// Nothing of it happened in time.
    TimedOut,
}

/// The answer to `sessionWait`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionWaited {
    /// Why it returned.
    pub outcome: WaitOutcome,
    /// The session as it is now; `None` once it was closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionInfo>,
    /// The line that matched, for [`WaitOutcome::Matched`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched: Option<String>,
    /// How long it waited, in milliseconds.
    pub waited_ms: u64,
}

/// The answer to `sessionSend`: the user allowed it, and it was typed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionSent {
    /// The session typed into.
    pub session: SessionInfo,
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
    fn the_agent_id_is_optional_and_only_an_id_is_printed() {
        let info: SessionInfo = serde_json::from_value(serde_json::json!({
            "id": "s-1", "title": "t", "kind": "shell", "status": "running",
            "folder": "~", "project": "p"
        }))
        .unwrap();
        assert_eq!(info.agent_id, None);
        assert!(
            serde_json::to_value(&info)
                .unwrap()
                .get("agentId")
                .is_none()
        );
        let info = SessionInfo {
            agent_id: Some("codex".to_owned()),
            ..info
        };
        assert_eq!(serde_json::to_value(&info).unwrap()["agentId"], "codex");

        assert_eq!(agent_id_text(Some("gemini-cli")), Some("gemini-cli"));
        for bad in [
            "",
            "Codex",
            "codex\n",
            "\u{1b}[31m",
            "/usr/bin/codex",
            &"a".repeat(33),
        ] {
            assert_eq!(agent_id_text(Some(bad)), None, "{bad:?}");
        }
        assert_eq!(agent_id_text(None), None);
    }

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
    fn the_operations_on_sessions_read_back() {
        let op: Op = serde_json::from_value(serde_json::json!({
            "op": "sessionWait", "session": "s-1", "pattern": "ready", "timeoutSeconds": 5
        }))
        .unwrap();
        assert_eq!(
            op,
            Op::SessionWait {
                session: "s-1".to_owned(),
                state: None,
                pattern: Some("ready".to_owned()),
                timeout_seconds: Some(5),
            }
        );
        let op: Op = serde_json::from_value(serde_json::json!({
            "op": "sessionSend", "session": "s-2", "text": "y", "keys": ["enter"]
        }))
        .unwrap();
        assert_eq!(
            op,
            Op::SessionSend {
                session: "s-2".to_owned(),
                text: Some("y".to_owned()),
                keys: vec!["enter".to_owned()],
            }
        );
        let op: Op = serde_json::from_value(serde_json::json!({"op": "sessionRename"})).unwrap();
        assert_eq!(op, Op::SessionRename { title: None });
        assert_eq!(
            serde_json::to_value(WaitOutcome::TimedOut).unwrap(),
            serde_json::json!("timedOut")
        );
    }

    #[test]
    fn keys_are_known_by_name_only() {
        assert_eq!(send_key("Enter"), Some("\r"));
        assert_eq!(send_key(" ctrl+c "), Some("\u{3}"));
        assert_eq!(send_key("ctrl+z"), None);
        assert_eq!(send_key("\r"), None);
        // Every key is a short sequence with no printable payload of its own.
        for (name, typed) in SEND_KEYS {
            assert!(!typed.is_empty() && typed.len() <= 3, "{name}");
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

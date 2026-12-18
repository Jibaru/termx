//! The wire protocol between termx and the programs that talk to it.
//!
//! termx listens on a local socket: a Unix domain socket on macOS and
//! Linux, a named pipe on Windows. Its clients are the hooks of Claude Code
//! (through `termx-cli hook`, see [`hook`]), the `termx` command and its
//! MCP server (`termx-cli mcp`).
//!
//! # Finding termx
//!
//! termx gives every program it starts in a terminal three environment
//! variables:
//!
//! | Variable              | Value                                              |
//! | --------------------- | -------------------------------------------------- |
//! | [`ENV_SESSION_ID`]    | The session the terminal belongs to (`s-...`).     |
//! | [`ENV_SOCKET`]        | The address of the socket of this run of termx.    |
//! | [`ENV_TICKET`]        | A secret drawn at random for this run of termx.    |
//!
//! A program without them was not started by termx, and has nothing to
//! talk to.
//!
//! # Messages
//!
//! Versions [`SUPPORTED_VERSIONS`]. A client connects, writes one request
//! per line (a JSON object followed by `\n`), and reads one response line
//! for each, in order. A request is at most [`MAX_MESSAGE_BYTES`] bytes, a
//! response at most [`MAX_RESPONSE_BYTES`], newline included. Every request
//! carries the version and the ticket:
//!
//! ```json
//! {"v":1,"ticket":"<ENV_TICKET>","op":"ping"}
//! {"v":1,"ticket":"<ENV_TICKET>","op":"hook","session":"s-0123456789abcdef",
//!  "event":{"name":"PreToolUse","claudeSessionId":"0b9d...",
//!           "pid":4242,"at":1795716005340123}}
//! {"v":2,"ticket":"<ENV_TICKET>","caller":"s-0123456789abcdef",
//!  "op":"configSet","patches":[{"key":"font.size","value":16}]}
//! ```
//!
//! and every response says whether it worked, with the version of the
//! request:
//!
//! ```json
//! {"v":1,"ok":true}
//! {"v":1,"ok":true,"protocol":2,"app":"termx","version":"0.1.0"}
//! {"v":2,"ok":true,"result":{"diff":[...],"warnings":[],"applied":true}}
//! {"v":1,"ok":false,"error":{"kind":"unauthorized","message":"..."}}
//! ```
//!
//! Version 1 has `ping` and `hook`, which is all the hook sender uses (it
//! keeps sending version 1, so that it works with every termx). Version 2
//! adds the operations of the command line and of the MCP server
//! ([`control`]): a version 1 request for one of them is answered
//! `unknownOp`, and a termx that only speaks version 1 answers a version 2
//! request `unsupportedVersion`. Version 3 adds `whoami`,
//! `sessionInspect`, `sessionWait` with `exit`, `skillStatus`, `skillSetup`
//! and the one
//! operation that answers more than once, `eventsSubscribe`: its response
//! lines go on (`event`) until the client closes the connection. A client
//! sends every request in the oldest version that has it
//! ([`Op::version`]), so that a version 2 termx still answers what it
//! knows. `caller` is the session the client runs in ([`ENV_SESSION_ID`]),
//! when it knows it.
//!
//! The error kinds are those of [`ErrorKind`]. After `unauthorized`,
//! `unsupportedVersion`, `tooLarge` or `malformed`, termx closes the
//! connection. A new version of the protocol only adds operations and
//! fields; a client must ignore fields it does not know. See
//! `docs/protocol.md` for every operation.

#![warn(missing_docs)]

pub mod client;
#[cfg(feature = "config")]
pub mod configure;
pub mod control;
pub mod hook;
pub mod parent;
pub mod service;

use serde::{Deserialize, Serialize};

/// The newest version of the protocol this crate speaks.
pub const PROTOCOL_VERSION: u32 = 3;

/// Every version of the protocol this crate speaks.
pub const SUPPORTED_VERSIONS: [u32; 3] = [1, 2, 3];

/// The longest request, newline included.
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024;

/// The longest response, newline included: the schema of the configuration
/// does not fit in a request line.
pub const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

/// The session of termx a program runs in.
pub const ENV_SESSION_ID: &str = "TERMX_SESSION_ID";

/// The address of the socket of termx: a path on macOS and Linux, the name
/// of a pipe (`\\.\pipe\...`) on Windows.
pub const ENV_SOCKET: &str = "TERMX_SOCKET";

/// The secret that authenticates requests. Not named `..._TOKEN` or
/// `..._SECRET`: Claude Code can strip variables with such names from the
/// environment of its hooks (`CLAUDE_CODE_SUBPROCESS_ENV_SCRUB`), which
/// would leave the hooks unable to talk to termx.
pub const ENV_TICKET: &str = "TERMX_TICKET";

/// Every variable termx sets for the programs of its terminals.
pub const ENV_VARIABLES: [&str; 3] = [ENV_SESSION_ID, ENV_SOCKET, ENV_TICKET];

/// Length of a ticket, in hexadecimal digits (128 bits).
pub const TICKET_HEX_LEN: usize = 32;

/// A request, as it is sent.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Request<'a> {
    /// The oldest version that has `op` ([`Op::version`]).
    pub v: u32,
    /// The ticket of the run of termx.
    pub ticket: &'a str,
    /// The session the client runs in, when it knows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caller: Option<&'a str>,
    /// What is asked.
    #[serde(flatten)]
    pub op: Op,
}

impl<'a> Request<'a> {
    /// A request for `op`, with `ticket`, in the oldest version that has
    /// `op`: a version 1 termx still understands `ping` and `hook`.
    #[must_use]
    pub fn new(ticket: &'a str, op: Op) -> Self {
        Self {
            v: op.version(),
            ticket,
            caller: None,
            op,
        }
    }

    /// The same request, from the session `caller`.
    #[must_use]
    pub fn from_session(mut self, caller: &'a str) -> Self {
        self.caller = Some(caller);
        self
    }

    /// The request as one line, newline included.
    #[must_use]
    pub fn to_line(&self) -> Vec<u8> {
        // Plain data with string keys: serializing cannot fail.
        let mut line = serde_json::to_vec(self).unwrap_or_default();
        line.push(b'\n');
        line
    }
}

/// The operations of the protocol. Those after [`Hook`](Self::Hook) are
/// version 2 or 3 ([`Op::version`]): see [`control`] for what they answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
// Requests are read one at a time: their size does not matter.
#[allow(clippy::large_enum_variant)]
pub enum Op {
    /// Is termx there, and which protocol does it speak?
    Ping,
    /// Claude Code ran a hook in a session of termx.
    Hook {
        /// The session of termx, from [`ENV_SESSION_ID`].
        session: String,
        /// What happened.
        event: HookEvent,
    },
    /// The configuration in effect, or one key of it:
    /// [`control::ConfigValue`].
    ConfigGet {
        /// A dotted key (`font.size`), or a table (`font`). The whole
        /// configuration when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
    },
    /// The JSON Schema of the configuration file: [`control::Schema`].
    ConfigSchema,
    /// Changes keys of the configuration, all or none, once they are
    /// valid: [`control::ConfigChange`].
    ConfigSet {
        /// What to change, in order.
        patches: Vec<control::ConfigPatch>,
        /// Only say what would change.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        dry_run: bool,
    },
    /// Checks the text of a configuration file: [`control::Validation`].
    ConfigValidate {
        /// The text of the file.
        text: String,
    },
    /// The themes there are: [`control::Themes`].
    ThemeList,
    /// Shows a theme for a while without saving it:
    /// [`control::ThemePreview`].
    ThemePreview {
        /// The name of the theme.
        name: String,
        /// How long, at most [`control::MAX_PREVIEW_SECONDS`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seconds: Option<u32>,
    },
    /// Ends the preview of a theme: keeps it (saves it, as
    /// [`ThemeSet`](Self::ThemeSet)) or goes back. A
    /// [`control::ConfigChange`] when kept, nothing more otherwise.
    ThemePreviewEnd {
        /// Save the theme previewed.
        keep: bool,
    },
    /// Saves the theme: [`control::ConfigChange`].
    ThemeSet {
        /// The name of the theme.
        name: String,
    },
    /// The key bindings: [`control::Keybindings`].
    KeybindingList,
    /// Binds a key to an action, or gives the action its default key back:
    /// [`control::ConfigChange`].
    KeybindingSet {
        /// The action (`new_session`, `toggle_sidebar`...).
        action: String,
        /// The chord (`cmd+shift+j`, `none`); `None` for the default.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
    },
    /// The sessions, without anything they printed:
    /// [`control::Sessions`].
    SessionList,
    /// Opens a new session and shows it: [`control::SessionCreated`].
    SessionNew {
        /// What it runs.
        kind: control::SessionKind,
        /// The folder; that of the caller, else the home directory, when
        /// absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        /// The command line of a background session.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<String>,
        /// A name for it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// Shows a file in the preview pane, next to the caller.
    Open {
        /// The path, absolute or relative to the folder of the caller.
        path: String,
        /// The line to show, from 1.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line: Option<u32>,
        /// The column, from 1.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        column: Option<u32>,
    },
    /// Shows a notification of the system. Limited in rate.
    Notify {
        /// At most [`control::MAX_TITLE_CHARS`] characters.
        title: String,
        /// At most [`control::MAX_BODY_CHARS`] characters.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body: Option<String>,
    },
    /// Gives the caller's own session a title for its task:
    /// [`control::SessionRenamed`]. Never another session, never over a
    /// name the user gave. Limited in rate.
    SessionRename {
        /// At most [`control::MAX_SESSION_TITLE_CHARS`] characters on one
        /// line. `None` or blank removes the title of the task.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    /// What a session shows, as plain text: [`control::SessionCapture`].
    SessionRead {
        /// The session (`s-...`).
        session: String,
        /// How many lines of scrollback above the screen, at most
        /// [`control::MAX_READ_LINES`]; [`control::DEFAULT_READ_LINES`]
        /// when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lines: Option<u32>,
    },
    /// Waits until the agent of a session reaches a state, or changes, or
    /// until its new output matches a pattern: [`control::SessionWaited`].
    SessionWait {
        /// The session (`s-...`).
        session: String,
        /// An agent state (`working`, `waitingForPermission`,
        /// `waitingForInput`, `done`), or `any` for any change. `any` when
        /// neither this nor `pattern` is given.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<String>,
        /// A regular expression, matched against each line of the output
        /// that follows, escapes removed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pattern: Option<String>,
        /// At most [`control::MAX_WAIT_SECONDS`];
        /// [`control::DEFAULT_WAIT_SECONDS`] when absent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeout_seconds: Option<u32>,
        /// Wait for the program of the session to end, and say with what
        /// status (version 3): `state` and `pattern` are then not given.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        exit: bool,
    },
    /// Types text and keys into another session, once the user allows it
    /// in the window: [`control::SessionSent`]. Off unless the user turned
    /// `mcp.allow_send` on.
    SessionSend {
        /// The session (`s-...`); never the caller's own.
        session: String,
        /// Text to type, on one line, at most [`control::MAX_SEND_CHARS`]
        /// characters.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        /// Keys to press after it, by name ([`control::SEND_KEYS`]).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        keys: Vec<String>,
    },
    /// Who asks, as termx found it from its process, and what the user
    /// allows tools to do: [`control::Whoami`] (version 3).
    Whoami,
    /// A session, what its agent does and what its program last reported
    /// (`OSC 7501`), without any text a program chose:
    /// [`control::SessionInspected`] (version 3).
    SessionInspect {
        /// The session: a target ([`control::TARGET_FORMS`]).
        session: String,
    },
    /// Streams what happens to the sessions of the caller's project, as
    /// metadata only: a first response with [`control::EventsSubscribed`],
    /// then one response line with an `event` ([`control::Event`]) for
    /// each, until the client closes the connection or termx ends the
    /// stream ([`control::EventsEnded`]) (version 3).
    EventsSubscribe {
        /// Only this session: a target ([`control::TARGET_FORMS`]).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<String>,
    },
    /// What of the termx plugin of a coding agent is installed, as the
    /// window sees it (its configuration folder of Claude Code):
    /// [`control::SkillStatus`] (version 3). Reads files only.
    SkillStatus,
    /// Installs (or removes) the termx plugin of a coding agent, once the
    /// user said yes in the window: [`control::SkillChanged`] (version 3).
    SkillSetup {
        /// The agent: `claude`.
        agent: String,
        /// Remove it instead.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        remove: bool,
        /// Only say what would change: the user is not asked.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        dry_run: bool,
    },
}

impl Op {
    /// The oldest version of the protocol that has this operation.
    #[must_use]
    pub fn version(&self) -> u32 {
        match self {
            Self::Ping | Self::Hook { .. } => 1,
            Self::Whoami
            | Self::SessionInspect { .. }
            | Self::EventsSubscribe { .. }
            | Self::SkillSetup { .. }
            | Self::SkillStatus
            | Self::SessionWait { exit: true, .. } => 3,
            _ => 2,
        }
    }

    /// The names of the operations of `version`, as they are sent.
    #[must_use]
    pub fn names(version: u32) -> &'static [&'static str] {
        const V1: &[&str] = &["ping", "hook"];
        const V2: &[&str] = &[
            "ping",
            "hook",
            "configGet",
            "configSchema",
            "configSet",
            "configValidate",
            "themeList",
            "themePreview",
            "themePreviewEnd",
            "themeSet",
            "keybindingList",
            "keybindingSet",
            "sessionList",
            "sessionNew",
            "open",
            "notify",
            "sessionRename",
            "sessionRead",
            "sessionWait",
            "sessionSend",
        ];
        const V3: &[&str] = &[
            "ping",
            "hook",
            "configGet",
            "configSchema",
            "configSet",
            "configValidate",
            "themeList",
            "themePreview",
            "themePreviewEnd",
            "themeSet",
            "keybindingList",
            "keybindingSet",
            "sessionList",
            "sessionNew",
            "open",
            "notify",
            "sessionRename",
            "sessionRead",
            "sessionWait",
            "sessionSend",
            "whoami",
            "sessionInspect",
            "eventsSubscribe",
            "skillSetup",
            "skillStatus",
        ];
        match version {
            1 => V1,
            2 => V2,
            3 => V3,
            _ => &[],
        }
    }
}

/// What a hook of Claude Code reports: the name of the event and the few
/// fields termx needs to follow the state of the agent. Never a prompt, a
/// tool input or output, a message, a path or a transcript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookEvent {
    /// `hook_event_name`: `PreToolUse`, `Stop`... Letters only.
    pub name: String,
    /// `session_id`: the conversation of Claude Code, which `claude
    /// --resume` takes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claude_session_id: Option<String>,
    /// `notification_type`, for `Notification`: `permission_prompt`,
    /// `idle_prompt`...
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notification_type: Option<String>,
    /// `tool_name`, only when it is one of [`hook::REPORTED_TOOLS`]: the
    /// tools that ask the user something. Other tool names are not sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// `source`, for `SessionStart`: `startup`, `resume`, `clear`,
    /// `compact`, `fork`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// `reason`, for `SessionEnd`: `clear`, `resume`, `logout`,
    /// `prompt_input_exit`, `other`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// `agent_id`, when the hook ran for a subagent: an identifier Claude
    /// Code draws for each subagent. `None` for the main agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// The process of Claude Code that ran the hook, when the hook could
    /// tell. See [`parent`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    /// When the hook started, in microseconds since 1970. Hooks run in
    /// processes of their own, so their reports can arrive out of order:
    /// this puts them back in order.
    pub at: u64,
}

/// A response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Response {
    /// The version of the request.
    pub v: u32,
    /// Whether the request was carried out.
    pub ok: bool,
    /// Why not, when it was not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<WireError>,
    /// For `ping`: the protocol termx speaks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<u32>,
    /// For `ping`: always `termx`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// For `ping`: the version of termx.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// For `ping`: every version of the protocol termx speaks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocols: Option<Vec<u32>>,
    /// What a version 2 operation answers: see [`control`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    /// One event of `eventsSubscribe` ([`control::Event`]), in a response
    /// line of its own (version 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<serde_json::Value>,
}

impl Response {
    /// A request that was carried out.
    #[must_use]
    pub fn ok() -> Self {
        Self {
            v: 1,
            ok: true,
            error: None,
            protocol: None,
            app: None,
            version: None,
            protocols: None,
            result: None,
            event: None,
        }
    }

    /// A request that was carried out, and what it answers.
    #[must_use]
    pub fn with_result(result: &impl Serialize) -> Self {
        match serde_json::to_value(result) {
            Ok(result) => Self {
                v: 2,
                result: Some(result),
                ..Self::ok()
            },
            Err(_) => Self::error(ErrorKind::Internal, "the answer could not be written"),
        }
    }

    /// The answer to `ping`.
    #[must_use]
    pub fn pong(version: &str) -> Self {
        Self {
            protocol: Some(PROTOCOL_VERSION),
            app: Some("termx".to_owned()),
            version: Some(version.to_owned()),
            protocols: Some(SUPPORTED_VERSIONS.to_vec()),
            ..Self::ok()
        }
    }

    /// The same response, for a request of version `v`.
    #[must_use]
    pub fn in_version(mut self, v: u32) -> Self {
        self.v = v;
        self
    }

    /// The result, read as a `T`.
    ///
    /// # Errors
    ///
    /// When there is no result, or it is not a `T`.
    pub fn result_as<T: serde::de::DeserializeOwned>(&self) -> Result<T, serde_json::Error> {
        T::deserialize(self.result.as_ref().unwrap_or(&serde_json::Value::Null))
    }

    /// A request that was refused.
    #[must_use]
    pub fn error(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            ok: false,
            error: Some(WireError {
                kind,
                message: message.into(),
                details: None,
            }),
            ..Self::ok()
        }
    }

    /// A request that was refused, with details a program can act on (the
    /// problems found in a configuration).
    #[must_use]
    pub fn error_with(
        kind: ErrorKind,
        message: impl Into<String>,
        details: &impl Serialize,
    ) -> Self {
        let mut response = Self::error(kind, message);
        if let Some(error) = &mut response.error {
            error.details = serde_json::to_value(details).ok();
        }
        response
    }

    /// A line of a stream: one event of `eventsSubscribe`, version 3.
    #[must_use]
    pub fn with_event(event: &impl Serialize) -> Self {
        match serde_json::to_value(event) {
            Ok(event) => Self {
                v: 3,
                event: Some(event),
                ..Self::ok()
            },
            Err(_) => Self::error(ErrorKind::Internal, "the event could not be written"),
        }
    }

    /// The response as one line, newline included.
    #[must_use]
    pub fn to_line(&self) -> Vec<u8> {
        let mut line = serde_json::to_vec(self).unwrap_or_default();
        line.push(b'\n');
        line
    }
}

/// Why a request was refused.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WireError {
    /// What a client can act on.
    pub kind: ErrorKind,
    /// For a person.
    pub message: String,
    /// For a program, depending on the kind: the problems of an
    /// `invalid` configuration ([`control::Problem`]s), the seconds to
    /// wait after `rateLimited`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
}

/// The kinds of [`WireError`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    /// Not a JSON object with the fields of a request.
    Malformed,
    /// Longer than [`MAX_MESSAGE_BYTES`].
    TooLarge,
    /// A version of the protocol termx does not speak.
    UnsupportedVersion,
    /// No ticket, or not the ticket of this run of termx.
    Unauthorized,
    /// An operation termx does not know.
    UnknownOp,
    /// No session of termx has this identifier.
    UnknownSession,
    /// termx could not carry it out.
    Internal,
    /// The arguments, or the configuration they would make, are not valid
    /// (version 2). Nothing was changed.
    Invalid,
    /// No such theme, action, key or file (version 2).
    NotFound,
    /// Asked too often: try again later (version 2).
    RateLimited,
    /// This termx cannot do it: no configuration, no window (version 2).
    Unavailable,
    /// Only the user may change this, in the settings of termx: a program
    /// may not (version 2). Nothing was changed. The message is meant to be
    /// passed on to the user.
    RequiresUser,
    /// The user was asked, and said no or did not answer in time (version
    /// 2). Nothing was done.
    Denied,
    /// The target names more than one session (version 3): `details` has
    /// the `candidates`. Nothing was done.
    Ambiguous,
    /// A kind this version of the protocol does not know.
    #[serde(other)]
    Other,
}

/// Whether `ticket` is shaped like a ticket: [`TICKET_HEX_LEN`] lower-case
/// hexadecimal digits.
#[must_use]
pub fn is_valid_ticket(ticket: &str) -> bool {
    ticket.len() == TICKET_HEX_LEN
        && ticket
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Compares two tickets in a time that does not depend on where they
/// differ.
#[must_use]
pub fn tickets_match(expected: &str, given: &str) -> bool {
    let (expected, given) = (expected.as_bytes(), given.as_bytes());
    if expected.len() != given.len() {
        return false;
    }
    expected
        .iter()
        .zip(given)
        .fold(0u8, |difference, (a, b)| difference | (a ^ b))
        == 0
}

/// Whether `id` is shaped like the identifier of a session of termx: 1 to
/// 64 letters, digits, `-` or `_`.
#[must_use]
pub fn is_valid_session_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_are_one_line_of_json() {
        let request = Request::new(
            "t",
            Op::Hook {
                session: "s-1".to_owned(),
                event: HookEvent {
                    name: "Stop".to_owned(),
                    claude_session_id: Some("abc".to_owned()),
                    notification_type: None,
                    tool: None,
                    source: None,
                    reason: None,
                    agent: None,
                    pid: Some(7),
                    at: 5,
                },
            },
        );

        let line = request.to_line();

        assert_eq!(line.last(), Some(&b'\n'));
        assert_eq!(line.iter().filter(|b| **b == b'\n').count(), 1);
        let json: serde_json::Value = serde_json::from_slice(&line).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "v": 1, "ticket": "t", "op": "hook", "session": "s-1",
                "event": {"name": "Stop", "claudeSessionId": "abc", "pid": 7, "at": 5}
            })
        );
        assert_eq!(
            serde_json::to_value(Request::new("t", Op::Ping)).unwrap(),
            serde_json::json!({"v": 1, "ticket": "t", "op": "ping"})
        );
    }

    #[test]
    fn responses_say_whether_it_worked() {
        let json = |response: Response| serde_json::to_value(response).unwrap();

        assert_eq!(
            json(Response::ok()),
            serde_json::json!({"v": 1, "ok": true})
        );
        assert_eq!(
            json(Response::pong("1.2.3")),
            serde_json::json!({"v": 1, "ok": true, "protocol": 3, "app": "termx", "version": "1.2.3", "protocols": [1, 2, 3]})
        );
        assert_eq!(
            json(Response::error(ErrorKind::Unauthorized, "no")),
            serde_json::json!({"v": 1, "ok": false, "error": {"kind": "unauthorized", "message": "no"}})
        );
        // A kind from a newer termx is not an error for an older client.
        let response: Response = serde_json::from_str(
            r#"{"v":1,"ok":false,"error":{"kind":"later","message":"x"},"extra":1}"#,
        )
        .unwrap();
        assert_eq!(response.error.unwrap().kind, ErrorKind::Other);
    }

    #[test]
    fn tickets_are_checked() {
        let ticket = "0123456789abcdef0123456789abcdef";
        assert!(is_valid_ticket(ticket));
        assert!(!is_valid_ticket(&ticket.to_uppercase()));
        assert!(!is_valid_ticket(&ticket[1..]));
        assert!(tickets_match(ticket, ticket));
        assert!(!tickets_match(ticket, "0123456789abcdef0123456789abcdee"));
        assert!(!tickets_match(ticket, ""));
    }

    #[test]
    fn session_ids_are_checked() {
        assert!(is_valid_session_id("s-0123456789abcdef"));
        for bad in ["", "a b", "../x", &"x".repeat(65)] {
            assert!(!is_valid_session_id(bad), "{bad:?}");
        }
    }
}

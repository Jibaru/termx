//! What the operations of the socket use of the configuration system
//! (`termx-config`, `termx_core::config`), as a trait.
//!
//! The types mirror those of `termx-config` field for field, and the
//! methods its functions, with the [`Caller`] argument its review adds to
//! changes: [`ConfigApi::snapshot`], [`apply`](ConfigApi::apply),
//! [`preview`](ConfigApi::preview) and [`end_preview`](ConfigApi::end_preview)
//! are those of `termx_config::ConfigService`; [`checked_text`](ConfigApi::checked_text)
//! is `termx_config::checked_text`, [`load_text`](ConfigApi::load_text)
//! `termx_config::load_text`, [`schema_json`](ConfigApi::schema_json),
//! [`list_themes`](ConfigApi::list_themes) and the key helpers those of the
//! same names. Implementing it for `termx_config::ConfigService` is
//! conversions only. Until then, [`super::fake::FakeConfigApi`] stands in.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

/// `termx_config::PatchOp`: one change to the configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum PatchOp {
    /// Sets the dotted `key` to `value`.
    Set {
        /// The key.
        key: String,
        /// The value, as JSON.
        value: Json,
    },
    /// Removes the dotted `key`, which then has its default.
    Unset {
        /// The key.
        key: String,
    },
}

impl PatchOp {
    /// The key it changes.
    #[must_use]
    pub fn key(&self) -> &str {
        match self {
            Self::Set { key, .. } | Self::Unset { key } => key,
        }
    }
}

/// `termx_config::Caller`: who asks for a change. A tool (the `termx`
/// command, the MCP server, the socket) may not change the keys only the
/// user may (`shell.*`, `editor.*`, `version`, `log.*`...).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caller {
    /// The settings screen, an edit by hand.
    User,
    /// The command line, the MCP server, the socket.
    Tool,
}

/// `termx_config::Severity`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    /// The file cannot be used.
    Error,
    /// The file is used.
    Warning,
}

/// `termx_config::DiagnosticKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DiagnosticKind {
    /// The file cannot be read.
    Io,
    /// Not valid TOML.
    Syntax,
    /// A wrong value.
    Invalid,
    /// A key termx does not know.
    UnknownKey,
    /// A key chord that cannot be used.
    Keybinding,
    /// A theme that cannot be found or read.
    Theme,
    /// A theme below the contrast rules.
    Contrast,
    /// The version of the file.
    Version,
    /// A key only the user may change, asked by a tool. Its message is
    /// meant to be passed on to the user.
    RequiresUser,
}

/// `termx_config::Diagnostic`: a problem in a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    /// Error or warning.
    pub severity: Severity,
    /// What kind of problem.
    pub kind: DiagnosticKind,
    /// The file, relative to the configuration folder.
    pub file: String,
    /// The dotted key.
    pub key: Option<String>,
    /// The line, from 1.
    pub line: Option<u32>,
    /// The column, from 1.
    pub column: Option<u32>,
    /// For the user.
    pub message: String,
}

/// `termx_config::Applied`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    /// The file written.
    pub path: PathBuf,
    /// Whether it had to be created.
    pub created: bool,
}

/// `termx_config::PatchError`.
#[derive(Debug)]
pub enum PatchError {
    /// The change would make the file invalid, or names no option.
    Invalid(Vec<Diagnostic>),
    /// The file cannot be read or written.
    Io(std::io::Error),
    /// Keys only the user may change, asked by a tool, with a message for
    /// the user.
    RequiresUser {
        /// The keys.
        keys: Vec<String>,
        /// For the user.
        message: String,
    },
}

/// `termx_config::theme::Appearance`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Appearance {
    /// Light text on a dark background.
    Dark,
    /// Dark text on a light background.
    Light,
}

/// `termx_config::ThemeListing`, with what is used of its
/// `ResolvedTheme`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeListing {
    /// The value of `theme` that chooses it.
    pub id: String,
    /// `theme.appearance`, when the theme can be read.
    pub appearance: Option<Appearance>,
    /// Why it cannot be used, when it cannot.
    pub error: Option<String>,
}

/// `termx_config::keys::Action`, with its default on this platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action {
    /// Its key in `[keybindings]`: `new_session`.
    pub key: String,
    /// What it does.
    pub label: String,
    /// Its default chord here (`Action::default_on(Platform::current())`).
    pub default: Option<String>,
}

/// `termx_config::Snapshot`, with `effective.config` as JSON.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    /// `serde_json::to_value(&effective.config)`: the options in effect.
    pub config: Json,
    /// The errors of the latest read, which was then not used.
    pub errors: Vec<Diagnostic>,
    /// The warnings of the latest read.
    pub warnings: Vec<Diagnostic>,
    /// The keys `config.toml` sets, dotted.
    pub set_keys: Vec<String>,
    /// Whether `config.toml` exists.
    pub file_exists: bool,
    /// Whether a preview is shown.
    pub previewing: bool,
}

/// The configuration system, as the adapter uses it. See the
/// [module documentation](self).
pub trait ConfigApi: Send + Sync + 'static {
    /// `paths().file()`.
    fn file(&self) -> PathBuf;
    /// `paths().dir()`.
    fn dir(&self) -> PathBuf;
    /// `ConfigService::snapshot`.
    fn snapshot(&self) -> Snapshot;
    /// `ConfigService::apply`.
    ///
    /// # Errors
    ///
    /// [`PatchError`].
    fn apply(&self, ops: &[PatchOp], caller: Caller) -> Result<(Applied, Snapshot), PatchError>;
    /// `ConfigService::preview`.
    ///
    /// # Errors
    ///
    /// The errors the result would have.
    fn preview(&self, ops: &[PatchOp], caller: Caller) -> Result<Snapshot, PatchError>;
    /// `ConfigService::end_preview`.
    fn end_preview(&self) -> Snapshot;
    /// `checked_text(paths, text, ops, platform, caller)`.
    ///
    /// # Errors
    ///
    /// [`PatchError::Invalid`] with the errors the result would have,
    /// [`PatchError::RequiresUser`].
    fn checked_text(
        &self,
        text: &str,
        ops: &[PatchOp],
        caller: Caller,
    ) -> Result<String, PatchError>;
    /// `load_text(paths, Some(text), platform)`: its diagnostics, and the
    /// options in effect (as JSON) when it has no error.
    fn load_text(&self, text: &str) -> (Option<Json>, Vec<Diagnostic>);
    /// `schema_json()`.
    fn schema_json(&self) -> Json;
    /// `list_themes(paths)`.
    fn list_themes(&self) -> Vec<ThemeListing>;
    /// `keys::ACTIONS`.
    fn actions(&self) -> Vec<Action>;
    /// `keys::parse_chord`, then `keys::reserved_reason`: the chord as the
    /// file writes it (`to_config_string`), or why it cannot be bound.
    ///
    /// # Errors
    ///
    /// Why the text cannot be bound.
    fn check_chord(&self, text: &str) -> Result<String, String>;
    /// The text of `config.toml`, empty when there is none.
    fn file_text(&self) -> String {
        std::fs::read_to_string(self.file()).unwrap_or_default()
    }
}

impl<A: ConfigApi> ConfigApi for std::sync::Arc<A> {
    fn file(&self) -> PathBuf {
        (**self).file()
    }
    fn dir(&self) -> PathBuf {
        (**self).dir()
    }
    fn snapshot(&self) -> Snapshot {
        (**self).snapshot()
    }
    fn apply(&self, ops: &[PatchOp], caller: Caller) -> Result<(Applied, Snapshot), PatchError> {
        (**self).apply(ops, caller)
    }
    fn preview(&self, ops: &[PatchOp], caller: Caller) -> Result<Snapshot, PatchError> {
        (**self).preview(ops, caller)
    }
    fn end_preview(&self) -> Snapshot {
        (**self).end_preview()
    }
    fn checked_text(
        &self,
        text: &str,
        ops: &[PatchOp],
        caller: Caller,
    ) -> Result<String, PatchError> {
        (**self).checked_text(text, ops, caller)
    }
    fn load_text(&self, text: &str) -> (Option<Json>, Vec<Diagnostic>) {
        (**self).load_text(text)
    }
    fn schema_json(&self) -> Json {
        (**self).schema_json()
    }
    fn list_themes(&self) -> Vec<ThemeListing> {
        (**self).list_themes()
    }
    fn actions(&self) -> Vec<Action> {
        (**self).actions()
    }
    fn check_chord(&self, text: &str) -> Result<String, String> {
        (**self).check_chord(text)
    }
    fn file_text(&self) -> String {
        (**self).file_text()
    }
}

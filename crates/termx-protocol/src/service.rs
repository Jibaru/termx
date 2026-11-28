//! The configuration, as the operations of the protocol see it: a thin
//! adapter over the configuration system of termx (`termx_core::config`),
//! so that the socket, the command line and the MCP server do not depend on
//! how the file is read, validated and written.
//!
//! It is here, in the small protocol crate, so that `termx-cli` can use a
//! configuration outside termx without linking the rest of termx, which
//! would slow down the start of its `hook`. The configuration system
//! implements [`ConfigService`]; tests use
//! `termx_core::control::adapter::TermxConfig` over
//! `termx_core::control::fake::FakeConfigApi`. Every change goes through
//! [`ConfigService::apply`], which validates the patches against the schema
//! of the configuration before it writes anything (all or nothing), and
//! writes the file in a way that keeps the rest of it as it was (comments,
//! order). The running termx picks the change up by its hot reload, like
//! an edit by hand.

use std::path::PathBuf;

use crate::control::{ConfigPatch, DiffEntry, Keybindings, Problem, Theme};
use serde_json::Value;

/// Why the configuration refused something. Nothing was changed.
#[derive(Debug, Clone, PartialEq)]
pub enum ConfigError {
    /// The patches, or the file they would make, are not valid.
    Invalid(Vec<Problem>),
    /// No such key, theme or action.
    NotFound(String),
    /// The file could not be read or written.
    Io(String),
    /// The configuration cannot do this (no configuration system, or a
    /// read-only one).
    Unavailable(String),
    /// Only the user may change these keys, in the settings of termx: the
    /// configuration refuses them to tools (`Caller::Tool`). `message`
    /// says why, for the user.
    RequiresUser {
        /// The keys refused.
        keys: Vec<String>,
        /// Why, for the user.
        message: String,
    },
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(_) => f.write_str("the configuration would not be valid"),
            Self::NotFound(message) | Self::Io(message) | Self::Unavailable(message) => {
                f.write_str(message)
            }
            Self::RequiresUser { message, .. } => f.write_str(message),
        }
    }
}

impl std::error::Error for ConfigError {}

/// What changing the configuration did.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Applied {
    /// One entry per key whose effective value changes.
    pub diff: Vec<DiffEntry>,
    /// What the user should know about a valid change.
    pub warnings: Vec<String>,
}

/// The configuration of termx, as the operations of the socket need it.
///
/// Keys are dotted paths into the TOML file (`font.size`), values are
/// JSON. Implementations are shared between threads.
pub trait ConfigService: Send + Sync + 'static {
    /// The configuration file.
    fn path(&self) -> PathBuf;

    /// The folder of the configuration, where a Claude Code session that
    /// configures termx starts.
    fn dir(&self) -> PathBuf {
        let path = self.path();
        path.parent()
            .map_or(path.clone(), std::path::Path::to_owned)
    }

    /// The effective value of `key` (a key or a table), or of the whole
    /// configuration, and whether the file sets it.
    ///
    /// # Errors
    ///
    /// [`ConfigError::NotFound`] for a key the schema does not have.
    fn get(&self, key: Option<&str>) -> Result<(Value, bool), ConfigError>;

    /// What is wrong with the file now: while it has errors, its last good
    /// version is in effect.
    fn problems(&self) -> Vec<Problem>;

    /// The JSON Schema of the file (`docs/config.schema.json`).
    fn schema(&self) -> Value;

    /// Applies `patches`, all or none, after checking that the file they
    /// make is valid; with `dry_run`, only says what would change. Always
    /// as a tool (`Caller::Tool`): the keys only the user may change are
    /// refused.
    ///
    /// # Errors
    ///
    /// [`ConfigError::Invalid`] with every problem found, before anything
    /// is written; [`ConfigError::RequiresUser`]; [`ConfigError::Io`].
    fn apply(&self, patches: &[ConfigPatch], dry_run: bool) -> Result<Applied, ConfigError>;

    /// The problems of `text`, as the text of a configuration file.
    fn validate(&self, text: &str) -> Vec<Problem>;

    /// Every theme, the current one marked.
    fn themes(&self) -> Vec<Theme>;

    /// The patch that selects the theme `name`.
    ///
    /// # Errors
    ///
    /// [`ConfigError::NotFound`] for a theme that does not exist.
    fn theme_patch(&self, name: &str) -> Result<ConfigPatch, ConfigError>;

    /// Shows `patches` in effect without writing them: the window looks as
    /// if they were applied until [`end_preview`](Self::end_preview). A
    /// new preview replaces the one before.
    ///
    /// # Errors
    ///
    /// Those of [`apply`](Self::apply).
    fn preview(&self, patches: &[ConfigPatch]) -> Result<(), ConfigError>;

    /// Ends the preview: the configuration of the file is in effect again.
    fn end_preview(&self);

    /// The actions, their keys and the keys that cannot be bound.
    fn keybindings(&self) -> Keybindings;

    /// The patch that binds `key` to `action`, or gives `action` its
    /// default back (`None`).
    ///
    /// # Errors
    ///
    /// [`ConfigError::NotFound`] for an action that does not exist,
    /// [`ConfigError::Invalid`] for a key that is not a key or is
    /// reserved.
    fn keybinding_patch(&self, action: &str, key: Option<&str>)
    -> Result<ConfigPatch, ConfigError>;
}

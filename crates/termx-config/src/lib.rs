//! User configuration of termx: `config.toml` and its themes.
//!
//! One TOML file is the source of truth, edited by hand, by the settings
//! screen and by tools. Everything works without it. See
//! `docs/configuration.md` for the user's side.
//!
//! This crate stands on its own (serde, `toml_edit`, schemars, tracing), so
//! that a small program such as `termx-cli` can read and change the
//! configuration without linking the rest of termx. `termx-core`
//! re-exports it as `termx_core::config`.
//!
//! # Layout
//!
//! - [`schema`]: the options, their defaults and their documentation.
//! - [`theme`]: themes, the built-in ones, colours and contrast.
//! - [`keys`]: key bindings: actions, chords, defaults, reserved keys.
//! - [`validate`]: problems with their line and column.
//! - [`load`]: reading the files into the [`Effective`] configuration.
//! - [`edit`]: changing the file without touching the rest of it.
//! - [`service`]: the live configuration: hot reload, last good.
//! - [`paths`]: where the files are.
//!
//! # The API for tools
//!
//! A program that reads or changes the configuration (the `termx` command
//! line, an MCP server) needs only these, and never the desktop
//! application (`termx_core::config` is the same thing):
//!
//! ```no_run
//! use termx_config::{self as config, Caller, ConfigPaths, PatchOp, Platform};
//!
//! let paths = ConfigPaths::new(config::paths::config_dir().unwrap());
//! // What is in effect, and what is wrong with the files.
//! let outcome = config::load(&paths, Platform::current());
//! for problem in &outcome.diagnostics {
//!     eprintln!("{problem}");
//! }
//! // The JSON Schema of the file, the same as docs/config.schema.json.
//! let _schema = config::schema_json();
//! // A validated change, written without touching the rest of the file.
//! // A running termx sees it within half a second. A program acting for
//! // the user is a `Caller::Tool`: the keys of `TOOL_DENIED` (those that
//! // run programs) are refused to it with `DiagnosticKind::RequiresUser`.
//! config::apply_patch(
//!     &paths,
//!     &[PatchOp::Set { key: "font.size".into(), value: 15.into() }],
//!     Platform::current(),
//!     Caller::Tool,
//! )
//! .unwrap();
//! ```
//!
//! Nothing else writes the file: the raw write is private to the crate, so
//! a tool cannot go around the check of [`Caller`]. Neither of these
//! compiles outside the crate:
//!
//! ```compile_fail
//! termx_config::files::write_atomic(std::path::Path::new("config.toml"), "shell.args = []");
//! ```
//!
//! ```compile_fail
//! termx_config::edit::write_atomic(std::path::Path::new("config.toml"), "shell.args = []");
//! ```
//!
//! [`get_value`] reads one key of the effective configuration, by its
//! dotted name. [`ConfigService::preview`] shows changes without writing
//! them (a theme tried out), until [`ConfigService::end_preview`].

#![warn(missing_docs)]

pub mod edit;
pub mod files;
mod generate;
pub mod keys;
pub mod load;
pub mod paths;
pub mod schema;
pub mod service;
pub mod theme;
pub mod validate;

#[cfg(test)]
mod tests;

use serde_json::Value as Json;

pub use self::edit::{
    Applied, Caller, PatchError, PatchOp, TOOL_DENIED, apply_patch, apply_to_text, checked_text,
    requires_user,
};
pub use self::generate::{default_file, reference_markdown};
pub use self::keys::{KeyChord, Platform};
pub use self::load::{
    Effective, Outcome, ThemeListing, Themes, list_themes, load, load_text, parse_config,
};
pub use self::paths::ConfigPaths;
pub use self::schema::{CURRENT_VERSION, Config, DEPRECATED_KEYS};
pub use self::service::{ConfigService, SHUTDOWN_WAIT, Snapshot};
pub use self::theme::ResolvedTheme;
pub use self::validate::{Diagnostic, DiagnosticKind, Severity};

/// The settings of the generator of both schemas.
fn generator() -> schemars::SchemaGenerator {
    schemars::generate::SchemaSettings::draft2020_12().into_generator()
}

/// The JSON Schema of `config.toml`: `docs/config.schema.json`.
///
/// Besides the standard keywords, every object has `x-termx-order`, the
/// order its keys are documented in, and every key binding
/// `x-termx-defaults` (its default chord per platform), `x-termx-command`
/// and `x-termx-scope`.
#[must_use]
pub fn schema_json() -> Json {
    let mut schema = generator().into_root_schema_for::<Config>().to_value();
    tidy(&mut schema);
    let defaults = toml_edit::ser::to_document(&Config::default()).ok();
    if let Some(defaults) = defaults {
        add_order(&mut schema, None, defaults.as_table());
    }
    schema
}

/// The JSON Schema of a theme file: `docs/theme.schema.json`.
#[must_use]
pub fn theme_schema_json() -> Json {
    let mut schema = generator()
        .into_root_schema_for::<theme::ThemeFile>()
        .to_value();
    tidy(&mut schema);
    let order: Vec<Json> = ["name", "appearance", "ui", "terminal"]
        .map(Json::from)
        .to_vec();
    schema["x-termx-order"] = Json::Array(order);
    for (def, roles) in [
        ("UiColors", theme::UiColors::ROLES),
        ("TerminalColors", theme::TerminalColors::ROLES),
    ] {
        if let Some(node) = schema.pointer_mut(&format!("/$defs/{def}")) {
            node["x-termx-order"] = Json::Array(roles.iter().map(|r| Json::from(*r)).collect());
        }
    }
    schema
}

/// The first paragraph of the documentation of a key is its title, the
/// rest its description; a title has no full stop.
fn tidy(node: &mut Json) {
    match node {
        Json::Object(map) => {
            if let Some(Json::Object(properties)) = map.get_mut("properties") {
                for property in properties.values_mut() {
                    if let Json::Object(property) = property {
                        if !property.contains_key("title")
                            && let Some(Json::String(description)) =
                                property.get("description").cloned()
                        {
                            match description.split_once("\n\n") {
                                Some((title, rest)) => {
                                    property.insert("title".into(), title.trim().into());
                                    property.insert("description".into(), rest.trim().into());
                                }
                                None => {
                                    property.insert("title".into(), description.trim().into());
                                    property.remove("description");
                                }
                            }
                        }
                        if let Some(Json::String(title)) = property.get_mut("title") {
                            let trimmed = title.trim_end_matches('.').to_owned();
                            *title = trimmed;
                        }
                    }
                }
            }
            if let Some(Json::String(description)) = map.get_mut("description") {
                *description = unwrap_lines(description);
            }
            for value in map.values_mut() {
                tidy(value);
            }
        }
        Json::Array(items) => items.iter_mut().for_each(tidy),
        _ => {}
    }
}

/// Joins the lines of each paragraph of `text`: the line breaks of a
/// documentation comment are not meant to be kept.
fn unwrap_lines(text: &str) -> String {
    text.split("\n\n")
        .map(|paragraph| paragraph.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Adds `x-termx-order` to the object schema at `pointer` (the root when
/// `None`), and to those of its tables, from the order of `defaults`.
fn add_order(root: &mut Json, pointer: Option<String>, defaults: &dyn toml_edit::TableLike) {
    let target = pointer.clone().unwrap_or_default();
    let mut order: Vec<String> = defaults.iter().map(|(key, _)| key.to_owned()).collect();
    let Some(node) = root.pointer(&target) else {
        return;
    };
    if node.get("x-termx-order").is_some() {
        return;
    }
    let properties: Vec<(String, Option<String>)> = node
        .get("properties")
        .and_then(Json::as_object)
        .map(|properties| {
            properties
                .iter()
                .map(|(key, value)| {
                    let reference = value
                        .get("$ref")
                        .and_then(Json::as_str)
                        .and_then(|r| r.strip_prefix('#'))
                        .map(str::to_owned);
                    (key.clone(), reference)
                })
                .collect()
        })
        .unwrap_or_default();
    for (key, _) in &properties {
        if !order.contains(key) {
            order.push(key.clone());
        }
    }
    if let Some(node) = root.pointer_mut(&target) {
        node["x-termx-order"] = Json::Array(order.iter().map(|k| Json::from(k.as_str())).collect());
    }
    for (key, reference) in properties {
        if let (Some(reference), Some(table)) = (
            reference,
            defaults.get(&key).and_then(toml_edit::Item::as_table_like),
        ) {
            add_order(root, Some(reference), table);
        }
    }
}

/// The value of the dotted `key` (`font.size`) in `config`, as JSON.
#[must_use]
///
/// A key of [`DEPRECATED_KEYS`] reads as the first key that replaced it
/// (see [`deprecated_value`]), so that a tool of an older termx reads back
/// what it wrote.
pub fn get_value(config: &Config, key: &str) -> Option<Json> {
    let json = serde_json::to_value(config).ok()?;
    let mut value = &json;
    for part in key.split('.') {
        match value.get(part) {
            Some(next) => value = next,
            None => return deprecated_value(&json, key),
        }
    }
    Some(value.clone())
}

/// The value of the deprecated `key` in `config` (the configuration as
/// JSON): that of the first key that replaced it, or for a section of
/// deprecated keys (`notifications`), each of them so read. `None` when
/// `key` is not deprecated.
#[must_use]
pub fn deprecated_value(config: &Json, key: &str) -> Option<Json> {
    let read = |new_key: &str| {
        let (section, name) = new_key.split_once('.')?;
        config.get(section)?.get(name).cloned()
    };
    if let Some((_, new_keys)) = DEPRECATED_KEYS.iter().find(|(old, _)| *old == key) {
        return read(new_keys.first()?);
    }
    let mut section = serde_json::Map::new();
    for (old, new_keys) in DEPRECATED_KEYS {
        if let Some((old_section, name)) = old.split_once('.')
            && old_section == key
            && let Some(value) = new_keys.first().and_then(|new_key| read(new_key))
        {
            section.insert(name.to_owned(), value);
        }
    }
    (!section.is_empty()).then_some(Json::Object(section))
}

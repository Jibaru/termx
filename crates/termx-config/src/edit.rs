//! Changing `config.toml` without touching anything else in it.
//!
//! A change sets or removes keys. The rest of the file stays byte for byte
//! as it was: comments, order, blank lines, quotes and line endings.
//!
//! - A key that is already in the file has its value replaced in place,
//!   and only its value: a comment after it on the same line stays.
//! - A key removed takes its line with it, and nothing else: the comment
//!   lines above it stay.
//! - A key that is not in the file yet is added at the end of its table,
//!   which is created at the end of the file if needed.
//!
//! A program that changes the file for the user (the `termx` command, the
//! MCP server) is a [`Caller::Tool`], and may not change the keys of
//! [`TOOL_DENIED`]: those that run programs, and those that are termx's own.
//!
//! The result is checked like a file read from disk before it is written:
//! a change that would make the file invalid is refused and changes
//! nothing. The file is written atomically (a new file renamed over the
//! old one), through a symbolic link if it is one, so that a file kept in
//! a dotfiles repository stays there.

use std::io;
use std::ops::Range;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use toml_edit::{DocumentMut, Item, TableLike, Value};

use super::keys::Platform;
use super::load::{MIGRATIONS, config_schema, migrate, move_deprecated, parse_config};
use super::paths::{ConfigPaths, FILE_NAME};
use super::schema::{CURRENT_VERSION, DEPRECATED_KEYS};
use super::validate::{Checker, Diagnostic, DiagnosticKind, Severity};

/// One change to the configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum PatchOp {
    /// Sets the dotted `key` (`font.size`) to `value`.
    Set {
        /// The key.
        key: String,
        /// The value, as JSON: a string, a number, a boolean, a list, or
        /// for a key binding per platform an object.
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

/// Who asks for a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Caller {
    /// The user: the settings screen of termx, or an edit of the file.
    User,
    /// A program acting for the user, driven by a model: the `termx`
    /// command, its MCP server, the socket of termx.
    Tool,
}

/// The keys a [`Caller::Tool`] may not change, by section or by key: a
/// change of any key under one of them is refused with
/// [`DiagnosticKind::RequiresUser`].
///
/// - `shell` and `editor` name programs termx runs, and their arguments:
///   a tool that sets them can make termx run anything.
/// - `log` decides what is written to the log the user shares in bug
///   reports.
/// - `version` belongs to termx: it says which format the file is in.
/// - `updates` decides whether termx learns of the releases that fix its
///   security problems: a tool has no reason to turn that off, and one
///   steered by something it read could keep termx on a vulnerable version.
/// - `mcp` decides what the tools may do to other sessions (type into
///   them): a tool must not grant itself more.
///
/// Any new key that names a program, a path to run, arguments or an
/// environment variable goes here: a test fails for an option whose name
/// says it is one (`program`, `args`, `command`, `exec`, `env`, `path`) or
/// that is a list of strings, if it is not covered.
pub const TOOL_DENIED: &[&str] = &["version", "shell", "editor", "log", "updates", "mcp"];

/// Whether a [`Caller::Tool`] may not change `key`.
#[must_use]
pub fn requires_user(key: &str) -> bool {
    TOOL_DENIED.iter().any(|denied| {
        key == *denied
            || key
                .strip_prefix(denied)
                .is_some_and(|rest| rest.starts_with('.'))
    })
}

/// What a tool is told about a key of [`TOOL_DENIED`].
fn requires_user_message(key: &str) -> &'static str {
    if key == "version"
        || key.starts_with("log")
        || key.starts_with("updates")
        || key.starts_with("mcp")
    {
        "This setting belongs to termx and to you; change it yourself in Settings"
    } else {
        "This setting runs programs; change it yourself in Settings"
    }
}

fn refused(key: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic {
        severity: Severity::Error,
        kind: DiagnosticKind::Invalid,
        file: FILE_NAME.to_owned(),
        key: Some(key.to_owned()),
        line: None,
        column: None,
        message: message.into(),
    }
}

/// Applies `ops` to the text of a configuration file.
///
/// # Errors
///
/// The problems of the result, or of a key that is not an option; nothing
/// is changed then.
pub fn apply_to_text(
    text: &str,
    ops: &[PatchOp],
    platform: Platform,
    caller: Caller,
) -> Result<String, Vec<Diagnostic>> {
    // A byte order mark is kept, out of the way of the positions.
    let (bom, text) = match text.strip_prefix('\u{feff}') {
        Some(rest) => ("\u{feff}", rest),
        None => ("", text),
    };
    let mut text = migrate_text(text)?;
    let ops = &replace_deprecated(ops);
    let checker = Checker::new(config_schema());
    let refusals: Vec<Diagnostic> = ops
        .iter()
        .filter(|op| caller == Caller::Tool && requires_user(op.key()))
        .map(|op| Diagnostic {
            kind: DiagnosticKind::RequiresUser,
            ..refused(op.key(), requires_user_message(op.key()))
        })
        .collect();
    if !refusals.is_empty() {
        return Err(refusals);
    }
    for op in ops {
        let key = op.key();
        if let PatchOp::Set { value, .. } = op
            && key == "version"
            && value
                .as_u64()
                .is_some_and(|v| v > u64::from(CURRENT_VERSION))
        {
            return Err(vec![refused(
                key,
                format!(
                    "this termx writes format version {CURRENT_VERSION}: a later version cannot be set"
                ),
            )]);
        }
        let schema = checker.schema_at(key);
        let is_leaf = schema.is_some_and(|schema| {
            schema.get("properties").is_none() || key.starts_with("keybindings.")
        });
        if !is_leaf || key.split('.').count() > 2 {
            return Err(vec![refused(key, format!("termx has no option \"{key}\""))]);
        }
        text = match op {
            PatchOp::Set { key, value } => set(&text, key, value)?,
            PatchOp::Unset { key } => unset(&text, key)?,
        };
    }
    let parsed = parse_config(&text, platform);
    let mut errors: Vec<Diagnostic> = parsed
        .diagnostics
        .into_iter()
        .filter(Diagnostic::is_error)
        .collect();
    // A key binding written takes no key another action has, on any
    // platform: reading the file would leave that action without one.
    let written: Vec<&str> = ops
        .iter()
        .filter_map(|op| op.key().strip_prefix("keybindings."))
        .filter_map(|rest| rest.split('.').next())
        .collect();
    if errors.is_empty()
        && !written.is_empty()
        && let Some(config) = &parsed.config
    {
        for problem in super::keys::write_conflicts(&config.keybindings.0, &written) {
            errors.push(Diagnostic {
                severity: super::validate::Severity::Error,
                kind: super::validate::DiagnosticKind::Keybinding,
                file: super::paths::FILE_NAME.to_owned(),
                key: Some(format!("keybindings.{}", problem.action)),
                line: None,
                column: None,
                message: problem.message,
            });
        }
    }
    if errors.is_empty() {
        Ok(format!("{bom}{text}"))
    } else {
        Err(errors)
    }
}

/// The text of a file of an older format, brought up to date, with the
/// keys of an older termx ([`DEPRECATED_KEYS`]) moved to those that
/// replaced them.
fn migrate_text(text: &str) -> Result<String, Vec<Diagnostic>> {
    let Ok(mut doc) = text.parse::<DocumentMut>() else {
        // Reported by the check of the result.
        return Ok(text.to_owned());
    };
    let migrated = match migrate(&mut doc, MIGRATIONS, CURRENT_VERSION) {
        Ok(migrated) => migrated.is_some(),
        Err(message) => return Err(vec![refused("version", message)]),
    };
    let moved = !move_deprecated(&mut doc).is_empty();
    if migrated || moved {
        Ok(same_line_endings(text, doc.to_string()))
    } else {
        Ok(text.to_owned())
    }
}

/// `ops`, with a change of a deprecated key made to the keys that replaced
/// it, as a tool that knows only an older termx would mean it.
fn replace_deprecated(ops: &[PatchOp]) -> Vec<PatchOp> {
    let mut out = Vec::with_capacity(ops.len());
    for op in ops {
        let Some((_, new_keys)) = DEPRECATED_KEYS.iter().find(|(old, _)| *old == op.key()) else {
            out.push(op.clone());
            continue;
        };
        for key in *new_keys {
            out.push(match op {
                PatchOp::Set { value, .. } => PatchOp::Set {
                    key: (*key).to_owned(),
                    value: value.clone(),
                },
                PatchOp::Unset { .. } => PatchOp::Unset {
                    key: (*key).to_owned(),
                },
            });
        }
    }
    out
}

fn to_toml(value: &Json) -> Option<Value> {
    Some(match value {
        Json::String(text) => Value::from(text.as_str()),
        Json::Bool(b) => Value::from(*b),
        Json::Number(n) => match n.as_i64() {
            Some(i) => Value::from(i),
            None => Value::from(n.as_f64()?),
        },
        Json::Array(items) => {
            let mut array = toml_edit::Array::new();
            for item in items {
                array.push(to_toml(item)?);
            }
            Value::Array(array)
        }
        Json::Object(map) => {
            let mut table = toml_edit::InlineTable::new();
            for (key, item) in map {
                table.insert(key, to_toml(item)?);
            }
            Value::InlineTable(table)
        }
        Json::Null => return None,
    })
}

/// The value as it is written in a file, without spaces around it.
fn repr(value: &Value) -> String {
    let mut value = value.clone();
    value.decor_mut().set_prefix("");
    value.decor_mut().set_suffix("");
    value.to_string()
}

/// Where the key at `path` is: the span of its value, the span of the key
/// itself, and whether it is directly in a standard table (not in an
/// inline table or array).
fn locate(text: &str, path: &[&str]) -> Option<(Range<usize>, Range<usize>, bool)> {
    let doc = toml_edit::Document::parse(text.to_owned()).ok()?;
    let mut table: &dyn TableLike = doc.as_table();
    let mut in_inline = false;
    for (index, part) in path.iter().enumerate() {
        let (key, item) = table.get_key_value(part)?;
        if index + 1 == path.len() {
            let value = item.as_value()?;
            return Some((value.span()?, key.span()?, !in_inline));
        }
        if item.is_inline_table() {
            in_inline = true;
        }
        table = item.as_table_like()?;
    }
    None
}

fn set(text: &str, key: &str, value: &Json) -> Result<String, Vec<Diagnostic>> {
    let Some(new) = to_toml(value) else {
        return Err(vec![refused(
            key,
            "a value cannot be null: remove the key instead",
        )]);
    };
    let path: Vec<&str> = key.split('.').collect();
    // In place, when the key is there.
    if let Some((span, _, _)) = locate(text, &path) {
        let mut out = String::with_capacity(text.len() + 16);
        out.push_str(&text[..span.start]);
        out.push_str(&repr(&new));
        out.push_str(&text[span.end..]);
        return Ok(out);
    }
    if let Some(inserted) = insert_line(text, &path, &repr(&new)) {
        return Ok(inserted);
    }
    let mut doc: DocumentMut = text.parse().map_err(|error: toml_edit::TomlError| {
        vec![refused(
            key,
            format!("the file is not valid TOML: {}", error.message().trim()),
        )]
    })?;
    let mut table: &mut dyn TableLike = doc.as_table_mut();
    for part in &path[..path.len() - 1] {
        if table.get(part).is_none() {
            let mut created = toml_edit::Table::new();
            created.set_implicit(false);
            table.insert(part, Item::Table(created));
        }
        let Some(next) = table.get_mut(part).and_then(Item::as_table_like_mut) else {
            return Err(vec![refused(
                key,
                format!("\"{part}\" is not a table in the file"),
            )]);
        };
        table = next;
    }
    let last = path[path.len() - 1];
    table.insert(last, Item::Value(new));
    Ok(same_line_endings(text, doc.to_string()))
}

/// The line ending of `text`: that of its first line, `\n` without one.
fn line_ending(text: &str) -> &'static str {
    match text.find('\n') {
        Some(at) if at > 0 && text.as_bytes()[at - 1] == b'\r' => "\r\n",
        _ => "\n",
    }
}

/// The offset right after the line that holds `offset`.
fn after_line(text: &str, offset: usize) -> usize {
    text[offset..]
        .find('\n')
        .map_or(text.len(), |at| offset + at + 1)
}

/// `text` with the line `key = value` added where the key belongs, as text:
/// after the last value of its table (or after its header, or at the end
/// in a new table), with the line ending of the file, and nothing else
/// touched. `None` when the table is not a plain `[table]` (a dotted or
/// inline one), which the document handles instead.
fn insert_line(text: &str, path: &[&str], value: &str) -> Option<String> {
    let doc = toml_edit::Document::parse(text.to_owned()).ok()?;
    let eol = line_ending(text);
    let last = toml_edit::Key::new(*path.last()?)
        .display_repr()
        .into_owned();
    let line = format!("{last} = {value}{eol}");
    let value_ends = |table: &dyn TableLike| {
        table
            .iter()
            .filter_map(|(_, item)| item.as_value().and_then(Value::span).map(|s| s.end))
            .max()
    };
    let at = match path {
        [_] => value_ends(doc.as_table()).map_or(0, |end| after_line(text, end)),
        [section, _] => match doc.get(section) {
            None => {
                let mut out = text.to_owned();
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push_str(eol);
                }
                if !out.is_empty() {
                    out.push_str(eol);
                }
                out.push_str(&format!("[{section}]{eol}{line}"));
                return Some(out);
            }
            Some(Item::Table(table)) if !table.is_dotted() && !table.is_implicit() => {
                match value_ends(table) {
                    Some(end) => after_line(text, end),
                    None => after_line(text, table.span()?.start),
                }
            }
            Some(_) => return None,
        },
        _ => return None,
    };
    let mut out = String::with_capacity(text.len() + line.len() + 2);
    out.push_str(&text[..at]);
    if at > 0 && !text[..at].ends_with('\n') {
        out.push_str(eol);
    }
    out.push_str(&line);
    out.push_str(&text[at..]);
    Some(out)
}

/// `new`, written by `toml_edit` with `\n`, with the line endings of
/// `old` when all of its lines end with `\r\n`. A file that mixes them (a
/// multi-line string with `\n` in a `\r\n` file) is left with `\n`: its
/// strings are never changed.
fn same_line_endings(old: &str, new: String) -> String {
    let lines = old.matches('\n').count();
    if lines > 0 && old.matches("\r\n").count() == lines {
        new.replace("\r\n", "\n").replace('\n', "\r\n")
    } else {
        new
    }
}

fn unset(text: &str, key: &str) -> Result<String, Vec<Diagnostic>> {
    let path: Vec<&str> = key.split('.').collect();
    let Some((value_span, key_span, standard)) = locate(text, &path) else {
        // Not in the file, or not a plain value: nothing to remove, or the
        // general way.
        return unset_in_document(text, &path, key);
    };
    let line_start = text[..key_span.start].rfind('\n').map_or(0, |i| i + 1);
    let before = &text[line_start..key_span.start];
    // Only the key on its line, possibly dotted (`font.size = 14`).
    let alone = standard
        && before.chars().all(|c| {
            c.is_whitespace() || c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '"' | '\'')
        });
    if !alone {
        return unset_in_document(text, &path, key);
    }
    let line_end = text[value_span.end..]
        .find('\n')
        .map_or(text.len(), |i| value_span.end + i + 1);
    // A comment after the value on the same line goes with it.
    let mut out = String::with_capacity(text.len());
    out.push_str(&text[..line_start]);
    out.push_str(&text[line_end..]);
    Ok(out)
}

fn unset_in_document(text: &str, path: &[&str], key: &str) -> Result<String, Vec<Diagnostic>> {
    let Ok(mut doc) = text.parse::<DocumentMut>() else {
        return Err(vec![refused(key, "the file is not valid TOML")]);
    };
    let mut table: &mut dyn TableLike = doc.as_table_mut();
    for part in &path[..path.len() - 1] {
        match table.get_mut(part).and_then(Item::as_table_like_mut) {
            Some(next) => table = next,
            None => return Ok(text.to_owned()),
        }
    }
    if table.remove(path[path.len() - 1]).is_none() {
        return Ok(text.to_owned());
    }
    Ok(same_line_endings(text, doc.to_string()))
}

/// `ops` applied to `text`, checked with the themes of `paths` too (a
/// theme that does not exist is refused).
///
/// # Errors
///
/// The errors the result would have.
pub fn checked_text(
    paths: &ConfigPaths,
    text: &str,
    ops: &[PatchOp],
    platform: Platform,
    caller: Caller,
) -> Result<String, Vec<Diagnostic>> {
    let new = apply_to_text(text, ops, platform, caller)?;
    let outcome = super::load::load_text(paths, Some(&new), platform);
    let errors: Vec<Diagnostic> = outcome
        .diagnostics
        .into_iter()
        .filter(Diagnostic::is_error)
        .collect();
    if errors.is_empty() {
        Ok(new)
    } else {
        Err(errors)
    }
}

/// What applying a change did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    /// The file written.
    pub path: PathBuf,
    /// Whether it had to be created (with the commented default).
    pub created: bool,
}

/// Applies `ops` to `config.toml` in `paths`, creating the file (with the
/// commented default of [`super::default_file`]) if it does not exist.
///
/// # Errors
///
/// [`PatchError::Invalid`] with the problems when the result would not be
/// valid, [`PatchError::Io`] when the file cannot be read or written.
pub fn apply_patch(
    paths: &ConfigPaths,
    ops: &[PatchOp],
    platform: Platform,
    caller: Caller,
) -> Result<Applied, PatchError> {
    let path = paths.file();
    let (text, created) = match super::files::read_bounded(&path) {
        Ok(Some(text)) => (text, false),
        Ok(None) => (super::default_file(platform), true),
        Err(error) => return Err(PatchError::Io(error)),
    };
    let new = checked_text(paths, &text, ops, platform, caller).map_err(PatchError::Invalid)?;
    if new != text || created {
        write_atomic(&path, &new).map_err(PatchError::Io)?;
    }
    Ok(Applied { path, created })
}

/// Why a change was not applied.
#[derive(Debug)]
pub enum PatchError {
    /// The change would make the file invalid, or names no option.
    Invalid(Vec<Diagnostic>),
    /// The file cannot be read or written.
    Io(io::Error),
}

impl std::fmt::Display for PatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(problems) => {
                let lines: Vec<String> = problems.iter().map(ToString::to_string).collect();
                f.write_str(&lines.join("\n"))
            }
            Self::Io(error) => write!(f, "the configuration file cannot be written: {error}"),
        }
    }
}

impl std::error::Error for PatchError {}

pub(crate) use super::files::write_atomic;

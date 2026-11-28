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
//! The result is checked like a file read from disk before it is written:
//! a change that would make the file invalid is refused and changes
//! nothing. The file is written atomically (a new file renamed over the
//! old one), through a symbolic link if it is one, so that a file kept in
//! a dotfiles repository stays there.

use std::io::{self, Write as _};
use std::ops::Range;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use toml_edit::{DocumentMut, Item, TableLike, Value};

use super::keys::Platform;
use super::load::{MIGRATIONS, config_schema, migrate, parse_config};
use super::paths::{ConfigPaths, FILE_NAME};
use super::schema::CURRENT_VERSION;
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
) -> Result<String, Vec<Diagnostic>> {
    let mut text = migrate_text(text)?;
    let checker = Checker::new(config_schema());
    for op in ops {
        let key = op.key();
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
    let errors: Vec<Diagnostic> = parsed
        .diagnostics
        .into_iter()
        .filter(Diagnostic::is_error)
        .collect();
    if errors.is_empty() {
        Ok(text)
    } else {
        Err(errors)
    }
}

/// The text of a file of an older format, brought up to date.
fn migrate_text(text: &str) -> Result<String, Vec<Diagnostic>> {
    let Ok(mut doc) = text.parse::<DocumentMut>() else {
        // Reported by the check of the result.
        return Ok(text.to_owned());
    };
    match migrate(&mut doc, MIGRATIONS, CURRENT_VERSION) {
        Ok(Some(_)) => Ok(doc.to_string()),
        Ok(None) => Ok(text.to_owned()),
        Err(message) => Err(vec![refused("version", message)]),
    }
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

/// `new` with the line endings of `old`: `toml_edit` writes `\n`.
fn same_line_endings(old: &str, new: String) -> String {
    if old.contains("\r\n") {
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
) -> Result<String, Vec<Diagnostic>> {
    let new = apply_to_text(text, ops, platform)?;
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
) -> Result<Applied, PatchError> {
    let path = paths.file();
    let (text, created) = match std::fs::read_to_string(&path) {
        Ok(text) => (text, false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            (super::default_file(platform), true)
        }
        Err(error) => return Err(PatchError::Io(error)),
    };
    let new = checked_text(paths, &text, ops, platform).map_err(PatchError::Invalid)?;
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

/// Writes `text` to `path` atomically, following a symbolic link at `path`.
///
/// # Errors
///
/// When the folder cannot be created or the file written.
pub fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    let target = match std::fs::canonicalize(path) {
        Ok(real) => real,
        Err(_) => path.to_owned(),
    };
    let dir = target
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_owned);
    std::fs::create_dir_all(&dir)?;
    let name = target.file_name().map_or_else(
        || "config.toml".into(),
        |n| n.to_string_lossy().into_owned(),
    );
    let temp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let result = (|| {
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, &target)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

//! Checking a TOML file against the JSON Schema of its types, with the
//! line and the column of every problem.
//!
//! The file is read with `toml_edit`, which keeps the position of each key
//! and value, and walked along the schema: every problem is found in one
//! pass, not only the first, and says where it is, which key it is about
//! and what was expected. Keys the schema does not know are warnings, with
//! the key that was probably meant.

use std::fmt;
use std::ops::Range;

use serde::Serialize;
use serde_json::Value as Json;
use toml_edit::{Item, TableLike, Value};

/// How bad a problem is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    /// The file cannot be used: termx keeps the last good configuration.
    Error,
    /// The file is used, but something in it is ignored or doubtful.
    Warning,
}

/// What kind of problem it is. Safe to log, unlike the message, which
/// can quote the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DiagnosticKind {
    /// The file cannot be read at all.
    Io,
    /// Not valid TOML.
    Syntax,
    /// A value of the wrong type, out of range, or not one of the choices.
    Invalid,
    /// A key termx does not know.
    UnknownKey,
    /// A key of an older termx, still read as the keys that replaced it.
    Deprecated,
    /// A key chord that cannot be read, takes a key of the terminal, or is
    /// taken twice.
    Keybinding,
    /// A theme that cannot be found or read, or a colour that is not one.
    Theme,
    /// A theme below the contrast rules.
    Contrast,
    /// The version of the file.
    Version,
    /// A key a program acting for the user may not change: the user has
    /// to (see `edit::TOOL_DENIED`).
    RequiresUser,
    /// More problems than are listed.
    More,
}

/// A problem in a configuration or theme file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostic {
    /// Error or warning.
    pub severity: Severity,
    /// What kind of problem.
    pub kind: DiagnosticKind,
    /// The file, relative to the configuration folder: `config.toml`,
    /// `themes/solarized.toml`.
    pub file: String,
    /// The key it is about, dotted: `font.size`.
    pub key: Option<String>,
    /// The line, from 1.
    pub line: Option<u32>,
    /// The column, from 1, in characters.
    pub column: Option<u32>,
    /// What is wrong and what was expected, for the user.
    pub message: String,
}

impl Diagnostic {
    /// Whether it is an error.
    #[must_use]
    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.file)?;
        if let Some(line) = self.line {
            write!(f, ":{line}")?;
            if let Some(column) = self.column {
                write!(f, ":{column}")?;
            }
        }
        f.write_str(": ")?;
        if let Some(key) = &self.key {
            write!(f, "{key}: ")?;
        }
        f.write_str(&self.message)
    }
}

/// The line and the column (from 1, in characters) of byte `offset` of
/// `text`.
#[must_use]
pub fn line_column(text: &str, offset: usize) -> (u32, u32) {
    let offset = offset.min(text.len());
    let before = text.get(..offset).unwrap_or(text);
    let line = before.matches('\n').count() + 1;
    let start = before.rfind('\n').map_or(0, |i| i + 1);
    let column = before[start..].chars().count() + 1;
    (
        u32::try_from(line).unwrap_or(u32::MAX),
        u32::try_from(column).unwrap_or(u32::MAX),
    )
}

/// Keys that people write and termx does not have yet, and what to say.
const NOT_YET: &[(&str, &str)] = &[(
    "font.ligatures",
    "font ligatures are not supported by the terminal renderer yet: the key is ignored",
)];

/// Builds diagnostics for one file.
pub struct Reporter<'a> {
    text: &'a str,
    file: &'a str,
    /// Where each line starts, built at the first position asked for.
    lines: Option<Vec<usize>>,
    out: Vec<Diagnostic>,
    /// The problems past [`MAX_DIAGNOSTICS`]: errors, then warnings.
    omitted: (usize, usize),
}

/// How many problems of a file are listed; the others are counted ("and
/// N more"). A hundred is more than anyone reads, and keeps a file of
/// thousands of mistakes cheap to report.
pub const MAX_DIAGNOSTICS: usize = 100;

impl<'a> Reporter<'a> {
    /// A reporter for `file`, whose content is `text`.
    #[must_use]
    pub fn new(text: &'a str, file: &'a str) -> Self {
        Self {
            text,
            file,
            lines: None,
            out: Vec::new(),
            omitted: (0, 0),
        }
    }

    /// The line and the column of byte `offset`, from an index of the
    /// starts of lines built once.
    fn position(&mut self, offset: usize) -> (u32, u32) {
        let text = self.text;
        let lines = self.lines.get_or_insert_with(|| {
            std::iter::once(0)
                .chain(text.match_indices('\n').map(|(at, _)| at + 1))
                .collect()
        });
        let offset = offset.min(text.len());
        let line = lines.partition_point(|start| *start <= offset).max(1);
        let start = lines[line - 1];
        let column = text
            .get(start..offset)
            .map_or(0, |part| part.chars().count())
            + 1;
        (
            u32::try_from(line).unwrap_or(u32::MAX),
            u32::try_from(column).unwrap_or(u32::MAX),
        )
    }

    /// Every problem recorded, the ones past [`MAX_DIAGNOSTICS`] as one
    /// last line that counts them.
    #[must_use]
    pub fn into_diagnostics(self) -> Vec<Diagnostic> {
        let mut out = self.out;
        let (errors, warnings) = self.omitted;
        if errors + warnings > 0 {
            out.push(Diagnostic {
                severity: if errors > 0 {
                    Severity::Error
                } else {
                    Severity::Warning
                },
                kind: DiagnosticKind::More,
                file: self.file.to_owned(),
                key: None,
                line: None,
                column: None,
                message: format!(
                    "and {} more problems ({errors} errors, {warnings} warnings)",
                    errors + warnings
                ),
            });
        }
        out
    }

    /// Records a problem at `span`.
    pub fn push(
        &mut self,
        severity: Severity,
        kind: DiagnosticKind,
        key: Option<&str>,
        span: Option<Range<usize>>,
        message: impl Into<String>,
    ) {
        if self.out.len() >= MAX_DIAGNOSTICS {
            match severity {
                Severity::Error => self.omitted.0 += 1,
                Severity::Warning => self.omitted.1 += 1,
            }
            return;
        }
        let position = span.map(|span| self.position(span.start));
        self.out.push(Diagnostic {
            severity,
            kind,
            file: self.file.to_owned(),
            key: key.filter(|key| !key.is_empty()).map(str::to_owned),
            line: position.map(|p| p.0),
            column: position.map(|p| p.1),
            message: message.into(),
        });
    }

    /// Whether a new problem would still be listed: past
    /// [`MAX_DIAGNOSTICS`] it is only counted, and its message need not be
    /// worked out.
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.out.len() >= MAX_DIAGNOSTICS
    }

    /// Whether an error was recorded.
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.omitted.0 > 0 || self.out.iter().any(Diagnostic::is_error)
    }
}

/// Reads `text` as TOML, keeping positions.
///
/// # Errors
///
/// A syntax error, with its position, recorded in `reporter`.
pub fn parse(text: &str, reporter: &mut Reporter<'_>) -> Option<toml_edit::Document<String>> {
    match toml_edit::Document::parse(text.to_owned()) {
        Ok(document) => Some(document),
        Err(error) => {
            let message = error.message().trim().to_owned();
            reporter.push(
                Severity::Error,
                DiagnosticKind::Syntax,
                None,
                error.span(),
                format!("this is not valid TOML: {message}"),
            );
            None
        }
    }
}

/// Walks a document along a JSON Schema.
pub struct Checker<'s> {
    root: &'s Json,
    leaves: Vec<String>,
}

impl<'s> Checker<'s> {
    /// A checker for documents of the schema `root`.
    #[must_use]
    pub fn new(root: &'s Json) -> Self {
        let mut checker = Self {
            root,
            leaves: Vec::new(),
        };
        let mut leaves = Vec::new();
        checker.collect_leaves(root, "", &mut leaves, 0);
        checker.leaves = leaves;
        checker
    }

    fn collect_leaves(&self, node: &Json, path: &str, out: &mut Vec<String>, depth: usize) {
        let node = self.resolve(node);
        if depth > 4 {
            return;
        }
        if let Some(properties) = node.get("properties").and_then(Json::as_object) {
            for (key, child) in properties {
                let child_path = join(path, key);
                out.push(child_path.clone());
                self.collect_leaves(child, &child_path, out, depth + 1);
            }
        }
    }

    /// Follows `$ref` within the root schema.
    #[must_use]
    pub fn resolve<'n>(&'n self, node: &'n Json) -> &'n Json {
        let mut node = node;
        for _ in 0..8 {
            let Some(reference) = node.get("$ref").and_then(Json::as_str) else {
                break;
            };
            let Some(pointer) = reference.strip_prefix('#') else {
                break;
            };
            match self.root.pointer(pointer) {
                Some(target) => node = target,
                None => break,
            }
        }
        node
    }

    /// The schema of the dotted `path`, if it names a key of the schema.
    #[must_use]
    pub fn schema_at(&self, path: &str) -> Option<&Json> {
        let mut node = self.resolve(self.root);
        for part in path.split('.') {
            node = self.resolve(node.get("properties")?.get(part)?);
        }
        Some(node)
    }

    /// Checks the table `table` at `path` against `schema`.
    pub fn check_table(
        &self,
        table: &dyn TableLike,
        schema: &Json,
        path: &str,
        reporter: &mut Reporter<'_>,
    ) {
        let schema = self.resolve(schema);
        let properties = schema.get("properties").and_then(Json::as_object);
        let closed = schema.get("additionalProperties") == Some(&Json::Bool(false));
        for (key, item) in table.iter() {
            let key_span = table.get_key_value(key).and_then(|(k, _)| k.span());
            let child_path = join(path, key);
            match properties.and_then(|p| p.get(key)) {
                Some(child) => self.check_item(item, child, &child_path, reporter),
                None if path.is_empty()
                    && properties.is_some_and(|p| p.contains_key("alerts"))
                    && deprecated_section(key)
                    && item.is_table_like() =>
                {
                    if let Some(inner) = item.as_table_like() {
                        check_deprecated(inner, &child_path, reporter);
                    }
                }
                None => {
                    let message = if reporter.is_full() {
                        String::new()
                    } else {
                        self.unknown_key_message(path, key, properties)
                    };
                    let severity = if closed {
                        Severity::Error
                    } else {
                        Severity::Warning
                    };
                    reporter.push(
                        severity,
                        DiagnosticKind::UnknownKey,
                        Some(&child_path),
                        key_span.or_else(|| item.span()),
                        message,
                    );
                }
            }
        }
    }

    fn unknown_key_message(
        &self,
        path: &str,
        key: &str,
        siblings: Option<&serde_json::Map<String, Json>>,
    ) -> String {
        let full = join(path, key);
        if let Some((_, said)) = NOT_YET.iter().find(|(known, _)| *known == full) {
            return (*said).to_owned();
        }
        let mut message = format!("termx has no option \"{full}\": it is ignored");
        let close = siblings.and_then(|siblings| {
            closest(key, siblings.keys().map(String::as_str)).map(|name| join(path, name))
        });
        let elsewhere = || {
            self.leaves
                .iter()
                .find(|leaf| leaf.rsplit('.').next() == Some(key) && **leaf != full)
                .cloned()
                .or_else(|| {
                    closest(&full, self.leaves.iter().map(String::as_str)).map(str::to_owned)
                })
        };
        if let Some(suggestion) = close.or_else(elsewhere) {
            message.push_str(&format!(". Did you mean \"{suggestion}\"?"));
        }
        message
    }

    fn check_item(&self, item: &Item, schema: &Json, path: &str, reporter: &mut Reporter<'_>) {
        let schema = self.resolve(schema);
        if is_object(schema)
            && let Some(table) = item.as_table_like()
        {
            self.check_table(table, schema, path, reporter);
            return;
        }
        if let Err(expected) = self.accepts(item, schema) {
            reporter.push(
                Severity::Error,
                DiagnosticKind::Invalid,
                Some(path),
                item.span(),
                format!("expected {expected}, found {}", describe_item(item)),
            );
        }
    }

    /// Whether `item` is valid for `schema`; else what was expected.
    fn accepts(&self, item: &Item, schema: &Json) -> Result<(), String> {
        let schema = self.resolve(schema);
        for word in ["anyOf", "oneOf"] {
            if let Some(branches) = schema.get(word).and_then(Json::as_array) {
                if branches
                    .iter()
                    .any(|branch| self.accepts(item, branch).is_ok())
                {
                    return Ok(());
                }
                return Err(self.expected(schema));
            }
        }
        if let Some(choices) = schema.get("enum").and_then(Json::as_array) {
            let ok = item
                .as_str()
                .is_some_and(|text| choices.iter().any(|choice| choice.as_str() == Some(text)));
            return if ok {
                Ok(())
            } else {
                Err(self.expected(schema))
            };
        }
        if let Some(constant) = schema.get("const") {
            let ok = item.as_str().is_some() && item.as_str() == constant.as_str();
            return if ok {
                Ok(())
            } else {
                Err(self.expected(schema))
            };
        }
        let types: Vec<&str> = match schema.get("type") {
            Some(Json::String(single)) => vec![single.as_str()],
            Some(Json::Array(many)) => many.iter().filter_map(Json::as_str).collect(),
            _ => return Ok(()),
        };
        let ok = types.iter().any(|kind| match *kind {
            "boolean" => item.as_bool().is_some(),
            "string" => item
                .as_str()
                .is_some_and(|text| within_length(text, schema)),
            "integer" => item
                .as_integer()
                .is_some_and(|n| in_range(n as f64, schema)),
            "number" => item
                .as_integer()
                .map(|n| n as f64)
                .or_else(|| item.as_float())
                .is_some_and(|n| n.is_finite() && in_range(n, schema)),
            "array" => item.as_array().is_some_and(|array| {
                let items = schema.get("items");
                let max = schema.get("maxItems").and_then(Json::as_u64);
                if max.is_some_and(|max| array.len() as u64 > max) {
                    return false;
                }
                array.iter().all(|value| {
                    items.is_none_or(|items| {
                        self.accepts(&Item::Value(value.clone()), items).is_ok()
                    })
                })
            }),
            "object" => item.as_table_like().is_some_and(|table| {
                let properties = schema.get("properties").and_then(Json::as_object);
                let closed = schema.get("additionalProperties") == Some(&Json::Bool(false));
                table
                    .iter()
                    .all(|(key, child)| match properties.and_then(|p| p.get(key)) {
                        Some(child_schema) => self.accepts(child, child_schema).is_ok(),
                        None => !closed,
                    })
            }),
            _ => true,
        });
        if ok {
            Ok(())
        } else {
            Err(self.expected(schema))
        }
    }

    /// What `schema` accepts, in words.
    #[must_use]
    pub fn expected(&self, schema: &Json) -> String {
        let schema = self.resolve(schema);
        let consts = |branches: &[Json]| -> Option<Vec<String>> {
            branches
                .iter()
                .map(|branch| {
                    self.resolve(branch)
                        .get("const")
                        .and_then(Json::as_str)
                        .map(quote)
                })
                .collect()
        };
        for word in ["anyOf", "oneOf"] {
            if let Some(branches) = schema.get(word).and_then(Json::as_array) {
                if let Some(values) = consts(branches) {
                    return format!("one of {}", values.join(", "));
                }
                let words: Vec<String> = branches.iter().map(|b| self.expected(b)).collect();
                return words.join(" or ");
            }
        }
        if let Some(choices) = schema.get("enum").and_then(Json::as_array) {
            let values: Vec<String> = choices.iter().filter_map(Json::as_str).map(quote).collect();
            return format!("one of {}", values.join(", "));
        }
        if let Some(constant) = schema.get("const").and_then(Json::as_str) {
            return quote(constant);
        }
        let kind = match schema.get("type") {
            Some(Json::String(single)) => single.as_str(),
            _ => "",
        };
        let range = |what: &str| {
            let min = schema.get("minimum").and_then(Json::as_f64);
            let max = schema.get("maximum").and_then(Json::as_f64);
            match (min, max) {
                (Some(min), Some(max)) => format!("{what} from {} to {}", number(min), number(max)),
                (Some(min), None) => format!("{what} of at least {}", number(min)),
                (None, Some(max)) => format!("{what} of at most {}", number(max)),
                (None, None) => what.to_owned(),
            }
        };
        match kind {
            "boolean" => "true or false".to_owned(),
            "string" => match schema.get("maxLength").and_then(Json::as_u64) {
                Some(max) => format!("a string (in quotes) of at most {max} characters"),
                None => "a string (in quotes)".to_owned(),
            },
            "integer" => range("a whole number"),
            "number" => range("a number"),
            "array" => {
                let items = schema.get("items").map(|items| self.expected(items));
                let list = match items {
                    Some(items) => format!("a list of {}", plural(&items)),
                    None => "a list".to_owned(),
                };
                match schema.get("maxItems").and_then(Json::as_u64) {
                    Some(max) => format!("{list}, at most {max} of them"),
                    None => list,
                }
            }
            "object" => "a table".to_owned(),
            _ => "a valid value".to_owned(),
        }
    }
}

fn plural(words: &str) -> String {
    words.strip_prefix("a string (in quotes)").map_or_else(
        || words.to_owned(),
        |rest| format!("strings (in quotes){rest}"),
    )
}

fn number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

fn quote(text: &str) -> String {
    format!("\"{text}\"")
}

fn within_length(text: &str, schema: &Json) -> bool {
    schema
        .get("maxLength")
        .and_then(Json::as_u64)
        .is_none_or(|max| text.chars().count() as u64 <= max)
}

fn in_range(n: f64, schema: &Json) -> bool {
    schema
        .get("minimum")
        .and_then(Json::as_f64)
        .is_none_or(|min| n >= min)
        && schema
            .get("maximum")
            .and_then(Json::as_f64)
            .is_none_or(|max| n <= max)
}

fn is_object(schema: &Json) -> bool {
    schema.get("type").and_then(Json::as_str) == Some("object")
        || (schema.get("type").is_none() && schema.get("properties").is_some())
}

/// `path.key`, or `key` at the top.
#[must_use]
pub fn join(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_owned()
    } else {
        format!("{path}.{key}")
    }
}

/// What an item is, for "found ...". Strings are quoted, shortened.
fn describe_item(item: &Item) -> String {
    match item {
        Item::None => "nothing".to_owned(),
        Item::Table(_) => "a table".to_owned(),
        Item::ArrayOfTables(_) => "a list of tables".to_owned(),
        Item::Value(value) => match value {
            Value::String(text) => {
                let text = text.value();
                let short: String = text.chars().take(40).collect();
                let ellipsis = if short.len() < text.len() { "…" } else { "" };
                format!("the string \"{short}{ellipsis}\"")
            }
            Value::Integer(n) => format!("{}", n.value()),
            Value::Float(n) => format!("{}", n.value()),
            Value::Boolean(b) => format!("{}", b.value()),
            Value::Datetime(_) => "a date".to_owned(),
            Value::Array(_) => "a list".to_owned(),
            Value::InlineTable(_) => "a table".to_owned(),
        },
    }
}

/// The edit distance of two strings, in characters: insertions,
/// deletions, substitutions and swaps of two neighbours (optimal string
/// alignment), so that `szie` is one typo away from `size`.
#[must_use]
pub fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    // Three rows: the one before the previous one is for swaps.
    let mut before: Vec<usize> = vec![0; b.len() + 1];
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current: Vec<usize> = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        current[0] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (previous[j] + 1)
                .min(current[j - 1] + 1)
                .min(previous[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(before[j - 2] + 1);
            }
            current[j] = best;
        }
        std::mem::swap(&mut before, &mut previous);
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b.len()]
}

/// The candidate closest to `word`, if one is close enough to be a typo.
#[must_use]
pub fn closest<'c>(word: &str, candidates: impl Iterator<Item = &'c str>) -> Option<&'c str> {
    let limit = (word.chars().count() / 3).max(1);
    candidates
        .map(|candidate| {
            (
                distance(&word.to_ascii_lowercase(), &candidate.to_ascii_lowercase()),
                candidate,
            )
        })
        .filter(|(d, _)| *d <= limit)
        .min_by_key(|(d, _)| *d)
        .map(|(_, candidate)| candidate)
}

/// Whether `key` is a table of the configuration that only holds keys of
/// [`DEPRECATED_KEYS`](super::schema::DEPRECATED_KEYS).
fn deprecated_section(key: &str) -> bool {
    super::schema::DEPRECATED_KEYS.iter().any(|(old, _)| {
        old.split_once('.')
            .is_some_and(|(section, _)| section == key)
    })
}

/// Checks a table of deprecated keys: each is a warning that says what
/// replaced it, and must still be a boolean; any other key is unknown.
fn check_deprecated(table: &dyn TableLike, path: &str, reporter: &mut Reporter<'_>) {
    for (key, item) in table.iter() {
        let full = join(path, key);
        let span = table
            .get_key_value(key)
            .and_then(|(k, _)| k.span())
            .or_else(|| item.span());
        let known = super::schema::DEPRECATED_KEYS
            .iter()
            .any(|(old, _)| *old == full);
        if !known {
            reporter.push(
                Severity::Warning,
                DiagnosticKind::UnknownKey,
                Some(&full),
                span,
                format!("termx has no option \"{full}\": it is ignored"),
            );
        } else if item.as_bool().is_some() {
            reporter.push(
                Severity::Warning,
                DiagnosticKind::Deprecated,
                Some(&full),
                span,
                super::load::deprecation_message(&full),
            );
        } else {
            reporter.push(
                Severity::Error,
                DiagnosticKind::Invalid,
                Some(&full),
                item.span().or(span),
                "expected true or false",
            );
        }
    }
}

/// The span of the value at the dotted `path` of `table`, else of the
/// nearest table above it that exists.
#[must_use]
pub fn span_of(table: &dyn TableLike, path: &str) -> Option<Range<usize>> {
    let mut current = table;
    let mut found = None;
    for part in path.split('.') {
        let (key, item) = current.get_key_value(part)?;
        found = item.span().or_else(|| key.span()).or(found);
        match item.as_table_like() {
            Some(next) => current = next,
            None => return found,
        }
    }
    found
}

/// The document as JSON, for `serde` to read. Dates become strings.
#[must_use]
pub fn to_json(table: &dyn TableLike) -> Json {
    let mut object = serde_json::Map::new();
    for (key, item) in table.iter() {
        if let Some(value) = item_json(item) {
            object.insert(key.to_owned(), value);
        }
    }
    Json::Object(object)
}

fn item_json(item: &Item) -> Option<Json> {
    match item {
        Item::None => None,
        Item::Table(table) => Some(to_json(table)),
        Item::ArrayOfTables(tables) => {
            Some(Json::Array(tables.iter().map(|t| to_json(t)).collect()))
        }
        Item::Value(value) => Some(value_json(value)),
    }
}

fn value_json(value: &Value) -> Json {
    match value {
        Value::String(text) => Json::String(text.value().clone()),
        Value::Integer(n) => Json::from(*n.value()),
        Value::Float(n) => {
            serde_json::Number::from_f64(*n.value()).map_or(Json::Null, Json::Number)
        }
        Value::Boolean(b) => Json::Bool(*b.value()),
        Value::Datetime(d) => Json::String(d.value().to_string()),
        Value::Array(array) => Json::Array(array.iter().map(value_json).collect()),
        Value::InlineTable(table) => to_json(table),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_are_lines_and_columns_from_one() {
        let text = "a = 1\nbé = \"x\"\n";
        assert_eq!(line_column(text, 0), (1, 1));
        assert_eq!(line_column(text, 6), (2, 1));
        // The column counts characters, not bytes.
        assert_eq!(
            line_column(text, text.find('=').map(|_| 11).unwrap()),
            (2, 5)
        );
    }

    #[test]
    fn typos_are_found_within_a_third_of_the_word() {
        let candidates = ["size", "family", "line_height"];
        assert_eq!(closest("szie", candidates.into_iter()), Some("size"));
        assert_eq!(closest("famly", candidates.into_iter()), Some("family"));
        assert_eq!(
            closest("line_heigth", candidates.into_iter()),
            Some("line_height")
        );
        assert_eq!(closest("colour", candidates.into_iter()), None);
        assert_eq!(distance("kitten", "sitting"), 3);
    }
}

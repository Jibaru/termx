//! Reading the configuration and its themes into what termx uses.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Serialize;
use toml_edit::DocumentMut;

use super::files::read_bounded;
use super::keys::{self, KeyChord, Platform};
use super::paths::{ConfigPaths, FILE_NAME, THEMES_DIR};
use super::schema::{CURRENT_VERSION, Config, DEPRECATED_KEYS};
use super::theme::{self, ResolvedTheme, ThemeFile};
use super::validate::{Checker, Diagnostic, DiagnosticKind, Reporter, Severity, span_of, to_json};

/// The themes the window paints with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Themes {
    /// Whether the window follows the appearance of the system: `dark`
    /// while it is dark, `light` while it is light. Otherwise `dark` is
    /// the theme, and `light` the same.
    pub follow_system: bool,
    /// The theme in dark mode, or the theme.
    pub dark: ResolvedTheme,
    /// The theme in light mode.
    pub light: ResolvedTheme,
}

/// The configuration in effect: the file over the defaults, with its
/// themes and its key bindings resolved.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Effective {
    /// The options, with the keys of the file (`font.size`).
    pub config: Config,
    /// The themes.
    pub themes: Themes,
    /// The chord of every action on this platform, by the command of the
    /// frontend (`newSession`); `None` for an action without one.
    pub keybindings: BTreeMap<String, Option<KeyChord>>,
}

impl Effective {
    /// What termx uses without a file on `platform`.
    #[must_use]
    pub fn defaults(platform: Platform) -> Self {
        let config = Config::default();
        let themes = Themes {
            follow_system: false,
            dark: theme::base_of(theme::Appearance::Dark),
            light: theme::base_of(theme::Appearance::Dark),
        };
        let keybindings = bindings(&config, platform);
        Self {
            config,
            themes,
            keybindings,
        }
    }
}

fn bindings(config: &Config, platform: Platform) -> BTreeMap<String, Option<KeyChord>> {
    keys::resolve(&config.keybindings.0, platform)
        .0
        .into_iter()
        .map(|(action, chord)| (action.command.to_owned(), chord))
        .collect()
}

/// A change made to a file of an older format, to bring it to the next
/// version.
#[derive(Debug, Clone, Copy)]
pub struct Migration {
    /// The version it reads; it writes `from + 1`.
    pub from: u32,
    /// What it changes, for the log.
    pub describe: &'static str,
    /// Changes the document.
    pub apply: fn(&mut DocumentMut),
}

/// The migrations from every older version, in order. Version 1 is the
/// first: there is none yet. A change to an option that would make files
/// written for an older termx wrong (a key renamed, a value that means
/// something else) bumps [`CURRENT_VERSION`] and adds one here.
pub const MIGRATIONS: &[Migration] = &[];

/// Brings `doc` to `current` with `migrations`. Returns the version it was
/// at when it changed it, `None` when it was current or newer.
///
/// # Errors
///
/// When no migration reads a version older than `current`.
pub fn migrate(
    doc: &mut DocumentMut,
    migrations: &[Migration],
    current: u32,
) -> Result<Option<u32>, String> {
    let found = doc
        .get("version")
        .and_then(toml_edit::Item::as_integer)
        .and_then(|v| u32::try_from(v).ok());
    let Some(start) = found else { return Ok(None) };
    if start >= current {
        return Ok(None);
    }
    let mut version = start;
    while version < current {
        let Some(step) = migrations.iter().find(|m| m.from == version) else {
            return Err(format!(
                "termx cannot read version {version} of the configuration format"
            ));
        };
        (step.apply)(doc);
        version += 1;
    }
    doc["version"] = toml_edit::value(i64::from(current));
    Ok(Some(start))
}

/// Moves the [`DEPRECATED_KEYS`] of `doc` to the keys that replaced them.
/// A key that replaces one and is already set keeps its value; only a
/// boolean is moved (anything else is left where it is, and reported as a
/// key termx does not know). A table left empty is removed. Returns the
/// deprecated keys found, in the order of [`DEPRECATED_KEYS`].
pub fn move_deprecated(doc: &mut DocumentMut) -> Vec<&'static str> {
    let mut found = Vec::new();
    // The comments above a table removed go above the table created.
    let mut created: Option<String> = None;
    let mut orphan_comment: Option<String> = None;
    for (old, new_keys) in DEPRECATED_KEYS {
        let Some((section, name)) = old.split_once('.') else {
            continue;
        };
        // The comments above the key, and after its value, go with it.
        let Some((key_decor, value)) = doc
            .get(section)
            .and_then(toml_edit::Item::as_table_like)
            .and_then(|table| table.get_key_value(name))
            .and_then(|(key, item)| {
                let value = item.as_value()?;
                value.as_bool()?;
                Some((key.leaf_decor().clone(), value.clone()))
            })
        else {
            continue;
        };
        let mut decorated = true;
        for new_key in *new_keys {
            let Some((new_section, new_name)) = new_key.split_once('.') else {
                continue;
            };
            if doc.get(new_section).is_none() {
                doc.insert(new_section, toml_edit::Item::Table(toml_edit::Table::new()));
                created = Some(new_section.to_owned());
            }
            let Some(item) = doc.get_mut(new_section) else {
                continue;
            };
            if item.get(new_name).is_some() {
                continue;
            }
            // The first key that replaces it takes its comments; the
            // others are plain.
            let mut moved = value.clone();
            if !decorated {
                moved.decor_mut().clear();
            }
            if let Some(table) = item.as_table_mut() {
                let mut key = toml_edit::Key::new(new_name);
                if decorated {
                    *key.leaf_decor_mut() = key_decor.clone();
                }
                table.insert_formatted(&key, toml_edit::Item::Value(moved));
            } else if let Some(table) = item.as_table_like_mut() {
                table.insert(new_name, toml_edit::Item::Value(moved));
            }
            decorated = false;
        }
        if let Some(table) = doc
            .get_mut(section)
            .and_then(toml_edit::Item::as_table_like_mut)
        {
            table.remove(name);
            if table.is_empty()
                && let Some(toml_edit::Item::Table(removed)) = doc.remove(section)
                && let Some(prefix) = removed.decor().prefix().and_then(|p| p.as_str())
                && !prefix.trim().is_empty()
            {
                orphan_comment = Some(prefix.to_owned());
            }
        }
        found.push(*old);
    }
    if let (Some(section), Some(comment)) = (created, orphan_comment)
        && let Some(table) = doc
            .get_mut(&section)
            .and_then(toml_edit::Item::as_table_mut)
    {
        table.decor_mut().set_prefix(comment);
    }
    found
}

/// [`move_deprecated`] on the configuration as JSON, to read it.
fn move_deprecated_json(json: &mut serde_json::Value) {
    for (old, new_keys) in DEPRECATED_KEYS {
        let Some((section, name)) = old.split_once('.') else {
            continue;
        };
        let Some(value) = json
            .get(section)
            .and_then(|table| table.get(name))
            .and_then(serde_json::Value::as_bool)
        else {
            continue;
        };
        for new_key in *new_keys {
            let Some((new_section, new_name)) = new_key.split_once('.') else {
                continue;
            };
            let Some(object) = json.as_object_mut() else {
                return;
            };
            let table = object
                .entry(new_section)
                .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
            if let Some(table) = table.as_object_mut() {
                table
                    .entry(new_name)
                    .or_insert(serde_json::Value::Bool(value));
            }
        }
    }
    if let Some(object) = json.as_object_mut() {
        for (old, _) in DEPRECATED_KEYS {
            if let Some((section, _)) = old.split_once('.') {
                object.remove(section);
            }
        }
    }
}

/// The warning about the deprecated `key`.
pub(crate) fn deprecation_message(key: &str) -> String {
    let replaced = DEPRECATED_KEYS
        .iter()
        .find(|(old, _)| *old == key)
        .map_or_else(String::new, |(_, new_keys)| new_keys.join(" and "));
    format!("{key} is deprecated: termx reads it as {replaced}; use that instead")
}

/// The JSON Schema of the configuration, generated once.
pub(crate) fn config_schema() -> &'static serde_json::Value {
    static SCHEMA: std::sync::OnceLock<serde_json::Value> = std::sync::OnceLock::new();
    SCHEMA.get_or_init(super::schema_json)
}

/// The JSON Schema of a theme, generated once.
pub(crate) fn theme_schema() -> &'static serde_json::Value {
    static SCHEMA: std::sync::OnceLock<serde_json::Value> = std::sync::OnceLock::new();
    SCHEMA.get_or_init(super::theme_schema_json)
}

/// What reading a configuration text gives.
#[derive(Debug, Clone)]
pub struct Parsed {
    /// The options, when the text has no error.
    pub config: Option<Config>,
    /// Every problem, errors and warnings.
    pub diagnostics: Vec<Diagnostic>,
    /// The version the text was migrated from, if it was.
    pub migrated_from: Option<u32>,
}

/// Reads the text of `config.toml`, on `platform`.
#[must_use]
pub fn parse_config(text: &str, platform: Platform) -> Parsed {
    parse_config_with(text, platform, MIGRATIONS, CURRENT_VERSION)
}

/// [`parse_config`] with other migrations: for tests.
#[must_use]
pub fn parse_config_with(
    text: &str,
    platform: Platform,
    migrations: &[Migration],
    current: u32,
) -> Parsed {
    // An older format is brought up to date in memory first; the file is
    // only rewritten by the next change made from termx.
    let mut migrated_text = None;
    let mut migrated_from = None;
    let mut early = Vec::new();
    if let Ok(mut doc) = text.parse::<DocumentMut>() {
        match migrate(&mut doc, migrations, current) {
            Ok(Some(from)) => {
                migrated_from = Some(from);
                migrated_text = Some(doc.to_string());
            }
            Ok(None) => {}
            Err(message) => {
                let mut reporter = Reporter::new(text, FILE_NAME);
                let span = span_of(doc.as_table(), "version");
                reporter.push(
                    Severity::Error,
                    DiagnosticKind::Version,
                    Some("version"),
                    span,
                    message,
                );
                early = reporter.into_diagnostics();
            }
        }
    }
    if !early.is_empty() {
        return Parsed {
            config: None,
            diagnostics: early,
            migrated_from: None,
        };
    }
    let text = migrated_text.as_deref().unwrap_or(text);
    let mut reporter = Reporter::new(text, FILE_NAME);
    let Some(doc) = super::validate::parse(text, &mut reporter) else {
        return Parsed {
            config: None,
            diagnostics: reporter.into_diagnostics(),
            migrated_from,
        };
    };
    let schema = config_schema();
    let checker = Checker::new(schema);
    checker.check_table(doc.as_table(), schema, "", &mut reporter);
    if reporter.has_errors() {
        return Parsed {
            config: None,
            diagnostics: reporter.into_diagnostics(),
            migrated_from,
        };
    }
    let mut json = to_json(doc.as_table());
    move_deprecated_json(&mut json);
    let mut config: Config = match serde_json::from_value(json) {
        Ok(config) => config,
        Err(error) => {
            reporter.push(
                Severity::Error,
                DiagnosticKind::Invalid,
                None,
                None,
                format!("the file could not be read: {error}"),
            );
            return Parsed {
                config: None,
                diagnostics: reporter.into_diagnostics(),
                migrated_from,
            };
        }
    };
    // Unknown actions were warned about.
    config
        .keybindings
        .0
        .retain(|key, _| keys::action(key).is_some());
    check_semantics(&config, &doc, platform, &mut reporter);
    let ok = !reporter.has_errors();
    Parsed {
        config: ok.then_some(config),
        diagnostics: reporter.into_diagnostics(),
        migrated_from,
    }
}

fn check_semantics(
    config: &Config,
    doc: &toml_edit::Document<String>,
    platform: Platform,
    reporter: &mut Reporter<'_>,
) {
    let table = doc.as_table();
    if config.version > CURRENT_VERSION {
        reporter.push(
            Severity::Warning,
            DiagnosticKind::Version,
            Some("version"),
            span_of(table, "version"),
            format!(
                "this file was written for a newer termx (format version {}, this termx reads {CURRENT_VERSION}): options it does not know are ignored",
                config.version
            ),
        );
    }
    if config.theme != "system" && !theme::is_valid_theme_name(&config.theme) {
        reporter.push(
            Severity::Error,
            DiagnosticKind::Theme,
            Some("theme"),
            span_of(table, "theme"),
            "a theme name has only letters, digits, \"-\", \"_\" and \".\": the name of a file in the themes folder, without .toml",
        );
    }
    let program = config.shell.program.trim();
    if !program.is_empty() {
        let path = Path::new(program);
        if !path.is_absolute() {
            reporter.push(
                Severity::Error,
                DiagnosticKind::Invalid,
                Some("shell.program"),
                span_of(table, "shell.program"),
                "expected the absolute path of a shell, such as /bin/zsh, or \"\" for your login shell",
            );
        } else if !path.is_file() {
            reporter.push(
                Severity::Warning,
                DiagnosticKind::Invalid,
                Some("shell.program"),
                span_of(table, "shell.program"),
                format!("{program} does not exist: new sessions use your login shell"),
            );
        }
    }
    if config
        .editor
        .command
        .first()
        .is_some_and(|p| p.trim().is_empty())
    {
        reporter.push(
            Severity::Error,
            DiagnosticKind::Invalid,
            Some("editor.command"),
            span_of(table, "editor.command"),
            "the first item of the editor command is the program: it cannot be empty",
        );
    }
    for problem in keys::resolve(&config.keybindings.0, platform).1 {
        let mut key = format!("keybindings.{}", problem.action);
        if let Some(only) = problem.platform {
            key = format!("{key}.{}", only.key());
        }
        let span = span_of(table, &key).or_else(|| span_of(table, "keybindings"));
        let severity = if problem.warning {
            Severity::Warning
        } else {
            Severity::Error
        };
        reporter.push(
            severity,
            DiagnosticKind::Keybinding,
            Some(&key),
            span,
            problem.message,
        );
    }
}

/// Reads the theme file `id` from `text`: the theme, and the problems.
#[must_use]
pub fn parse_theme(id: &str, text: &str) -> (Option<ResolvedTheme>, Vec<Diagnostic>) {
    let file = format!("{THEMES_DIR}/{id}.toml");
    let mut reporter = Reporter::new(text, &file);
    let Some(doc) = super::validate::parse(text, &mut reporter) else {
        return (None, reporter.into_diagnostics());
    };
    let schema = theme_schema();
    Checker::new(schema).check_table(doc.as_table(), schema, "", &mut reporter);
    if reporter.has_errors() {
        return (None, reporter.into_diagnostics());
    }
    let parsed: ThemeFile = match serde_json::from_value(to_json(doc.as_table())) {
        Ok(parsed) => parsed,
        Err(error) => {
            reporter.push(
                Severity::Error,
                DiagnosticKind::Theme,
                None,
                None,
                format!("the theme could not be read: {error}"),
            );
            return (None, reporter.into_diagnostics());
        }
    };
    for (section, entries) in [
        ("ui", parsed.ui.entries()),
        ("terminal", parsed.terminal.entries()),
    ] {
        for (role, colour) in entries {
            let Some(colour) = colour else { continue };
            if let Err(message) = theme::normalise_colour(colour) {
                let key = format!("{section}.{role}");
                reporter.push(
                    Severity::Error,
                    DiagnosticKind::Theme,
                    Some(&key),
                    span_of(doc.as_table(), &key),
                    message,
                );
            }
        }
    }
    if reporter.has_errors() {
        return (None, reporter.into_diagnostics());
    }
    let resolved = theme::resolve(id, &parsed);
    for problem in theme::contrast_problems(&resolved) {
        let key = problem.fore.trim_start_matches("white text").to_owned();
        let key = if key.is_empty() {
            problem.back.clone()
        } else {
            key
        };
        let span = span_of(doc.as_table(), &key);
        reporter.push(
            Severity::Warning,
            DiagnosticKind::Contrast,
            Some(&key),
            span,
            format!("{problem}: it may be hard to read"),
        );
    }
    (Some(resolved), reporter.into_diagnostics())
}

/// Finds the theme `name`: built in, else in the themes folder. Returns the
/// theme, the problems, and the file it read, if any.
#[must_use]
pub fn load_theme(
    paths: &ConfigPaths,
    name: &str,
) -> (Option<ResolvedTheme>, Vec<Diagnostic>, Option<PathBuf>) {
    if let Some(builtin) = theme::builtin(name) {
        return (Some(builtin), Vec::new(), None);
    }
    let path = paths.theme_file(name);
    match read_bounded(&path) {
        Ok(Some(text)) => {
            let (theme, diagnostics) = parse_theme(name, &text);
            (theme, diagnostics, Some(path))
        }
        found => {
            let message = match found {
                Err(error) => {
                    format!("the theme file {THEMES_DIR}/{name}.toml cannot be read: {error}")
                }
                Ok(_) => {
                    let mut available: Vec<String> = theme::BUILTIN_THEMES
                        .iter()
                        .map(|(id, _)| (*id).to_owned())
                        .collect();
                    available.extend(theme_ids(paths));
                    format!(
                        "there is no theme \"{name}\": the themes are {}, or a file {THEMES_DIR}/{name}.toml",
                        available.join(", ")
                    )
                }
            };
            let diagnostic = Diagnostic {
                severity: Severity::Error,
                kind: DiagnosticKind::Theme,
                file: FILE_NAME.to_owned(),
                key: Some("theme".to_owned()),
                line: None,
                column: None,
                message,
            };
            (None, vec![diagnostic], Some(path))
        }
    }
}

/// A theme that can be chosen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeListing {
    /// The value of `theme` that chooses it.
    pub id: String,
    /// The theme, when it can be read.
    pub theme: Option<ResolvedTheme>,
    /// Why it cannot be used, when it cannot.
    pub error: Option<String>,
}

/// How many entries of the themes folder are looked at, and how many
/// themes are listed: a folder of thousands of files is not a folder of
/// themes, and each listed theme is read and checked.
pub const MAX_THEME_ENTRIES: usize = 1000;
/// See [`MAX_THEME_ENTRIES`].
pub const MAX_THEMES: usize = 100;

/// The names of the theme files of the themes folder, sorted: at most
/// [`MAX_THEMES`], from the first [`MAX_THEME_ENTRIES`] entries. The
/// built-in names are left out.
#[must_use]
pub fn theme_ids(paths: &ConfigPaths) -> Vec<String> {
    let mut ids = Vec::new();
    if let Ok(entries) = std::fs::read_dir(paths.themes_dir()) {
        for entry in entries.take(MAX_THEME_ENTRIES).flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("toml") {
                continue;
            }
            let Some(id) = path.file_stem().and_then(|s| s.to_str()).map(str::to_owned) else {
                continue;
            };
            if theme::is_valid_theme_name(&id) && theme::builtin_source(&id).is_none() {
                ids.push(id);
            }
        }
    }
    ids.sort();
    ids.truncate(MAX_THEMES);
    ids
}

/// The built-in themes, then those of the themes folder, by name.
#[must_use]
pub fn list_themes(paths: &ConfigPaths) -> Vec<ThemeListing> {
    let mut listings: Vec<ThemeListing> = theme::BUILTIN_THEMES
        .iter()
        .map(|(id, _)| ThemeListing {
            id: (*id).to_owned(),
            theme: theme::builtin(id),
            error: None,
        })
        .collect();
    for id in theme_ids(paths) {
        let listing = match read_bounded(&paths.theme_file(&id)) {
            Ok(Some(text)) => {
                let (theme, diagnostics) = parse_theme(&id, &text);
                let error = diagnostics
                    .iter()
                    .find(|d| d.is_error())
                    .map(ToString::to_string);
                ThemeListing { id, theme, error }
            }
            Ok(None) => continue,
            Err(error) => ThemeListing {
                id,
                theme: None,
                error: Some(error.to_string()),
            },
        };
        listings.push(listing);
    }
    listings
}

/// What reading the configuration folder gives.
#[derive(Debug, Clone)]
pub struct Outcome {
    /// What to use, when the files have no error.
    pub effective: Option<Effective>,
    /// Every problem.
    pub diagnostics: Vec<Diagnostic>,
    /// Whether `config.toml` exists.
    pub file_exists: bool,
    /// The files read, to watch: `config.toml` and the theme files.
    pub files: Vec<PathBuf>,
}

/// Reads `config.toml` and its themes. A missing file is the defaults.
#[must_use]
pub fn load(paths: &ConfigPaths, platform: Platform) -> Outcome {
    let file = paths.file();
    let text = match read_bounded(&file) {
        Ok(text) => text,
        Err(error) => {
            return Outcome {
                effective: None,
                diagnostics: vec![Diagnostic {
                    severity: Severity::Error,
                    kind: DiagnosticKind::Io,
                    file: FILE_NAME.to_owned(),
                    key: None,
                    line: None,
                    column: None,
                    message: format!("the file cannot be read: {error}"),
                }],
                file_exists: true,
                files: vec![file],
            };
        }
    };
    load_text(paths, text.as_deref(), platform)
}

/// [`load`] with `text` as the content of `config.toml` (`None`: no file),
/// and the themes read from `paths`. What a preview shows.
#[must_use]
pub fn load_text(paths: &ConfigPaths, text: Option<&str>, platform: Platform) -> Outcome {
    let file = paths.file();
    let file_exists = text.is_some();
    let parsed = parse_config(text.unwrap_or(""), platform);
    let mut diagnostics = parsed.diagnostics;
    let mut files = vec![file];
    let Some(config) = parsed.config else {
        return Outcome {
            effective: None,
            diagnostics,
            file_exists,
            files,
        };
    };
    let (names, follow_system) = if config.theme == "system" {
        ((theme::DEFAULT_DARK, theme::DEFAULT_LIGHT), true)
    } else {
        ((config.theme.as_str(), config.theme.as_str()), false)
    };
    let (dark, dark_problems, dark_file) = load_theme(paths, names.0);
    diagnostics.extend(dark_problems);
    files.extend(dark_file);
    let light = if follow_system {
        let (light, problems, file) = load_theme(paths, names.1);
        diagnostics.extend(problems);
        files.extend(file);
        light
    } else {
        dark.clone()
    };
    let effective = match (dark, light) {
        (Some(dark), Some(light)) if !diagnostics.iter().any(Diagnostic::is_error) => {
            let keybindings = bindings(&config, platform);
            Some(Effective {
                config,
                themes: Themes {
                    follow_system,
                    dark,
                    light,
                },
                keybindings,
            })
        }
        _ => None,
    };
    Outcome {
        effective,
        diagnostics,
        file_exists,
        files,
    }
}

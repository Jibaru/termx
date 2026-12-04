//! The configuration of termx (`termx-config`) as the operations of the
//! protocol see it: [`TermxConfig`] implements [`ConfigService`] for the
//! socket of the application and for the `termx` command outside termx.
//!
//! It gives before and after of every key that changes, problems with where
//! they are, themes and the current one, key bindings checked as the file
//! checks them, and previews.
//!
//! # Always as a tool
//!
//! Every change, preview and check goes through one private helper,
//! [`AsTool`], whose caller is [`Caller::Tool`]: the configuration refuses
//! the keys only the user may change (`termx_config::edit::TOOL_DENIED`:
//! `shell`, `editor`, `log`, `updates`, `mcp`, `version`) with diagnostics of kind
//! [`DiagnosticKind::RequiresUser`], which come back as
//! [`ConfigError::RequiresUser`] with their message for the user. The
//! adapter refuses those keys itself too, before asking. It never writes
//! the file: only `ConfigService::apply` of `termx-config` does.
//!
//! It is in this crate, behind the `config` feature, so that `termx-cli`
//! can use it without the rest of termx: `termx-config` links no system
//! framework, and the start of `hook` stays as it was.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::Value as Json;
use termx_config::keys::{self, Platform};
use termx_config::theme::Appearance;
use termx_config::{
    Applied as Written, Caller, ConfigPaths, Diagnostic, DiagnosticKind, PatchError, PatchOp,
    Severity, Snapshot,
};

use crate::control::{
    Binding, ConfigPatch, DiffEntry, Keybindings, Problem, Severity as WireSeverity, Theme,
};
use crate::service::{Applied, ConfigError, ConfigService};

/// What the adapter uses of `termx_config::ConfigService`: a seam, so that a
/// test can record who asked ([`Recording`]).
pub trait ConfigApi: Send + Sync + 'static {
    /// `ConfigService::paths`.
    fn paths(&self) -> ConfigPaths;
    /// `ConfigService::platform`.
    fn platform(&self) -> Platform;
    /// `ConfigService::snapshot`.
    fn snapshot(&self) -> Snapshot;
    /// `ConfigService::apply`.
    ///
    /// # Errors
    ///
    /// Those of `termx_config::apply_patch`.
    fn apply(&self, ops: &[PatchOp], caller: Caller) -> Result<(Written, Snapshot), PatchError>;
    /// `ConfigService::preview`.
    ///
    /// # Errors
    ///
    /// The problems the file would have.
    fn preview(&self, ops: &[PatchOp], caller: Caller) -> Result<Snapshot, Vec<Diagnostic>>;
    /// `ConfigService::end_preview`.
    fn end_preview(&self) -> Snapshot;
    /// `termx_config::checked_text` in the folder of this configuration.
    ///
    /// # Errors
    ///
    /// The problems the result would have.
    fn checked_text(
        &self,
        text: &str,
        ops: &[PatchOp],
        caller: Caller,
    ) -> Result<String, Vec<Diagnostic>> {
        termx_config::checked_text(&self.paths(), text, ops, self.platform(), caller)
    }
}

impl ConfigApi for termx_config::ConfigService {
    fn paths(&self) -> ConfigPaths {
        termx_config::ConfigService::paths(self).clone()
    }
    fn platform(&self) -> Platform {
        termx_config::ConfigService::platform(self)
    }
    fn snapshot(&self) -> Snapshot {
        termx_config::ConfigService::snapshot(self)
    }
    fn apply(&self, ops: &[PatchOp], caller: Caller) -> Result<(Written, Snapshot), PatchError> {
        termx_config::ConfigService::apply(self, ops, caller)
    }
    fn preview(&self, ops: &[PatchOp], caller: Caller) -> Result<Snapshot, Vec<Diagnostic>> {
        termx_config::ConfigService::preview(self, ops, caller)
    }
    fn end_preview(&self) -> Snapshot {
        termx_config::ConfigService::end_preview(self)
    }
}

/// Another [`ConfigApi`] that records the caller of every change asked:
/// for the tests that prove nothing asks as the user.
#[derive(Debug)]
pub struct Recording<A> {
    inner: A,
    callers: Mutex<Vec<Caller>>,
}

impl<A> Recording<A> {
    /// Records what is asked of `inner`.
    pub fn new(inner: A) -> Self {
        Self {
            inner,
            callers: Mutex::new(Vec::new()),
        }
    }

    /// What it records.
    pub fn inner(&self) -> &A {
        &self.inner
    }

    /// The caller of every apply, preview and check, in order.
    #[must_use]
    pub fn callers(&self) -> Vec<Caller> {
        self.callers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn record(&self, caller: Caller) {
        self.callers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(caller);
    }
}

impl<A: ConfigApi> ConfigApi for Recording<A> {
    fn paths(&self) -> ConfigPaths {
        self.inner.paths()
    }
    fn platform(&self) -> Platform {
        self.inner.platform()
    }
    fn snapshot(&self) -> Snapshot {
        self.inner.snapshot()
    }
    fn apply(&self, ops: &[PatchOp], caller: Caller) -> Result<(Written, Snapshot), PatchError> {
        self.record(caller);
        self.inner.apply(ops, caller)
    }
    fn preview(&self, ops: &[PatchOp], caller: Caller) -> Result<Snapshot, Vec<Diagnostic>> {
        self.record(caller);
        self.inner.preview(ops, caller)
    }
    fn end_preview(&self) -> Snapshot {
        self.inner.end_preview()
    }
    fn checked_text(
        &self,
        text: &str,
        ops: &[PatchOp],
        caller: Caller,
    ) -> Result<String, Vec<Diagnostic>> {
        self.record(caller);
        self.inner.checked_text(text, ops, caller)
    }
}

impl<A: ConfigApi> ConfigApi for Arc<A> {
    fn paths(&self) -> ConfigPaths {
        (**self).paths()
    }
    fn platform(&self) -> Platform {
        (**self).platform()
    }
    fn snapshot(&self) -> Snapshot {
        (**self).snapshot()
    }
    fn apply(&self, ops: &[PatchOp], caller: Caller) -> Result<(Written, Snapshot), PatchError> {
        (**self).apply(ops, caller)
    }
    fn preview(&self, ops: &[PatchOp], caller: Caller) -> Result<Snapshot, Vec<Diagnostic>> {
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
    ) -> Result<String, Vec<Diagnostic>> {
        (**self).checked_text(text, ops, caller)
    }
}

/// The only way this module changes, previews or checks a change: always
/// as [`Caller::Tool`]. See the [module documentation](self).
struct AsTool<'a, A>(&'a A);

impl<A: ConfigApi> AsTool<'_, A> {
    /// The caller of every change made through the socket, the MCP server
    /// and the `termx` command.
    const CALLER: Caller = Caller::Tool;

    fn apply(&self, ops: &[PatchOp]) -> Result<Snapshot, ConfigError> {
        self.0
            .apply(ops, Self::CALLER)
            .map(|(_, snapshot)| snapshot)
            .map_err(|error| match error {
                PatchError::Invalid(diagnostics) => refused(&diagnostics),
                PatchError::Io(error) => {
                    ConfigError::Io(format!("the configuration file cannot be written: {error}"))
                }
            })
    }

    fn preview(&self, ops: &[PatchOp]) -> Result<(), ConfigError> {
        self.0
            .preview(ops, Self::CALLER)
            .map(|_| ())
            .map_err(|diagnostics| refused(&diagnostics))
    }

    fn checked_text(&self, text: &str, ops: &[PatchOp]) -> Result<String, ConfigError> {
        self.0
            .checked_text(text, ops, Self::CALLER)
            .map_err(|diagnostics| refused(&diagnostics))
    }
}

/// The configuration behind [`ConfigService`].
#[derive(Debug)]
pub struct TermxConfig<A> {
    api: A,
}

impl<A: ConfigApi> TermxConfig<A> {
    /// The adapter over `api`.
    #[must_use]
    pub fn new(api: A) -> Self {
        Self { api }
    }

    /// What it adapts.
    #[must_use]
    pub fn api(&self) -> &A {
        &self.api
    }

    fn config_json(snapshot: &Snapshot) -> Json {
        serde_json::to_value(&snapshot.effective.config).unwrap_or(Json::Null)
    }

    fn file_text(&self) -> String {
        termx_config::files::read_bounded(&self.api.paths().file())
            .ok()
            .flatten()
            .unwrap_or_default()
    }
}

/// Whether a tool may not change `key`: `termx_config::requires_user`.
#[must_use]
pub fn is_user_only(key: &str) -> bool {
    termx_config::requires_user(key.trim())
}

/// What a tool that asked to change `keys` is told, to pass on to the user,
/// when the adapter refuses them itself.
#[must_use]
pub fn user_only_message(keys: &[String]) -> String {
    format!(
        "nothing was changed: only you can change {} in termx, in Settings (or by editing config.toml yourself): \
         {} what termx runs, records or installs, or what tools may do to other sessions, so a program or Claude may not change {} through termx",
        keys.join(", "),
        if keys.len() == 1 {
            "it decides"
        } else {
            "they decide"
        },
        if keys.len() == 1 { "it" } else { "them" },
    )
}

fn refuse_user_only(patches: &[ConfigPatch]) -> Result<(), ConfigError> {
    let keys: Vec<String> = patches
        .iter()
        .filter(|patch| is_user_only(&patch.key))
        .map(|patch| patch.key.trim().to_owned())
        .collect();
    if keys.is_empty() {
        Ok(())
    } else {
        Err(ConfigError::RequiresUser {
            message: user_only_message(&keys),
            keys,
        })
    }
}

/// What the configuration refused, as the protocol says it.
fn refused(diagnostics: &[Diagnostic]) -> ConfigError {
    let user_only: Vec<&Diagnostic> = diagnostics
        .iter()
        .filter(|d| d.kind == DiagnosticKind::RequiresUser)
        .collect();
    if user_only.is_empty() {
        return ConfigError::Invalid(problems(diagnostics));
    }
    let keys: Vec<String> = user_only.iter().filter_map(|d| d.key.clone()).collect();
    let reasons: Vec<&str> = user_only.iter().map(|d| d.message.as_str()).collect();
    let mut reasons_unique = reasons.clone();
    reasons_unique.dedup();
    ConfigError::RequiresUser {
        message: format!(
            "nothing was changed: {} ({})",
            reasons_unique.join("; "),
            keys.join(", ")
        ),
        keys,
    }
}

fn problem(diagnostic: &Diagnostic) -> Problem {
    Problem {
        key: diagnostic.key.clone(),
        file: Some(diagnostic.file.clone()),
        line: diagnostic.line,
        column: diagnostic.column,
        message: diagnostic.message.clone(),
        severity: match diagnostic.severity {
            Severity::Error => WireSeverity::Error,
            Severity::Warning => WireSeverity::Warning,
        },
    }
}

fn problems(diagnostics: &[Diagnostic]) -> Vec<Problem> {
    diagnostics.iter().map(problem).collect()
}

fn ops(patches: &[ConfigPatch]) -> Vec<PatchOp> {
    patches
        .iter()
        .map(|patch| match &patch.value {
            Some(value) => PatchOp::Set {
                key: patch.key.trim().to_owned(),
                value: value.clone(),
            },
            None => PatchOp::Unset {
                key: patch.key.trim().to_owned(),
            },
        })
        .collect()
}

/// The leaves of `value`, by dotted key. A key binding given per platform
/// is one leaf.
fn leaves(value: &Json) -> BTreeMap<String, Json> {
    fn walk(prefix: &str, value: &Json, depth: usize, out: &mut BTreeMap<String, Json>) {
        match value {
            Json::Object(map) if !(prefix.starts_with("keybindings.") && depth == 2) => {
                for (key, value) in map {
                    let key = if prefix.is_empty() {
                        key.clone()
                    } else {
                        format!("{prefix}.{key}")
                    };
                    walk(&key, value, depth + 1, out);
                }
            }
            other => {
                out.insert(prefix.to_owned(), other.clone());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk("", value, 0, &mut out);
    out
}

fn diff(before: &Json, after: &Json) -> Vec<DiffEntry> {
    let (before, after) = (leaves(before), leaves(after));
    let mut keys: Vec<&String> = before.keys().chain(after.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .filter(|key| before.get(*key) != after.get(*key))
        .map(|key| DiffEntry {
            key: key.clone(),
            before: before.get(key).cloned(),
            after: after.get(key).cloned(),
        })
        .collect()
}

fn at<'a>(config: &'a Json, key: &str) -> Option<&'a Json> {
    key.split('.')
        .try_fold(config, |value, part| value.get(part))
}

/// The theme value that follows the appearance of the system.
const SYSTEM_THEME: &str = "system";

/// The keys a binding cannot take, as `keys::reserved_reason` decides them.
const RESERVED_RULES: &[&str] = &[
    "keys that type a character, alone or with Shift or Alt/Option (Alt is the Meta key of programs in the terminal)",
    "Ctrl with a letter, a digit, [ ] \\ / - or Space (Ctrl+C, Ctrl+R...)",
    "navigation and function keys alone or with one of Shift, Ctrl or Alt, Escape, Tab, Enter",
];

fn problem_at(key: &str, message: String) -> Problem {
    Problem {
        key: Some(key.to_owned()),
        file: None,
        line: None,
        column: None,
        message,
        severity: WireSeverity::Error,
    }
}

impl<A: ConfigApi> ConfigService for TermxConfig<A> {
    fn path(&self) -> PathBuf {
        self.api.paths().file()
    }

    fn dir(&self) -> PathBuf {
        self.api.paths().dir().to_owned()
    }

    fn get(&self, key: Option<&str>) -> Result<(Json, bool), ConfigError> {
        let snapshot = self.api.snapshot();
        let config = Self::config_json(&snapshot);
        let Some(key) = key.map(str::trim).filter(|key| !key.is_empty()) else {
            return Ok((config, !snapshot.set_keys.is_empty()));
        };
        // A key of an older termx reads as the key that replaced it.
        let value = at(&config, key)
            .cloned()
            .or_else(|| termx_config::deprecated_value(&config, key))
            .ok_or_else(|| ConfigError::NotFound(format!("{key} is not a setting of termx")))?;
        let set = snapshot.set_keys.iter().any(|set| {
            set == key || set.starts_with(&format!("{key}.")) || key.starts_with(&format!("{set}."))
        });
        Ok((value, set))
    }

    fn problems(&self) -> Vec<Problem> {
        let snapshot = self.api.snapshot();
        let mut all = problems(&snapshot.errors);
        all.extend(problems(&snapshot.warnings));
        all
    }

    fn schema(&self) -> Json {
        termx_config::schema_json()
    }

    fn apply(&self, patches: &[ConfigPatch], dry_run: bool) -> Result<Applied, ConfigError> {
        refuse_user_only(patches)?;
        let ops = ops(patches);
        let before = Self::config_json(&self.api.snapshot());
        if dry_run {
            let text = AsTool(&self.api).checked_text(&self.file_text(), &ops)?;
            let outcome =
                termx_config::load_text(&self.api.paths(), Some(&text), self.api.platform());
            let after = outcome
                .effective
                .as_ref()
                .map(|effective| serde_json::to_value(&effective.config).unwrap_or(Json::Null))
                .ok_or_else(|| ConfigError::Invalid(problems(&outcome.diagnostics)))?;
            return Ok(Applied {
                diff: diff(&before, &after),
                warnings: outcome
                    .diagnostics
                    .iter()
                    .filter(|d| d.severity == Severity::Warning)
                    .map(|d| d.message.clone())
                    .collect(),
            });
        }
        let after = AsTool(&self.api).apply(&ops)?;
        Ok(Applied {
            diff: diff(&before, &Self::config_json(&after)),
            warnings: after.warnings.iter().map(|d| d.message.clone()).collect(),
        })
    }

    fn validate(&self, text: &str) -> Vec<Problem> {
        problems(
            &termx_config::load_text(&self.api.paths(), Some(text), self.api.platform())
                .diagnostics,
        )
    }

    fn themes(&self) -> Vec<Theme> {
        let current = Self::config_json(&self.api.snapshot())["theme"]
            .as_str()
            .map(str::to_owned);
        let mut themes: Vec<Theme> = termx_config::list_themes(&self.api.paths())
            .into_iter()
            .filter(|listing| listing.error.is_none())
            .map(|listing| Theme {
                current: current.as_deref() == Some(listing.id.as_str()),
                appearance: listing.theme.map(|theme| {
                    match theme.appearance {
                        Appearance::Dark => "dark",
                        Appearance::Light => "light",
                    }
                    .to_owned()
                }),
                name: listing.id,
            })
            .collect();
        themes.push(Theme {
            name: SYSTEM_THEME.to_owned(),
            appearance: Some("follows the system".to_owned()),
            current: current.as_deref() == Some(SYSTEM_THEME),
        });
        themes
    }

    fn theme_patch(&self, name: &str) -> Result<ConfigPatch, ConfigError> {
        let name = name.trim();
        let listings = termx_config::list_themes(&self.api.paths());
        if let Some(listing) = listings.iter().find(|listing| listing.id == name)
            && let Some(error) = &listing.error
        {
            return Err(ConfigError::Invalid(vec![problem_at(
                "theme",
                format!("the theme {name} cannot be used: {error}"),
            )]));
        }
        if name != SYSTEM_THEME && !listings.iter().any(|listing| listing.id == name) {
            let names: Vec<&str> = listings.iter().map(|listing| listing.id.as_str()).collect();
            return Err(ConfigError::NotFound(format!(
                "there is no theme named {name}; the themes are {}, and {SYSTEM_THEME}",
                names.join(", ")
            )));
        }
        Ok(ConfigPatch {
            key: "theme".to_owned(),
            value: Some(Json::from(name)),
        })
    }

    fn preview(&self, patches: &[ConfigPatch]) -> Result<(), ConfigError> {
        refuse_user_only(patches)?;
        AsTool(&self.api).preview(&ops(patches))
    }

    fn end_preview(&self) {
        let _ = self.api.end_preview();
    }

    fn keybindings(&self) -> Keybindings {
        let platform = self.api.platform();
        let config = Self::config_json(&self.api.snapshot());
        let bindings = keys::ACTIONS
            .iter()
            .map(|action| {
                let default = action.default_on(platform).map(str::to_owned);
                let key = match config["keybindings"].get(action.key) {
                    Some(Json::String(text)) if text == "none" => None,
                    Some(Json::String(text)) => Some(text.clone()),
                    Some(Json::Object(per)) => per
                        .get(platform.key())
                        .and_then(Json::as_str)
                        .map(str::to_owned)
                        .or_else(|| default.clone()),
                    _ => default.clone(),
                };
                Binding {
                    action: action.key.to_owned(),
                    key,
                    default_key: default,
                    description: Some(action.label.to_owned()),
                }
            })
            .collect();
        Keybindings {
            bindings,
            reserved: RESERVED_RULES
                .iter()
                .map(|rule| (*rule).to_owned())
                .collect(),
        }
    }

    fn keybinding_patch(
        &self,
        action: &str,
        key: Option<&str>,
    ) -> Result<ConfigPatch, ConfigError> {
        let action = action.trim();
        if keys::action(action).is_none() {
            return Err(ConfigError::NotFound(format!(
                "there is no action named {action}: see list_keybindings (termx keys list)"
            )));
        }
        let config_key = format!("keybindings.{action}");
        let Some(key) = key.map(str::trim) else {
            return Ok(ConfigPatch {
                key: config_key,
                value: None,
            });
        };
        if key.eq_ignore_ascii_case("none") {
            return Ok(ConfigPatch {
                key: config_key,
                value: Some(Json::from("none")),
            });
        }
        let platform = self.api.platform();
        let chord = keys::parse_chord_on(key, platform).map_err(|error| {
            ConfigError::Invalid(vec![problem_at(
                &config_key,
                format!("{key} cannot be bound: {}", error.0),
            )])
        })?;
        if let Some(why) = keys::reserved_reason(&chord) {
            return Err(ConfigError::Invalid(vec![problem_at(
                &config_key,
                format!("{key} cannot be bound: it is reserved, {why}"),
            )]));
        }
        Ok(ConfigPatch {
            key: config_key,
            value: Some(Json::from(chord.to_config_string(platform))),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_only_keys_are_those_of_termx_config() {
        for key in [
            "shell.program",
            " shell.args ",
            "editor.command",
            "shell",
            "version",
            "log.level",
        ] {
            assert!(is_user_only(key), "{key}");
        }
        for key in ["font.size", "theme", "shells", "sessions.kill_grace_ms"] {
            assert!(!is_user_only(key), "{key}");
        }
    }

    #[test]
    fn a_refusal_of_the_configuration_itself_is_said_to_need_the_user() {
        let refusal = termx_config::apply_to_text(
            "",
            &[PatchOp::Set {
                key: "shell.program".to_owned(),
                value: Json::from("/bin/sh"),
            }],
            Platform::current(),
            Caller::Tool,
        )
        .unwrap_err();

        match refused(&refusal) {
            ConfigError::RequiresUser { keys, message } => {
                assert_eq!(keys, ["shell.program"]);
                assert!(message.contains("Settings"), "{message}");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_diff_lists_only_the_leaves_that_change() {
        let before =
            serde_json::json!({"font": {"size": 13, "family": "Menlo"}, "keybindings": {}});
        let after = serde_json::json!({"font": {"size": 16, "family": "Menlo"}, "keybindings": {"new_session": {"macos": "cmd+t"}}});

        let entries = diff(&before, &after);

        assert_eq!(entries.len(), 2, "{entries:?}");
        assert_eq!(entries[0].key, "font.size");
        assert_eq!(entries[1].key, "keybindings.new_session");
        assert_eq!(entries[1].before, None);
    }
}

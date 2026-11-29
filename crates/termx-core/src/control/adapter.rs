//! The configuration system ([`ConfigApi`]) as the operations of the
//! socket see it ([`ConfigService`]): before and after of every key that
//! changes, problems with where they are, themes and the current one, key
//! bindings checked as the file would check them, previews, and the keys a
//! program may not change.
//!
//! # Keys only the user changes
//!
//! Every change is asked as [`Caller::Tool`]: the configuration refuses the
//! keys only the user may change (`shell.*`, `editor.*`, `version`,
//! `log.*`, and any key that runs a command), and the refusal comes back
//! as [`ConfigError::RequiresUser`] with its message for the user. The
//! adapter also refuses [`USER_ONLY`] itself, before asking: a program in a
//! terminal of termx (Claude among them, perhaps steered by what it read)
//! could otherwise make termx start a program of its choosing in every new
//! session, outside the permissions of Claude Code. The user changes them
//! in the settings screen, or in the file by hand.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::Value as Json;
use termx_protocol::control::{
    Binding, ConfigPatch, DiffEntry, Keybindings, Problem, Severity as WireSeverity, Theme,
};
use termx_protocol::service::{Applied, ConfigError, ConfigService};

use super::api::{
    self, Appearance, Caller, ConfigApi, Diagnostic, DiagnosticKind, PatchError, PatchOp,
};

/// The keys and tables only the user changes, as the configuration
/// documents them for [`Caller::Tool`]: see the
/// [module documentation](self). A key under one of these tables
/// (`shell.args`) is one too.
pub const USER_ONLY: &[&str] = &["shell", "editor", "version", "log"];

/// The keys a binding cannot take, as `keys::reserved_reason` decides them.
const RESERVED_RULES: &[&str] = &[
    "keys that type a character, alone or with Shift or Alt/Option (Alt is the Meta key of programs in the terminal)",
    "Ctrl with a letter, a digit, [ ] \\ / - or Space (Ctrl+C, Ctrl+R...)",
    "Escape, Tab, Enter, Backspace, and the arrow, navigation and function keys alone or with one of Shift, Ctrl or Alt",
];

/// The theme value that follows the appearance of the system.
const SYSTEM_THEME: &str = "system";

/// The configuration system behind [`ConfigService`].
#[derive(Debug)]
pub struct TermxConfig<A> {
    api: A,
}

/// The only way this module changes, previews or checks a change of the
/// configuration: through [`ConfigApi::apply`], [`ConfigApi::preview`] and
/// [`ConfigApi::checked_text`], always as [`Caller::Tool`]. Nothing here
/// writes the file itself.
struct AsTool<'a, A>(&'a A);

impl<A: ConfigApi> AsTool<'_, A> {
    /// The caller of every change made through the socket, the MCP server
    /// and the `termx` command.
    const CALLER: Caller = Caller::Tool;

    fn apply(&self, ops: &[PatchOp]) -> Result<api::Snapshot, ConfigError> {
        self.0
            .apply(ops, Self::CALLER)
            .map(|(_, snapshot)| snapshot)
            .map_err(refused)
    }

    fn preview(&self, ops: &[PatchOp]) -> Result<(), ConfigError> {
        self.0
            .preview(ops, Self::CALLER)
            .map(|_| ())
            .map_err(refused)
    }

    fn checked_text(&self, text: &str, ops: &[PatchOp]) -> Result<String, ConfigError> {
        self.0
            .checked_text(text, ops, Self::CALLER)
            .map_err(refused)
    }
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
}

/// Whether `key` is, or is under, one of [`USER_ONLY`].
#[must_use]
pub fn is_user_only(key: &str) -> bool {
    let key = key.trim();
    USER_ONLY
        .iter()
        .any(|table| key == *table || key.starts_with(&format!("{table}.")))
}

/// What a tool that asked to change `keys` is told, to pass on to the user.
#[must_use]
pub fn user_only_message(keys: &[String]) -> String {
    format!(
        "nothing was changed: only you can change {} in termx, in Settings (or by editing config.toml yourself): \
         {} what termx runs or how it records, so a program or Claude may not change {} through termx",
        keys.join(", "),
        if keys.len() == 1 {
            "it decides"
        } else {
            "they decide"
        },
        if keys.len() == 1 { "it" } else { "them" },
    )
}

/// Refuses `patches` that hold a key only the user may change.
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
fn refused(error: PatchError) -> ConfigError {
    match error {
        PatchError::RequiresUser { keys, message } => ConfigError::RequiresUser { keys, message },
        PatchError::Invalid(diagnostics) => {
            let user_only: Vec<&Diagnostic> = diagnostics
                .iter()
                .filter(|d| d.kind == DiagnosticKind::RequiresUser)
                .collect();
            if user_only.is_empty() {
                return invalid(&diagnostics);
            }
            ConfigError::RequiresUser {
                keys: user_only.iter().filter_map(|d| d.key.clone()).collect(),
                message: user_only
                    .iter()
                    .map(|d| d.message.as_str())
                    .collect::<Vec<_>>()
                    .join("; "),
            }
        }
        PatchError::Io(error) => {
            ConfigError::Io(format!("the configuration file cannot be written: {error}"))
        }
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
            api::Severity::Error => WireSeverity::Error,
            api::Severity::Warning => WireSeverity::Warning,
        },
    }
}

fn problems(diagnostics: &[Diagnostic]) -> Vec<Problem> {
    diagnostics.iter().map(problem).collect()
}

fn invalid(diagnostics: &[Diagnostic]) -> ConfigError {
    ConfigError::Invalid(problems(diagnostics))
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
            // `[keybindings]` holds actions; their values may be tables.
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

impl<A: ConfigApi> ConfigService for TermxConfig<A> {
    fn path(&self) -> PathBuf {
        self.api.file()
    }

    fn dir(&self) -> PathBuf {
        self.api.dir()
    }

    fn get(&self, key: Option<&str>) -> Result<(Json, bool), ConfigError> {
        let snapshot = self.api.snapshot();
        let Some(key) = key.map(str::trim).filter(|key| !key.is_empty()) else {
            return Ok((
                snapshot.config,
                snapshot.file_exists && !snapshot.set_keys.is_empty(),
            ));
        };
        let value = at(&snapshot.config, key)
            .cloned()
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
        self.api.schema_json()
    }

    fn apply(&self, patches: &[ConfigPatch], dry_run: bool) -> Result<Applied, ConfigError> {
        refuse_user_only(patches)?;
        let ops = ops(patches);
        let before = self.api.snapshot();
        if dry_run {
            let text = AsTool(&self.api).checked_text(&self.api.file_text(), &ops)?;
            let (after, diagnostics) = self.api.load_text(&text);
            let after = after.ok_or_else(|| invalid(&diagnostics))?;
            return Ok(Applied {
                diff: diff(&before.config, &after),
                warnings: diagnostics
                    .iter()
                    .filter(|d| d.severity == api::Severity::Warning)
                    .map(|d| d.message.clone())
                    .collect(),
            });
        }
        let after = AsTool(&self.api).apply(&ops)?;
        Ok(Applied {
            diff: diff(&before.config, &after.config),
            warnings: after.warnings.iter().map(|d| d.message.clone()).collect(),
        })
    }

    fn validate(&self, text: &str) -> Vec<Problem> {
        problems(&self.api.load_text(text).1)
    }

    fn themes(&self) -> Vec<Theme> {
        let current = self.api.snapshot().config["theme"]
            .as_str()
            .map(str::to_owned);
        let mut themes: Vec<Theme> = self
            .api
            .list_themes()
            .into_iter()
            .filter(|listing| listing.error.is_none())
            .map(|listing| Theme {
                current: current.as_deref() == Some(listing.id.as_str()),
                appearance: listing.appearance.map(|appearance| {
                    match appearance {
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
        let listings = self.api.list_themes();
        if let Some(listing) = listings.iter().find(|listing| listing.id == name)
            && let Some(error) = &listing.error
        {
            return Err(ConfigError::Invalid(vec![Problem {
                key: Some("theme".to_owned()),
                file: None,
                line: None,
                column: None,
                message: format!("the theme {name} cannot be used: {error}"),
                severity: WireSeverity::Error,
            }]));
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
        let config = self.api.snapshot().config;
        let bindings = self
            .api
            .actions()
            .into_iter()
            .map(|action| {
                let key = match config["keybindings"].get(&action.key) {
                    Some(Json::String(text)) if text == "none" => None,
                    Some(Json::String(text)) => Some(text.clone()),
                    // Per platform: shown as the file has it.
                    Some(other) => Some(other.to_string()),
                    None => action.default.clone(),
                };
                Binding {
                    action: action.key,
                    key,
                    default_key: action.default,
                    description: Some(action.label),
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
        if !self.api.actions().iter().any(|known| known.key == action) {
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
        let chord = self.api.check_chord(key).map_err(|why| {
            ConfigError::Invalid(vec![Problem {
                key: Some(config_key.clone()),
                file: None,
                line: None,
                column: None,
                message: format!("{key} cannot be bound: {why}"),
                severity: WireSeverity::Error,
            }])
        })?;
        Ok(ConfigPatch {
            key: config_key,
            value: Some(Json::from(chord)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_only_keys_cover_their_tables() {
        for key in [
            "shell.program",
            " shell.args ",
            "editor.command",
            "shell",
            "editor",
            "version",
            "log.level",
            "log",
        ] {
            assert!(is_user_only(key), "{key}");
        }
        for key in [
            "font.size",
            "theme",
            "shells",
            "editors.x",
            "sessions.shell",
            "versions",
            "logo",
        ] {
            assert!(!is_user_only(key), "{key}");
        }
        assert!(user_only_message(&["shell.program".to_owned()]).contains("in Settings"));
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
        assert_eq!(
            entries[1].after,
            Some(serde_json::json!({"macos": "cmd+t"}))
        );
    }
}

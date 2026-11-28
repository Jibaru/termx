//! A configuration kept in memory, with a small schema of its own: what
//! the tests of the socket, the command line and the MCP server run
//! against, and an example of what an implementation of [`ConfigService`]
//! must do (validate everything before changing anything, report a diff,
//! preview without writing).
//!
//! Keys: `font.size` (integer, 6 to 72), `font.family` (text), `theme`
//! (one of [`MemoryConfig::THEMES`]), `notifications.done` (boolean),
//! `keybindings.<action>` (a key, see [`MemoryConfig::ACTIONS`]).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use serde_json::{Value, json};
use termx_protocol::control::{
    Binding, ConfigPatch, DiffEntry, Keybindings, Problem, Severity, Theme,
};

use crate::pty::lock;
use termx_protocol::service::{Applied, ConfigError, ConfigService};

/// A configuration in memory. See the [module documentation](self).
#[derive(Debug)]
pub struct MemoryConfig {
    path: PathBuf,
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    /// What "the file" sets.
    file: BTreeMap<String, Value>,
    /// What a preview shows over it.
    preview: BTreeMap<String, Value>,
    /// How many times "the file" was written.
    writes: u32,
}

impl MemoryConfig {
    /// The themes, and whether each is light.
    pub const THEMES: &[(&str, &str)] = &[
        ("termx-dark", "dark"),
        ("termx-light", "light"),
        ("solarized-light", "light"),
    ];

    /// The actions and their default keys.
    pub const ACTIONS: &[(&str, &str, &str)] = &[
        ("session.new", "Cmd+Shift+T", "New session"),
        ("terminal.clear", "Cmd+K", "Clear the terminal"),
        ("sidebar.toggle", "Cmd+B", "Show or hide the sidebar"),
    ];

    /// Keys the terminal needs.
    pub const RESERVED: &[&str] = &["Ctrl+C", "Ctrl+D", "Ctrl+Z", "Ctrl+R", "Escape", "Tab"];

    /// An empty configuration, said to be in the file `path`.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            state: Mutex::new(State::default()),
        }
    }

    /// How many times the file was written.
    #[must_use]
    pub fn writes(&self) -> u32 {
        lock(&self.state).writes
    }

    /// The value of `key` in effect, preview included.
    #[must_use]
    pub fn effective(&self, key: &str) -> Option<Value> {
        let state = lock(&self.state);
        state
            .preview
            .get(key)
            .or_else(|| state.file.get(key))
            .cloned()
            .or_else(|| default(key))
    }

    fn check(key: &str, value: &Value) -> Result<(), Problem> {
        let problem = |message: String| Problem {
            key: Some(key.to_owned()),
            line: None,
            message,
            severity: Severity::Error,
        };
        match key {
            "font.size" => match value.as_i64() {
                Some(size) if (6..=72).contains(&size) => Ok(()),
                _ => Err(problem(
                    "font.size is a whole number from 6 to 72".to_owned(),
                )),
            },
            "font.family" => value
                .as_str()
                .filter(|family| !family.trim().is_empty())
                .map(|_| ())
                .ok_or_else(|| problem("font.family is the name of a font".to_owned())),
            "notifications.done" => value
                .as_bool()
                .map(|_| ())
                .ok_or_else(|| problem("notifications.done is true or false".to_owned())),
            "theme" => match value.as_str() {
                Some(name) if Self::THEMES.iter().any(|(theme, _)| *theme == name) => Ok(()),
                _ => Err(problem(format!(
                    "theme is one of {}",
                    Self::THEMES
                        .iter()
                        .map(|(name, _)| *name)
                        .collect::<Vec<_>>()
                        .join(", ")
                ))),
            },
            _ => match key.strip_prefix("keybindings.") {
                Some(action) if Self::ACTIONS.iter().any(|(name, _, _)| *name == action) => {
                    match value.as_str() {
                        Some(key) if Self::RESERVED.contains(&key) => {
                            Err(problem(format!("{key} is reserved: the terminal needs it")))
                        }
                        Some(key) if is_key(key) => Ok(()),
                        _ => Err(problem("a key looks like Cmd+Shift+K".to_owned())),
                    }
                }
                _ => Err(problem(format!("{key} is not a setting of termx"))),
            },
        }
    }

    /// The patches applied to `base`, or every problem they have.
    fn patched(
        base: &BTreeMap<String, Value>,
        patches: &[ConfigPatch],
    ) -> Result<BTreeMap<String, Value>, Vec<Problem>> {
        let mut next = base.clone();
        let mut problems = Vec::new();
        for patch in patches {
            match &patch.value {
                None => {
                    if is_known(&patch.key) {
                        next.remove(&patch.key);
                    } else {
                        problems.push(Problem {
                            key: Some(patch.key.clone()),
                            line: None,
                            message: format!("{} is not a setting of termx", patch.key),
                            severity: Severity::Error,
                        });
                    }
                }
                Some(value) => match Self::check(&patch.key, value) {
                    Ok(()) => {
                        next.insert(patch.key.clone(), value.clone());
                    }
                    Err(problem) => problems.push(problem),
                },
            }
        }
        if problems.is_empty() {
            Ok(next)
        } else {
            Err(problems)
        }
    }
}

fn is_key(key: &str) -> bool {
    let parts: Vec<&str> = key.split('+').collect();
    let (last, modifiers) = parts.split_last().unwrap_or((&"", &[]));
    !last.is_empty()
        && modifiers
            .iter()
            .all(|m| matches!(*m, "Cmd" | "Ctrl" | "Alt" | "Option" | "Shift" | "Meta"))
}

fn is_known(key: &str) -> bool {
    matches!(
        key,
        "font.size" | "font.family" | "theme" | "notifications.done"
    ) || key
        .strip_prefix("keybindings.")
        .is_some_and(|action| MemoryConfig::ACTIONS.iter().any(|(a, _, _)| *a == action))
}

fn default(key: &str) -> Option<Value> {
    match key {
        "font.size" => Some(json!(13)),
        "font.family" => Some(json!("Menlo")),
        "theme" => Some(json!("termx-dark")),
        "notifications.done" => Some(json!(false)),
        _ => key.strip_prefix("keybindings.").and_then(|action| {
            MemoryConfig::ACTIONS
                .iter()
                .find(|(a, _, _)| *a == action)
                .map(|(_, key, _)| json!(key))
        }),
    }
}

fn all_keys() -> Vec<String> {
    let mut keys: Vec<String> = ["font.size", "font.family", "theme", "notifications.done"]
        .iter()
        .map(|key| (*key).to_owned())
        .collect();
    keys.extend(
        MemoryConfig::ACTIONS
            .iter()
            .map(|(action, _, _)| format!("keybindings.{action}")),
    );
    keys
}

/// `key` and its value in `values` (or its default), nested as TOML
/// tables would be.
fn nested(values: &BTreeMap<String, Value>, prefix: Option<&str>) -> Value {
    let mut root = serde_json::Map::new();
    for key in all_keys() {
        let rest = match prefix {
            None => key.as_str(),
            Some(prefix) => match key.strip_prefix(prefix).and_then(|r| r.strip_prefix('.')) {
                Some(rest) => rest,
                None => continue,
            },
        };
        let value = values.get(&key).cloned().or_else(|| default(&key));
        let mut table = &mut root;
        let parts: Vec<&str> = rest.split('.').collect();
        for part in &parts[..parts.len() - 1] {
            table = table
                .entry((*part).to_owned())
                .or_insert_with(|| Value::Object(serde_json::Map::new()))
                .as_object_mut()
                .expect("tables only");
        }
        table.insert(
            parts[parts.len() - 1].to_owned(),
            value.unwrap_or(Value::Null),
        );
    }
    Value::Object(root)
}

impl ConfigService for MemoryConfig {
    fn path(&self) -> PathBuf {
        self.path.clone()
    }

    fn get(&self, key: Option<&str>) -> Result<(Value, bool), ConfigError> {
        let state = lock(&self.state);
        let mut values = state.file.clone();
        values.extend(state.preview.clone());
        match key {
            None => Ok((nested(&values, None), !state.file.is_empty())),
            Some(key) if is_known(key) => Ok((
                values
                    .get(key)
                    .cloned()
                    .or_else(|| default(key))
                    .unwrap_or(Value::Null),
                state.file.contains_key(key),
            )),
            Some(key) => {
                let table = nested(&values, Some(key));
                if table.as_object().is_some_and(|table| !table.is_empty()) {
                    let set = state.file.keys().any(|k| k.starts_with(&format!("{key}.")));
                    Ok((table, set))
                } else {
                    Err(ConfigError::NotFound(format!(
                        "{key} is not a setting of termx"
                    )))
                }
            }
        }
    }

    fn problems(&self) -> Vec<Problem> {
        Vec::new()
    }

    fn schema(&self) -> Value {
        json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "title": "termx configuration (in-memory test schema)",
            "type": "object",
            "properties": {
                "font": {"type": "object", "properties": {
                    "size": {"type": "integer", "minimum": 6, "maximum": 72, "default": 13},
                    "family": {"type": "string", "default": "Menlo"}
                }},
                "theme": {"type": "string", "default": "termx-dark"},
                "notifications": {"type": "object", "properties": {
                    "done": {"type": "boolean", "default": false}
                }},
                "keybindings": {"type": "object", "additionalProperties": {"type": "string"}}
            }
        })
    }

    fn apply(&self, patches: &[ConfigPatch], dry_run: bool) -> Result<Applied, ConfigError> {
        let mut state = lock(&self.state);
        let next = Self::patched(&state.file, patches).map_err(ConfigError::Invalid)?;
        let effective = |values: &BTreeMap<String, Value>, key: &str| {
            values.get(key).cloned().or_else(|| default(key))
        };
        let diff: Vec<DiffEntry> = all_keys()
            .into_iter()
            .filter_map(|key| {
                let before = effective(&state.file, &key);
                let after = effective(&next, &key);
                (before != after).then_some(DiffEntry { key, before, after })
            })
            .collect();
        let mut warnings = Vec::new();
        if diff.iter().any(|entry| entry.key == "font.family") {
            warnings.push("font.family only applies if the font is installed".to_owned());
        }
        if !dry_run && next != state.file {
            state.file = next;
            state.writes += 1;
        }
        Ok(Applied { diff, warnings })
    }

    fn validate(&self, text: &str) -> Vec<Problem> {
        // "key = value" lines, values as JSON: enough to test with.
        let mut problems = Vec::new();
        for (number, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let line_number = u32::try_from(number + 1).ok();
            let Some((key, value)) = line.split_once('=') else {
                problems.push(Problem {
                    key: None,
                    line: line_number,
                    message: "expected key = value".to_owned(),
                    severity: Severity::Error,
                });
                continue;
            };
            let key = key.trim();
            match serde_json::from_str::<Value>(value.trim()) {
                Ok(value) => {
                    if let Err(mut problem) = Self::check(key, &value) {
                        problem.line = line_number;
                        problems.push(problem);
                    }
                }
                Err(_) => problems.push(Problem {
                    key: Some(key.to_owned()),
                    line: line_number,
                    message: "the value is not valid".to_owned(),
                    severity: Severity::Error,
                }),
            }
        }
        problems
    }

    fn themes(&self) -> Vec<Theme> {
        let current = self.effective("theme");
        Self::THEMES
            .iter()
            .map(|(name, appearance)| Theme {
                name: (*name).to_owned(),
                appearance: Some((*appearance).to_owned()),
                current: current.as_ref().and_then(Value::as_str) == Some(name),
            })
            .collect()
    }

    fn theme_patch(&self, name: &str) -> Result<ConfigPatch, ConfigError> {
        if !Self::THEMES.iter().any(|(theme, _)| *theme == name) {
            return Err(ConfigError::NotFound(format!(
                "there is no theme named {name}"
            )));
        }
        Ok(ConfigPatch {
            key: "theme".to_owned(),
            value: Some(json!(name)),
        })
    }

    fn preview(&self, patches: &[ConfigPatch]) -> Result<(), ConfigError> {
        let mut state = lock(&self.state);
        let preview = Self::patched(&BTreeMap::new(), patches).map_err(ConfigError::Invalid)?;
        state.preview = preview;
        Ok(())
    }

    fn end_preview(&self) {
        lock(&self.state).preview.clear();
    }

    fn keybindings(&self) -> Keybindings {
        Keybindings {
            bindings: Self::ACTIONS
                .iter()
                .map(|(action, key, description)| Binding {
                    action: (*action).to_owned(),
                    key: self
                        .effective(&format!("keybindings.{action}"))
                        .and_then(|key| key.as_str().map(str::to_owned)),
                    default_key: Some((*key).to_owned()),
                    description: Some((*description).to_owned()),
                })
                .collect(),
            reserved: Self::RESERVED.iter().map(|key| (*key).to_owned()).collect(),
        }
    }

    fn keybinding_patch(
        &self,
        action: &str,
        key: Option<&str>,
    ) -> Result<ConfigPatch, ConfigError> {
        if !Self::ACTIONS.iter().any(|(name, _, _)| *name == action) {
            return Err(ConfigError::NotFound(format!(
                "there is no action named {action}"
            )));
        }
        let patch = ConfigPatch {
            key: format!("keybindings.{action}"),
            value: key.map(|key| json!(key)),
        };
        if let Some(value) = &patch.value {
            Self::check(&patch.key, value)
                .map_err(|problem| ConfigError::Invalid(vec![problem]))?;
        }
        Ok(patch)
    }
}

//! A configuration system in memory, with the signatures of
//! `termx-config` ([`ConfigApi`]) and a part of its options and rules:
//! what the tests of the socket, the command line and the MCP server run
//! against, through the real adapter ([`super::adapter::TermxConfig`]).
//!
//! Options (defaults as in `termx-config`): `version`, `theme`
//! (`termx-dark`, `termx-light`, a user theme `solarized-light`, or
//! `system`), `font.family`, `font.size` (6 to 72), `terminal.scrollback`,
//! `shell.program`, `shell.args`, `editor.command`, `notifications.enabled`,
//! `notifications.on_done`, `keybindings.<action>` for `new_session`,
//! `toggle_sidebar` and `close_pane`. "The file" is `key = <JSON>` lines.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use serde_json::{Value as Json, json};

use super::api::{
    Action, Appearance, Applied, Caller, ConfigApi, Diagnostic, DiagnosticKind, PatchError,
    PatchOp, Severity, Snapshot, ThemeListing,
};
use crate::pty::lock;

/// The actions, their labels and their defaults (as on macOS).
const ACTIONS: &[(&str, &str, &str)] = &[
    ("new_session", "New session", "cmd+shift+t"),
    ("toggle_sidebar", "Show or hide the sidebar", "cmd+b"),
    ("close_pane", "Close pane", "cmd+w"),
];

/// The themes and their appearance.
const THEMES: &[(&str, Appearance)] = &[
    ("termx-dark", Appearance::Dark),
    ("termx-light", Appearance::Light),
    ("solarized-light", Appearance::Light),
];

fn defaults() -> Json {
    json!({
        "version": 1,
        "theme": "termx-dark",
        "font": { "family": "Menlo", "size": 13 },
        "terminal": { "scrollback": 10000 },
        "shell": { "program": "", "args": [] },
        "editor": { "command": [] },
        "notifications": { "enabled": true, "on_done": false },
        "keybindings": {},
        "log": { "level": "info" }
    })
}

/// What a tool may not change, as `termx-config` documents it for
/// `Caller::Tool`.
const TOOL_DENYLIST: &[&str] = &["shell", "editor", "version", "log"];

/// The longest text, in characters, and list, in items, a value may be.
pub const MAX_TEXT_CHARS: usize = 1024;
/// See [`MAX_TEXT_CHARS`].
pub const MAX_LIST_ITEMS: usize = 64;

/// The configuration in memory. See the [module documentation](self).
#[derive(Debug)]
pub struct FakeConfigApi {
    dir: PathBuf,
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    /// More keys refused to tools, as a later version may add.
    denied: Vec<String>,
    /// The caller of every change asked (apply, preview, checked_text).
    callers: Vec<Caller>,
    file: BTreeMap<String, Json>,
    exists: bool,
    preview: Option<Vec<PatchOp>>,
    writes: u32,
}

impl FakeConfigApi {
    /// No file yet, in the configuration folder `dir`.
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            state: Mutex::new(State::default()),
        }
    }

    /// Refuses `key` to tools too, as a key that runs a command added
    /// later would be.
    pub fn deny_to_tools(&self, key: &str) {
        lock(&self.state).denied.push(key.to_owned());
    }

    /// The caller of every change asked, in order: apply, preview and
    /// checked_text.
    #[must_use]
    pub fn callers(&self) -> Vec<Caller> {
        lock(&self.state).callers.clone()
    }

    /// How many times the file was written.
    #[must_use]
    pub fn writes(&self) -> u32 {
        lock(&self.state).writes
    }

    /// The value of `key` in effect, preview included.
    #[must_use]
    pub fn effective(&self, key: &str) -> Option<Json> {
        let config = self.snapshot().config;
        key.split('.')
            .try_fold(&config, |value, part| value.get(part))
            .cloned()
    }

    fn problem(key: &str, kind: DiagnosticKind, line: Option<u32>, message: String) -> Diagnostic {
        Diagnostic {
            severity: Severity::Error,
            kind,
            file: "config.toml".to_owned(),
            key: Some(key.to_owned()),
            line,
            column: line.map(|_| 1),
            message,
        }
    }

    fn check(&self, key: &str, value: &Json, line: Option<u32>) -> Option<Diagnostic> {
        let invalid = |message: &str| {
            Some(Self::problem(
                key,
                DiagnosticKind::Invalid,
                line,
                message.to_owned(),
            ))
        };
        let too_long = match value {
            Json::String(text) => text.chars().count() > MAX_TEXT_CHARS,
            Json::Array(items) => items.len() > MAX_LIST_ITEMS,
            _ => false,
        };
        if too_long {
            return invalid(&format!(
                "too long: at most {MAX_TEXT_CHARS} characters, or {MAX_LIST_ITEMS} items"
            ));
        }
        if let Some(action) = key.strip_prefix("keybindings.") {
            if !ACTIONS.iter().any(|(name, _, _)| *name == action) {
                return Some(Self::problem(
                    key,
                    DiagnosticKind::UnknownKey,
                    line,
                    format!("{key} is not an option"),
                ));
            }
            return match value {
                Json::String(text) if text == "none" => None,
                Json::String(text) => self.check_chord(text).err().map(|why| {
                    Self::problem(
                        key,
                        DiagnosticKind::Keybinding,
                        line,
                        format!("{text}: {why}"),
                    )
                }),
                Json::Object(_) => None,
                _ => invalid("a key chord, \"none\", or a table per platform"),
            };
        }
        let Some(expected) = key
            .split('.')
            .try_fold(defaults(), |value, part| value.get(part).cloned())
        else {
            return Some(Self::problem(
                key,
                DiagnosticKind::UnknownKey,
                line,
                format!("{key} is not an option"),
            ));
        };
        match key {
            "font.size" => match value.as_i64() {
                Some(size) if (6..=72).contains(&size) => None,
                _ => invalid("a whole number from 6 to 72"),
            },
            "theme" => match value.as_str() {
                Some(name) if name == "system" || THEMES.iter().any(|(id, _)| *id == name) => None,
                Some(name) => Some(Self::problem(
                    key,
                    DiagnosticKind::Theme,
                    line,
                    format!("there is no theme {name}"),
                )),
                None => invalid("the name of a theme"),
            },
            _ if expected.is_object() => invalid("a table"),
            _ => {
                let same = matches!(
                    (&expected, value),
                    (Json::Bool(_), Json::Bool(_))
                        | (Json::Number(_), Json::Number(_))
                        | (Json::String(_), Json::String(_))
                        | (Json::Array(_), Json::Array(_))
                );
                (!same).then(|| {
                    Self::problem(
                        key,
                        DiagnosticKind::Invalid,
                        line,
                        format!("expected a value like {expected}"),
                    )
                })
            }
        }
    }

    /// The file `text`, read, and its problems.
    fn parse(&self, text: &str) -> (BTreeMap<String, Json>, Vec<Diagnostic>) {
        let mut values = BTreeMap::new();
        let mut problems = Vec::new();
        for (number, line) in text.lines().enumerate() {
            let line_number = u32::try_from(number + 1).ok();
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                problems.push(Diagnostic {
                    severity: Severity::Error,
                    kind: DiagnosticKind::Syntax,
                    file: "config.toml".to_owned(),
                    key: None,
                    line: line_number,
                    column: Some(1),
                    message: "expected key = value".to_owned(),
                });
                continue;
            };
            let key = key.trim().to_owned();
            match serde_json::from_str::<Json>(value.trim()) {
                Ok(value) => {
                    if let Some(problem) = self.check(&key, &value, line_number) {
                        problems.push(problem);
                    }
                    values.insert(key, value);
                }
                Err(_) => problems.push(Self::problem(
                    &key,
                    DiagnosticKind::Syntax,
                    line_number,
                    "the value is not valid".to_owned(),
                )),
            }
        }
        (values, problems)
    }

    fn text_of(values: &BTreeMap<String, Json>) -> String {
        values
            .iter()
            .map(|(key, value)| format!("{key} = {value}\n"))
            .collect()
    }

    fn effective_of(values: &BTreeMap<String, Json>) -> Json {
        let mut config = defaults();
        for (key, value) in values {
            let parts: Vec<&str> = key.split('.').collect();
            let mut node = &mut config;
            for part in &parts[..parts.len() - 1] {
                if node.get(*part).is_none() {
                    node[*part] = json!({});
                }
                node = &mut node[*part];
            }
            node[parts[parts.len() - 1]] = value.clone();
        }
        config
    }

    fn patched(
        &self,
        text: &str,
        ops: &[PatchOp],
        caller: Caller,
    ) -> Result<BTreeMap<String, Json>, PatchError> {
        lock(&self.state).callers.push(caller);
        if caller == Caller::Tool {
            let denied = lock(&self.state).denied.clone();
            let keys: Vec<String> = ops
                .iter()
                .map(|op| op.key().to_owned())
                .filter(|key| {
                    TOOL_DENYLIST
                        .iter()
                        .any(|table| key == table || key.starts_with(&format!("{table}.")))
                        || denied.contains(key)
                })
                .collect();
            if !keys.is_empty() {
                return Err(PatchError::RequiresUser {
                    message: format!("{} can only be changed in Settings", keys.join(", ")),
                    keys,
                });
            }
        }
        let (mut values, _) = self.parse(text);
        let mut problems = Vec::new();
        for op in ops {
            match op {
                PatchOp::Set { key, value } => {
                    if let Some(problem) = self.check(key, value, None) {
                        problems.push(problem);
                    }
                    values.insert(key.clone(), value.clone());
                }
                PatchOp::Unset { key } => {
                    values.remove(key);
                }
            }
        }
        if problems.is_empty() {
            Ok(values)
        } else {
            Err(PatchError::Invalid(problems))
        }
    }
}

impl ConfigApi for FakeConfigApi {
    fn file(&self) -> PathBuf {
        self.dir.join("config.toml")
    }

    fn dir(&self) -> PathBuf {
        self.dir.clone()
    }

    fn snapshot(&self) -> Snapshot {
        let state = lock(&self.state);
        let mut values = state.file.clone();
        if let Some(ops) = &state.preview {
            for op in ops {
                match op {
                    PatchOp::Set { key, value } => {
                        values.insert(key.clone(), value.clone());
                    }
                    PatchOp::Unset { key } => {
                        values.remove(key);
                    }
                }
            }
        }
        Snapshot {
            config: Self::effective_of(&values),
            errors: Vec::new(),
            warnings: Vec::new(),
            set_keys: state.file.keys().cloned().collect(),
            file_exists: state.exists,
            previewing: state.preview.is_some(),
        }
    }

    fn apply(&self, ops: &[PatchOp], caller: Caller) -> Result<(Applied, Snapshot), PatchError> {
        let text = self.file_text();
        let values = self.patched(&text, ops, caller)?;
        let created = {
            let mut state = lock(&self.state);
            let created = !state.exists;
            if values != state.file || created {
                state.file = values;
                state.writes += 1;
            }
            state.exists = true;
            state.preview = None;
            created
        };
        Ok((
            Applied {
                path: self.file(),
                created,
            },
            self.snapshot(),
        ))
    }

    fn preview(&self, ops: &[PatchOp], caller: Caller) -> Result<Snapshot, PatchError> {
        self.patched(&self.file_text(), ops, caller)?;
        lock(&self.state).preview = Some(ops.to_vec());
        Ok(self.snapshot())
    }

    fn end_preview(&self) -> Snapshot {
        lock(&self.state).preview = None;
        self.snapshot()
    }

    fn checked_text(
        &self,
        text: &str,
        ops: &[PatchOp],
        caller: Caller,
    ) -> Result<String, PatchError> {
        self.patched(text, ops, caller)
            .map(|values| Self::text_of(&values))
    }

    fn load_text(&self, text: &str) -> (Option<Json>, Vec<Diagnostic>) {
        let (values, problems) = self.parse(text);
        let effective = problems
            .iter()
            .all(|p| p.severity != Severity::Error)
            .then(|| Self::effective_of(&values));
        (effective, problems)
    }

    fn schema_json(&self) -> Json {
        json!({
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "title": "termx configuration (test schema)",
            "type": "object",
            "properties": {
                "theme": { "type": "string", "default": "termx-dark" },
                "font": { "type": "object", "properties": {
                    "size": { "type": "integer", "minimum": 6, "maximum": 72, "default": 13 },
                    "family": { "type": "string", "default": "Menlo" }
                }},
                "notifications": { "type": "object", "properties": {
                    "enabled": { "type": "boolean", "default": true },
                    "on_done": { "type": "boolean", "default": false }
                }},
                "keybindings": { "type": "object" }
            }
        })
    }

    fn list_themes(&self) -> Vec<ThemeListing> {
        THEMES
            .iter()
            .map(|(id, appearance)| ThemeListing {
                id: (*id).to_owned(),
                appearance: Some(*appearance),
                error: None,
            })
            .collect()
    }

    fn actions(&self) -> Vec<Action> {
        ACTIONS
            .iter()
            .map(|(key, label, default)| Action {
                key: (*key).to_owned(),
                label: (*label).to_owned(),
                default: Some((*default).to_owned()),
            })
            .collect()
    }

    fn check_chord(&self, text: &str) -> Result<String, String> {
        let lower = text.trim().to_ascii_lowercase();
        let parts: Vec<&str> = lower.split('+').map(str::trim).collect();
        let (key, modifiers) = parts.split_last().ok_or("an empty chord")?;
        if key.is_empty() {
            return Err("it has no key".to_owned());
        }
        let has = |name: &[&str]| modifiers.iter().any(|m| name.contains(m));
        if let Some(unknown) = modifiers
            .iter()
            .find(|m| !["cmd", "ctrl", "alt", "option", "shift", "super", "meta"].contains(m))
        {
            return Err(format!("{unknown} is not a modifier"));
        }
        let cmd = has(&["cmd", "super", "meta"]);
        let ctrl = has(&["ctrl"]);
        if !cmd && (key.len() == 1 && !ctrl || ctrl && key.len() == 1 && !has(&["shift"])) {
            return Err("it is reserved: programs in the terminal need it".to_owned());
        }
        if !cmd && matches!(*key, "escape" | "tab" | "enter") {
            return Err("it is reserved: programs in the terminal need it".to_owned());
        }
        let mut out: Vec<&str> = Vec::new();
        for (wanted, names) in [
            ("ctrl", &["ctrl"][..]),
            ("alt", &["alt", "option"][..]),
            ("shift", &["shift"][..]),
            ("cmd", &["cmd", "super", "meta"][..]),
        ] {
            if has(names) {
                out.push(wanted);
            }
        }
        out.push(key);
        Ok(out.join("+"))
    }

    fn file_text(&self) -> String {
        Self::text_of(&lock(&self.state).file)
    }
}

//! Key bindings: the actions of the window, the syntax of a key chord, the
//! defaults of each platform and the keys that always belong to the
//! program in the terminal.
//!
//! A chord is written as modifiers and a key joined by `+`, in any case and
//! any order: `cmd+shift+t`, `ctrl+shift+d`, `alt+cmd+left`, `f2`.
//!
//! | Modifier | Also written                 | Is                            |
//! | -------- | ---------------------------- | ----------------------------- |
//! | `mod`    |                              | Cmd on macOS, Ctrl elsewhere: one chord for every platform |
//! | `cmd`    | `command`, `super`, `win`, `meta` | Cmd on macOS, Windows key elsewhere |
//! | `ctrl`   | `control`                    | Control                       |
//! | `alt`    | `option`, `opt`              | Alt, Option on macOS          |
//! | `shift`  |                              | Shift                         |
//!
//! Keys: `a` to `z`, `0` to `9`, `f1` to `f24`, `left`, `right`, `up`,
//! `down`, `enter`, `tab`, `space`, `escape`, `backspace`, `delete`,
//! `insert`, `home`, `end`, `pageup`, `pagedown`, and the punctuation
//! `[ ] \ / - = , . ; ' `` ` (or their names: `bracketleft`, `comma`...).
//! A key is the physical key, as on a US keyboard, whatever the layout
//! types on it.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

/// The platform a binding applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    /// macOS.
    Macos,
    /// Windows.
    Windows,
    /// Linux and the other Unix systems.
    Linux,
}

impl Platform {
    /// The platform termx was built for.
    #[must_use]
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::Macos
        } else if cfg!(windows) {
            Self::Windows
        } else {
            Self::Linux
        }
    }

    /// Every platform.
    pub const ALL: [Self; 3] = [Self::Macos, Self::Windows, Self::Linux];

    /// The name of the platform in a binding table: `macos`, `windows`, `linux`.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Macos => "macos",
            Self::Windows => "windows",
            Self::Linux => "linux",
        }
    }
}

/// Where a binding applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Scope {
    /// Everywhere, the terminal included.
    Global,
    /// Only while the focus is outside the terminal (in the sidebar).
    OutsideTerminal,
    /// Only while the preview pane has the focus (searching the file shown).
    Preview,
}

/// An action of the window that a key can be bound to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Action {
    /// Its key in the `[keybindings]` table: `new_session`.
    pub key: &'static str,
    /// Its identifier in the frontend: `newSession`.
    pub command: &'static str,
    /// What it does, for the user.
    pub label: &'static str,
    /// Where its binding applies.
    pub scope: Scope,
    /// Its default chord on macOS, if any.
    pub macos: Option<&'static str>,
    /// Its default chord on Windows and Linux, if any.
    pub other: Option<&'static str>,
}

impl Action {
    /// The default chord of the action on `platform`, if it has one.
    #[must_use]
    pub fn default_on(&self, platform: Platform) -> Option<&'static str> {
        match platform {
            Platform::Macos => self.macos,
            Platform::Windows | Platform::Linux => self.other,
        }
    }
}

const fn global(
    key: &'static str,
    command: &'static str,
    label: &'static str,
    macos: Option<&'static str>,
    other: Option<&'static str>,
) -> Action {
    Action {
        key,
        command,
        label,
        scope: Scope::Global,
        macos,
        other,
    }
}

macro_rules! jump {
    ($n:literal) => {
        global(
            concat!("jump_to_session_", $n),
            concat!("jumpToSession", $n),
            concat!("Go to session ", $n),
            Some(concat!("cmd+", $n)),
            Some(concat!("ctrl+shift+", $n)),
        )
    };
}

/// Every action that can be bound, in the order the documentation and the
/// settings list them. The defaults are those of
/// `apps/desktop/src/keybindings/keybindings.ts`; a test there checks that
/// the two agree (through `docs/config.schema.json`).
pub const ACTIONS: &[Action] = &[
    global(
        "new_session",
        "newSession",
        "New session",
        Some("cmd+shift+t"),
        Some("ctrl+shift+t"),
    ),
    global(
        "new_sibling_session",
        "newSiblingSession",
        "New Claude session in the same project",
        Some("cmd+shift+n"),
        Some("ctrl+shift+n"),
    ),
    global(
        "close_session",
        "closeSession",
        "Close session",
        Some("cmd+shift+w"),
        Some("ctrl+shift+w"),
    ),
    global(
        "reopen_closed_session",
        "reopenClosedSession",
        "Reopen the session closed last (within a minute)",
        Some("alt+cmd+t"),
        Some("ctrl+shift+z"),
    ),
    global(
        "split_right",
        "splitRight",
        "Split right",
        Some("cmd+d"),
        Some("ctrl+shift+d"),
    ),
    global(
        "split_down",
        "splitDown",
        "Split down",
        Some("cmd+shift+d"),
        Some("ctrl+shift+e"),
    ),
    global(
        "close_pane",
        "closePane",
        "Close pane",
        Some("cmd+w"),
        Some("ctrl+shift+alt+w"),
    ),
    global(
        "focus_pane_left",
        "focusPaneLeft",
        "Focus the pane on the left",
        Some("alt+cmd+left"),
        Some("ctrl+shift+left"),
    ),
    global(
        "focus_pane_right",
        "focusPaneRight",
        "Focus the pane on the right",
        Some("alt+cmd+right"),
        Some("ctrl+shift+right"),
    ),
    global(
        "focus_pane_up",
        "focusPaneUp",
        "Focus the pane above",
        Some("alt+cmd+up"),
        Some("ctrl+shift+up"),
    ),
    global(
        "focus_pane_down",
        "focusPaneDown",
        "Focus the pane below",
        Some("alt+cmd+down"),
        Some("ctrl+shift+down"),
    ),
    global(
        "next_session",
        "nextSession",
        "Next session",
        Some("cmd+shift+]"),
        Some("ctrl+shift+]"),
    ),
    global(
        "previous_session",
        "previousSession",
        "Previous session",
        Some("cmd+shift+["),
        Some("ctrl+shift+["),
    ),
    global(
        "focus_back",
        "focusBack",
        "Back to the session focused before",
        Some("cmd+["),
        Some("alt+shift+left"),
    ),
    global(
        "focus_forward",
        "focusForward",
        "Forward to the session focused next",
        Some("cmd+]"),
        Some("alt+shift+right"),
    ),
    jump!("1"),
    jump!("2"),
    jump!("3"),
    jump!("4"),
    jump!("5"),
    jump!("6"),
    jump!("7"),
    jump!("8"),
    jump!("9"),
    global(
        "toggle_sidebar",
        "toggleSidebar",
        "Show or hide the sidebar",
        Some("cmd+b"),
        Some("ctrl+shift+b"),
    ),
    global(
        "focus_sidebar",
        "focusSidebar",
        "Go to the sidebar",
        Some("cmd+0"),
        Some("ctrl+shift+0"),
    ),
    Action {
        key: "rename_session",
        command: "renameSession",
        label: "Rename session (in the sidebar)",
        scope: Scope::OutsideTerminal,
        macos: Some("f2"),
        other: Some("f2"),
    },
    global(
        "jump_to_waiting_session",
        "jumpToWaitingSession",
        "Go to the session waiting longest",
        Some("cmd+shift+a"),
        Some("ctrl+shift+a"),
    ),
    global(
        "next_waiting_session",
        "nextWaitingSession",
        "Next session that needs you",
        None,
        None,
    ),
    global(
        "cycle_activity_filter",
        "cycleActivityFilter",
        "Filter the sidebar: all, waiting, working, done or failed",
        Some("cmd+period"),
        Some("ctrl+shift+period"),
    ),
    global(
        "toggle_sidebar_sort",
        "toggleSidebarSort",
        "Sort the sidebar: manual or recently used",
        None,
        None,
    ),
    global(
        "open_activity",
        "openActivity",
        "Open the activity inbox",
        Some("cmd+shift+i"),
        Some("ctrl+shift+l"),
    ),
    global(
        "open_settings",
        "openSettings",
        "Open the settings",
        Some("cmd+comma"),
        Some("ctrl+comma"),
    ),
    global(
        "toggle_preview",
        "togglePreview",
        "Show or hide the preview",
        Some("alt+cmd+p"),
        Some("ctrl+shift+y"),
    ),
    global(
        "open_changes",
        "openChanges",
        "Show the changes of the repository",
        Some("cmd+shift+g"),
        Some("ctrl+shift+g"),
    ),
    global(
        "preview_last_path",
        "previewLastPath",
        "Preview the last file path printed",
        Some("cmd+shift+o"),
        Some("ctrl+shift+o"),
    ),
    Action {
        key: "find_in_preview",
        command: "findInPreview",
        label: "Find in the preview (while it has the focus)",
        scope: Scope::Preview,
        macos: Some("cmd+f"),
        other: Some("ctrl+f"),
    },
    global(
        "open_command_palette",
        "openCommandPalette",
        "Command palette: run a command, go to a session, change a shortcut",
        Some("cmd+shift+p"),
        Some("ctrl+shift+p"),
    ),
    global(
        "clear_scrollback",
        "clearScrollback",
        "Clear the screen and the scrollback of the terminal",
        Some("cmd+k"),
        Some("ctrl+shift+k"),
    ),
];

/// The action whose key in `[keybindings]` is `key`.
#[must_use]
pub fn action(key: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|action| action.key == key)
}

/// A key with its modifiers, as the frontend matches it: `code` is the
/// physical key of a `KeyboardEvent` (`KeyT`, `Digit1`, `ArrowLeft`, `F2`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct KeyChord {
    /// The physical key.
    pub code: String,
    /// Cmd on macOS, the Windows key elsewhere.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub meta: bool,
    /// Control.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ctrl: bool,
    /// Shift.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shift: bool,
    /// Alt, or Option.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alt: bool,
}

impl KeyChord {
    fn plain(code: &str) -> Self {
        Self {
            code: code.to_owned(),
            meta: false,
            ctrl: false,
            shift: false,
            alt: false,
        }
    }

    /// The chord written the way `platform` names it, in the order termx
    /// writes it: `ctrl+alt+shift+cmd+t` (`super` instead of `cmd` outside
    /// macOS).
    #[must_use]
    pub fn to_config_string(&self, platform: Platform) -> String {
        let mut parts: Vec<&str> = Vec::new();
        if self.ctrl {
            parts.push("ctrl");
        }
        if self.alt {
            parts.push("alt");
        }
        if self.shift {
            parts.push("shift");
        }
        if self.meta {
            parts.push(if platform == Platform::Macos {
                "cmd"
            } else {
                "super"
            });
        }
        let name = key_name(&self.code);
        let mut out = parts.join("+");
        if !out.is_empty() {
            out.push('+');
        }
        out.push_str(&name);
        out
    }
}

/// Why a chord could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChordError(pub String);

impl fmt::Display for ChordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Named keys: what a chord may say, and the code it means.
const NAMED_KEYS: &[(&str, &str)] = &[
    ("left", "ArrowLeft"),
    ("arrowleft", "ArrowLeft"),
    ("right", "ArrowRight"),
    ("arrowright", "ArrowRight"),
    ("up", "ArrowUp"),
    ("arrowup", "ArrowUp"),
    ("down", "ArrowDown"),
    ("arrowdown", "ArrowDown"),
    ("enter", "Enter"),
    ("return", "Enter"),
    ("tab", "Tab"),
    ("space", "Space"),
    ("escape", "Escape"),
    ("esc", "Escape"),
    ("backspace", "Backspace"),
    ("delete", "Delete"),
    ("del", "Delete"),
    ("insert", "Insert"),
    ("ins", "Insert"),
    ("home", "Home"),
    ("end", "End"),
    ("pageup", "PageUp"),
    ("pagedown", "PageDown"),
    ("[", "BracketLeft"),
    ("bracketleft", "BracketLeft"),
    ("]", "BracketRight"),
    ("bracketright", "BracketRight"),
    ("\\", "Backslash"),
    ("backslash", "Backslash"),
    ("/", "Slash"),
    ("slash", "Slash"),
    ("-", "Minus"),
    ("minus", "Minus"),
    ("=", "Equal"),
    ("equal", "Equal"),
    (",", "Comma"),
    ("comma", "Comma"),
    (".", "Period"),
    ("period", "Period"),
    (";", "Semicolon"),
    ("semicolon", "Semicolon"),
    ("'", "Quote"),
    ("quote", "Quote"),
    ("`", "Backquote"),
    ("backquote", "Backquote"),
];

/// How termx writes the key of `code` in a chord.
fn key_name(code: &str) -> String {
    if let Some(letter) = code.strip_prefix("Key") {
        return letter.to_ascii_lowercase();
    }
    if let Some(digit) = code.strip_prefix("Digit") {
        return digit.to_owned();
    }
    if code.starts_with('F') && code[1..].parse::<u8>().is_ok() {
        return code.to_ascii_lowercase();
    }
    let short = match code {
        "ArrowLeft" => "left",
        "ArrowRight" => "right",
        "ArrowUp" => "up",
        "ArrowDown" => "down",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        _ => {
            return NAMED_KEYS
                .iter()
                .find(|(name, named)| {
                    *named == code && name.chars().all(|c| c.is_ascii_alphabetic())
                })
                .map_or_else(|| code.to_ascii_lowercase(), |(name, _)| (*name).to_owned());
        }
    };
    short.to_owned()
}

/// The code of the key `name`.
fn key_code(name: &str) -> Option<String> {
    let lower = name.to_ascii_lowercase();
    let mut chars = lower.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_lowercase() {
            return Some(format!("Key{}", c.to_ascii_uppercase()));
        }
        if c.is_ascii_digit() {
            return Some(format!("Digit{c}"));
        }
    }
    if let Some(number) = lower.strip_prefix('f')
        && let Ok(n) = number.parse::<u8>()
        && (1..=24).contains(&n)
        && !number.starts_with('0')
    {
        return Some(format!("F{n}"));
    }
    NAMED_KEYS
        .iter()
        .find(|(alias, _)| *alias == lower)
        .map(|(_, code)| (*code).to_owned())
}

/// Reads a chord as the platform termx runs on reads it: `cmd+shift+t`,
/// `mod+shift+t`. See [`parse_chord_on`].
///
/// # Errors
///
/// A [`ChordError`] that says what is wrong, for the user.
pub fn parse_chord(text: &str) -> Result<KeyChord, ChordError> {
    parse_chord_on(text, Platform::current())
}

/// Whether `text` names Cmd (or the Windows key) itself, rather than
/// `mod`: such a chord means the Windows key outside macOS.
fn names_meta(text: &str) -> bool {
    text.split('+').any(|part| {
        matches!(
            part.trim().to_ascii_lowercase().as_str(),
            "cmd" | "command" | "super" | "win" | "meta"
        )
    }) && text.split('+').count() > 1
}

/// Reads a chord as it means on `platform`. `mod` is Cmd on macOS and Ctrl
/// on Windows and Linux, so that one chord fits every platform: `mod+d` is
/// Cmd+D on a Mac and Ctrl+D elsewhere. See the [module documentation](self).
///
/// # Errors
///
/// A [`ChordError`] that says what is wrong, for the user.
pub fn parse_chord_on(text: &str, platform: Platform) -> Result<KeyChord, ChordError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err(ChordError("the key chord is empty".to_owned()));
    }
    // `+` cannot be the key: it joins the parts.
    let parts: Vec<&str> = trimmed.split('+').map(str::trim).collect();
    if parts.iter().any(|part| part.is_empty()) {
        return Err(ChordError(format!(
            "\"{trimmed}\" has an empty part: write the parts joined by a single \"+\" (for the + key, write \"equal\" with shift)"
        )));
    }
    let (key, modifiers) = parts.split_last().unwrap_or((&"", &[]));
    let mut chord = KeyChord::plain("");
    for modifier in modifiers {
        let flag = match modifier.to_ascii_lowercase().as_str() {
            "cmd" | "command" | "super" | "win" | "meta" => &mut chord.meta,
            "mod" if platform == Platform::Macos => &mut chord.meta,
            "mod" | "ctrl" | "control" => &mut chord.ctrl,
            "alt" | "option" | "opt" => &mut chord.alt,
            "shift" => &mut chord.shift,
            _ => {
                return Err(ChordError(format!(
                    "\"{modifier}\" is not a modifier: use mod, cmd, ctrl, alt or shift"
                )));
            }
        };
        if *flag {
            return Err(ChordError(format!("\"{trimmed}\" names a modifier twice")));
        }
        *flag = true;
    }
    match key_code(key) {
        Some(code) => {
            chord.code = code;
            Ok(chord)
        }
        None if key_code_is_modifier(key) => Err(ChordError(format!(
            "\"{trimmed}\" has no key: it must end with a key, such as cmd+shift+t"
        ))),
        None => Err(ChordError(format!(
            "\"{key}\" is not a key termx knows: use a letter, a digit, f1 to f24, an arrow (left, right, up, down), a named key (enter, tab, space, home...) or punctuation"
        ))),
    }
}

fn key_code_is_modifier(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "cmd"
            | "mod"
            | "command"
            | "super"
            | "win"
            | "meta"
            | "ctrl"
            | "control"
            | "alt"
            | "option"
            | "opt"
            | "shift"
    )
}

/// Keys that type a character.
fn is_printable(code: &str) -> bool {
    code.starts_with("Key")
        || code.starts_with("Digit")
        || matches!(
            code,
            "BracketLeft"
                | "BracketRight"
                | "Backslash"
                | "Slash"
                | "Minus"
                | "Equal"
                | "Comma"
                | "Period"
                | "Semicolon"
                | "Quote"
                | "Backquote"
                | "Space"
        )
}

/// Navigation and function keys that programs read.
fn is_navigation(code: &str) -> bool {
    matches!(
        code,
        "Escape"
            | "Tab"
            | "Enter"
            | "Backspace"
            | "Delete"
            | "Insert"
            | "Home"
            | "End"
            | "PageUp"
            | "PageDown"
            | "ArrowLeft"
            | "ArrowRight"
            | "ArrowUp"
            | "ArrowDown"
    ) || code
        .strip_prefix('F')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=12).contains(&n))
}

/// Why `chord` must reach the program in the terminal, if it must: a
/// binding that applies in the terminal may not take it.
///
/// The rules are those of `PTY_RESERVED` in
/// `apps/desktop/src/keybindings/keybindings.ts`, and a little stricter:
///
/// - a key that types a character, alone, with Shift or with Alt (Option
///   types characters on macOS, and is Meta for readline and Claude Code);
/// - Ctrl with a letter, a digit, `[ ] \ / -` or Space: the control codes
///   of shells and editors (Ctrl+C, Ctrl+R...), and Ctrl+Shift+- (Ctrl+_);
/// - a navigation or function key (F1 to F12) alone or with one of Shift,
///   Ctrl or Alt.
#[must_use]
pub fn reserved_reason(chord: &KeyChord) -> Option<&'static str> {
    let code = chord.code.as_str();
    let modifiers = (chord.meta, chord.ctrl, chord.alt, chord.shift);
    if chord.meta {
        return None;
    }
    if is_printable(code) {
        match modifiers {
            (_, false, _, _) => {
                return Some(
                    "it types a character, or is a Meta (Alt) shortcut of the program in the terminal",
                );
            }
            (_, true, false, false)
                if code != "Equal"
                    && !matches!(
                        code,
                        "Comma" | "Period" | "Semicolon" | "Quote" | "Backquote"
                    ) =>
            {
                return Some(
                    "it is a control key of the program in the terminal (such as Ctrl+C or Ctrl+R)",
                );
            }
            (_, true, false, true) if code == "Minus" => {
                return Some("it is Ctrl+_, the undo key of the program in the terminal");
            }
            _ => return None,
        }
    }
    if is_navigation(code) {
        let count = usize::from(chord.ctrl) + usize::from(chord.alt) + usize::from(chord.shift);
        if count <= 1 {
            return Some("programs in the terminal read this key");
        }
    }
    None
}

/// How the user writes a binding: one chord for every platform, or one per
/// platform. `"none"` (or an empty string) removes the default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum KeyBinding {
    /// The same chord on every platform.
    Chord(String),
    /// A chord per platform; a platform left out keeps its default.
    PerPlatform {
        /// On macOS.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        macos: Option<String>,
        /// On Windows.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        windows: Option<String>,
        /// On Linux.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        linux: Option<String>,
    },
}

impl KeyBinding {
    /// What the binding says for `platform`: `None` when it keeps the
    /// default there, `Some(None)` when it removes it, `Some(Some(chord))`
    /// when it sets one.
    #[must_use]
    pub fn for_platform(&self, platform: Platform) -> Option<Option<&str>> {
        let text = match self {
            Self::Chord(text) => Some(text.as_str()),
            Self::PerPlatform {
                macos,
                windows,
                linux,
            } => match platform {
                Platform::Macos => macos.as_deref(),
                Platform::Windows => windows.as_deref(),
                Platform::Linux => linux.as_deref(),
            },
        }?;
        Some(if is_unbound(text) { None } else { Some(text) })
    }

    /// Every chord text the binding holds, with the platform it is for
    /// (`None` for every platform).
    #[must_use]
    pub fn texts(&self) -> Vec<(Option<Platform>, &str)> {
        match self {
            Self::Chord(text) => vec![(None, text.as_str())],
            Self::PerPlatform {
                macos,
                windows,
                linux,
            } => [
                (Platform::Macos, macos),
                (Platform::Windows, windows),
                (Platform::Linux, linux),
            ]
            .into_iter()
            .filter_map(|(platform, text)| text.as_deref().map(|text| (Some(platform), text)))
            .collect(),
        }
    }
}

/// Whether a binding text removes the binding.
#[must_use]
pub fn is_unbound(text: &str) -> bool {
    let text = text.trim();
    text.is_empty() || text.eq_ignore_ascii_case("none")
}

/// A problem with the `[keybindings]` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindingProblem {
    /// The action whose binding it is (its key in the table).
    pub action: String,
    /// The platform of a per-platform chord, if the problem is in one.
    pub platform: Option<Platform>,
    /// What is wrong, for the user.
    pub message: String,
    /// Whether it is only a warning: the binding is used.
    pub warning: bool,
}

/// The effective binding of every action on `platform`: the defaults with
/// `overrides` applied. `None` for an action without a key.
///
/// Returns the problems found: a chord that cannot be read, a chord that
/// takes a key the terminal needs, and two actions on the same chord. The
/// overrides of actions termx does not know are ignored here (the
/// validation of the file warns about them).
#[must_use]
pub fn resolve(
    overrides: &BTreeMap<String, KeyBinding>,
    platform: Platform,
) -> (
    Vec<(&'static Action, Option<KeyChord>)>,
    Vec<BindingProblem>,
) {
    let mut problems = Vec::new();
    // Every chord written for any platform must be readable, so that a
    // file shared between machines is right on all of them.
    for (key, binding) in overrides {
        if action(key).is_none() {
            continue;
        }
        for (only, text) in binding.texts() {
            if is_unbound(text) {
                continue;
            }
            let scope = action(key).map_or(Scope::Global, |a| a.scope);
            // A chord for every platform must be right on each of them:
            // `mod+c` is Ctrl+C outside macOS.
            let platforms = only.map_or_else(|| Platform::ALL.to_vec(), |p| vec![p]);
            let mut failed = false;
            for each in &platforms {
                let problem = match parse_chord_on(text, *each) {
                    Err(error) => Some(error.0),
                    Ok(chord) if scope == Scope::Global => reserved_reason(&chord).map(|reason| {
                        let on = if only.is_none() && text.to_ascii_lowercase().contains("mod") {
                            format!(" on {}", if *each == Platform::Macos { "macOS" } else { "Windows and Linux" })
                        } else {
                            String::new()
                        };
                        format!(
                            "\"{}\" is kept for the program in the terminal{on}: {reason}. Choose a chord with mod (Cmd on macOS), or ctrl+shift",
                            text.trim()
                        )
                    }),
                    Ok(_) => None,
                };
                if let Some(message) = problem {
                    problems.push(BindingProblem {
                        action: key.clone(),
                        platform: only,
                        message,
                        warning: false,
                    });
                    failed = true;
                    break;
                }
            }
            if !failed && only.is_none() && names_meta(text) {
                problems.push(BindingProblem {
                    action: key.clone(),
                    platform: None,
                    message: format!(
                        "\"{}\" names Cmd, which is the Windows key on Windows and Linux: write mod for Cmd on macOS and Ctrl elsewhere, or a chord per platform",
                        text.trim()
                    ),
                    warning: true,
                });
            }
        }
    }

    let mut resolved = Vec::new();
    for action in ACTIONS {
        let chord = match overrides
            .get(action.key)
            .and_then(|b| b.for_platform(platform))
        {
            Some(Some(text)) => parse_chord_on(text, platform).ok(),
            Some(None) => None,
            None => action
                .default_on(platform)
                .and_then(|text| parse_chord_on(text, platform).ok()),
        };
        resolved.push((action, chord));
    }

    // Two actions on the same chord. A chord the user gave wins over a
    // default, which is then left without a key (a warning: a file written
    // before that default existed stays valid). Two chords the user gave
    // are an error, on the one set later in the order of the actions.
    for index in 0..resolved.len() {
        for other in 0..index {
            let (Some(chord), Some(other_chord)) = (&resolved[index].1, &resolved[other].1) else {
                continue;
            };
            if chord != other_chord {
                continue;
            }
            let chord = chord.clone();
            let (action, kept) = (resolved[index].0, resolved[other].0);
            let set = |a: &Action| {
                overrides
                    .get(a.key)
                    .is_some_and(|binding| binding.for_platform(platform).is_some())
            };
            match (set(action), set(kept)) {
                (true, true) | (false, false) => {
                    let (culprit, holder) = if overrides.contains_key(action.key) {
                        (action, kept)
                    } else {
                        (kept, action)
                    };
                    problems.push(BindingProblem {
                        action: culprit.key.to_owned(),
                        platform: None,
                        message: format!(
                            "\"{}\" is already bound to {}",
                            chord.to_config_string(platform),
                            holder.key
                        ),
                        warning: false,
                    });
                }
                (user, _) => {
                    let (winner, loser, at) = if user {
                        (action, kept, other)
                    } else {
                        (kept, action, index)
                    };
                    resolved[at].1 = None;
                    problems.push(BindingProblem {
                        action: loser.key.to_owned(),
                        platform: None,
                        message: format!(
                            "{} has no key: its default \"{}\" is bound to {} in [keybindings] (give {} another chord to use it)",
                            loser.key,
                            chord.to_config_string(platform),
                            winner.key,
                            loser.key
                        ),
                        warning: true,
                    });
                }
            }
        }
    }
    (resolved, problems)
}

/// The chords of the actions in `written` that another action has, with
/// `overrides` and the defaults, on any platform: a change of
/// `[keybindings]` must take no key another action uses, on this platform
/// or another one (`mod+e` is Cmd+E on macOS and Ctrl+E elsewhere). Reading
/// a file is more lenient: a chord of the file then wins over a default,
/// with a warning (see [`resolve`]).
#[must_use]
pub fn write_conflicts(
    overrides: &BTreeMap<String, KeyBinding>,
    written: &[&str],
) -> Vec<BindingProblem> {
    let mut problems = Vec::new();
    for platform in Platform::ALL {
        let chords: Vec<(&Action, Option<KeyChord>)> = ACTIONS
            .iter()
            .map(|action| {
                let chord = match overrides
                    .get(action.key)
                    .and_then(|b| b.for_platform(platform))
                {
                    Some(Some(text)) => parse_chord_on(text, platform).ok(),
                    Some(None) => None,
                    None => action
                        .default_on(platform)
                        .and_then(|text| parse_chord_on(text, platform).ok()),
                };
                (action, chord)
            })
            .collect();
        for (action, chord) in &chords {
            let Some(chord) = chord else { continue };
            if !written.contains(&action.key) {
                continue;
            }
            for (other, other_chord) in &chords {
                if other.key == action.key || other_chord.as_ref() != Some(chord) {
                    continue;
                }
                let name = match platform {
                    Platform::Macos => "macOS",
                    Platform::Windows => "Windows",
                    Platform::Linux => "Linux",
                };
                problems.push(BindingProblem {
                    action: action.key.to_owned(),
                    platform: None,
                    message: format!(
                        "\"{}\" is already bound to {} on {name}",
                        chord.to_config_string(platform),
                        other.key
                    ),
                    warning: false,
                });
            }
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(text: &str) -> KeyChord {
        parse_chord(text).unwrap()
    }

    fn mac_only(text: &str) -> KeyBinding {
        KeyBinding::PerPlatform {
            macos: Some(text.to_owned()),
            windows: None,
            linux: None,
        }
    }

    #[test]
    fn chords_are_read_in_any_case_and_order_with_aliases() {
        let expected = KeyChord {
            code: "KeyT".to_owned(),
            meta: true,
            ctrl: false,
            shift: true,
            alt: false,
        };
        assert_eq!(chord("cmd+shift+t"), expected);
        assert_eq!(chord("Shift+Command+T"), expected);
        assert_eq!(chord(" super + shift + t "), expected);
        assert_eq!(chord("alt+cmd+left").code, "ArrowLeft");
        assert_eq!(chord("ctrl+shift+]").code, "BracketRight");
        assert_eq!(chord("f2"), KeyChord::plain("F2"));
        assert_eq!(chord("ctrl+comma").code, "Comma");
        assert_eq!(chord("ctrl+shift+1").code, "Digit1");
    }

    #[test]
    fn malformed_chords_say_what_is_wrong() {
        for (text, says) in [
            ("", "empty"),
            ("cmd+", "empty part"),
            ("cmd++t", "empty part"),
            ("hyper+t", "not a modifier"),
            ("cmd+shift", "has no key"),
            ("cmd+cmd+t", "twice"),
            ("cmd+f25", "not a key"),
            ("cmd+tt", "not a key"),
        ] {
            let error = parse_chord(text).unwrap_err();
            assert!(error.0.contains(says), "{text:?}: {error}");
        }
    }

    #[test]
    fn chords_are_written_back_the_way_they_are_read() {
        for platform in Platform::ALL {
            for action in ACTIONS {
                let Some(text) = action.default_on(platform) else {
                    continue;
                };
                let parsed = chord(text);
                assert_eq!(chord(&parsed.to_config_string(platform)), parsed, "{text}");
            }
        }
        assert_eq!(
            chord("shift+cmd+t").to_config_string(Platform::Macos),
            "shift+cmd+t"
        );
        assert_eq!(chord("cmd+[").to_config_string(Platform::Linux), "super+[");
        assert_eq!(
            chord("ctrl+comma").to_config_string(Platform::Linux),
            "ctrl+comma"
        );
    }

    #[test]
    fn no_default_takes_a_key_of_the_terminal_and_none_is_taken_twice() {
        for platform in Platform::ALL {
            let (resolved, problems) = resolve(&BTreeMap::new(), platform);
            assert!(problems.is_empty(), "{platform:?}: {problems:?}");
            for (action, chord) in resolved {
                if let (Scope::Global, Some(chord)) = (action.scope, chord) {
                    assert_eq!(reserved_reason(&chord), None, "{}", action.key);
                }
            }
        }
    }

    #[test]
    fn keys_of_the_terminal_are_refused() {
        for text in [
            "ctrl+c",
            "ctrl+r",
            "ctrl+b",
            "alt+b",
            "t",
            "shift+t",
            "escape",
            "shift+tab",
            "f5",
            "ctrl+left",
            "ctrl+shift+-",
            "space",
            "alt+comma",
            "enter",
            "shift+enter",
        ] {
            assert!(reserved_reason(&chord(text)).is_some(), "{text}");
        }
        for text in [
            "cmd+c",
            "ctrl+shift+c",
            "ctrl+comma",
            "ctrl+shift+left",
            "f13",
            "ctrl+alt+shift+f5",
        ] {
            assert_eq!(reserved_reason(&chord(text)), None, "{text}");
        }
    }

    #[test]
    fn overrides_replace_or_remove_defaults() {
        let overrides = BTreeMap::from([
            (
                "new_session".to_owned(),
                KeyBinding::Chord("mod+alt+n".to_owned()),
            ),
            (
                "split_right".to_owned(),
                KeyBinding::Chord("none".to_owned()),
            ),
            (
                "split_down".to_owned(),
                KeyBinding::PerPlatform {
                    macos: None,
                    windows: Some("ctrl+shift+alt+e".to_owned()),
                    linux: None,
                },
            ),
        ]);
        let get = |platform| {
            let (resolved, problems) = resolve(&overrides, platform);
            assert!(problems.is_empty(), "{problems:?}");
            resolved
                .into_iter()
                .map(|(action, chord)| (action.key, chord))
                .collect::<BTreeMap<_, _>>()
        };
        let mac = get(Platform::Macos);
        assert_eq!(mac["new_session"], Some(chord("cmd+alt+n")));
        assert_eq!(mac["split_right"], None);
        assert_eq!(mac["split_down"], Some(chord("cmd+shift+d")));
        assert_eq!(
            get(Platform::Windows)["split_down"],
            Some(chord("ctrl+shift+alt+e"))
        );
        assert_eq!(
            get(Platform::Linux)["split_down"],
            Some(chord("ctrl+shift+e"))
        );
    }

    #[test]
    fn a_chord_of_the_file_wins_over_a_default_and_two_of_the_file_are_an_error() {
        // Over a default: that action is left without a key, with a warning.
        let overrides = BTreeMap::from([("new_session".to_owned(), mac_only("cmd+d"))]);
        let (resolved, problems) = resolve(&overrides, Platform::Macos);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].action, "split_right");
        assert!(problems[0].warning);
        assert!(
            problems[0].message.contains("new_session"),
            "{}",
            problems[0].message
        );
        let chord_of = |key: &str| {
            resolved
                .iter()
                .find(|(action, _)| action.key == key)
                .and_then(|(_, chord)| chord.clone())
        };
        assert_eq!(chord_of("new_session"), Some(chord("cmd+d")));
        assert_eq!(chord_of("split_right"), None);
        // Not on the platforms the chord is not given for.
        assert!(resolve(&overrides, Platform::Linux).1.is_empty());

        // Two chords of the file: an error.
        let overrides = BTreeMap::from([
            ("new_session".to_owned(), mac_only("cmd+y")),
            ("split_right".to_owned(), mac_only("cmd+y")),
        ]);
        let (_, problems) = resolve(&overrides, Platform::Macos);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(!problems[0].warning);
        assert!(problems[0].message.contains("already bound"));

        // Freeing it first leaves nothing to say.
        let overrides = BTreeMap::from([
            ("new_session".to_owned(), mac_only("cmd+d")),
            (
                "split_right".to_owned(),
                KeyBinding::Chord("none".to_owned()),
            ),
        ]);
        assert!(resolve(&overrides, Platform::Macos).1.is_empty());
    }

    #[test]
    fn a_reserved_or_malformed_chord_for_another_platform_is_reported_too() {
        let overrides = BTreeMap::from([(
            "new_session".to_owned(),
            KeyBinding::PerPlatform {
                macos: Some("cmd+n".to_owned()),
                windows: Some("ctrl+n".to_owned()),
                linux: Some("ctrl+shift+nope".to_owned()),
            },
        )]);
        let (_, problems) = resolve(&overrides, Platform::Macos);
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(
            problems
                .iter()
                .any(|p| p.platform == Some(Platform::Windows)
                    && p.message.contains("kept for the program in the terminal"))
        );
        assert!(
            problems
                .iter()
                .any(|p| p.platform == Some(Platform::Linux) && p.message.contains("not a key"))
        );
    }

    #[test]
    fn mod_is_cmd_on_macos_and_ctrl_elsewhere() {
        let mac = parse_chord_on("mod+shift+t", Platform::Macos).unwrap();
        assert!(mac.meta && !mac.ctrl && mac.shift);
        for platform in [Platform::Windows, Platform::Linux] {
            let other = parse_chord_on("mod+shift+t", platform).unwrap();
            assert!(other.ctrl && !other.meta && other.shift);
        }
        // One chord for every platform, checked on each: mod+r is Ctrl+R
        // outside macOS, which the terminal needs.
        let overrides = BTreeMap::from([(
            "new_session".to_owned(),
            KeyBinding::Chord("mod+r".to_owned()),
        )]);
        let (resolved, problems) = resolve(&overrides, Platform::Macos);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(
            problems[0].message.contains("on Windows and Linux"),
            "{}",
            problems[0].message
        );
        assert!(!problems[0].warning);
        assert!(
            resolved
                .iter()
                .any(|(a, c)| a.key == "new_session" && c.as_ref().is_some_and(|c| c.meta))
        );
    }

    #[test]
    fn cmd_for_every_platform_is_a_warning() {
        let overrides = BTreeMap::from([(
            "new_session".to_owned(),
            KeyBinding::Chord("cmd+alt+y".to_owned()),
        )]);
        let (_, problems) = resolve(&overrides, Platform::Linux);
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].warning);
        assert!(
            problems[0].message.contains("write mod"),
            "{}",
            problems[0].message
        );
        // Per platform, it is what the user meant.
        let overrides = BTreeMap::from([(
            "new_session".to_owned(),
            KeyBinding::PerPlatform {
                macos: Some("cmd+alt+y".to_owned()),
                windows: None,
                linux: None,
            },
        )]);
        assert!(resolve(&overrides, Platform::Linux).1.is_empty());
    }

    #[test]
    fn rename_may_keep_f2_outside_the_terminal() {
        let overrides = BTreeMap::from([(
            "rename_session".to_owned(),
            KeyBinding::Chord("f3".to_owned()),
        )]);
        assert!(resolve(&overrides, Platform::Linux).1.is_empty());
    }

    #[test]
    fn a_write_takes_no_key_another_action_has_on_any_platform() {
        let written = |text: &str| {
            let overrides =
                BTreeMap::from([("split_right".to_owned(), KeyBinding::Chord(text.to_owned()))]);
            write_conflicts(&overrides, &["split_right"])
        };
        // Free everywhere.
        assert!(written("mod+alt+shift+y").is_empty());
        // Ctrl+Shift+E is split_down on Windows and Linux only.
        let problems = written("mod+shift+e");
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems.iter().all(|p| p.message.contains("split_down")));
        assert!(problems.iter().any(|p| p.message.ends_with("on Linux")));
        // For macOS alone, nothing else is touched.
        let overrides = BTreeMap::from([(
            "split_right".to_owned(),
            KeyBinding::PerPlatform {
                macos: Some("cmd+e".to_owned()),
                windows: None,
                linux: None,
            },
        )]);
        assert!(write_conflicts(&overrides, &["split_right"]).is_empty());
        // A conflict of an action not written is not this write's.
        let overrides = BTreeMap::from([(
            "new_session".to_owned(),
            KeyBinding::Chord("mod+d".to_owned()),
        )]);
        assert!(write_conflicts(&overrides, &["toggle_sidebar"]).is_empty());
    }

    #[test]
    fn action_keys_and_commands_are_unique() {
        let keys: std::collections::BTreeSet<_> = ACTIONS.iter().map(|a| a.key).collect();
        let commands: std::collections::BTreeSet<_> = ACTIONS.iter().map(|a| a.command).collect();
        assert_eq!(keys.len(), ACTIONS.len());
        assert_eq!(commands.len(), ACTIONS.len());
    }
}

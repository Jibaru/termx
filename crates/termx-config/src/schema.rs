//! The options of `config.toml`, with their defaults and their
//! documentation.
//!
//! These types are the schema: the JSON Schema (`docs/config.schema.json`),
//! the commented default file, the reference in `docs/configuration.md` and
//! the settings screen are all generated from them. The first line of the
//! documentation of a field is its label, the rest its description.

use std::borrow::Cow;
use std::collections::BTreeMap;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};

use super::keys::{ACTIONS, KeyBinding, Platform};

/// The longest chord text: `ctrl+alt+shift+cmd+bracketright` is 31.
const MAX_CHORD_CHARS: u32 = 64;

// The other limits on sizes, in the attributes below, are far above any
// real value and far below what would cost something to hold or show:
// a theme name is a file name (64); a CSS font list of a few fallbacks is
// under 100 characters (256); a path to run is at most `PATH_MAX`, 4096 on
// Linux (4096 for each argument too); no shell or editor needs more than a
// handful of arguments (64). The file itself is at most 1 MiB
// (`files::MAX_FILE_BYTES`).

/// The version of the format this termx writes and reads.
pub const CURRENT_VERSION: u32 = 1;

/// The configuration of termx.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
#[schemars(title = "termx configuration")]
pub struct Config {
    /// Format version.
    ///
    /// The version of the format of this file. termx writes it and updates
    /// files of an older version; leave it as it is.
    #[schemars(range(min = 1))]
    pub version: u32,
    /// Theme.
    ///
    /// The colours of the window and of the terminal: `"system"` follows
    /// the appearance of the system (termx-dark or termx-light), any other
    /// value names a theme: a built-in one (`termx-dark`, `termx-light`) or
    /// a file in the `themes` folder next to this file, without `.toml`.
    #[schemars(length(max = 64))]
    pub theme: String,
    /// Font.
    pub font: Font,
    /// Terminal.
    pub terminal: Terminal,
    /// Shell.
    pub shell: Shell,
    /// Editor.
    pub editor: Editor,
    /// Preview.
    ///
    /// The preview of the files and folders whose paths the terminal
    /// prints.
    pub preview: Preview,
    /// Alerts.
    ///
    /// How termx tells you about a session that needs you, is done or
    /// failed while you look elsewhere: a notification of the system, a
    /// count on the icon of the app (the Dock on macOS, the taskbar on
    /// Windows, launchers that support it on Linux), and a short sound.
    /// Each status takes any combination of them.
    pub alerts: Alerts,
    /// Sidebar.
    pub sidebar: Sidebar,
    /// Key bindings.
    ///
    /// A key chord for any action of the window, which replaces its
    /// default. Write the chord as modifiers and a key joined by `+`
    /// (`cmd+shift+t`, `ctrl+shift+d`, `alt+cmd+left`, `f2`), `"none"` to
    /// remove the default, or a table with a chord per platform (`{ macos =
    /// "cmd+t", windows = "ctrl+shift+t", linux = "ctrl+shift+t" }`; a
    /// platform left out keeps its default). Keys that programs in the
    /// terminal need (Ctrl+C, Ctrl+R, Alt+B, Escape, plain letters...) are
    /// refused.
    pub keybindings: Keybindings,
    /// Log.
    pub log: Log,
    /// Sessions.
    pub sessions: Sessions,
    /// Updates.
    pub updates: Updates,
    /// Claude Code.
    pub claude: Claude,
    /// Tools for Claude (MCP).
    pub mcp: Mcp,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            theme: super::theme::DEFAULT_DARK.to_owned(),
            font: Font::default(),
            terminal: Terminal::default(),
            shell: Shell::default(),
            editor: Editor::default(),
            preview: Preview::default(),
            alerts: Alerts::default(),
            sidebar: Sidebar::default(),
            keybindings: Keybindings::default(),
            log: Log::default(),
            sessions: Sessions::default(),
            updates: Updates::default(),
            claude: Claude::default(),
            mcp: Mcp::default(),
        }
    }
}

/// The font of the terminal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Font {
    /// Font family.
    ///
    /// The font of the terminal. Empty, termx uses its own: SF Mono on
    /// macOS, and JetBrains Mono, which it bundles, on Windows and Linux.
    /// A font that is not installed falls back to that one, and the
    /// symbols of Powerline prompts come from MesloLGS NF when it is
    /// installed. A CSS font list (`"Iosevka", monospace`) is used as it
    /// is. Before termx 0.3 the default was MesloLGS NF: a prompt that is
    /// drawn for it, such as Powerlevel10k, keeps its look with
    /// `font.family = "MesloLGS NF"`.
    #[schemars(length(max = 256))]
    pub family: String,
    /// Font size.
    ///
    /// In points (CSS pixels).
    #[schemars(range(min = 6, max = 72))]
    pub size: f64,
    /// Line height.
    ///
    /// The height of a line, as a multiple of the height of the font.
    #[schemars(range(min = 0.8, max = 3))]
    pub line_height: f64,
}

impl Default for Font {
    fn default() -> Self {
        Self {
            family: String::new(),
            size: 14.0,
            line_height: 1.0,
        }
    }
}

/// What draws the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Renderer {
    /// WebGL, and the DOM renderer when WebGL is unavailable or its context
    /// is lost.
    #[default]
    Auto,
    /// WebGL, started again when its context is lost.
    Webgl,
    /// Never WebGL: slower, but right where WebGL draws garbled text.
    Dom,
}

/// Which Option keys are Meta, on macOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum OptionAsMeta {
    /// The left Option key is Meta, the right one types characters.
    #[default]
    Left,
    /// Both are Meta: Option cannot type characters.
    Both,
    /// Both type characters: Meta shortcuts need Escape.
    None,
}

/// The shape of the cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum CursorStyle {
    /// A block over the character.
    #[default]
    Block,
    /// A line under the character.
    Underline,
    /// A thin line before the character.
    Bar,
}

/// How the terminal behaves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Terminal {
    /// Scrollback.
    ///
    /// How many lines each terminal keeps above the screen.
    #[schemars(range(min = 0, max = 1_000_000))]
    pub scrollback: u32,
    /// Renderer.
    ///
    /// What draws the terminal. Choose `dom` if WebGL draws garbled text on
    /// a machine.
    pub renderer: Renderer,
    /// Option as Meta (macOS).
    ///
    /// Which Option keys send Meta (Escape and the key), as Claude Code and
    /// shells expect for shortcuts such as Option+B, instead of typing the
    /// characters of the keyboard layout. Option+Enter is a new line in
    /// Claude Code with every setting. Only macOS has it.
    pub option_as_meta: OptionAsMeta,
    /// Cursor style.
    pub cursor_style: CursorStyle,
    /// Blinking cursor.
    pub cursor_blink: bool,
    /// Copy on select.
    ///
    /// Copy text to the clipboard as soon as it is selected.
    pub copy_on_select: bool,
    /// Programs may copy (OSC 52).
    ///
    /// Whether programs may put text on the clipboard with the OSC 52
    /// escape sequence, as Claude Code's `/copy` and tmux do. They can never
    /// read it.
    pub osc52_write: bool,
}

impl Default for Terminal {
    fn default() -> Self {
        Self {
            scrollback: 10_000,
            renderer: Renderer::Auto,
            option_as_meta: OptionAsMeta::Left,
            cursor_style: CursorStyle::Block,
            cursor_blink: false,
            copy_on_select: false,
            osc52_write: true,
        }
    }
}

/// The shell of the sessions.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Shell {
    /// Shell program.
    ///
    /// The absolute path of the shell of shell sessions, which also starts
    /// Claude Code and background commands. Empty: your login shell
    /// (`$SHELL`, or PowerShell on Windows). Applies to sessions started
    /// afterwards.
    #[schemars(length(max = 4096))]
    pub program: String,
    /// Shell arguments.
    ///
    /// The arguments of the shell of shell sessions. Empty: started as a
    /// login shell.
    #[schemars(length(max = 64), inner(length(max = 4096)))]
    pub args: Vec<String>,
}

/// The editor files are opened in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Editor {
    /// Editor command.
    ///
    /// The program, then its arguments, that opens a file of a link
    /// (Cmd+Shift+click, Ctrl+Shift+click elsewhere). `{file}`, `{line}`
    /// and `{column}` are replaced: `["zed", "{file}:{line}:{column}"]`.
    /// Empty: Visual Studio Code when it is installed, else the application
    /// of the system.
    #[schemars(length(max = 64), inner(length(max = 4096)))]
    pub command: Vec<String>,
}

/// The preview of the paths the terminal prints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Preview {
    /// Preview on hover.
    ///
    /// Show a small preview of a file or folder when the pointer rests on
    /// its path in the terminal: an image, the first page of a PDF, the
    /// first lines of a file, the first entries of a folder.
    /// Cmd+click (Ctrl+click on Windows and Linux) still opens it in the
    /// preview pane.
    pub hover: bool,
    /// Hover delay.
    ///
    /// In milliseconds: how long the pointer rests on a path before its
    /// preview is shown.
    #[schemars(range(min = 100, max = 3000))]
    pub hover_delay_ms: u32,
}

impl Default for Preview {
    fn default() -> Self {
        Self {
            hover: true,
            hover_delay_ms: 350,
        }
    }
}

/// How termx tells you about sessions, per status.
///
/// `notifications.enabled` and `notifications.on_done`, from termx 0.1,
/// are still read (see [`DEPRECATED_KEYS`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Alerts {
    /// Notify when a session needs me.
    ///
    /// A notification of the system when a session waits for your
    /// permission, your answer or your sign-in, and you are not looking at
    /// it.
    pub waiting_notify: bool,
    /// Count sessions that need me on the app icon.
    ///
    /// Sessions that wait for you count in the badge of the app icon.
    pub waiting_badge: bool,
    /// Play a sound when a session needs me.
    pub waiting_sound: bool,
    /// Notify when a session is done.
    ///
    /// A notification of the system when a session finishes what it was
    /// asked and you are not looking at it.
    pub done_notify: bool,
    /// Count sessions done and not seen on the app icon.
    ///
    /// Sessions that finished count in the badge of the app icon until you
    /// have seen them.
    pub done_badge: bool,
    /// Play a sound when a session is done.
    pub done_sound: bool,
    /// Notify when a session fails.
    ///
    /// A notification of the system when a session reports an error and
    /// you are not looking at it.
    pub error_notify: bool,
    /// Count sessions failed and not seen on the app icon.
    ///
    /// Sessions that failed count in the badge of the app icon until you
    /// have seen them.
    pub error_badge: bool,
    /// Play a sound when a session fails.
    pub error_sound: bool,
    /// Sound volume.
    ///
    /// 0 is silent. The sounds are short, built into termx, and
    /// follow the limits of the notifications: once per wait, never for a
    /// session you are looking at, never more than one every few seconds.
    #[schemars(range(min = 0, max = 100))]
    pub sound_volume: u32,
}

impl Default for Alerts {
    fn default() -> Self {
        Self {
            waiting_notify: true,
            waiting_badge: true,
            waiting_sound: false,
            done_notify: false,
            done_badge: true,
            done_sound: false,
            error_notify: true,
            error_badge: true,
            error_sound: false,
            sound_volume: 60,
        }
    }
}

/// Keys of older versions of termx that are still read, each with the keys
/// that replaced it. A file that sets one is read as if it set those
/// instead (unless it sets them too, which wins), with a warning; the next
/// change made from termx rewrites it.
///
/// - `notifications.enabled` ("Notify when a session needs me") is
///   `alerts.waiting_notify`.
/// - `notifications.on_done` ("Also when a session is done") covered
///   sessions done and sessions failed: it is `alerts.done_notify` and
///   `alerts.error_notify`.
pub const DEPRECATED_KEYS: &[(&str, &[&str])] = &[
    ("notifications.enabled", &["alerts.waiting_notify"]),
    (
        "notifications.on_done",
        &["alerts.done_notify", "alerts.error_notify"],
    ),
];

/// The sidebar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Sidebar {
    /// Width.
    ///
    /// In pixels. Dragging the edge of the sidebar changes it.
    #[schemars(range(min = 200, max = 520))]
    pub width: u32,
    /// Shown at start.
    ///
    /// Whether the sidebar is shown when termx starts. Cmd+B (Ctrl+Shift+B)
    /// shows or hides it until termx quits.
    pub visible: bool,
    /// Sort sessions.
    ///
    /// The order of the sessions within each project, and of the projects.
    /// `"recent"` puts the sessions you used last (showed, focused or typed
    /// in, never what their program did) first, and the projects by their
    /// most recent session; background commands stay last. Rows move once
    /// the pointer leaves the sidebar. Dragging a session goes back to
    /// `"manual"`, keeping the order shown. Also in the menu of the sidebar
    /// and the command palette.
    pub sort: SidebarSort,
    /// Coding agent.
    ///
    /// Which coding agent runs in a session (Claude Code, Codex, Gemini
    /// CLI...), at the end of its row, in the header of its pane and in the
    /// activity inbox. termx knows it from the hooks of Claude Code, from
    /// what the program says of itself, and on macOS and Linux from the
    /// program in the foreground of the terminal; it never guesses.
    pub agent: SidebarAgent,
}

impl Default for Sidebar {
    fn default() -> Self {
        Self {
            width: 280,
            visible: true,
            sort: SidebarSort::Manual,
            agent: SidebarAgent::Name,
        }
    }
}

/// How the sidebar sorts the sessions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SidebarSort {
    /// In the order you gave them, by dragging.
    #[default]
    Manual,
    /// The most recently used first.
    Recent,
}

/// How the coding agent of a session is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SidebarAgent {
    /// Not shown.
    Off,
    /// Its name, as text.
    #[default]
    Name,
    /// Its mark, where its owner allowed termx to use it; its name
    /// otherwise.
    Logo,
}

/// The levels of the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum LogLevelSetting {
    /// Nothing but panics.
    Off,
    /// Failures only.
    Error,
    /// Failures and what termx recovered from.
    Warn,
    /// Lifecycle events as well.
    #[default]
    Info,
    /// Details for investigating a problem.
    Debug,
    /// Everything.
    Trace,
}

/// The log file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Log {
    /// Log level.
    ///
    /// How much termx writes to its log file. The `TERMX_LOG` environment
    /// variable, when set, wins.
    pub level: LogLevelSetting,
}

/// Sessions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Sessions {
    /// Kill grace period.
    ///
    /// In milliseconds: how long a program has to end once its session is
    /// closed, before it is killed. Applies to sessions started afterwards.
    /// When termx quits, programs get at most 3000.
    #[schemars(range(min = 0, max = 60_000))]
    pub kill_grace_ms: u32,
}

impl Default for Sessions {
    fn default() -> Self {
        Self {
            // `termx_core::pty::DEFAULT_KILL_GRACE`; a test there keeps the two equal.
            kill_grace_ms: 3000,
        }
    }
}

/// Whether termx looks for new versions of itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Updates {
    /// Check for updates.
    ///
    /// Whether termx asks GitHub, when it starts and every few hours, if a
    /// new version was released, and offers to install it. The request
    /// says nothing about you, your sessions or your files. **Check for
    /// Updates…** in the menu still works when this is off.
    pub check: bool,
}

impl Default for Updates {
    fn default() -> Self {
        Self { check: true }
    }
}

/// What termx lets Claude Code do in its own session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Claude {
    /// Claude titles its session.
    ///
    /// Whether Claude Code may give its own session a short title for the
    /// task it works on, shown in the sidebar. It never renames another
    /// session, and never replaces a name you gave: rename a session
    /// yourself to keep your name, clear the name to let Claude title it
    /// again.
    pub auto_title: bool,
}

impl Default for Claude {
    fn default() -> Self {
        Self { auto_title: true }
    }
}

/// Which sessions a program may read and wait on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ReadScope {
    /// The sessions of the project of the session that asks, its
    /// background commands included.
    #[default]
    Project,
    /// Every session.
    All,
}

/// What the tools of termx for Claude (its MCP server and the `termx`
/// command) may do to other sessions. Only you can change these: tools
/// may not, and a change made to the file outside Settings waits for you to
/// confirm it in the window.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Mcp {
    /// Sessions Claude may read.
    ///
    /// Which sessions Claude may read and wait on (`read_session`,
    /// `wait_for_session`) from a session: `project`, those of the same
    /// project (its background commands included), or `all`.
    pub read_scope: ReadScope,
    /// Allow typing into other sessions.
    ///
    /// Whether Claude may ask to type text and keys into another session
    /// (`send_to_session`). Even when on, termx shows you the session and
    /// the exact text first, and types nothing unless you choose Allow
    /// within a minute. Never into the session that asks. Only you can turn
    /// this on: tools may not change it.
    pub allow_send: bool,
}

/// The `[keybindings]` table: action → chord. Only what differs from the
/// defaults.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Keybindings(pub BTreeMap<String, KeyBinding>);

impl JsonSchema for Keybindings {
    fn schema_name() -> Cow<'static, str> {
        "Keybindings".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let binding = generator.subschema_for::<KeyBinding>();
        let mut properties = serde_json::Map::new();
        for action in ACTIONS {
            let mut schema = binding.clone();
            let describe = |platform| action.default_on(platform).unwrap_or("none");
            let object = schema.ensure_object();
            object.insert("title".into(), action.label.into());
            object.insert(
                "description".into(),
                format!(
                    "{}. Default: {} on macOS, {} on Windows and Linux.",
                    action.label,
                    describe(Platform::Macos),
                    describe(Platform::Linux),
                )
                .into(),
            );
            let defaults: serde_json::Map<String, serde_json::Value> = Platform::ALL
                .iter()
                .map(|platform| {
                    (
                        platform.key().to_owned(),
                        action
                            .default_on(*platform)
                            .map_or(serde_json::Value::Null, Into::into),
                    )
                })
                .collect();
            object.insert("x-termx-defaults".into(), defaults.into());
            object.insert("x-termx-command".into(), action.command.into());
            object.insert(
                "x-termx-scope".into(),
                serde_json::to_value(action.scope).unwrap_or_default(),
            );
            properties.insert(action.key.to_owned(), schema.into());
        }
        let order: Vec<serde_json::Value> = ACTIONS.iter().map(|a| a.key.into()).collect();
        json_schema!({
            "type": "object",
            "properties": properties,
            "x-termx-order": order,
        })
    }
}

impl JsonSchema for KeyBinding {
    fn schema_name() -> Cow<'static, str> {
        "KeyBinding".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "anyOf": [
                {
                    "type": "string",
                    "maxLength": MAX_CHORD_CHARS,
                    "description": "A key chord for every platform, or \"none\"."
                },
                {
                    "type": "object",
                    "description": "A key chord per platform.",
                    "properties": {
                        "macos": { "type": "string", "maxLength": MAX_CHORD_CHARS },
                        "windows": { "type": "string", "maxLength": MAX_CHORD_CHARS },
                        "linux": { "type": "string", "maxLength": MAX_CHORD_CHARS }
                    },
                    "additionalProperties": false
                }
            ]
        })
    }
}

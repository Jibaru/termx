//! The arguments of the `termx` command.

use clap::{Args, Parser, Subcommand, ValueEnum};

/// Configure and drive the termx you run in.
///
/// Inside a terminal of termx, every command talks to its window. Outside
/// termx, the configuration commands work on the file directly (when this
/// build has a configuration), and the others explain that they need termx.
#[derive(Debug, Parser)]
#[command(
    name = "termx",
    bin_name = "termx",
    version,
    propagate_version = true,
    after_help = "Exit status: 0 done, 1 refused or failed, 2 wrong arguments, 3 not inside termx \
(or termx unreachable), 4 the configuration would not be valid, 5 asked too often, 6 a setting only \
you can change, in the settings of termx (the shell, the editor command)."
)]
pub struct Cli {
    /// Print JSON instead of text, for programs.
    #[arg(long, global = true)]
    pub json: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Read, change and check the configuration (config.toml).
    #[command(subcommand)]
    Config(ConfigCommand),
    /// List, preview and choose themes.
    #[command(subcommand)]
    Theme(ThemeCommand),
    /// List and change key bindings.
    #[command(subcommand)]
    Keys(KeysCommand),
    /// List and open sessions.
    #[command(subcommand)]
    Session(SessionCommand),
    /// Show a file in the preview pane, next to this session.
    #[command(
        after_help = "Examples:\n  termx open README.md\n  termx open src/main.rs:42\n  termx open src/main.rs:42:7"
    )]
    Open {
        /// The file, relative to this folder or absolute, with an optional
        /// `:line` or `:line:column`.
        path: String,
    },
    /// Show a notification of the system. At most a few at once.
    Notify {
        /// The title, one line.
        title: String,
        /// The text under it.
        body: Option<String>,
    },
    /// Run the MCP server of termx on standard input and output. Claude Code
    /// starts it through the termx plugin.
    #[command(hide = true)]
    Mcp,
}

#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Print the configuration in effect, or one key or table of it.
    #[command(
        after_help = "Examples:\n  termx config get\n  termx config get font.size\n  termx config get font"
    )]
    Get {
        /// A dotted key (`font.size`) or a table (`font`).
        key: Option<String>,
    },
    /// Change one key. The value is read as JSON when it is (16, true,
    /// "x", [..]), else as text.
    #[command(
        after_help = "Examples:\n  termx config set font.size 16\n  termx config set theme termx-light\n  termx config set notifications.on_done true"
    )]
    Set {
        /// The dotted key.
        key: String,
        /// The new value.
        value: String,
        /// Only print what would change.
        #[arg(long)]
        dry_run: bool,
    },
    /// Remove a key from the file: it takes its default again.
    Unset {
        /// The dotted key.
        key: String,
        /// Only print what would change.
        #[arg(long)]
        dry_run: bool,
    },
    /// Print the path of the configuration file.
    Path,
    /// Check a configuration file (the one in use by default).
    Validate {
        /// The file to check.
        file: Option<std::path::PathBuf>,
    },
    /// Print the JSON Schema of the configuration file.
    Schema,
}

#[derive(Debug, Subcommand)]
pub enum ThemeCommand {
    /// List the themes; the current one is marked with *.
    List,
    /// Show a theme for a while without saving it. Keep it with
    /// `termx theme keep`, or it goes back on its own.
    Preview {
        /// The theme.
        name: String,
        /// How long, in seconds (at most 120).
        #[arg(long, default_value_t = termx_protocol::control::DEFAULT_PREVIEW_SECONDS)]
        seconds: u32,
    },
    /// Save the theme being previewed.
    Keep,
    /// End the preview now, without saving it.
    Revert,
    /// Save a theme.
    Set {
        /// The theme.
        name: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum KeysCommand {
    /// List the actions, their keys, and the keys that cannot be bound.
    List,
    /// Bind a key to an action.
    #[command(after_help = "Example:\n  termx keys set new_session cmd+t")]
    Set {
        /// The action, as `termx keys list` names it.
        action: String,
        /// The chord, such as cmd+shift+k or ctrl+shift+k, or `none`.
        key: String,
    },
    /// Give an action its default key back.
    Reset {
        /// The action.
        action: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum SessionCommand {
    /// List the sessions: identifier, kind, state and title.
    List,
    /// Open a new session and show it.
    New(NewSession),
}

#[derive(Debug, Args)]
pub struct NewSession {
    /// What it runs.
    #[arg(long, value_enum, default_value_t = Kind::Shell)]
    pub kind: Kind,
    /// Its folder: this one when omitted.
    #[arg(long)]
    pub cwd: Option<String>,
    /// The command line of a background session.
    #[arg(long)]
    pub command: Option<String>,
    /// A name for it.
    #[arg(long)]
    pub name: Option<String>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum Kind {
    /// Claude Code.
    Claude,
    /// Your shell.
    Shell,
    /// A long-running command (needs --command).
    Background,
}

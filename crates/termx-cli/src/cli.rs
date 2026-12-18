//! The arguments of the `termx` command.

use clap::{Args, Parser, Subcommand, ValueEnum};

/// Configure and drive the termx you run in.
///
/// Inside a terminal of termx, every command talks to its window. Outside
/// termx, the configuration commands work on the file directly (when this
/// build has a configuration), and the others explain that they need termx.
/// `termx guide` explains how a coding agent uses it.
#[derive(Debug, Parser)]
#[command(name = "termx", bin_name = "termx", version, propagate_version = true)]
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
    /// List, open, title, inspect, read, wait on and type into sessions.
    #[command(subcommand)]
    Session(SessionCommand),
    /// Say which session this program runs in, as termx finds it from its
    /// processes, and what the user allows tools to do.
    Whoami,
    /// Follow what happens to the sessions of this project, as it happens:
    /// one line per event, metadata only (never what a session prints).
    #[command(
        after_help = "Events: session_created, session_closed, session_exited, agent_state_changed, program_status_changed, title_changed, focus_changed.\n\nExamples:\n  termx events --json\n  termx events --session 'Dev server' --json"
    )]
    Events {
        /// Only this session (a target: see `termx guide`).
        #[arg(long, value_name = "TARGET")]
        session: Option<String>,
    },
    /// Print the guide for coding agents: what termx lets them do, and how.
    Guide,
    /// Show, check, install or remove the termx skill and plugin of a coding
    /// agent.
    #[command(subcommand)]
    Skill(SkillCommand),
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
        after_help = "Examples:\n  termx config set font.size 16\n  termx config set theme termx-light\n  termx config set alerts.done_notify true"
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
        /// The chord, such as cmd+shift+j or ctrl+shift+j, or `none`.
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
    /// Open a new shell or Claude Code session and show it. A command (a
    /// background session) is only started from the termx window.
    New(NewSession),
    /// Title this session after the task it works on: a few words. Without
    /// a title, remove it. Never another session, never over a name you
    /// gave it.
    #[command(
        after_help = "Examples:\n  termx session rename \"Fix the login bug\"\n  termx session rename"
    )]
    Rename {
        /// At most 60 characters, on one line.
        title: Option<String>,
    },
    /// Show a session: what it runs, what its agent does and what its
    /// program last reported, never what it printed.
    #[command(
        after_help = "Examples:\n  termx session inspect self --json\n  termx session inspect 'Dev server'"
    )]
    Inspect {
        /// The session: its identifier, the end of it (4 or more hexadecimal
        /// digits), its title or name, self or focused.
        #[arg(value_name = "TARGET")]
        session: String,
    },
    /// Print what a session shows, as plain text: its screen, and lines
    /// above it.
    #[command(after_help = "Example:\n  termx session read s-0123456789abcdef --lines 100")]
    Read {
        /// The session: its identifier, the end of it (4 or more hexadecimal
        /// digits), its title or name, self or focused.
        #[arg(value_name = "TARGET")]
        session: String,
        /// Lines of scrollback above the screen (at most 500).
        #[arg(long, default_value_t = termx_protocol::control::DEFAULT_READ_LINES)]
        lines: u32,
    },
    /// Wait until the agent of a session reaches a state, changes, or until
    /// a line it prints matches a pattern, or (--exit) until its program
    /// ends. Exit status 1 when the time runs out.
    #[command(
        after_help = "With --exit, the exit status is that of the program of the session (modulo 256; 1 when a signal ended it or for a nonzero multiple of 256). It can collide with termx's own statuses: use --json and read outcome and exitCode.\n\nExamples:\n  termx session wait s-0123456789abcdef --state done\n  termx session wait s-0123456789abcdef --pattern 'listening on port \\d+' --timeout 300\n  termx session wait 'Tests' --exit --timeout 600 --json"
    )]
    Wait {
        /// The session: its identifier, the end of it (4 or more hexadecimal
        /// digits), its title or name, self or focused.
        #[arg(value_name = "TARGET")]
        session: String,
        /// working, waitingForPermission, waitingForInput, waitingForAuth,
        /// done, error, idle, or any
        /// (any change; the default without --pattern).
        #[arg(long, conflicts_with = "exit")]
        state: Option<String>,
        /// A regular expression, matched against each new line.
        #[arg(long, conflicts_with = "exit")]
        pattern: Option<String>,
        /// Wait for the program of the session to end, and exit with its
        /// status.
        #[arg(long)]
        exit: bool,
        /// Seconds, at most 600.
        #[arg(long, default_value_t = termx_protocol::control::DEFAULT_WAIT_SECONDS)]
        timeout: u32,
    },
    /// Type text and keys into another session, once you allow it in the
    /// termx window. Off unless mcp.allow_send is on in Settings.
    #[command(
        after_help = "Keys: enter, tab, shift+tab, escape, backspace, up, down, right, left, ctrl+c, ctrl+d.\n\nExample:\n  termx session send s-0123456789abcdef 'npm test' --key enter"
    )]
    Send {
        /// The session: its identifier, the end of it (4 or more hexadecimal
        /// digits), its title or name, or focused (never this one).
        #[arg(value_name = "TARGET")]
        session: String,
        /// The text, on one line.
        text: Option<String>,
        /// A key to press after the text; repeat for more.
        #[arg(long = "key")]
        keys: Vec<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum SkillCommand {
    /// Print the guide for coding agents (the same as `termx guide`).
    Show,
    /// Say what is installed for each coding agent termx knows, and whether
    /// it is up to date. Changes nothing.
    Status,
    /// Install the termx plugin (skills, hooks, MCP server) of a coding
    /// agent, once you say yes: in the termx window when run inside termx,
    /// else on this terminal.
    #[command(after_help = "Example:\n  termx skill setup --agent claude --dry-run")]
    Setup(SkillTarget),
    /// Remove the termx plugin of a coding agent, once you say yes, putting
    /// its settings back as they were when nothing else changed them.
    Remove(SkillTarget),
}

#[derive(Debug, Args)]
pub struct SkillTarget {
    /// The coding agent.
    #[arg(long, value_enum)]
    pub agent: Agent,
    /// Only print what would change.
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum Agent {
    /// Claude Code.
    Claude,
}

#[derive(Debug, Args)]
pub struct NewSession {
    /// What it runs.
    #[arg(long, value_enum, default_value_t = Kind::Shell)]
    pub kind: Kind,
    /// Its folder: this one when omitted.
    #[arg(long)]
    pub cwd: Option<String>,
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
}

/// The command line, with the exit statuses in its help.
#[must_use]
pub fn command() -> clap::Command {
    use clap::CommandFactory;
    let statuses = crate::exit::help();
    Cli::command()
        .after_help(statuses.clone())
        .after_long_help(statuses)
}

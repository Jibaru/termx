//! Which coding agent runs in a session: Claude Code, Codex, Gemini CLI...
//!
//! termx shows the agent of a session by its name, as text. What leaves
//! this module is only ever an [`AgentId`]: never a command line, a path or
//! what a program printed.
//!
//! # Where the identity comes from
//!
//! From the most to the least authoritative, the first that says something
//! wins:
//!
//! 1. **The kind of the session**: a Claude Code session is always Claude
//!    Code, whatever runs or reports in it.
//! 2. **The hooks** of the Claude Code plugin of termx reported in this run
//!    of the agent: Claude Code.
//! 3. **The foreground process** of the terminal, on macOS and Linux: the
//!    leader of its foreground process group, matched by its executable
//!    and, for an interpreter (Node.js, Bun, Deno, Python), by the script
//!    it runs ([`identify`]). Windows has no such detection.
//! 4. **`OSC 7501`**: the program named itself (`app`), and the name is in
//!    the [alias table](AgentId::from_app). The `app` is self-reported,
//!    untrusted output, and only ever displayed: it counts only when the
//!    process says nothing (an unknown program, or Windows), so a program
//!    cannot pass itself off as an agent that the process contradicts. A
//!    name the table does not know says nothing (it is never shown).
//! 5. Nothing. termx never guesses.
//!
//! # Lifetime
//!
//! The identity is sticky for one run of an agent: once the foreground
//! process group was recognised, it stays recognised while that group is
//! in the foreground, whatever its leader does next. It ends:
//!
//! - when a new shell prompt starts (`OSC 133;A`),
//! - when the foreground goes back to the shell, or to another program,
//! - when the process of the terminal exits.
//!
//! A `done` or an `error` the user has not seen yet keeps the identity of
//! the agent that reported it until it is seen ([`Identity::settle`]).
//!
//! # When the process is looked at
//!
//! Never on a timer of its own: right away when a session is shown, on
//! each burst of output while the shell waits at its prompt (the user
//! types, then runs a command), and otherwise at most every
//! [`SAMPLE_INTERVAL`] while a terminal prints. The workspace decides
//! (see [`workspace`](crate::workspace)); this module only says what a
//! process is.
//!
//! # Marks
//!
//! The names are text. A per-vendor mark may be shown later in place of
//! the name, but only from `assets/third-party-marks/`, with the written
//! permission of its owner: see the README of that folder.
//! [`AgentId::has_mark`] says whether one is approved; none is today.

use std::path::Path;
use std::time::Duration;

use serde::Serialize;

pub mod process;

pub use process::{Foreground, ProcSource, SystemProc, foreground};

/// How often the foreground process of a terminal that prints is looked at,
/// at most.
pub const SAMPLE_INTERVAL: Duration = Duration::from_secs(2);

/// A coding agent termx knows by name.
///
/// Serialized as a short, stable id (`"claude-code"`, `"codex"`): that is
/// all a frontend or a client of the socket is told. New versions only add
/// ids; a client shows nothing for an id it does not know.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[non_exhaustive]
pub enum AgentId {
    /// Claude Code, by Anthropic.
    #[serde(rename = "claude-code")]
    ClaudeCode,
    /// Codex CLI, by OpenAI.
    #[serde(rename = "codex")]
    Codex,
    /// Gemini CLI, by Google.
    #[serde(rename = "gemini-cli")]
    GeminiCli,
    /// GitHub Copilot CLI.
    #[serde(rename = "copilot")]
    Copilot,
    /// OpenCode.
    #[serde(rename = "opencode")]
    OpenCode,
    /// Crush, by Charm.
    #[serde(rename = "crush")]
    Crush,
    /// Pi, the coding agent.
    #[serde(rename = "pi")]
    Pi,
    /// Amp, by Sourcegraph.
    #[serde(rename = "amp")]
    Amp,
    /// Aider.
    #[serde(rename = "aider")]
    Aider,
    /// Goose, by Block.
    #[serde(rename = "goose")]
    Goose,
    /// Cursor CLI.
    #[serde(rename = "cursor")]
    Cursor,
}

impl AgentId {
    /// Every agent, in no particular order.
    pub const ALL: [Self; 11] = [
        Self::ClaudeCode,
        Self::Codex,
        Self::GeminiCli,
        Self::Copilot,
        Self::OpenCode,
        Self::Crush,
        Self::Pi,
        Self::Amp,
        Self::Aider,
        Self::Goose,
        Self::Cursor,
    ];

    /// The id, as it is serialized.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude-code",
            Self::Codex => "codex",
            Self::GeminiCli => "gemini-cli",
            Self::Copilot => "copilot",
            Self::OpenCode => "opencode",
            Self::Crush => "crush",
            Self::Pi => "pi",
            Self::Amp => "amp",
            Self::Aider => "aider",
            Self::Goose => "goose",
            Self::Cursor => "cursor",
        }
    }

    /// The name shown to the user. Product names identify compatible
    /// software, nothing more.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::GeminiCli => "Gemini CLI",
            Self::Copilot => "Copilot",
            Self::OpenCode => "OpenCode",
            Self::Crush => "Crush",
            Self::Pi => "Pi",
            Self::Amp => "Amp",
            Self::Aider => "Aider",
            Self::Goose => "Goose",
            Self::Cursor => "Cursor",
        }
    }

    /// Whether termx has a mark of this agent whose owner allowed its use
    /// (see `assets/third-party-marks/README.md`). None has one today: the
    /// name is shown instead.
    #[must_use]
    pub const fn has_mark(self) -> bool {
        false
    }

    /// The agent an `OSC 7501` `app` names, by the alias table: the exact
    /// name, in any case. Anything else names no agent.
    #[must_use]
    pub fn from_app(app: &str) -> Option<Self> {
        // The protocol caps `app` at 32 bytes; this table never needs more.
        if app.len() > 32 {
            return None;
        }
        let app = app.to_ascii_lowercase();
        APP_ALIASES
            .iter()
            .find(|(alias, _)| *alias == app)
            .map(|(_, agent)| *agent)
    }
}

/// What an `OSC 7501` `app` may be, for each agent.
const APP_ALIASES: &[(&str, AgentId)] = &[
    ("claude", AgentId::ClaudeCode),
    ("claude-code", AgentId::ClaudeCode),
    ("codex", AgentId::Codex),
    ("gemini", AgentId::GeminiCli),
    ("gemini-cli", AgentId::GeminiCli),
    ("copilot", AgentId::Copilot),
    ("opencode", AgentId::OpenCode),
    ("crush", AgentId::Crush),
    ("pi", AgentId::Pi),
    ("amp", AgentId::Amp),
    ("aider", AgentId::Aider),
    ("goose", AgentId::Goose),
    ("cursor-agent", AgentId::Cursor),
];

/// The names of the programs of each agent, as an executable or as the
/// script an interpreter runs.
const PROGRAMS: &[(&str, AgentId)] = &[
    ("claude", AgentId::ClaudeCode),
    ("codex", AgentId::Codex),
    ("gemini", AgentId::GeminiCli),
    ("copilot", AgentId::Copilot),
    ("opencode", AgentId::OpenCode),
    ("crush", AgentId::Crush),
    ("pi", AgentId::Pi),
    ("amp", AgentId::Amp),
    ("aider", AgentId::Aider),
    ("goose", AgentId::Goose),
    ("cursor-agent", AgentId::Cursor),
];

/// Parts of a path that only the package of an agent has: where npm, pip or
/// the installer of the agent put it.
const PACKAGES: &[(&str, AgentId)] = &[
    ("/@anthropic-ai/claude-code/", AgentId::ClaudeCode),
    ("/.local/share/claude/versions/", AgentId::ClaudeCode),
    ("/@openai/codex/", AgentId::Codex),
    ("/@google/gemini-cli/", AgentId::GeminiCli),
    ("/@github/copilot/", AgentId::Copilot),
    ("/opencode-ai/", AgentId::OpenCode),
    ("/@charmland/crush/", AgentId::Crush),
    ("/@mariozechner/pi-coding-agent/", AgentId::Pi),
    ("/@sourcegraph/amp/", AgentId::Amp),
    ("/aider-chat/", AgentId::Aider),
    ("/cursor-agent/", AgentId::Cursor),
];

/// What `deno run npm:<package>` names, for each agent.
const NPM_SPECIFIERS: &[(&str, AgentId)] = &[
    ("npm:@anthropic-ai/claude-code", AgentId::ClaudeCode),
    ("npm:@openai/codex", AgentId::Codex),
    ("npm:@google/gemini-cli", AgentId::GeminiCli),
    ("npm:@github/copilot", AgentId::Copilot),
    ("npm:opencode-ai", AgentId::OpenCode),
    ("npm:@sourcegraph/amp", AgentId::Amp),
];

/// The interpreters whose script says which program runs.
fn is_interpreter(name: &str) -> bool {
    matches!(name, "node" | "nodejs" | "bun" | "deno")
        || name
            .strip_prefix("python")
            .is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit() || c == '.'))
}

/// Most arguments looked at.
pub const MAX_ARGS: usize = 16;
/// Longest argument looked at, in bytes; a longer one is skipped.
pub const MAX_ARG_BYTES: usize = 4096;

/// The agent a process runs, from its executable and its arguments, or
/// `None` when it is none termx knows. See the
/// [module documentation](self).
///
/// Only the first [`MAX_ARGS`] arguments are looked at, and none longer
/// than [`MAX_ARG_BYTES`].
#[must_use]
pub fn identify(exe: Option<&Path>, args: &[String]) -> Option<AgentId> {
    let args: Vec<&str> = args
        .iter()
        .take(MAX_ARGS)
        .map(|arg| {
            if arg.len() > MAX_ARG_BYTES {
                ""
            } else {
                arg.as_str()
            }
        })
        .collect();
    let exe_text = exe.map(|exe| exe.to_string_lossy().replace('\\', "/"));

    let names: Vec<String> = exe_text
        .iter()
        .map(String::as_str)
        .chain(args.first().copied())
        .map(program_name)
        .filter(|name| !name.is_empty())
        .collect();

    for name in &names {
        if let Some(agent) = by_program(name) {
            return Some(agent);
        }
    }
    // The executable lives in the package of an agent (an installer that
    // names its binary after its version, a Node.js bundled with it).
    if let Some(agent) = exe_text.as_deref().and_then(by_package) {
        return Some(agent);
    }
    if names.iter().any(|name| is_interpreter(name)) {
        return script(&args).and_then(|script| match script {
            Script::Module(module) => by_program(&module.to_ascii_lowercase()),
            Script::Path(path) => {
                let path = path.replace('\\', "/");
                by_package(&path)
                    .or_else(|| by_specifier(&path))
                    .or_else(|| by_program(&program_name(&path)))
            }
        });
    }
    None
}

/// What an interpreter runs.
enum Script<'a> {
    /// `python -m <module>`.
    Module(&'a str),
    /// A file, or a package specifier.
    Path(&'a str),
}

/// The script of an interpreter's command line: the first argument after
/// the interpreter that is not an option (or the subcommand `run` of Deno
/// and Bun). Only that one: a later argument is the script's own.
fn script<'a>(args: &[&'a str]) -> Option<Script<'a>> {
    let mut rest = args.iter().skip(1).copied();
    while let Some(arg) = rest.next() {
        if arg.is_empty() {
            return None;
        }
        if arg == "-m" {
            return rest.next().map(Script::Module);
        }
        if let Some(module) = arg.strip_prefix("-m").filter(|m| !m.is_empty()) {
            return Some(Script::Module(module));
        }
        if arg.starts_with('-') || arg == "run" {
            continue;
        }
        return Some(Script::Path(arg));
    }
    None
}

/// The name of a program from its path: its last component, in lower case,
/// without the extension of a script or of Windows, and without the target
/// triple some native builds carry (`codex-aarch64-apple-darwin`).
fn program_name(path: &str) -> String {
    let base = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let mut name = base.to_ascii_lowercase();
    for extension in [".exe", ".js", ".mjs", ".cjs", ".ts", ".py", ".cmd"] {
        if let Some(stripped) = name.strip_suffix(extension) {
            name = stripped.to_owned();
            break;
        }
    }
    for arch in ["-x86_64-", "-aarch64-", "-arm64-"] {
        if let Some(at) = name.find(arch) {
            name.truncate(at);
            break;
        }
    }
    name
}

fn by_program(name: &str) -> Option<AgentId> {
    PROGRAMS
        .iter()
        .find(|(program, _)| *program == name)
        .map(|(_, agent)| *agent)
}

fn by_package(path: &str) -> Option<AgentId> {
    let path = path.to_ascii_lowercase();
    PACKAGES
        .iter()
        .find(|(marker, _)| path.contains(marker))
        .map(|(_, agent)| *agent)
}

fn by_specifier(spec: &str) -> Option<AgentId> {
    let spec = spec.to_ascii_lowercase();
    NPM_SPECIFIERS
        .iter()
        .find(|(prefix, _)| {
            spec.strip_prefix(prefix)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(['@', '/']))
        })
        .map(|(_, agent)| *agent)
}

/// Which agent a session runs, from every source: see the
/// [module documentation](self). One per session; the workspace feeds it
/// and reads [`Identity::current`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Identity {
    /// The hooks of Claude Code reported in this run.
    hooks: bool,
    /// What the program named itself (`OSC 7501` `app`), when the alias
    /// table knows it.
    app: Option<AgentId>,
    /// The foreground process group recognised, and its agent.
    process: Option<(u32, AgentId)>,
    /// The identity of a `done` or an `error` not seen yet, once its
    /// sources have ended.
    held: Option<AgentId>,
}

impl Identity {
    /// The agent, or `None`. `claude_session` says the session is a Claude
    /// Code session (`SessionKind::Claude`).
    #[must_use]
    pub fn current(&self, claude_session: bool) -> Option<AgentId> {
        if claude_session || self.hooks {
            return Some(AgentId::ClaudeCode);
        }
        self.process
            .map(|(_, agent)| agent)
            .or(self.app)
            .or(self.held)
    }

    /// The hooks of Claude Code reported (`true`), or its conversation
    /// ended or its process is gone (`false`).
    pub fn hooks(&mut self, reporting: bool) {
        self.hooks = reporting;
    }

    /// The program reported its status with this `app`: an agent of the
    /// alias table replaces what was known; any other name changes
    /// nothing.
    pub fn app(&mut self, app: &str) {
        if let Some(agent) = AgentId::from_app(app) {
            self.app = Some(agent);
        }
    }

    /// The records of the program were all cleared: its `app` goes with
    /// them.
    pub fn app_cleared(&mut self) {
        self.app = None;
    }

    /// What is in the foreground of the terminal now.
    pub fn sampled(&mut self, foreground: Foreground) {
        match foreground {
            Foreground::Shell => self.run_ended(),
            Foreground::Agent { group, agent } => {
                // Sticky: the run that was recognised stays what it was.
                if self.process.is_none_or(|(known, _)| known != group) {
                    self.process = Some((group, agent));
                }
            }
            Foreground::Other { group } => {
                if self.process.is_some_and(|(known, _)| known != group) {
                    self.process = None;
                }
            }
        }
    }

    /// The run of the agent ended: a new shell prompt, the shell back in
    /// the foreground, or the process of the terminal gone.
    pub fn run_ended(&mut self) {
        self.hooks = false;
        self.app = None;
        self.process = None;
    }

    /// Keeps or lets go of the identity of a finished run. `before` is
    /// what [`current`](Self::current) said before the last change, and
    /// `unseen_result` whether the session shows a `done` or an `error`
    /// the user has not seen. Call it after every change.
    pub fn settle(&mut self, before: Option<AgentId>, unseen_result: bool, claude_session: bool) {
        if !unseen_result {
            self.held = None;
            return;
        }
        if self.hooks || self.app.is_some() || self.process.is_some() {
            // A run is known: nothing to hold.
            self.held = None;
        } else if self.current(claude_session).is_none() {
            self.held = before;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| (*arg).to_owned()).collect()
    }

    fn id(exe: &str, list: &[&str]) -> Option<AgentId> {
        identify(Some(Path::new(exe)), &args(list))
    }

    #[test]
    fn the_alias_table_maps_only_what_it_lists() {
        for (alias, agent) in APP_ALIASES {
            assert_eq!(AgentId::from_app(alias), Some(*agent), "{alias}");
            assert_eq!(AgentId::from_app(&alias.to_uppercase()), Some(*agent));
        }
        for unknown in [
            "",
            "brew",
            "claude2",
            " claude",
            "claude ",
            "gemini-cli-x",
            "codex/../x",
            "<script>",
            "Claude\u{202e}",
            &"a".repeat(40),
        ] {
            assert_eq!(AgentId::from_app(unknown), None, "{unknown:?}");
        }
    }

    #[test]
    fn every_agent_has_a_name_and_an_id_that_round_trip() {
        for agent in AgentId::ALL {
            assert!(!agent.display_name().is_empty());
            assert!(!agent.has_mark(), "no mark is approved yet");
            let json = serde_json::to_value(agent).unwrap();
            assert_eq!(json, agent.as_str());
            assert!(
                agent
                    .as_str()
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b == b'-')
            );
        }
    }

    #[test]
    fn executables_are_matched_by_their_name() {
        assert_eq!(
            id("/opt/homebrew/bin/codex", &["codex"]),
            Some(AgentId::Codex)
        );
        assert_eq!(
            id("/usr/local/bin/goose", &["goose", "session"]),
            Some(AgentId::Goose)
        );
        assert_eq!(id("/usr/bin/crush", &["crush"]), Some(AgentId::Crush));
        assert_eq!(id("/x/opencode", &["opencode"]), Some(AgentId::OpenCode));
        assert_eq!(
            id(
                "/x/node_modules/@openai/codex/vendor/codex-aarch64-apple-darwin",
                &["codex-aarch64-apple-darwin"]
            ),
            Some(AgentId::Codex)
        );
        assert_eq!(
            id("C:\\Tools\\Codex.EXE", &["codex.exe"]),
            Some(AgentId::Codex)
        );
        assert_eq!(id("/bin/zsh", &["-zsh"]), None);
        assert_eq!(id("/usr/bin/vim", &["vim", "claude.md"]), None);
    }

    #[test]
    fn a_versioned_installer_is_known_by_its_name_or_its_folder() {
        // The native Claude Code names its binary after its version.
        assert_eq!(
            id("/Users/me/.local/share/claude/versions/2.1.3", &["claude"]),
            Some(AgentId::ClaudeCode)
        );
        assert_eq!(
            id("/Users/me/.local/share/claude/versions/2.1.3", &["2.1.3"]),
            Some(AgentId::ClaudeCode)
        );
        // The Node.js bundled with the Cursor CLI.
        assert_eq!(
            id(
                "/Users/me/.local/share/cursor-agent/versions/1/node",
                &["node", "index.js"]
            ),
            Some(AgentId::Cursor)
        );
    }

    #[test]
    fn interpreters_are_matched_by_their_script() {
        assert_eq!(
            id(
                "/opt/homebrew/bin/node",
                &["node", "/opt/homebrew/bin/gemini"]
            ),
            Some(AgentId::GeminiCli)
        );
        assert_eq!(
            id(
                "/usr/bin/node",
                &[
                    "node",
                    "--no-warnings",
                    "/usr/lib/node_modules/@google/gemini-cli/dist/index.js"
                ]
            ),
            Some(AgentId::GeminiCli)
        );
        assert_eq!(
            id(
                "/usr/bin/node",
                &["node", "/usr/lib/node_modules/@openai/codex/bin/codex.js"]
            ),
            Some(AgentId::Codex)
        );
        assert_eq!(
            id(
                "/usr/bin/node",
                &["node", "/x/node_modules/@anthropic-ai/claude-code/cli.js"]
            ),
            Some(AgentId::ClaudeCode)
        );
        assert_eq!(
            id(
                "/x/bun",
                &[
                    "bun",
                    "run",
                    "/x/node_modules/@sourcegraph/amp/dist/main.js"
                ]
            ),
            Some(AgentId::Amp)
        );
        assert_eq!(
            id(
                "/x/deno",
                &["deno", "run", "-A", "npm:@google/gemini-cli@latest"]
            ),
            Some(AgentId::GeminiCli)
        );
        assert_eq!(
            id(
                "/usr/bin/python3.12",
                &["python3", "/home/me/.local/bin/aider"]
            ),
            Some(AgentId::Aider)
        );
        assert_eq!(
            id(
                "/usr/bin/python3",
                &["python3", "-m", "aider", "--model", "x"]
            ),
            Some(AgentId::Aider)
        );
        assert_eq!(
            id(
                "/home/me/.local/share/uv/tools/aider-chat/bin/python",
                &["python", "/home/me/.local/bin/aider"]
            ),
            Some(AgentId::Aider)
        );
    }

    #[test]
    fn only_the_script_of_an_interpreter_counts() {
        // A later argument is the script's own.
        assert_eq!(id("/usr/bin/node", &["node", "server.js", "codex"]), None);
        assert_eq!(
            id("/usr/bin/node", &["node", "build.js", "--agent", "gemini"]),
            None
        );
        // Not an interpreter: its arguments say nothing.
        assert_eq!(
            id("/usr/bin/less", &["less", "/x/@openai/codex/README"]),
            None
        );
        // An interpreter alone.
        assert_eq!(id("/usr/bin/node", &["node"]), None);
        assert_eq!(id("/usr/bin/python3", &["python3", "-m"]), None);
        // npx resolves the package later: not guessed.
        assert_eq!(
            id(
                "/usr/bin/node",
                &["node", "/usr/lib/node_modules/npm/bin/npx-cli.js"]
            ),
            None
        );
        assert_eq!(id("/usr/bin/nodemon", &["nodemon", "codex.js"]), None);
    }

    #[test]
    fn what_is_looked_at_is_bounded() {
        let long = format!("/{}/@openai/codex/bin/codex.js", "a".repeat(MAX_ARG_BYTES));
        assert_eq!(id("/usr/bin/node", &["node", &long]), None);
        // Options all the way to the limit: the script is past it.
        let options: Vec<&str> = std::iter::once("node")
            .chain(std::iter::repeat_n("--flag", MAX_ARGS + 4))
            .chain(std::iter::once("/x/@openai/codex/bin/codex.js"))
            .collect();
        assert_eq!(id("/usr/bin/node", &options), None);
        assert_eq!(identify(None, &[]), None);
    }

    #[test]
    fn the_sources_are_taken_in_order() {
        let mut identity = Identity::default();
        assert_eq!(identity.current(false), None);
        assert_eq!(identity.current(true), Some(AgentId::ClaudeCode));
        // Without a process that says otherwise, the app is believed.
        identity.app("gemini");
        assert_eq!(identity.current(false), Some(AgentId::GeminiCli));
        // A recognised process beats what the program says of itself.
        identity.sampled(Foreground::Agent {
            group: 10,
            agent: AgentId::Codex,
        });
        assert_eq!(identity.current(false), Some(AgentId::Codex));
        // An unknown program in front: the app speaks again.
        identity.sampled(Foreground::Other { group: 11 });
        assert_eq!(identity.current(false), Some(AgentId::GeminiCli));
        // The hooks beat the process and the app.
        identity.sampled(Foreground::Agent {
            group: 12,
            agent: AgentId::Codex,
        });
        identity.hooks(true);
        assert_eq!(identity.current(false), Some(AgentId::ClaudeCode));
        identity.hooks(false);
        assert_eq!(identity.current(false), Some(AgentId::Codex));
    }

    #[test]
    fn a_claude_code_session_is_always_claude_code() {
        let mut identity = Identity::default();
        identity.app("codex");
        identity.sampled(Foreground::Agent {
            group: 10,
            agent: AgentId::GeminiCli,
        });
        assert_eq!(identity.current(true), Some(AgentId::ClaudeCode));
    }

    #[test]
    fn an_app_the_table_does_not_know_says_nothing() {
        let mut identity = Identity::default();
        identity.app("brew");
        assert_eq!(identity.current(false), None);
        identity.app("codex");
        identity.app("unknown-thing");
        assert_eq!(identity.current(false), Some(AgentId::Codex));
    }

    #[test]
    fn a_recognised_run_is_sticky_until_its_group_leaves() {
        let mut identity = Identity::default();
        identity.sampled(Foreground::Agent {
            group: 10,
            agent: AgentId::Codex,
        });
        // The same group, now matched as something else: still Codex.
        identity.sampled(Foreground::Agent {
            group: 10,
            agent: AgentId::Pi,
        });
        assert_eq!(identity.current(false), Some(AgentId::Codex));
        // The same group, unrecognised for a moment: still Codex.
        identity.sampled(Foreground::Other { group: 10 });
        assert_eq!(identity.current(false), Some(AgentId::Codex));
        // Another program in front.
        identity.sampled(Foreground::Other { group: 11 });
        assert_eq!(identity.current(false), None);
        // A new run.
        identity.sampled(Foreground::Agent {
            group: 12,
            agent: AgentId::GeminiCli,
        });
        assert_eq!(identity.current(false), Some(AgentId::GeminiCli));
        identity.sampled(Foreground::Agent {
            group: 13,
            agent: AgentId::Aider,
        });
        assert_eq!(identity.current(false), Some(AgentId::Aider));
    }

    #[test]
    fn the_shell_in_front_ends_the_run() {
        let mut identity = Identity::default();
        assert_eq!(
            AgentId::from_app("agent"),
            None,
            "too generic to name Cursor"
        );
        identity.hooks(true);
        identity.app("codex");
        identity.sampled(Foreground::Agent {
            group: 10,
            agent: AgentId::Codex,
        });
        identity.sampled(Foreground::Shell);
        assert_eq!(identity.current(false), None);
        // A Claude Code session stays Claude Code.
        assert_eq!(identity.current(true), Some(AgentId::ClaudeCode));
    }

    #[test]
    fn a_result_not_seen_keeps_its_identity_until_seen() {
        let mut identity = Identity::default();
        identity.app("codex");
        let before = identity.current(false);
        identity.run_ended();
        identity.settle(before, true, false);
        assert_eq!(identity.current(false), Some(AgentId::Codex));
        // Something else that clears keeps holding it.
        let before = identity.current(false);
        identity.sampled(Foreground::Shell);
        identity.settle(before, true, false);
        assert_eq!(identity.current(false), Some(AgentId::Codex));
        // Seen: gone.
        let before = identity.current(false);
        identity.settle(before, false, false);
        assert_eq!(identity.current(false), None);
    }

    #[test]
    fn nothing_is_held_without_a_result_to_see() {
        let mut identity = Identity::default();
        identity.app("codex");
        let before = identity.current(false);
        identity.run_ended();
        identity.settle(before, false, false);
        assert_eq!(identity.current(false), None);
    }

    #[test]
    fn a_new_run_replaces_what_was_held() {
        let mut identity = Identity::default();
        identity.app("codex");
        let before = identity.current(false);
        identity.run_ended();
        identity.settle(before, true, false);
        let before = identity.current(false);
        identity.sampled(Foreground::Agent {
            group: 20,
            agent: AgentId::GeminiCli,
        });
        identity.settle(before, true, false);
        assert_eq!(identity.current(false), Some(AgentId::GeminiCli));
        let before = identity.current(false);
        identity.run_ended();
        identity.settle(before, true, false);
        assert_eq!(identity.current(false), Some(AgentId::GeminiCli));
    }
}

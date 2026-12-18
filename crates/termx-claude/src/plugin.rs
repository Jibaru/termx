//! The files of the termx plugin, as termx writes them.
//!
//! The plugin lives in a local marketplace, a directory of termx:
//!
//! ```text
//! <plugin dir>/
//!   .claude-plugin/marketplace.json     the marketplace "termx", one plugin
//!   termx/
//!     .claude-plugin/plugin.json        the plugin "termx", with the version of termx
//!     hooks/hooks.json                  the hooks, which run bin/termx-cli-<hash> hook
//!     .mcp.json                         the MCP server "termx": bin/termx-cli-<hash> mcp
//!     skills/termx-config/SKILL.md      how to change the settings of termx
//!     skills/termx-sessions/SKILL.md    titling this session, watching others
//!     bin/termx-cli-<hash>[.exe]        a copy of termx-cli
//!     bin/termx                         `termx`, on the PATH of the Bash tool
//!     bin/termx.cmd                     the same, on Windows
//!     README.md
//! ```
//!
//! Claude Code puts the `bin/` of an enabled plugin on the `PATH` of its
//! Bash tool, and starts the servers of its `.mcp.json` on its own, with
//! `${CLAUDE_PLUGIN_ROOT}` for the plugin directory. The server is given the
//! variables of termx explicitly (`${TERMX_SOCKET:-}`...), so that it finds
//! termx whatever Claude Code passes on, and gets empty values (which mean
//! "outside termx") where they are not set.
//!
//! Claude Code loads a plugin of a local directory marketplace in place,
//! without copying it, so this directory is what runs. The hooks name the
//! copy of the hook sender by its absolute path, and run it without a shell
//! (the exec form of a hook command: `command` and `args`), so that a path
//! with spaces needs no quoting and no shell starts on any platform.
//!
//! The copy is named after a hash of its content. A hook that runs while
//! termx updates the plugin keeps its file (on Windows a running program
//! cannot be replaced), and the new hooks name the new file; the old one
//! is removed once it can be.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// The name of the marketplace, and of the plugin in it.
pub const NAME: &str = "termx";

/// How the plugin is named in `enabledPlugins`.
pub const PLUGIN_ID: &str = "termx@termx";

/// The manifest of the plugin, with `@VERSION@` for the version.
const PLUGIN_JSON: &str = include_str!("../../../plugin/.claude-plugin/plugin.json");

/// The hooks, with `@TERMX_CLI@` for the hook sender.
const HOOKS_JSON: &str = include_str!("../../../plugin/hooks/hooks.json");

/// What the plugin says about itself.
const README: &str = include_str!("../../../plugin/README.md");

/// The MCP server, with `@TERMX_CLI_NAME@` for the name of the copy of
/// termx-cli.
const MCP_JSON: &str = include_str!("../../../plugin/.mcp.json");

/// The skill that tells Claude how to configure termx.
const CONFIG_SKILL: &str = include_str!("../../../plugin/skills/termx-config/SKILL.md");

/// The skill that tells Claude to title its session, and how to watch
/// other sessions.
const SESSIONS_SKILL: &str = include_str!("../../../plugin/skills/termx-sessions/SKILL.md");

/// `termx` for the Bash tool, with `@TERMX_CLI_NAME@`.
const TERMX_SCRIPT: &str = include_str!("../../../plugin/bin/termx");

/// `termx` for Windows, with `@TERMX_CLI_NAME@`.
const TERMX_CMD: &str = include_str!("../../../plugin/bin/termx.cmd");

/// The name of the MCP server, in `.mcp.json`. Its tools are
/// `mcp__plugin_termx_termx__<tool>`.
pub const MCP_SERVER: &str = "termx";

/// The name of the skill about the configuration.
pub const SKILL: &str = "termx-config";

/// The name of the skill about sessions.
pub const SESSIONS_SKILL_NAME: &str = "termx-sessions";

/// The version written into the plugin: that of termx, and of the format of
/// its files, so that a change to the plugin alone also counts as a new
/// version.
#[must_use]
pub fn version() -> String {
    format!("{}+plugin.{}", env!("CARGO_PKG_VERSION"), FORMAT)
}

/// Raised whenever what termx writes in the plugin changes.
const FORMAT: u32 = 4;

/// One file of the plugin and what it holds.
pub struct PluginFile {
    /// Relative to the plugin directory.
    pub path: PathBuf,
    /// What it holds.
    pub content: Vec<u8>,
    /// Whether it is a program.
    pub executable: bool,
    /// Whether it is named after its content (the copy of termx-cli), so
    /// that a file of the same size is the same file: it is never
    /// rewritten, which a running program on Windows could not be.
    pub named_by_content: bool,
}

/// The name of the copy of the hook sender whose content is `binary`.
#[must_use]
pub fn sender_name(binary: &[u8]) -> String {
    let suffix = if cfg!(windows) { ".exe" } else { "" };
    format!("termx-cli-{:016x}{suffix}", fnv1a(binary))
}

/// The files of the plugin in `dir`, with `binary` as the hook sender.
#[must_use]
pub fn files(dir: &Path, binary: &[u8]) -> Vec<PluginFile> {
    let sender = Path::new(NAME).join("bin").join(sender_name(binary));
    let sender_path = dir.join(&sender);
    let hooks = HOOKS_JSON.replace(
        "\"@TERMX_CLI@\"",
        &serde_json::to_string(&sender_path.to_string_lossy()).unwrap_or_default(),
    );
    let manifest = PLUGIN_JSON.replace("@VERSION@", &version());
    let name = sender_name(binary);
    let bin = Path::new(NAME).join("bin");
    let marketplace = serde_json::json!({
        "name": NAME,
        "owner": { "name": "termx" },
        "metadata": {
            "description": "The Claude Code plugin of termx, written by termx on this machine."
        },
        "plugins": [{
            "name": NAME,
            "source": format!("./{NAME}"),
            "description": "Tells termx what each Claude Code session it hosts is doing, and lets Claude configure termx.",
            "version": version(),
            // On only where the settings say so: removing that member
            // turns it off, even if Claude Code kept a copy.
            "defaultEnabled": false,
        }],
    });
    let mut files = vec![
        PluginFile {
            path: Path::new(".claude-plugin").join("marketplace.json"),
            content: pretty(&marketplace).into_bytes(),
            executable: false,
            named_by_content: false,
        },
        PluginFile {
            path: Path::new(NAME).join(".claude-plugin").join("plugin.json"),
            content: manifest.into_bytes(),
            executable: false,
            named_by_content: false,
        },
        PluginFile {
            path: Path::new(NAME).join("hooks").join("hooks.json"),
            content: hooks.into_bytes(),
            executable: false,
            named_by_content: false,
        },
        PluginFile {
            path: Path::new(NAME).join("README.md"),
            content: README.as_bytes().to_vec(),
            executable: false,
            named_by_content: false,
        },
        PluginFile {
            path: Path::new(NAME).join(".mcp.json"),
            content: MCP_JSON.replace("@TERMX_CLI_NAME@", &name).into_bytes(),
            executable: false,
            named_by_content: false,
        },
        PluginFile {
            path: Path::new(NAME).join("skills").join(SKILL).join("SKILL.md"),
            content: CONFIG_SKILL.as_bytes().to_vec(),
            executable: false,
            named_by_content: false,
        },
        PluginFile {
            path: Path::new(NAME)
                .join("skills")
                .join(SESSIONS_SKILL_NAME)
                .join("SKILL.md"),
            content: SESSIONS_SKILL.as_bytes().to_vec(),
            executable: false,
            named_by_content: false,
        },
        PluginFile {
            path: bin.join("termx"),
            content: TERMX_SCRIPT.replace("@TERMX_CLI_NAME@", &name).into_bytes(),
            executable: true,
            named_by_content: false,
        },
    ];
    if cfg!(windows) {
        files.push(PluginFile {
            path: bin.join("termx.cmd"),
            content: TERMX_CMD.replace("@TERMX_CLI_NAME@", &name).into_bytes(),
            executable: false,
            named_by_content: false,
        });
    }
    // The copy of termx-cli last: the others name it.
    files.push(PluginFile {
        path: sender,
        content: binary.to_vec(),
        executable: true,
        named_by_content: true,
    });
    files
}

/// The events the hooks of the plugin are registered for.
#[must_use]
pub fn hooked_events() -> Vec<String> {
    serde_json::from_str::<Value>(HOOKS_JSON)
        .ok()
        .and_then(|hooks| {
            hooks["hooks"]
                .as_object()
                .map(|events| events.keys().cloned().collect())
        })
        .unwrap_or_default()
}

/// The version of the plugin installed in `dir`, if it has one.
#[must_use]
pub fn installed_version(dir: &Path) -> Option<String> {
    let manifest = std::fs::read(dir.join(NAME).join(".claude-plugin").join("plugin.json")).ok()?;
    let manifest: Value = serde_json::from_slice(&manifest).ok()?;
    manifest["version"].as_str().map(str::to_owned)
}

/// The copy of termx-cli the hooks of the plugin installed in `dir` run,
/// if they name one.
#[must_use]
pub fn installed_sender(dir: &Path) -> Option<PathBuf> {
    let hooks = std::fs::read(dir.join(NAME).join("hooks").join("hooks.json")).ok()?;
    let hooks: Value = serde_json::from_slice(&hooks).ok()?;
    hooks["hooks"]
        .as_object()?
        .values()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(|group| group["hooks"].as_array())
        .flatten()
        .find_map(|hook| hook["command"].as_str())
        .map(PathBuf::from)
}

fn pretty(value: &Value) -> String {
    let mut text = serde_json::to_string_pretty(value).unwrap_or_default();
    text.push('\n');
    text
}

/// [`fnv1a`] of `bytes`, as 16 hexadecimal digits.
pub(crate) fn hash(bytes: &[u8]) -> String {
    format!("{:016x}", fnv1a(bytes))
}

/// The 64-bit FNV-1a hash: enough to tell two builds of the hook sender
/// apart, and free of dependencies.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hooks_run_the_copy_of_the_sender_without_a_shell() {
        let dir = Path::new(if cfg!(windows) {
            r"C:\Users\A B\termx"
        } else {
            "/home/a b/termx"
        });
        let files = files(dir, b"binary");
        let hooks = files
            .iter()
            .find(|file| file.path.ends_with(Path::new("hooks").join("hooks.json")))
            .unwrap();
        let hooks: Value = serde_json::from_slice(&hooks.content).unwrap();
        let sender = dir.join(NAME).join("bin").join(sender_name(b"binary"));

        let events = hooks["hooks"].as_object().unwrap();
        assert!(events.len() >= 10);
        for (event, groups) in events {
            for group in groups.as_array().unwrap() {
                for hook in group["hooks"].as_array().unwrap() {
                    assert_eq!(hook["type"], "command", "{event}");
                    assert_eq!(
                        hook["command"],
                        sender.to_string_lossy().as_ref(),
                        "{event}"
                    );
                    assert_eq!(hook["args"], serde_json::json!(["hook"]), "{event}");
                    // Never blocks Claude Code, except to be sure the end
                    // of the session is delivered before it exits.
                    assert_eq!(
                        hook["async"].as_bool().unwrap_or(false),
                        event != "SessionEnd",
                        "{event}"
                    );
                }
            }
        }
        for event in [
            "SessionStart",
            "SessionEnd",
            "UserPromptSubmit",
            "PreToolUse",
            "PostToolUse",
            "PermissionRequest",
            "Notification",
            "Stop",
            "StopFailure",
            "SubagentStop",
        ] {
            assert!(events.contains_key(event), "{event} is not hooked");
        }
    }

    #[test]
    fn the_manifests_name_the_plugin_and_its_version() {
        let files = files(Path::new("/x"), b"binary");
        let json = |end: &str| -> Value {
            let file = files.iter().find(|file| file.path.ends_with(end)).unwrap();
            serde_json::from_slice(&file.content).unwrap()
        };
        let marketplace = json("marketplace.json");
        assert_eq!(marketplace["name"], NAME);
        assert_eq!(marketplace["plugins"][0]["name"], NAME);
        assert_eq!(marketplace["plugins"][0]["source"], "./termx");
        let manifest = json("plugin.json");
        assert_eq!(manifest["name"], NAME);
        assert_eq!(manifest["version"], version());
        assert_eq!(manifest["defaultEnabled"], false);
        assert_eq!(marketplace["plugins"][0]["defaultEnabled"], false);
        assert!(files.iter().any(|file| file.executable));
    }

    #[test]
    fn the_skills_have_the_front_matter_claude_code_reads() {
        for (name, mentions) in [
            (SKILL, "set_config"),
            (SESSIONS_SKILL_NAME, "rename_session"),
        ] {
            check_skill(name, mentions);
        }
    }

    fn check_skill(name: &str, mentions: &str) {
        let files = files(Path::new("/x"), b"binary");
        let skill = files
            .iter()
            .find(|file| {
                file.path
                    .ends_with(Path::new("skills").join(name).join("SKILL.md"))
            })
            .unwrap();
        let text = std::str::from_utf8(&skill.content).unwrap();
        // The front matter is read only when `---` is the first line.
        let rest = text.strip_prefix("---\n").unwrap();
        let (front, body) = rest.split_once("\n---\n").unwrap();
        let mut fields = std::collections::BTreeMap::new();
        for line in front.lines() {
            let (key, value) = line.split_once(": ").unwrap();
            assert!(fields.insert(key, value).is_none(), "{key} twice");
        }
        assert_eq!(fields["name"], name);
        // Listed with `when_to_use` in at most 1,536 characters.
        let listed = fields["description"].len() + fields["when_to_use"].len();
        assert!(listed < 1536, "{listed}");
        for tool in fields["allowed-tools"].split(' ') {
            assert!(
                tool.starts_with(&format!("mcp__plugin_{NAME}_{MCP_SERVER}__")),
                "{tool}"
            );
        }
        for key in fields.keys() {
            assert!(
                ["name", "description", "when_to_use", "allowed-tools"].contains(key),
                "{key}"
            );
        }
        // Under 500 lines, and no angle brackets (shown escaped).
        assert!(text.lines().count() < 500);
        assert!(!front.contains('<') && !front.contains('>'));
        assert!(body.contains(mentions));
    }

    #[test]
    fn the_mcp_server_runs_the_copy_of_termx_cli_from_the_plugin_root() {
        let files = files(Path::new("/x"), b"binary");
        let mcp = files
            .iter()
            .find(|file| file.path.ends_with(".mcp.json"))
            .unwrap();
        let mcp: Value = serde_json::from_slice(&mcp.content).unwrap();
        let server = &mcp["mcpServers"][MCP_SERVER];
        assert_eq!(
            server["command"],
            format!("${{CLAUDE_PLUGIN_ROOT}}/bin/{}", sender_name(b"binary"))
        );
        for variable in termx_protocol::ENV_VARIABLES {
            assert_eq!(server["env"][variable], format!("${{{variable}:-}}"));
        }
        // Only the copy of termx-cli is compared by size.
        assert_eq!(files.iter().filter(|file| file.named_by_content).count(), 1);
    }

    #[test]
    fn senders_with_different_content_have_different_names() {
        assert_ne!(sender_name(b"one"), sender_name(b"two"));
        assert_eq!(sender_name(b"one"), sender_name(b"one"));
    }
}

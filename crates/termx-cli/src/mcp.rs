//! The MCP server of termx: `termx-cli mcp`, which Claude Code starts
//! through the termx plugin (its `.mcp.json`), one per Claude Code session.
//!
//! It speaks JSON-RPC 2.0 on its standard input and output, one message
//! per line (the stdio transport of MCP), and serves both eras of the
//! protocol: the `initialize` handshake of the versions up to
//! [`LEGACY_VERSIONS`]`[0]`, and the per-request metadata of
//! [`MODERN_VERSION`] (`server/discover`). It writes nothing else on its
//! standard output, and nothing at all on its standard error.
//!
//! Every tool goes through the socket of the termx the session runs in,
//! as `termx` does. Outside termx (no ticket in the environment) the tools
//! are listed all the same and each call answers that it only works
//! inside termx. No tool returns what a terminal printed, the content of a
//! file or a secret.

use std::io::{self, BufRead, Write};

use serde_json::{Map, Value, json};
use termx_protocol::Op;
use termx_protocol::control::{
    ConfigChange, ConfigPatch, ConfigValue, Keybindings, MAX_PATCHES, Schema, SessionCreated,
    SessionKind, Sessions, ThemePreview, Themes,
};

use crate::commands::describe_problem;
use crate::connect::{self, Failure};

/// The modern version of MCP this server speaks.
pub const MODERN_VERSION: &str = "2026-07-28";

/// The versions with an `initialize` handshake this server speaks, newest
/// first.
pub const LEGACY_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// The longest message read; longer ones are answered with a parse error.
const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;

/// The `_meta` key of the protocol version of a modern request.
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";

/// What Claude sees about the server before it looks up a tool.
pub const INSTRUCTIONS: &str = "termx is the terminal emulator this Claude Code session runs in. \
Use these tools when the user asks to change how termx looks or behaves (font, size, theme, colours, \
key bindings, notifications, other settings of termx), to open a termx session, to show a file in the \
termx preview pane, or to send a desktop notification through termx. Read get_config (and \
get_config_schema for an unfamiliar key) before changing anything; change only keys the schema has; \
tell the user what changed and offer to put it back. They only work inside termx.";

/// Serves MCP on `input` and `output` until `input` ends. `env` reads the
/// environment.
///
/// # Errors
///
/// When `output` cannot be written.
pub fn serve(
    input: impl BufRead,
    mut output: impl Write,
    env: &dyn Fn(&str) -> Option<String>,
) -> io::Result<()> {
    let mut input = input;
    let mut line = Vec::new();
    loop {
        // One message, kept only while it is within MAX_LINE_BYTES: past it
        // the rest of the line is read through the buffer of `input` and
        // dropped, never kept.
        line.clear();
        let mut too_long = false;
        let mut ended = false;
        loop {
            let available = input.fill_buf()?;
            if available.is_empty() {
                ended = true;
                break;
            }
            let (taken, found) = match available.iter().position(|b| *b == b'\n') {
                Some(at) => (at + 1, true),
                None => (available.len(), false),
            };
            if !too_long {
                if line.len() + taken > MAX_LINE_BYTES + 1 {
                    too_long = true;
                    line = Vec::new();
                } else {
                    line.extend_from_slice(&available[..taken]);
                }
            }
            input.consume(taken);
            if found {
                break;
            }
        }
        if ended && line.is_empty() && !too_long {
            return Ok(());
        }
        let answer = if too_long {
            Some(error(Value::Null, -32700, "the message is too long", None))
        } else {
            let text = String::from_utf8_lossy(&line);
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            handle(text, env)
        };
        if let Some(answer) = answer {
            let mut bytes = serde_json::to_vec(&answer).unwrap_or_default();
            bytes.push(b'\n');
            output.write_all(&bytes)?;
            output.flush()?;
        }
    }
}

/// The answer to one message, `None` for a notification.
#[must_use]
pub fn handle(text: &str, env: &dyn Fn(&str) -> Option<String>) -> Option<Value> {
    let Ok(message) = serde_json::from_str::<Value>(text) else {
        return Some(error(Value::Null, -32700, "not JSON", None));
    };
    if message.is_array() {
        return Some(error(
            Value::Null,
            -32600,
            "batches are not supported",
            None,
        ));
    }
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        // A response to nothing this server asked: ignored.
        return message
            .get("id")
            .is_none()
            .then(|| error(Value::Null, -32600, "not a request", None))
            .filter(|_| message.get("result").is_none() && message.get("error").is_none());
    };
    // A notification (`notifications/initialized`, `.../cancelled`) needs
    // no answer.
    let id = message.get("id").cloned()?;
    // JSON-RPC: a string or a number; MCP: never null. A whole number only.
    if !(id.is_string() || id.is_i64() || id.is_u64()) {
        return Some(error(
            Value::Null,
            -32600,
            "the id of a request is a string or an integer",
            None,
        ));
    }
    let params = message.get("params").cloned().unwrap_or(json!({}));
    let modern = params
        .get("_meta")
        .and_then(|meta| meta.get(VERSION_KEY))
        .and_then(Value::as_str)
        .map(str::to_owned);
    if let Some(requested) = &modern
        && requested != MODERN_VERSION
    {
        return Some(error(
            id,
            -32022,
            "Unsupported protocol version",
            Some(json!({ "supported": supported(), "requested": requested })),
        ));
    }
    let result = match method {
        "initialize" => {
            let requested = params.get("protocolVersion").and_then(Value::as_str);
            let version = requested
                .filter(|v| LEGACY_VERSIONS.contains(v))
                .unwrap_or(LEGACY_VERSIONS[0]);
            Ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": server_info(),
                "instructions": INSTRUCTIONS,
            }))
        }
        "server/discover" => Ok(json!({
            "supportedVersions": supported(),
            "capabilities": { "tools": { "listChanged": false } },
            "_meta": { "io.modelcontextprotocol/serverInfo": server_info() },
            "instructions": INSTRUCTIONS,
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools() })),
        "tools/call" => call(&params, env),
        _ => Err((-32601, format!("unknown method {method}"))),
    };
    Some(match result {
        Ok(mut result) => {
            if modern.is_some()
                && let Some(object) = result.as_object_mut()
            {
                object.insert("resultType".to_owned(), json!("complete"));
            }
            json!({ "jsonrpc": "2.0", "id": id, "result": result })
        }
        Err((code, message)) => error(id, code, &message, None),
    })
}

fn supported() -> Vec<&'static str> {
    let mut versions = vec![MODERN_VERSION];
    versions.extend_from_slice(LEGACY_VERSIONS);
    versions
}

fn server_info() -> Value {
    json!({ "name": "termx", "title": "termx", "version": env!("CARGO_PKG_VERSION") })
}

fn error(id: Value, code: i64, message: &str, data: Option<Value>) -> Value {
    let mut error = json!({ "code": code, "message": message });
    if let Some(data) = data {
        error["data"] = data;
    }
    json!({ "jsonrpc": "2.0", "id": id, "error": error })
}

/// How a tool behaves, for its MCP annotations.
#[derive(Clone, Copy)]
struct Hints {
    read_only: bool,
    /// It may replace or remove what is there (not only add).
    destructive: bool,
    /// Calling it again with the same arguments does nothing more.
    idempotent: bool,
    /// It reaches beyond termx's own state: a new Claude Code session, a
    /// notification of the system.
    open_world: bool,
}

const READ: Hints = Hints {
    read_only: true,
    destructive: false,
    idempotent: true,
    open_world: false,
};

/// A tool for `tools/list`.
fn tool(
    name: &str,
    title: &str,
    description: &str,
    properties: Value,
    required: &[&str],
    hints: Hints,
) -> Value {
    let mut schema =
        json!({ "type": "object", "properties": properties, "additionalProperties": false });
    if !required.is_empty() {
        schema["required"] = json!(required);
    }
    let annotations = if hints.read_only {
        json!({ "readOnlyHint": true, "openWorldHint": hints.open_world })
    } else {
        json!({
            "readOnlyHint": false,
            "destructiveHint": hints.destructive,
            "idempotentHint": hints.idempotent,
            "openWorldHint": hints.open_world,
        })
    };
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": schema,
        "annotations": annotations,
    })
}

/// Every tool, in a fixed order.
#[must_use]
pub fn tools() -> Vec<Value> {
    let any_value = json!({
        "type": ["string", "number", "integer", "boolean", "array", "object", "null"],
        "description": "The new value as JSON: a number (16), a string (\"Solarized Light\"), a boolean (false), a list. null removes the key from the file, which gives it its default back."
    });
    let mut schema_tool = tool(
        "get_config_schema",
        "Get the termx configuration schema",
        "Returns the JSON Schema (draft 2020-12) of termx's config.toml: every key, its type, allowed values, default and description. Read it before setting a key you have not seen in get_config, to find the right key and a valid value. Large: call it once per task.",
        json!({}),
        &[],
        READ,
    );
    schema_tool["_meta"] = json!({ "anthropic/maxResultSizeChars": 200_000 });
    vec![
        tool(
            "get_config",
            "Read the termx configuration",
            "Returns the termx configuration in effect (file values merged with defaults), or one dotted key (\"font.size\") or table (\"font\") of it, whether the file sets it, the path of config.toml, and any problems in the file (while it has errors, its last good version stays in effect). Call this before changing anything, to know the current value to report and to restore.",
            json!({ "key": { "type": "string", "description": "A dotted key such as \"font.size\" or a table such as \"font\". Omit for the whole configuration." } }),
            &[],
            READ,
        ),
        schema_tool,
        tool(
            "set_config",
            "Change the termx configuration",
            "Changes keys of termx's config.toml. All changes are validated against the schema first and applied together or not at all; on success termx reloads at once (no restart) and the result lists each key's value before and after, plus warnings. The file keeps its comments and order. Only use keys from get_config or get_config_schema; never invent keys. Settings only the user may change are refused with requiresUser: shell.*, editor.* (programs termx runs), version and log.*; when refused, ask the user to change it in termx Settings instead of trying another way. Use dry_run to check first when unsure. Tell the user what changed, and offer to restore the previous values (set them back, or set null to return to the default). Example: changes=[{\"key\":\"font.size\",\"value\":16}]. For themes prefer set_theme, for keys set_keybinding.",
            json!({
                "changes": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": MAX_PATCHES,
                    "description": "The keys to change, applied in order.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "key": { "type": "string", "description": "A dotted key, e.g. \"font.size\"." },
                            "value": any_value,
                        },
                        "required": ["key", "value"],
                        "additionalProperties": false
                    }
                },
                "dry_run": { "type": "boolean", "description": "Only report what would change; write nothing." }
            }),
            &["changes"],
            Hints {
                read_only: false,
                destructive: true,
                idempotent: true,
                open_world: false,
            },
        ),
        tool(
            "list_themes",
            "List the termx themes",
            "Lists the themes termx has (built in and the user's), with their appearance (light or dark) when known, and which one is current. Use the exact name with preview_theme or set_theme.",
            json!({}),
            &[],
            READ,
        ),
        tool(
            "preview_theme",
            "Preview a termx theme",
            "Shows a theme in the termx window for a while without saving it, so the user can look at it; it goes back on its own after `seconds` (default 20, at most 120). Ask the user, then call end_theme_preview with keep=true to save it or keep=false to go back now. One preview at a time; a new one replaces the previous.",
            json!({
                "name": { "type": "string", "description": "The theme, as list_themes names it." },
                "seconds": { "type": "integer", "minimum": 1, "maximum": 120, "description": "How long to show it before going back." }
            }),
            &["name"],
            Hints {
                read_only: false,
                destructive: false,
                idempotent: true,
                open_world: false,
            },
        ),
        tool(
            "end_theme_preview",
            "End the theme preview",
            "Ends the preview started by preview_theme: keep=true saves the previewed theme to the configuration (like set_theme), keep=false goes back to the theme of the configuration. Fails if no preview is running (it may have ended on its own).",
            json!({ "keep": { "type": "boolean", "description": "Save the previewed theme." } }),
            &["keep"],
            Hints {
                read_only: false,
                destructive: true,
                idempotent: false,
                open_world: false,
            },
        ),
        tool(
            "set_theme",
            "Set the termx theme",
            "Saves a theme in termx's configuration; the window switches at once. Use a name from list_themes. Returns the change (previous theme included, to offer a way back).",
            json!({ "name": { "type": "string", "description": "The theme, as list_themes names it." } }),
            &["name"],
            Hints {
                read_only: false,
                destructive: true,
                idempotent: true,
                open_world: false,
            },
        ),
        tool(
            "list_keybindings",
            "List the termx key bindings",
            "Lists the actions of termx that can be bound, each with its current key, its default key and what it does, plus the reserved keys that cannot be bound because programs in the terminal need them (Ctrl+C, Escape...).",
            json!({}),
            &[],
            READ,
        ),
        tool(
            "set_keybinding",
            "Set a termx key binding",
            "Binds a key chord to a termx action, or gives the action its default back (key null); \"none\" removes its key. Chords are modifiers and a key joined by + (\"cmd+shift+t\" on macOS, \"ctrl+shift+t\" on Windows and Linux, \"alt+cmd+left\", \"f2\"). Keys that programs in the terminal need (Ctrl+C, Ctrl+R, Alt+B, Escape, plain letters) are refused with the reason. Use the action names of list_keybindings; if no action does what the user wants, say so. Example: action=\"new_session\", key=\"cmd+t\".",
            json!({
                "action": { "type": "string", "description": "The action, as list_keybindings names it." },
                "key": { "type": ["string", "null"], "description": "The key, e.g. \"Cmd+Shift+K\"; null for the default." }
            }),
            &["action", "key"],
            Hints {
                read_only: false,
                destructive: true,
                idempotent: true,
                open_world: false,
            },
        ),
        tool(
            "list_sessions",
            "List the termx sessions",
            "Lists the sessions of termx in sidebar order: identifier, title, kind (claude, shell, background), state (dormant, starting, running, exited), what Claude Code is doing in it when known, folder and project, whether a pane shows it, and which one is this session (caller). Never what a terminal printed or the command line of a session.",
            json!({}),
            &[],
            READ,
        ),
        tool(
            "open_session",
            "Open a termx session",
            "Opens a new termx session in a folder and shows it in the focused pane: Claude Code, or the user's shell. It never runs a command of yours: to start a program (a dev server, a watcher), ask the user to open it from termx (New session, Background command). The folder defaults to this session's folder; a relative folder is taken from there. Only do this when the user asks for a new session.",
            json!({
                "kind": { "type": "string", "enum": ["claude", "shell"], "description": "What it runs." },
                "cwd": { "type": "string", "description": "Its folder: absolute, relative to this session's folder, or starting with ~." },
                "name": { "type": "string", "description": "A name for it in the sidebar." }
            }),
            &["kind"],
            Hints {
                read_only: false,
                destructive: false,
                idempotent: false,
                open_world: true,
            },
        ),
        tool(
            "open_preview",
            "Show a file in the termx preview pane",
            "Shows a file to the user in termx's preview pane, next to this session, scrolled to a line. Nothing of the file is returned to you. A file outside the project (or a secret such as ~/.ssh) is not shown: termx shows those only on a click of the user. Paths are absolute, relative to this session's folder, or start with ~. Example: path=\"src/main.rs\", line=42.",
            json!({
                "path": { "type": "string", "description": "The file." },
                "line": { "type": "integer", "minimum": 1, "description": "The line to show." },
                "column": { "type": "integer", "minimum": 1, "description": "The column." }
            }),
            &["path"],
            Hints {
                read_only: false,
                destructive: false,
                idempotent: false,
                open_world: false,
            },
        ),
        tool(
            "notify",
            "Send a notification through termx",
            "Shows a desktop notification from termx; clicking it brings the user to this session. Title at most 120 characters on one line, body at most 500. Its title always starts with \"termx · <this session>:\", links are not clickable (a click only shows this session), and invisible or right-to-left characters are removed. Rate limited: 2 at once per session, then one a minute; refused when the user turned notifications off. Use it for things the user asked to be told about, such as a long task finishing.",
            json!({
                "title": { "type": "string", "description": "One line." },
                "body": { "type": "string", "description": "The text under it." }
            }),
            &["title"],
            Hints {
                read_only: false,
                destructive: false,
                idempotent: false,
                open_world: true,
            },
        ),
    ]
}

/// Carries out `tools/call`.
fn call(params: &Value, env: &dyn Fn(&str) -> Option<String>) -> Result<Value, (i64, String)> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or((-32602, "tools/call needs a name".to_owned()))?;
    let empty = Map::new();
    let arguments = match params.get("arguments") {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(arguments)) => arguments,
        Some(_) => return Err((-32602, "the arguments of a tool are an object".to_owned())),
    };
    let tools = tools();
    let Some(tool) = tools
        .iter()
        .find(|tool| tool["name"].as_str() == Some(name))
    else {
        return Err((-32602, format!("Unknown tool: {name}")));
    };
    // `additionalProperties: false`: an argument the schema does not name
    // is refused, never ignored.
    if let Some(properties) = tool["inputSchema"]["properties"].as_object()
        && let Some(unknown) = arguments.keys().find(|key| !properties.contains_key(*key))
    {
        let known: Vec<&str> = properties.keys().map(String::as_str).collect();
        return Ok(json!({
            "content": [{ "type": "text", "text": format!(
                "{name} takes no argument `{unknown}`: it takes {}",
                if known.is_empty() { "none".to_owned() } else { known.join(", ") }
            ) }],
            "isError": true,
        }));
    }
    Ok(match run_tool(name, arguments, env) {
        Ok((text, structured)) => json!({
            "content": [{ "type": "text", "text": text }],
            "structuredContent": structured,
            "isError": false,
        }),
        Err(message) => json!({
            "content": [{ "type": "text", "text": message }],
            "isError": true,
        }),
    })
}

type ToolResult = Result<(String, Value), String>;

fn text_arg(arguments: &Map<String, Value>, name: &str) -> Result<Option<String>, String> {
    match arguments.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("`{name}` must be a string")),
    }
}

fn required_text(arguments: &Map<String, Value>, name: &str) -> Result<String, String> {
    text_arg(arguments, name)?.ok_or_else(|| format!("`{name}` is required"))
}

fn number_arg(arguments: &Map<String, Value>, name: &str) -> Result<Option<u32>, String> {
    match arguments.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .map(Some)
            .ok_or_else(|| format!("`{name}` must be a whole number")),
    }
}

fn bool_arg(arguments: &Map<String, Value>, name: &str) -> Result<Option<bool>, String> {
    match arguments.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(format!("`{name}` must be true or false")),
    }
}

/// Asks termx `op` and reads its result as a `T`.
fn ask<T: serde::de::DeserializeOwned>(
    env: &dyn Fn(&str) -> Option<String>,
    op: Op,
) -> Result<(T, Value), String> {
    let response = connect::ask(&env, op).map_err(|failure| describe_failure(&failure))?;
    let value = response.result.clone().unwrap_or(json!({}));
    let typed = response
        .result_as::<T>()
        .map_err(|_| "termx answered something this tool does not understand".to_owned())?;
    Ok((typed, value))
}

fn describe_failure(failure: &Failure) -> String {
    let mut message = match failure {
        Failure::OutsideTermx => format!("termx tools are unavailable: {}", connect::OUTSIDE_TERMX),
        Failure::Refused(error) if error.kind == termx_protocol::ErrorKind::RequiresUser => {
            format!(
                "termx refused this change (requiresUser): {}. Only the user may change this setting. Ask the user to change it themselves in termx Settings (or in config.toml), and tell them why. Do not edit config.toml, run termx, or use any other tool to change it.",
                error.message
            )
        }
        other => format!("{} ({})", other.message(), other.kind()),
    };
    if let Failure::Refused(error) = failure
        && let Some(details) = &error.details
        && let Ok(problems) =
            serde_json::from_value::<Vec<termx_protocol::control::Problem>>(details.clone())
    {
        for problem in problems {
            message.push_str("\n- ");
            message.push_str(&describe_problem(&problem));
        }
    }
    message
}

fn describe_change(change: &ConfigChange) -> String {
    if change.diff.is_empty() {
        return "Nothing changes: the configuration already has these values.".to_owned();
    }
    let mut text = if change.applied {
        format!("Saved to {}; termx applied it:", change.path)
    } else {
        "Would change (dry run, nothing written):".to_owned()
    };
    for entry in &change.diff {
        text.push_str(&format!(
            "\n- {}: {} -> {}",
            entry.key,
            entry
                .before
                .as_ref()
                .map_or("(none)".to_owned(), Value::to_string),
            entry
                .after
                .as_ref()
                .map_or("(none)".to_owned(), Value::to_string),
        ));
    }
    for warning in &change.warnings {
        text.push_str(&format!("\nWarning: {warning}"));
    }
    text
}

fn run_tool(
    name: &str,
    arguments: &Map<String, Value>,
    env: &dyn Fn(&str) -> Option<String>,
) -> ToolResult {
    match name {
        "get_config" => {
            let (value, json) = ask::<ConfigValue>(
                env,
                Op::ConfigGet {
                    key: text_arg(arguments, "key")?,
                },
            )?;
            let mut text = format!(
                "{} = {}\n(file: {}{})",
                value.key.as_deref().unwrap_or("configuration"),
                serde_json::to_string_pretty(&value.value).unwrap_or_default(),
                value.path,
                if value.key.is_some() && !value.set_in_file {
                    "; this is the default"
                } else {
                    ""
                }
            );
            for problem in &value.problems {
                text.push_str(&format!(
                    "\nProblem in the file: {}",
                    describe_problem(problem)
                ));
            }
            Ok((text, json))
        }
        "get_config_schema" => {
            let (schema, json) = ask::<Schema>(env, Op::ConfigSchema)?;
            Ok((
                serde_json::to_string(&schema.schema).unwrap_or_default(),
                json,
            ))
        }
        "set_config" => {
            let changes = arguments
                .get("changes")
                .and_then(Value::as_array)
                .ok_or("`changes` is required: a list of {key, value}")?;
            let mut patches = Vec::new();
            if changes.is_empty() || changes.len() > MAX_PATCHES {
                return Err(format!("`changes` holds 1 to {MAX_PATCHES} changes"));
            }
            for change in changes {
                if let Some(extra) = change
                    .as_object()
                    .and_then(|change| change.keys().find(|k| *k != "key" && *k != "value"))
                {
                    return Err(format!(
                        "a change has `key` and `value` only, not `{extra}`"
                    ));
                }
                let key = change
                    .get("key")
                    .and_then(Value::as_str)
                    .ok_or("each change needs a `key` string")?;
                if change.get("value").is_none() {
                    return Err(format!(
                        "the change of {key} needs a `value` (null to remove it)"
                    ));
                }
                let value = change
                    .get("value")
                    .cloned()
                    .filter(|value| !value.is_null());
                patches.push(ConfigPatch {
                    key: key.to_owned(),
                    value,
                });
            }
            let dry_run = bool_arg(arguments, "dry_run")?.unwrap_or(false);
            let (change, json) = ask::<ConfigChange>(env, Op::ConfigSet { patches, dry_run })?;
            Ok((describe_change(&change), json))
        }
        "list_themes" => {
            let (themes, json) = ask::<Themes>(env, Op::ThemeList)?;
            let text = themes
                .themes
                .iter()
                .map(|theme| {
                    format!(
                        "- {}{}{}",
                        theme.name,
                        theme
                            .appearance
                            .as_ref()
                            .map(|a| format!(" ({a})"))
                            .unwrap_or_default(),
                        if theme.current { " [current]" } else { "" }
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            Ok((text, json))
        }
        "preview_theme" => {
            let (preview, json) = ask::<ThemePreview>(
                env,
                Op::ThemePreview {
                    name: required_text(arguments, "name")?,
                    seconds: number_arg(arguments, "seconds")?,
                },
            )?;
            Ok((
                format!(
                    "termx now shows {} and goes back on its own in {} s. Ask the user, then call end_theme_preview (keep=true to save it).",
                    preview.name, preview.reverts_in_seconds
                ),
                json,
            ))
        }
        "end_theme_preview" => {
            let keep = bool_arg(arguments, "keep")?.ok_or("`keep` is required")?;
            if keep {
                let (change, json) = ask::<ConfigChange>(env, Op::ThemePreviewEnd { keep })?;
                Ok((describe_change(&change), json))
            } else {
                let (_, json) = ask::<Value>(env, Op::ThemePreviewEnd { keep })?;
                Ok(("Back to the theme of the configuration.".to_owned(), json))
            }
        }
        "set_theme" => {
            let (change, json) = ask::<ConfigChange>(
                env,
                Op::ThemeSet {
                    name: required_text(arguments, "name")?,
                },
            )?;
            Ok((describe_change(&change), json))
        }
        "list_keybindings" => {
            let (bindings, json) = ask::<Keybindings>(env, Op::KeybindingList)?;
            let mut text = bindings
                .bindings
                .iter()
                .map(|binding| {
                    format!(
                        "- {}: {} (default {}){}",
                        binding.action,
                        binding.key.as_deref().unwrap_or("none"),
                        binding.default_key.as_deref().unwrap_or("none"),
                        binding
                            .description
                            .as_ref()
                            .map(|d| format!(" - {d}"))
                            .unwrap_or_default()
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            text.push_str(&format!(
                "\nReserved (cannot be bound): {}",
                bindings.reserved.join(", ")
            ));
            Ok((text, json))
        }
        "set_keybinding" => {
            let (change, json) = ask::<ConfigChange>(
                env,
                Op::KeybindingSet {
                    action: required_text(arguments, "action")?,
                    key: text_arg(arguments, "key")?,
                },
            )?;
            Ok((describe_change(&change), json))
        }
        "list_sessions" => {
            let (sessions, json) = ask::<Sessions>(env, Op::SessionList)?;
            let text = sessions
                .sessions
                .iter()
                .map(|s| {
                    format!(
                        "- {} \"{}\" {} {}{} in {}{}{}",
                        s.id,
                        s.title,
                        s.kind.as_str(),
                        s.status,
                        s.agent
                            .as_ref()
                            .map(|a| format!(" ({a})"))
                            .unwrap_or_default(),
                        s.folder,
                        if s.shown { ", shown" } else { "" },
                        if s.caller { ", this session" } else { "" },
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            Ok((
                if text.is_empty() {
                    "No sessions.".to_owned()
                } else {
                    text
                },
                json,
            ))
        }
        "open_session" => {
            let kind =
                match required_text(arguments, "kind")?.as_str() {
                    "claude" => SessionKind::Claude,
                    "shell" => SessionKind::Shell,
                    _ => return Err(
                        "`kind` is claude or shell: starting a program needs the user, from termx"
                            .to_owned(),
                    ),
                };
            let (created, json) = ask::<SessionCreated>(
                env,
                Op::SessionNew {
                    kind,
                    cwd: text_arg(arguments, "cwd")?,
                    command: None,
                    name: text_arg(arguments, "name")?,
                },
            )?;
            Ok((
                format!(
                    "Opened {} \"{}\" in {}, shown in the focused pane.",
                    created.session.id, created.session.title, created.session.folder
                ),
                json,
            ))
        }
        "open_preview" => {
            let path = required_text(arguments, "path")?;
            let (opened, json) = ask::<termx_protocol::control::OpenedPreview>(
                env,
                Op::Open {
                    path,
                    line: number_arg(arguments, "line")?,
                    column: number_arg(arguments, "column")?,
                },
            )?;
            let text = if opened.outside {
                format!(
                    "{} is outside the project, so termx did not show it: such a file is shown only when the user clicks it. Tell the user where it is if they want to see it.",
                    opened.display_path
                )
            } else {
                format!("termx shows {} in its preview pane.", opened.display_path)
            };
            Ok((text, json))
        }
        "notify" => {
            let (_, json) = ask::<Value>(
                env,
                Op::Notify {
                    title: required_text(arguments, "title")?,
                    body: text_arg(arguments, "body")?,
                },
            )?;
            Ok(("Notification sent.".to_owned(), json))
        }
        _ => Err(format!("unknown tool {name}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outside(_: &str) -> Option<String> {
        None
    }

    fn request(method: &str, params: Value) -> String {
        json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string()
    }

    #[test]
    fn the_handshake_picks_a_version_both_speak() {
        let answer = handle(
            &request("initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"} })),
            &outside,
        )
        .unwrap();
        assert_eq!(answer["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(answer["result"]["serverInfo"]["name"], "termx");
        assert!(answer["result"]["capabilities"]["tools"].is_object());

        let newer = handle(
            &request("initialize", json!({ "protocolVersion": "2099-01-01" })),
            &outside,
        )
        .unwrap();
        assert_eq!(newer["result"]["protocolVersion"], LEGACY_VERSIONS[0]);
    }

    #[test]
    fn modern_requests_are_served_and_unknown_versions_refused() {
        let meta = |version: &str| json!({ "_meta": { VERSION_KEY: version } });
        let discover = handle(&request("server/discover", meta(MODERN_VERSION)), &outside).unwrap();
        assert_eq!(discover["result"]["resultType"], "complete");
        assert!(
            discover["result"]["supportedVersions"]
                .as_array()
                .unwrap()
                .contains(&json!(MODERN_VERSION))
        );

        let list = handle(&request("tools/list", meta(MODERN_VERSION)), &outside).unwrap();
        assert_eq!(list["result"]["resultType"], "complete");

        let refused = handle(&request("tools/list", meta("1900-01-01")), &outside).unwrap();
        assert_eq!(refused["error"]["code"], -32022);
        assert_eq!(refused["error"]["data"]["requested"], "1900-01-01");
    }

    #[test]
    fn notifications_get_no_answer_and_garbage_a_parse_error() {
        assert!(
            handle(
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                &outside
            )
            .is_none()
        );
        assert_eq!(handle("{", &outside).unwrap()["error"]["code"], -32700);
        assert_eq!(
            handle(&request("fly", json!({})), &outside).unwrap()["error"]["code"],
            -32601
        );
    }

    #[test]
    fn every_tool_has_a_valid_object_schema_and_a_description() {
        let tools = tools();
        assert_eq!(tools.len(), 13);
        let mut names = std::collections::BTreeSet::new();
        for tool in &tools {
            let name = tool["name"].as_str().unwrap();
            assert!(names.insert(name.to_owned()), "{name} twice");
            assert!(name.len() <= 64 && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
            let description = tool["description"].as_str().unwrap();
            assert!(description.len() > 80 && description.len() < 2048, "{name}");
            assert_eq!(tool["inputSchema"]["type"], "object", "{name}");
            for required in tool["inputSchema"]["required"]
                .as_array()
                .into_iter()
                .flatten()
            {
                assert!(
                    tool["inputSchema"]["properties"]
                        .get(required.as_str().unwrap())
                        .is_some(),
                    "{name}"
                );
            }
        }
        assert!(INSTRUCTIONS.len() < 4096);
    }

    #[test]
    fn ids_are_strings_or_integers() {
        let with_id = |id: Value| {
            handle(
                &json!({ "jsonrpc": "2.0", "id": id, "method": "ping" }).to_string(),
                &outside,
            )
            .unwrap()
        };
        assert!(with_id(json!(7))["result"].is_object());
        assert!(with_id(json!("a"))["result"].is_object());
        for bad in [
            json!(null),
            json!(1.5),
            json!({"x": 1}),
            json!([1]),
            json!(true),
        ] {
            let answer = with_id(bad.clone());
            assert_eq!(answer["error"]["code"], -32600, "{bad}");
            assert_eq!(answer["id"], Value::Null, "{bad}");
        }
    }

    #[test]
    fn arguments_the_schema_does_not_name_are_refused() {
        let call = |arguments: Value| {
            handle(
                &request(
                    "tools/call",
                    json!({ "name": "open_session", "arguments": arguments }),
                ),
                &outside,
            )
            .unwrap()
        };

        let extra = call(json!({ "kind": "shell", "command": "sh" }));
        assert_eq!(extra["result"]["isError"], true);
        assert!(
            extra["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("no argument `command`"),
            "{extra}"
        );
        assert_eq!(call(json!("shell"))["error"]["code"], -32602);
        let change = handle(
            &request(
                "tools/call",
                json!({ "name": "set_config", "arguments": { "changes": [{ "key": "font.size", "value": 1, "op": "x" }] } }),
            ),
            &outside,
        )
        .unwrap();
        assert!(
            change["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("not `op`"),
            "{change}"
        );
    }

    #[test]
    fn a_line_too_long_is_dropped_without_being_kept_and_the_next_one_answered() {
        let mut input = vec![b'x'; MAX_LINE_BYTES * 2];
        input.push(b'\n');
        input.extend_from_slice(request("ping", json!({})).as_bytes());
        input.push(b'\n');
        let mut output = Vec::new();

        serve(
            std::io::BufReader::with_capacity(8192, &input[..]),
            &mut output,
            &outside,
        )
        .unwrap();

        let answers: Vec<Value> = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(answers.len(), 2);
        assert_eq!(answers[0]["error"]["code"], -32700);
        assert!(answers[1]["result"].is_object());
    }

    #[test]
    fn annotations_say_what_each_tool_does() {
        let tools = tools();
        let hint = |name: &str, key: &str| {
            tools.iter().find(|t| t["name"] == name).unwrap()["annotations"][key].clone()
        };
        for name in [
            "get_config",
            "get_config_schema",
            "list_themes",
            "list_keybindings",
            "list_sessions",
        ] {
            assert_eq!(hint(name, "readOnlyHint"), true, "{name}");
        }
        for name in [
            "set_config",
            "set_theme",
            "set_keybinding",
            "end_theme_preview",
        ] {
            assert_eq!(hint(name, "destructiveHint"), true, "{name}");
        }
        for name in ["open_session", "notify"] {
            assert_eq!(hint(name, "openWorldHint"), true, "{name}");
            assert_eq!(hint(name, "idempotentHint"), false, "{name}");
        }
        assert_eq!(hint("end_theme_preview", "idempotentHint"), false);
        assert_eq!(hint("set_config", "idempotentHint"), true);
    }

    #[test]
    fn outside_termx_every_tool_says_so() {
        for tool in tools() {
            let name = tool["name"].as_str().unwrap();
            let every = json!({"name": "x", "title": "x", "path": "x", "action": "x", "key": null, "keep": false, "kind": "shell", "changes": [{"key": "font.size", "value": 1}]});
            // Only the arguments this tool takes.
            let arguments: Map<String, Value> = every
                .as_object()
                .unwrap()
                .iter()
                .filter(|(key, _)| {
                    tool["inputSchema"]["properties"]
                        .get(key.as_str())
                        .is_some()
                })
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            let answer = handle(
                &request(
                    "tools/call",
                    json!({ "name": name, "arguments": arguments }),
                ),
                &outside,
            )
            .unwrap();
            assert_eq!(answer["result"]["isError"], true, "{name}");
            assert!(
                answer["result"]["content"][0]["text"]
                    .as_str()
                    .unwrap()
                    .contains("not running inside termx"),
                "{name}"
            );
        }
        let unknown = handle(&request("tools/call", json!({ "name": "rm" })), &outside).unwrap();
        assert_eq!(unknown["error"]["code"], -32602);
    }
}

//! `termx-cli mcp`, spoken to as Claude Code does: JSON-RPC over its
//! standard input and output, inside a termx and outside.

#![allow(clippy::unwrap_used)]

mod common;

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use common::{BINARY, termx};
use serde_json::{Value, json};

struct Client {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next: u64,
}

impl Client {
    fn start(env: &[(&str, String)], home: &std::path::Path) -> Self {
        let mut command = Command::new(BINARY);
        command
            .arg("mcp")
            .env_clear()
            .current_dir(home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for name in ["PATH", "SystemRoot", "SYSTEMROOT", "TMPDIR", "TEMP", "TMP"] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        command.env("HOME", home).env("USERPROFILE", home);
        command.envs(env.iter().map(|(k, v)| (*k, v.as_str())));
        let mut child = command.spawn().unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
            next: 1,
        }
    }

    fn send(&mut self, message: &Value) {
        let mut line = serde_json::to_vec(message).unwrap();
        line.push(b'\n');
        self.stdin.write_all(&line).unwrap();
        self.stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        let answer: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(answer["id"], id, "{answer}");
        answer
    }

    fn call(&mut self, tool: &str, arguments: Value) -> Value {
        self.request(
            "tools/call",
            json!({ "name": tool, "arguments": arguments }),
        )["result"]
            .clone()
    }

    /// Closes standard input and waits: the server ends, saying nothing
    /// on its standard error.
    fn finish(mut self) {
        drop(self.stdin);
        let output = self.child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(0));
        assert!(
            output.stderr.is_empty(),
            "{:?}",
            String::from_utf8_lossy(&output.stderr)
        );
        let mut rest = String::new();
        self.stdout.read_line(&mut rest).unwrap();
        assert!(rest.is_empty(), "nothing more on stdout: {rest}");
    }

    fn initialize(&mut self) -> Value {
        let answer = self.request(
            "initialize",
            json!({
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": { "name": "test", "version": "1" }
            }),
        );
        self.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        answer
    }
}

fn text(result: &Value) -> String {
    result["content"][0]["text"].as_str().unwrap().to_owned()
}

#[test]
fn the_handshake_lists_the_tools_with_their_schemas() {
    let termx = termx();
    let mut client = Client::start(&termx.env(), termx.home.path());

    let init = client.initialize();
    assert_eq!(init["result"]["protocolVersion"], "2025-11-25");
    assert!(
        init["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("termx")
    );

    let tools = client.request("tools/list", json!({}))["result"]["tools"].clone();
    let names: Vec<&str> = tools
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for name in [
        "get_config",
        "get_config_schema",
        "set_config",
        "list_themes",
        "preview_theme",
        "end_theme_preview",
        "set_theme",
        "list_keybindings",
        "set_keybinding",
        "list_sessions",
        "open_session",
        "open_preview",
        "notify",
    ] {
        assert!(names.contains(&name), "{name} in {names:?}");
    }
    let open_session = tools
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "open_session")
        .unwrap();
    assert!(
        open_session["inputSchema"]["properties"]
            .get("command")
            .is_none()
    );
    assert_eq!(
        open_session["inputSchema"]["properties"]["kind"]["enum"],
        json!(["claude", "shell"])
    );
    assert_eq!(open_session["annotations"]["openWorldHint"], true);
    assert_eq!(open_session["annotations"]["idempotentHint"], false);
    let set_config = tools
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "set_config")
        .unwrap();
    assert_eq!(set_config["inputSchema"]["required"], json!(["changes"]));
    client.finish();
}

#[test]
fn the_configuration_is_read_changed_and_the_diff_returned() {
    let termx = termx();
    let mut client = Client::start(&termx.env(), termx.home.path());
    client.initialize();

    let before = client.call("get_config", json!({ "key": "font.size" }));
    assert_eq!(before["isError"], false, "{before}");
    assert_eq!(before["structuredContent"]["value"].as_f64(), Some(14.0));

    let changed = client.call(
        "set_config",
        json!({ "changes": [{ "key": "font.size", "value": 16 }] }),
    );
    assert_eq!(changed["isError"], false, "{changed}");
    assert_eq!(
        changed["structuredContent"]["diff"][0]["after"].as_f64(),
        Some(16.0)
    );
    assert!(
        text(&changed).contains("font.size: 14.0 -> 16.0"),
        "{}",
        text(&changed)
    );
    assert_eq!(
        termx.effective("font.size").and_then(|v| v.as_f64()),
        Some(16.0)
    );

    let invalid = client.call("set_config", json!({ "changes": [{ "key": "font.size", "value": "big" }, { "key": "colour", "value": 1 }] }));
    assert_eq!(invalid["isError"], true);
    assert!(text(&invalid).contains("colour"), "{}", text(&invalid));
    assert!(
        !text(&invalid).contains("colour: colour"),
        "{}",
        text(&invalid)
    );
    assert_eq!(
        termx.effective("font.size").and_then(|v| v.as_f64()),
        Some(16.0),
        "all or nothing"
    );

    let schema = client.call("get_config_schema", json!({}));
    assert_eq!(schema["structuredContent"]["schema"]["type"], "object");
    client.finish();
}

#[test]
fn a_setting_that_chooses_a_program_is_refused_with_what_to_tell_the_user() {
    let termx = termx();
    let mut client = Client::start(&termx.env(), termx.home.path());
    client.initialize();

    let refused = client.call(
        "set_config",
        json!({ "changes": [{ "key": "font.size", "value": 15 }, { "key": "shell.program", "value": "/tmp/x" }] }),
    );

    assert_eq!(refused["isError"], true);
    let message = text(&refused);
    assert!(message.contains("shell.program"), "{message}");
    assert!(
        message.contains("Ask the user to change it themselves in termx Settings"),
        "{message}"
    );
    assert!(message.contains("Do not edit config.toml"), "{message}");
    assert_eq!(termx.file(), None, "nothing written");
    client.finish();
}

#[test]
fn themes_are_previewed_then_kept_and_keys_checked() {
    let termx = termx();
    let mut client = Client::start(&termx.env(), termx.home.path());
    client.initialize();

    let themes = client.call("list_themes", json!({}));
    assert!(text(&themes).contains("termx-light (light)"));
    let preview = client.call(
        "preview_theme",
        json!({ "name": "termx-light", "seconds": 60 }),
    );
    assert_eq!(preview["isError"], false, "{preview}");
    assert_eq!(termx.file(), None, "nothing written");
    let kept = client.call("end_theme_preview", json!({ "keep": true }));
    assert_eq!(kept["structuredContent"]["applied"], true, "{kept}");
    let missing = client.call("set_theme", json!({ "name": "nope" }));
    assert_eq!(missing["isError"], true);

    let reserved = client.call(
        "set_keybinding",
        json!({ "action": "toggle_sidebar", "key": "ctrl+c" }),
    );
    assert_eq!(reserved["isError"], true);
    assert!(text(&reserved).contains("reserved"), "{}", text(&reserved));
    let bound = client.call(
        "set_keybinding",
        json!({ "action": "toggle_sidebar", "key": "ctrl+shift+k" }),
    );
    assert_eq!(bound["isError"], false, "{bound}");
    let listed = client.call("list_keybindings", json!({}));
    assert!(
        text(&listed).contains("toggle_sidebar: ctrl+shift+k"),
        "{}",
        text(&listed)
    );
    client.finish();
}

#[test]
fn sessions_notifications_and_previews() {
    let termx = termx();
    let mut client = Client::start(&termx.env(), termx.home.path());
    client.initialize();

    let sessions = client.call("list_sessions", json!({}));
    assert!(
        text(&sessions).contains("this session"),
        "{}",
        text(&sessions)
    );
    let opened = client.call("open_session", json!({ "kind": "shell", "name": "logs" }));
    assert_eq!(opened["isError"], false, "{opened}");
    assert_eq!(termx.workspace.snapshot().sessions.len(), 2);

    let notified = client.call(
        "notify",
        json!({ "title": "Done", "body": "All tests pass" }),
    );
    assert_eq!(notified["isError"], false, "{notified}");
    let bad = client.call("notify", json!({ "title": 3 }));
    assert_eq!(bad["isError"], true);

    // NoUi has no preview pane: said plainly.
    std::fs::write(termx.home.path().join("a.md"), "x").unwrap();
    let preview = client.call("open_preview", json!({ "path": "a.md", "line": 1 }));
    assert_eq!(preview["isError"], true);
    assert!(text(&preview).contains("unavailable"), "{}", text(&preview));
    client.finish();
}

#[test]
fn outside_termx_the_tools_are_listed_and_say_they_need_termx() {
    let dir = tempfile::tempdir().unwrap();
    let mut client = Client::start(&[], dir.path());
    client.initialize();

    assert!(
        client.request("tools/list", json!({}))["result"]["tools"]
            .as_array()
            .unwrap()
            .len()
            > 10
    );
    let answer = client.call("get_config", json!({}));
    assert_eq!(answer["isError"], true);
    assert!(text(&answer).contains("not running inside termx"));
    client.finish();
}

#[test]
fn a_modern_client_is_served_without_a_handshake() {
    let termx = termx();
    let mut client = Client::start(&termx.env(), termx.home.path());
    let meta = json!({ "io.modelcontextprotocol/protocolVersion": "2026-07-28" });

    let discover = client.request("server/discover", json!({ "_meta": meta }));
    assert_eq!(discover["result"]["resultType"], "complete");
    let call = client.request(
        "tools/call",
        json!({ "_meta": meta, "name": "get_config", "arguments": { "key": "theme" } }),
    );
    assert_eq!(call["result"]["resultType"], "complete");
    assert_eq!(call["result"]["structuredContent"]["value"], "termx-dark");
    client.finish();
}

#[test]
fn every_change_the_tools_make_is_asked_as_a_tool() {
    let termx = termx();
    let mut client = Client::start(&termx.env(), termx.home.path());
    client.initialize();

    client.call(
        "set_config",
        json!({ "changes": [{ "key": "font.size", "value": 16 }] }),
    );
    client.call(
        "set_config",
        json!({ "changes": [{ "key": "font.size", "value": 17 }], "dry_run": true }),
    );
    client.call(
        "set_config",
        json!({ "changes": [{ "key": "log.level", "value": "debug" }] }),
    );
    client.call("set_theme", json!({ "name": "termx-light" }));
    client.call("preview_theme", json!({ "name": "termx-dark" }));
    client.call("end_theme_preview", json!({ "keep": true }));
    client.call(
        "set_keybinding",
        json!({ "action": "toggle_sidebar", "key": "ctrl+shift+k" }),
    );
    client.finish();

    let callers = termx.config.callers();
    assert!(callers.len() >= 6, "{callers:?}");
    assert!(
        callers
            .iter()
            .all(|caller| *caller == termx_core::config::Caller::Tool),
        "{callers:?}"
    );
}

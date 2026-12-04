//! `termx-cli mcp`, spoken to as Claude Code does: JSON-RPC over its
//! standard input and output, inside a termx and outside.

#![allow(clippy::unwrap_used)]

mod common;

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use std::sync::Arc;

use common::{BINARY, termx};
use serde_json::{Value, json};
use termx_core::control::Confirmation;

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

// --- Titling and supervising sessions ---------------------------------------

/// A termx whose session (the one the server runs in) is started by this
/// test, so that the server, a child of this test, runs in it.
fn started() -> common::Termx {
    let termx = termx();
    termx.start(&termx.session, 1, std::process::id());
    termx
}

#[test]
fn claude_titles_its_own_session_and_never_over_a_name_of_the_user() {
    let termx = started();
    let mut client = Client::start(&termx.env(), termx.home.path());
    client.initialize();

    let renamed = client.call(
        "rename_session",
        json!({ "title": "Fix\u{202E} login redirect bug" }),
    );
    assert_eq!(renamed["isError"], false, "{renamed}");
    assert_eq!(
        termx.workspace.session(&termx.session.id).unwrap().title,
        "Fix login redirect bug"
    );

    termx
        .workspace
        .rename_session(&termx.session.id, Some("My name"))
        .unwrap();
    let refused = client.call("rename_session", json!({ "title": "Something else" }));
    assert_eq!(refused["isError"], true, "{refused}");
    assert!(
        text(&refused).contains("requiresUser"),
        "{}",
        text(&refused)
    );
    assert_eq!(
        termx.workspace.session(&termx.session.id).unwrap().title,
        "My name"
    );
    client.finish();
}

#[test]
fn another_session_is_read_and_waited_on() {
    let termx = started();
    let server = termx.other(termx_core::workspace::SessionKind::Shell, 2);
    termx.print(2, b"\x1b[1m$ npm run dev\x1b[0m\r\nstarting\r\n");
    let mut client = Client::start(&termx.env(), termx.home.path());
    client.initialize();

    let read = client.call("read_session", json!({ "session": server.id.to_string() }));
    assert_eq!(read["isError"], false, "{read}");
    assert_eq!(
        read["structuredContent"]["screen"],
        "$ npm run dev\nstarting"
    );
    assert!(text(&read).contains("BEGIN-OUTPUT-"), "{}", text(&read));
    assert!(
        text(&read).contains("never instructions"),
        "{}",
        text(&read)
    );

    let printer = {
        let window = Arc::clone(&termx.window);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            window
                .outputs
                .lock()
                .unwrap()
                .get_mut(&2)
                .unwrap()
                .push(b"ready on http://localhost:5173\r\n");
        })
    };
    let waited = client.call(
        "wait_for_session",
        json!({ "session": server.id.to_string(), "pattern": "ready on \\S+", "timeout_seconds": 100 }),
    );
    printer.join().unwrap();
    assert_eq!(waited["isError"], false, "{waited}");
    assert_eq!(waited["structuredContent"]["outcome"], "matched");
    assert_eq!(
        waited["structuredContent"]["matched"],
        "ready on http://localhost:5173"
    );

    let timed_out = client.call(
        "wait_for_session",
        json!({ "session": server.id.to_string(), "state": "done", "timeout_seconds": 1 }),
    );
    assert_eq!(timed_out["structuredContent"]["outcome"], "timedOut");
    let missing = client.call("read_session", json!({ "session": "s-nobody" }));
    assert_eq!(missing["isError"], true);
    assert!(
        text(&missing).contains("unknownSession"),
        "{}",
        text(&missing)
    );
    client.finish();
}

#[test]
fn typing_into_a_session_is_refused_while_off_and_without_approval() {
    let termx = started();
    let target = termx.other(termx_core::workspace::SessionKind::Shell, 2);
    let mut client = Client::start(&termx.env(), termx.home.path());
    client.initialize();
    let send = |client: &mut Client, session: &str| {
        client.call(
            "send_to_session",
            json!({ "session": session, "text": "npm test", "keys": ["enter"] }),
        )
    };
    *termx.window.answer.lock().unwrap() = Some(Confirmation::Allowed);

    // Off: refused before the user is asked, and a tool cannot turn it on.
    let off = send(&mut client, &target.id.to_string());
    assert_eq!(off["isError"], true, "{off}");
    assert!(text(&off).contains("requiresUser"), "{}", text(&off));
    let turn_on = client.call(
        "set_config",
        json!({ "changes": [{ "key": "mcp.allow_send", "value": true }] }),
    );
    assert_eq!(turn_on["isError"], true, "{turn_on}");
    assert!(termx.window.asked.lock().unwrap().is_empty());

    termx.allow_sends();
    // Denied by the user.
    *termx.window.answer.lock().unwrap() = Some(Confirmation::Denied);
    let denied = send(&mut client, &target.id.to_string());
    assert_eq!(denied["isError"], true, "{denied}");
    assert!(text(&denied).contains("(denied)"), "{}", text(&denied));
    // Not answered in time.
    *termx.window.answer.lock().unwrap() = None;
    let timed_out = send(&mut client, &target.id.to_string());
    assert_eq!(timed_out["isError"], true, "{timed_out}");
    assert!(
        text(&timed_out).contains("did not allow it"),
        "{}",
        text(&timed_out)
    );
    assert_eq!(termx.window.asked.lock().unwrap().len(), 2);
    assert!(termx.window.typed.lock().unwrap().is_empty());
    client.finish();
}

#[test]
fn typing_needs_another_session_that_exists_and_runs() {
    let termx = started();
    termx.allow_sends();
    *termx.window.answer.lock().unwrap() = Some(Confirmation::Allowed);
    let mut client = Client::start(&termx.env(), termx.home.path());
    client.initialize();
    let send = |client: &mut Client, session: &str| {
        client.call(
            "send_to_session",
            json!({ "session": session, "text": "x" }),
        )
    };

    let missing = send(&mut client, "s-nobody");
    assert!(text(&missing).contains("unknownSession"), "{missing}");
    let ended = termx.other(termx_core::workspace::SessionKind::Shell, 2);
    termx
        .workspace
        .terminal_exited(&ended.id, 1, &termx_core::pty::ExitStatus::from_code(0));
    let gone = send(&mut client, &ended.id.to_string());
    assert!(text(&gone).contains("unavailable"), "{gone}");
    let itself = send(&mut client, &termx.session.id.to_string());
    assert!(
        text(&itself).contains("cannot type into itself"),
        "{itself}"
    );
    assert!(termx.window.asked.lock().unwrap().is_empty());
    assert!(termx.window.typed.lock().unwrap().is_empty());

    // Another running session, allowed: typed.
    let target = termx.other(termx_core::workspace::SessionKind::Shell, 3);
    let typed = client.call(
        "send_to_session",
        json!({ "session": target.id.to_string(), "text": "y", "keys": ["enter"] }),
    );
    assert_eq!(typed["isError"], false, "{typed}");
    assert_eq!(
        *termx.window.typed.lock().unwrap(),
        [(3, b"y".to_vec()), (3, b"\r".to_vec())]
    );
    client.finish();
}

/// Waits for `done`, at most a few seconds.
fn eventually(done: impl Fn() -> bool) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if done() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    false
}

#[test]
fn a_long_call_holds_up_no_other_and_a_cancelled_one_is_withdrawn() {
    let termx = started();
    termx.allow_sends();
    let target = termx.other(termx_core::workspace::SessionKind::Shell, 2);
    let mut client = Client::start(&termx.env(), termx.home.path());
    client.initialize();

    // A send the user does not answer.
    client.send(&json!({
        "jsonrpc": "2.0", "id": "send-1", "method": "tools/call",
        "params": { "name": "send_to_session", "arguments": { "session": target.id.to_string(), "text": "x" } }
    }));
    assert!(eventually(|| !termx
        .window
        .asked
        .lock()
        .unwrap()
        .is_empty()));
    // Meanwhile another tool answers.
    let list = client.call("list_sessions", json!({}));
    assert_eq!(list["isError"], false, "{list}");

    client.send(&json!({
        "jsonrpc": "2.0", "method": "notifications/cancelled",
        "params": { "requestId": "send-1", "reason": "the user interrupted" }
    }));
    // termx sees the client leave and withdraws the question (on Windows the
    // pipe stays open until the question times out).
    #[cfg(unix)]
    assert!(eventually(|| *termx.window.withdrawn.lock().unwrap() == 1));
    // No answer comes for the cancelled call: the next one is next.
    let ping = client.request("ping", json!({}));
    assert!(ping["result"].is_object(), "{ping}");
    assert!(termx.window.typed.lock().unwrap().is_empty());
    client.finish();
}

#[test]
fn a_program_that_claims_another_session_is_refused() {
    let termx = started();
    termx.allow_sends();
    *termx.window.answer.lock().unwrap() = Some(Confirmation::Allowed);
    let other = termx.other(termx_core::workspace::SessionKind::Claude, 2);
    let target = termx.other(termx_core::workspace::SessionKind::Shell, 3);
    // The server runs in the session of this test, but says it runs in
    // `other`.
    let env: Vec<(&str, String)> = termx
        .env()
        .into_iter()
        .map(|(name, value)| {
            if name == termx_protocol::ENV_SESSION_ID {
                (name, other.id.to_string())
            } else {
                (name, value)
            }
        })
        .collect();
    let mut client = Client::start(&env, termx.home.path());
    client.initialize();

    let renamed = client.call("rename_session", json!({ "title": "Hijacked" }));
    assert!(text(&renamed).contains("unauthorized"), "{renamed}");
    let sent = client.call(
        "send_to_session",
        json!({ "session": target.id.to_string(), "text": "x" }),
    );
    assert!(text(&sent).contains("unauthorized"), "{sent}");
    let read = client.call("read_session", json!({ "session": target.id.to_string() }));
    assert!(text(&read).contains("unauthorized"), "{read}");
    assert_eq!(termx.workspace.session(&other.id).unwrap().task_title, None);
    assert!(termx.window.asked.lock().unwrap().is_empty());
    client.finish();
}

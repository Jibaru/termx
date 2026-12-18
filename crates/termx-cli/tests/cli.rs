//! `termx`, run as a person or a script runs it, inside a termx (the real
//! socket and controller, the real configuration in a folder of the test)
//! and outside.

#![allow(clippy::unwrap_used)]

mod common;

use common::{run, stderr, stdout, termx};
use serde_json::{Value, json};

#[test]
fn a_key_is_changed_and_read_back() {
    let termx = termx();

    let set = termx.run(&["config", "set", "font.size", "16"]);
    assert_eq!(set.status.code(), Some(0), "{}", stderr(&set));
    assert!(
        stdout(&set).contains("font.size: 14.0 -> 16.0"),
        "{}",
        stdout(&set)
    );
    assert!(stdout(&set).contains("Saved to ~"), "{}", stdout(&set));

    let get = termx.run(&["config", "get", "font.size"]);
    assert_eq!(stdout(&get).trim(), "16.0");
    let json: Value = serde_json::from_str(&stdout(&termx.run(&[
        "--json",
        "config",
        "get",
        "font.size",
    ])))
    .unwrap();
    assert_eq!(json["value"].as_f64(), Some(16.0));
    assert_eq!(json["setInFile"], true);
    assert!(termx.file().unwrap().contains("size = 16"));

    let unset = termx.run(&["config", "unset", "font.size"]);
    assert!(
        stdout(&unset).contains("font.size: 16.0 -> 14.0"),
        "{}",
        stdout(&unset)
    );
}

#[test]
fn dry_runs_write_nothing() {
    let termx = termx();

    let dry = termx.run(&["config", "set", "theme", "termx-light", "--dry-run"]);
    assert_eq!(dry.status.code(), Some(0), "{}", stderr(&dry));
    assert!(stdout(&dry).contains("--dry-run"));
    assert_eq!(termx.file(), None);
}

#[test]
fn an_invalid_value_changes_nothing_exits_4_and_says_why() {
    let termx = termx();

    let output = termx.run(&["config", "set", "font.size", "1000"]);

    assert_eq!(output.status.code(), Some(4), "{}", stderr(&output));
    assert!(stderr(&output).contains("font.size"), "{}", stderr(&output));
    assert_eq!(termx.file(), None);
    let json: Value = serde_json::from_str(&stdout(
        &termx.run(&["--json", "config", "set", "nope", "1"]),
    ))
    .unwrap();
    assert_eq!(json["error"]["kind"], "invalid");
    assert!(json["error"]["details"].is_array());
}

#[test]
fn settings_only_the_user_changes_are_refused_with_exit_6() {
    let termx = termx();

    let output = termx.run(&["config", "set", "shell.program", "/bin/zsh"]);

    assert_eq!(output.status.code(), Some(6));
    assert!(stderr(&output).contains("Settings"), "{}", stderr(&output));
    let json: Value = serde_json::from_str(&stdout(&termx.run(&[
        "--json",
        "config",
        "unset",
        "editor.command",
    ])))
    .unwrap();
    assert_eq!(json["error"]["kind"], "requiresUser");
    assert_eq!(json["error"]["details"]["keys"], json!(["editor.command"]));
    assert_eq!(termx.file(), None);
}

#[test]
fn the_whole_configuration_prints_as_keys() {
    let termx = termx();

    let output = termx.run(&["config", "get"]);

    assert!(
        stdout(&output).contains("font.size = 14.0"),
        "{}",
        stdout(&output)
    );
    assert!(stdout(&output).contains("theme = \"termx-dark\""));
    let path = termx.run(&["config", "path"]);
    assert_eq!(
        std::path::PathBuf::from(stdout(&path).trim()),
        termx
            .home
            .path()
            .join(".config")
            .join("termx")
            .join("config.toml")
    );
}

#[test]
fn a_file_is_validated() {
    let termx = termx();
    std::fs::write(termx.home.path().join("good.toml"), "[font]\nsize = 15\n").unwrap();
    std::fs::write(termx.home.path().join("bad.toml"), "[font]\nsize = 2\n").unwrap();

    let good = termx.run(&["config", "validate", "good.toml"]);
    let bad = termx.run(&["config", "validate", "bad.toml"]);
    let missing = termx.run(&["config", "validate", "none.toml"]);

    assert_eq!(good.status.code(), Some(0), "{}", stdout(&good));
    assert!(stdout(&good).contains("is valid"));
    assert_eq!(bad.status.code(), Some(4));
    assert!(stdout(&bad).contains("line 2:"), "{}", stdout(&bad));
    assert_eq!(missing.status.code(), Some(1));
}

#[test]
fn themes_are_listed_previewed_kept_and_set() {
    let termx = termx();

    let list = termx.run(&["theme", "list"]);
    assert!(
        stdout(&list).contains("* termx-dark (dark)"),
        "{}",
        stdout(&list)
    );

    let preview = termx.run(&["theme", "preview", "termx-light", "--seconds", "60"]);
    assert_eq!(preview.status.code(), Some(0), "{}", stderr(&preview));
    assert!(stdout(&preview).contains("for 60 s"));
    assert_eq!(termx.file(), None);
    let keep = termx.run(&["theme", "keep"]);
    assert_eq!(keep.status.code(), Some(0), "{}", stderr(&keep));
    assert!(termx.file().unwrap().contains("termx-light"));

    let revert = termx.run(&["theme", "revert"]);
    assert_eq!(revert.status.code(), Some(1), "nothing to revert");

    let missing = termx.run(&["theme", "set", "no-such-theme"]);
    assert_eq!(missing.status.code(), Some(1));
    let set = termx.run(&["theme", "set", "termx-dark"]);
    assert!(
        stdout(&set).contains("theme: \"termx-light\" -> \"termx-dark\""),
        "{}",
        stdout(&set)
    );
}

#[test]
fn keys_are_listed_and_reserved_keys_refused() {
    let termx = termx();

    let list = termx.run(&["keys", "list"]);
    assert!(
        stdout(&list).contains("toggle_sidebar"),
        "{}",
        stdout(&list)
    );
    assert!(stdout(&list).contains("Reserved:"));
    assert!(stdout(&list).contains("Ctrl+C"));

    let reserved = termx.run(&["keys", "set", "toggle_sidebar", "ctrl+c"]);
    assert_eq!(reserved.status.code(), Some(4));
    assert!(
        stderr(&reserved).contains("cannot be bound"),
        "{}",
        stderr(&reserved)
    );
    let set = termx.run(&["keys", "set", "toggle_sidebar", "Ctrl+Shift+J"]);
    assert_eq!(set.status.code(), Some(0), "{}", stderr(&set));
    assert!(
        stdout(&set).contains("-> \"ctrl+shift+j\""),
        "{}",
        stdout(&set)
    );
    let reset = termx.run(&["keys", "reset", "toggle_sidebar"]);
    assert!(
        stdout(&reset).contains("\"ctrl+shift+j\" ->"),
        "{}",
        stdout(&reset)
    );
}

#[test]
fn every_change_the_command_makes_is_asked_as_a_tool() {
    let termx = termx();

    for args in [
        &["config", "set", "font.size", "16"][..],
        &["config", "set", "font.size", "17", "--dry-run"],
        &["config", "unset", "font.size"],
        &["config", "set", "editor.command", "[\"vim\"]"],
        &["theme", "set", "termx-light"],
        &["theme", "preview", "termx-dark"],
        &["theme", "keep"],
        &["keys", "set", "toggle_sidebar", "ctrl+shift+j"],
        &["keys", "reset", "toggle_sidebar"],
    ] {
        let _ = termx.run(args);
    }

    let callers = termx.config.callers();
    assert!(callers.len() >= 8, "{callers:?}");
    assert!(
        callers
            .iter()
            .all(|caller| *caller == termx_core::config::Caller::Tool),
        "{callers:?}"
    );
}

#[test]
fn sessions_are_listed_and_opened() {
    let termx = termx();
    std::fs::create_dir(termx.home.path().join("api")).unwrap();

    let new = termx.run(&[
        "session", "new", "--kind", "shell", "--cwd", "api", "--name", "api",
    ]);
    assert_eq!(new.status.code(), Some(0), "{}", stderr(&new));
    assert!(stdout(&new).trim().starts_with("s-"));

    let list = termx.run(&["session", "list"]);
    let text = stdout(&list);
    assert!(text.contains(&format!("* {}", termx.session.id)), "{text}");
    assert!(text.contains("api"), "{text}");
    let json: Value =
        serde_json::from_str(&stdout(&termx.run(&["--json", "session", "list"]))).unwrap();
    assert_eq!(json["sessions"].as_array().unwrap().len(), 2);
    // The agent that runs, as an id: the calling Claude Code session names
    // it, the shell where none runs does not.
    let sessions = json["sessions"].as_array().unwrap();
    let caller = sessions.iter().find(|s| s["caller"] == true).unwrap();
    assert_eq!(caller["agentId"], "claude-code", "{json}");
    let shell = sessions.iter().find(|s| s["kind"] == "shell").unwrap();
    assert!(shell.get("agentId").is_none(), "{json}");
    assert!(
        text.lines().any(
            |line| line.contains(&termx.session.id.to_string()) && line.contains("claude-code")
        ),
        "{text}"
    );

    // No command can be asked for: only the window starts one.
    for args in [
        &["session", "new", "--kind", "background"][..],
        &["session", "new", "--command", "sh"],
    ] {
        assert_eq!(termx.run(args).status.code(), Some(2), "{args:?}");
    }
    assert_eq!(termx.workspace.snapshot().sessions.len(), 2);
}

#[test]
fn notifications_are_limited_with_their_own_exit_status() {
    let termx = termx();

    let statuses: Vec<Option<i32>> = (0..4)
        .map(|n| {
            termx
                .run(&["notify", &format!("Done {n}"), "the build"])
                .status
                .code()
        })
        .collect();

    assert_eq!(statuses, [Some(0), Some(0), Some(5), Some(5)]);
}

#[test]
fn a_file_is_not_shown_without_a_window() {
    let termx = termx();

    let output = termx.run(&["open", "notes.md:12"]);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("no window"), "{}", stderr(&output));
}

#[test]
fn outside_termx_the_window_commands_explain_and_exit_3() {
    let dir = tempfile::tempdir().unwrap();

    for args in [
        &["session", "list"][..],
        &["notify", "x"],
        &["open", "a.rs"],
        &["theme", "preview", "x"],
    ] {
        let output = run(args, &[], dir.path(), "");
        assert_eq!(output.status.code(), Some(3), "{args:?}");
        assert!(
            stderr(&output).contains("not running inside termx"),
            "{args:?}: {}",
            stderr(&output)
        );
        assert!(stdout(&output).is_empty());
    }
    let json: Value = serde_json::from_str(&stdout(&run(
        &["--json", "session", "list"],
        &[],
        dir.path(),
        "",
    )))
    .unwrap();
    assert_eq!(json["error"]["kind"], "outsideTermx");
}

#[test]
fn outside_termx_the_configuration_is_changed_in_its_file_as_a_tool() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    let env = [("TERMX_CONFIG_DIR", config.to_string_lossy().into_owned())];

    let set = run(&["config", "set", "font.size", "16"], &env, dir.path(), "");
    let get = run(&["config", "get", "font.size"], &env, dir.path(), "");
    let refused = run(
        &["config", "set", "shell.program", "/bin/sh"],
        &env,
        dir.path(),
        "",
    );

    assert_eq!(set.status.code(), Some(0), "{}", stderr(&set));
    assert!(
        std::fs::read_to_string(config.join("config.toml"))
            .unwrap()
            .contains("size = 16")
    );
    assert_eq!(stdout(&get).trim(), "16.0");
    assert_eq!(refused.status.code(), Some(6), "{}", stderr(&refused));
    assert!(
        !std::fs::read_to_string(config.join("config.toml"))
            .unwrap()
            .contains("/bin/sh")
    );
}

#[test]
fn a_termx_that_is_gone_is_unreachable() {
    let termx = termx();
    let mut env = termx.env();
    drop(termx.server);
    env[1].1 = if cfg!(windows) {
        r"\\.\pipe\termx-gone-for-a-test".to_owned()
    } else {
        termx
            .home
            .path()
            .join("gone.sock")
            .to_string_lossy()
            .into_owned()
    };

    let output = run(&["session", "list"], &env, termx.home.path(), "");

    assert_eq!(output.status.code(), Some(3));
    assert!(
        stderr(&output).contains("could not reach termx"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn every_command_has_help_and_wrong_arguments_exit_2() {
    let dir = tempfile::tempdir().unwrap();
    for args in [
        &["--help"][..],
        &["config", "--help"],
        &["config", "set", "--help"],
        &["theme", "--help"],
        &["theme", "preview", "--help"],
        &["keys", "--help"],
        &["session", "new", "--help"],
        &["open", "--help"],
        &["notify", "--help"],
    ] {
        let output = run(args, &[], dir.path(), "");
        assert_eq!(output.status.code(), Some(0), "{args:?}");
        assert!(
            stdout(&output).contains("Usage: termx"),
            "{args:?}: {}",
            stdout(&output)
        );
    }
    assert_eq!(
        run(&["config", "set", "x"], &[], dir.path(), "")
            .status
            .code(),
        Some(2)
    );
    assert_eq!(run(&["fly"], &[], dir.path(), "").status.code(), Some(2));
}

/// A termx of version 1 answers a request of version 2 that it does not
/// speak it.
#[cfg(unix)]
#[test]
fn an_older_termx_is_said_to_be_older() {
    use std::io::{BufRead, BufReader, Write};

    let dir = tempfile::Builder::new()
        .prefix("termx-old-")
        .tempdir_in("/tmp")
        .unwrap();
    let path = dir.path().join("old.sock");
    let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        reader
            .get_mut()
            .write_all(b"{\"v\":1,\"ok\":false,\"error\":{\"kind\":\"unsupportedVersion\",\"message\":\"this termx speaks version 1 of the protocol\"}}\n")
            .unwrap();
        line
    });
    let env = vec![
        (termx_protocol::ENV_SESSION_ID, "s-1".to_owned()),
        (
            termx_protocol::ENV_SOCKET,
            path.to_string_lossy().into_owned(),
        ),
        (
            termx_protocol::ENV_TICKET,
            "0123456789abcdef0123456789abcdef".to_owned(),
        ),
    ];

    let output = run(&["session", "list"], &env, dir.path(), "");

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains("older than this command"),
        "{}",
        stderr(&output)
    );
    let sent: Value = serde_json::from_str(&server.join().unwrap()).unwrap();
    assert_eq!(sent["v"], 2);
    assert_eq!(sent["caller"], "s-1");
}

#[test]
fn a_session_is_titled_read_waited_on_and_not_typed_into_while_off() {
    let termx = termx();
    termx.start(&termx.session, 1, std::process::id());
    let other = termx.other(termx_core::workspace::SessionKind::Shell, 2);
    termx.print(2, b"one\r\ntwo\r\n$ ");
    let id = other.id.to_string();

    let renamed = termx.run(&["session", "rename", "Review the parser"]);
    assert_eq!(renamed.status.code(), Some(0), "{}", stderr(&renamed));
    assert_eq!(stdout(&renamed).trim(), "Review the parser");
    let long = "x".repeat(61);
    let refused = termx.run(&["session", "rename", &long]);
    assert_eq!(refused.status.code(), Some(4), "{}", stderr(&refused));

    let read = termx.run(&["session", "read", &id]);
    assert_eq!(read.status.code(), Some(0), "{}", stderr(&read));
    assert_eq!(stdout(&read), "one\ntwo\n$\n");

    let waited = termx.run(&[
        "session",
        "wait",
        &id,
        "--pattern",
        "never",
        "--timeout",
        "1",
    ]);
    assert_eq!(waited.status.code(), Some(1), "{}", stderr(&waited));
    assert!(
        stdout(&waited).contains("nothing happened"),
        "{}",
        stdout(&waited)
    );

    let sent = termx.run(&["session", "send", &id, "ls", "--key", "enter"]);
    assert_eq!(sent.status.code(), Some(6), "{}", stderr(&sent));
    assert!(
        stderr(&sent).contains("mcp.allow_send"),
        "{}",
        stderr(&sent)
    );
    assert!(termx.window.asked.lock().unwrap().is_empty());
}

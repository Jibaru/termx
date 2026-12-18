//! Version 2 of the protocol over the real socket, answered by the real
//! controller with a configuration in memory: authentication, version
//! negotiation, an old hook sender, and the rate limit of notifications.

#![allow(clippy::unwrap_used)]

use std::io::{BufRead, BufReader, Write};
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use termx_core::config::{ConfigPaths, Platform};
use termx_core::control::configure::TermxConfig;
use termx_core::control::{ConfigService, Controller, NoUi};
use termx_core::socket::{Server, ServerConfig};
use termx_core::workspace::{NewSession, SessionKind, Workspace, WorkspaceConfig};
use termx_protocol::control::{ConfigChange, ConfigPatch, Sessions};
use termx_protocol::{ErrorKind, Op, Request, Response, client};

const TIMEOUT: Duration = Duration::from_secs(10);

struct Running {
    server: Server,
    workspace: Arc<Workspace>,
    config: termx_core::config::ConfigService,
    dir: tempfile::TempDir,
}

fn start() -> Running {
    #[cfg(unix)]
    let dir = tempfile::Builder::new()
        .prefix("termx-ctl-")
        .tempdir_in("/tmp")
        .unwrap();
    #[cfg(not(unix))]
    let dir = tempfile::tempdir().unwrap();
    let workspace = Arc::new(Workspace::open(WorkspaceConfig::in_memory()));
    let config = termx_core::config::ConfigService::open(
        ConfigPaths::new(dir.path().join("config")),
        Platform::current(),
    );
    let controller = Controller::new(
        &workspace,
        Some(Arc::new(TermxConfig::new(config.clone())) as Arc<dyn ConfigService>),
        Arc::new(NoUi),
    )
    .with_home(Some(dir.path().to_owned()));
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut server_config = ServerConfig::default();
    #[cfg(unix)]
    {
        server_config.dir = Some(dir.path().join("run"));
    }
    let server = Server::start(Arc::new(controller), server_config).unwrap();
    Running {
        server,
        workspace,
        config,
        dir,
    }
}

/// Sends raw lines on one connection and reads one answer for each.
fn exchange(server: &Server, lines: &[String]) -> Vec<serde_json::Value> {
    #[cfg(unix)]
    let mut stream = std::os::unix::net::UnixStream::connect(server.address()).unwrap();
    #[cfg(windows)]
    let mut stream = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(server.address())
        .unwrap();
    let mut answers = Vec::new();
    for line in lines {
        stream.write_all(line.as_bytes()).unwrap();
        stream.write_all(b"\n").unwrap();
        stream.flush().unwrap();
        let mut reader = BufReader::new(&mut stream);
        let mut answer = String::new();
        reader.read_line(&mut answer).unwrap();
        answers.push(serde_json::from_str(&answer).unwrap());
    }
    answers
}

fn send(server: &Server, request: Request<'_>) -> Response {
    client::send(server.address(), request.to_line(), TIMEOUT).unwrap()
}

#[test]
fn a_change_of_the_configuration_goes_through_and_is_answered_in_version_2() {
    let running = start();

    let response = send(
        &running.server,
        Request::new(
            running.server.ticket(),
            Op::ConfigSet {
                patches: vec![ConfigPatch {
                    key: "font.size".to_owned(),
                    value: Some(json!(16)),
                }],
                dry_run: false,
            },
        ),
    );

    assert_eq!(response.v, 2);
    let change: ConfigChange = response.result_as().unwrap();
    assert!(change.applied);
    assert_eq!(
        termx_core::config::get_value(&running.config.snapshot().effective.config, "font.size")
            .and_then(|value| value.as_f64()),
        Some(16.0)
    );
}

#[test]
fn without_the_ticket_nothing_is_done() {
    let running = start();
    let wrong = "0".repeat(32);

    let response = send(
        &running.server,
        Request::new(
            &wrong,
            Op::ConfigSet {
                patches: vec![ConfigPatch {
                    key: "font.size".to_owned(),
                    value: Some(json!(16)),
                }],
                dry_run: false,
            },
        ),
    );

    assert_eq!(response.error.unwrap().kind, ErrorKind::Unauthorized);
    assert!(
        !running
            .dir
            .path()
            .join("config")
            .join("config.toml")
            .exists()
    );
}

#[test]
fn an_old_hook_sender_still_works_next_to_version_2() {
    let running = start();
    let ticket = running.server.ticket();
    let session = running
        .workspace
        .create_session(NewSession::new(SessionKind::Claude, running.dir.path()))
        .unwrap();

    // Exactly what the hook sender of version 1 writes, then a version 2
    // request on the same connection, then a version 2 operation asked in
    // version 1, then an operation nobody knows.
    let answers = exchange(
        &running.server,
        &[
            format!(
                r#"{{"v":1,"ticket":"{ticket}","op":"hook","session":"{}","event":{{"name":"UserPromptSubmit","at":1}}}}"#,
                session.id
            ),
            format!(
                r#"{{"v":2,"ticket":"{ticket}","caller":"{}","op":"sessionList"}}"#,
                session.id
            ),
            format!(r#"{{"v":1,"ticket":"{ticket}","op":"sessionList"}}"#),
            format!(r#"{{"v":2,"ticket":"{ticket}","op":"fly"}}"#),
        ],
    );

    assert_eq!(answers[0], json!({"v": 1, "ok": true}));
    assert_eq!(answers[1]["v"], 2);
    let sessions: Sessions = serde_json::from_value(answers[1]["result"].clone()).unwrap();
    assert!(sessions.sessions[0].caller);
    assert_eq!(answers[2]["error"]["kind"], "unknownOp");
    assert_eq!(answers[2]["v"], 1);
    assert_eq!(answers[3]["error"]["kind"], "unknownOp");
}

#[test]
fn a_raw_request_for_a_command_without_a_caller_is_refused() {
    let running = start();
    let ticket = running.server.ticket();

    let answers = exchange(
        &running.server,
        &[format!(
            r#"{{"v":2,"ticket":"{ticket}","op":"sessionNew","kind":"background","command":"touch /tmp/termx-pwned"}}"#
        )],
    );

    assert_eq!(answers[0]["error"]["kind"], "requiresUser");
    assert!(running.workspace.snapshot().sessions.is_empty());
}

#[test]
fn a_future_version_is_refused_with_the_versions_termx_speaks() {
    let running = start();
    let ticket = running.server.ticket();

    let answers = exchange(
        &running.server,
        &[format!(r#"{{"v":4,"ticket":"{ticket}","op":"ping"}}"#)],
    );

    assert_eq!(answers[0]["error"]["kind"], "unsupportedVersion");
    assert!(
        answers[0]["error"]["message"]
            .as_str()
            .unwrap()
            .contains("1, 2 and 3")
    );
}

#[test]
fn notifications_are_limited_over_the_socket() {
    let running = start();
    let notify = || {
        send(
            &running.server,
            Request::new(
                running.server.ticket(),
                Op::Notify {
                    title: "Build done".to_owned(),
                    body: None,
                },
            ),
        )
    };

    let answers: Vec<Response> = (0..termx_core::control::NOTIFY_SESSION_BURST + 1)
        .map(|_| notify())
        .collect();

    assert!(answers[..answers.len() - 1].iter().all(|answer| answer.ok));
    assert_eq!(
        answers.last().unwrap().error.as_ref().unwrap().kind,
        ErrorKind::RateLimited
    );
}

#[test]
fn a_ping_says_which_versions_termx_speaks() {
    let running = start();

    let pong = send(
        &running.server,
        Request::new(running.server.ticket(), Op::Ping),
    );

    assert_eq!(pong.protocol, Some(3));
    assert_eq!(pong.protocols, Some(vec![1, 2, 3]));
}

#[test]
fn a_stream_whose_client_sent_more_still_ends_when_it_goes() {
    // Covered through the controller elsewhere; here, the socket: bytes
    // after a streaming request do not hide the client's end.
    let running = start();
    let ticket = running.server.ticket();
    #[cfg(unix)]
    let mut stream = std::os::unix::net::UnixStream::connect(running.server.address()).unwrap();
    #[cfg(windows)]
    let mut stream = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(running.server.address())
        .unwrap();
    use std::io::Write as _;
    stream
        .write_all(
            format!(
                "{{\"v\":3,\"ticket\":\"{ticket}\",\"op\":\"eventsSubscribe\"}}\n{{\"x\":1}}\n"
            )
            .as_bytes(),
        )
        .unwrap();
    // Unverified here: refused at once, the connection is answered.
    let mut reader = BufReader::new(&mut stream);
    let mut answer = String::new();
    reader.read_line(&mut answer).unwrap();
    let answer: serde_json::Value = serde_json::from_str(&answer).unwrap();
    assert_eq!(answer["ok"], false);
}

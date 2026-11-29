//! A termx for the tests: the real socket and controller, a configuration
//! in memory, an empty home directory.

#![allow(clippy::unwrap_used, dead_code)]

use std::io::Write;
use std::process::{Command, Output, Stdio};
use std::sync::Arc;

use termx_core::config::{ConfigPaths, Platform};
use termx_core::control::configure::{ConfigApi, Recording, TermxConfig};
use termx_core::control::{ConfigService, Controller, NoUi};
use termx_core::socket::{Server, ServerConfig};
use termx_core::workspace::{NewSession, Session, SessionKind, Workspace, WorkspaceConfig};

pub const BINARY: &str = env!("CARGO_BIN_EXE_termx-cli");

pub struct Termx {
    pub server: Server,
    pub workspace: Arc<Workspace>,
    pub config: Arc<Recording<termx_core::config::ConfigService>>,
    pub session: Session,
    pub home: tempfile::TempDir,
}

pub fn termx() -> Termx {
    #[cfg(unix)]
    let home = tempfile::Builder::new()
        .prefix("termx-cli-")
        .tempdir_in("/tmp")
        .unwrap();
    #[cfg(not(unix))]
    let home = tempfile::tempdir().unwrap();
    let workspace = Arc::new(Workspace::open(WorkspaceConfig::in_memory()));
    let config = Arc::new(Recording::new(termx_core::config::ConfigService::open(
        ConfigPaths::new(home.path().join(".config").join("termx")),
        Platform::current(),
    )));
    let controller = Controller::new(
        &workspace,
        Some(Arc::new(TermxConfig::new(Arc::clone(&config))) as Arc<dyn ConfigService>),
        Arc::new(NoUi),
    )
    .with_home(Some(home.path().to_owned()));
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut server_config = ServerConfig::default();
    #[cfg(unix)]
    {
        server_config.dir = Some(home.path().join("run"));
    }
    let server = Server::start(Arc::new(controller), server_config).unwrap();
    let session = workspace
        .create_session(NewSession::new(SessionKind::Claude, home.path()))
        .unwrap();
    Termx {
        server,
        workspace,
        config,
        session,
        home,
    }
}

impl Termx {
    /// The value of `key` in effect.
    pub fn effective(&self, key: &str) -> Option<serde_json::Value> {
        termx_core::config::get_value(&self.config.snapshot().effective.config, key)
    }

    /// The text of config.toml, `None` when there is none.
    pub fn file(&self) -> Option<String> {
        std::fs::read_to_string(
            self.home
                .path()
                .join(".config")
                .join("termx")
                .join("config.toml"),
        )
        .ok()
    }

    /// The variables termx gives the programs of this session.
    pub fn env(&self) -> Vec<(&'static str, String)> {
        vec![
            (termx_protocol::ENV_SESSION_ID, self.session.id.to_string()),
            (termx_protocol::ENV_SOCKET, self.server.address().to_owned()),
            (termx_protocol::ENV_TICKET, self.server.ticket().to_owned()),
        ]
    }

    /// Runs `termx <args>` in this session.
    pub fn run(&self, args: &[&str]) -> Output {
        run(args, &self.env(), self.home.path(), "")
    }
}

/// Runs the program with only `env` (and what any program needs to
/// start), in `cwd`, with `input` on its standard input.
pub fn run(args: &[&str], env: &[(&str, String)], cwd: &std::path::Path, input: &str) -> Output {
    let mut command = Command::new(BINARY);
    command
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for name in ["PATH", "SystemRoot", "SYSTEMROOT", "TMPDIR", "TEMP", "TMP"] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command.env("HOME", cwd).env("USERPROFILE", cwd);
    command.envs(env.iter().map(|(k, v)| (*k, v.as_str())));
    let mut child = command.spawn().unwrap();
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

pub fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

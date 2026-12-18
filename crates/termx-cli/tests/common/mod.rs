//! A termx for the tests: the real socket and controller, a configuration
//! in memory, an empty home directory, and a window whose terminals are
//! recorded output.

#![allow(clippy::unwrap_used, dead_code)]

use std::collections::HashMap;
use std::io::Write;
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use termx_core::config::{ConfigPaths, Platform};
use termx_core::control::configure::{ConfigApi, Recording, TermxConfig};
use termx_core::control::{
    ConfigService, Confirmation, Controller, McpApproved, OpenedPreview, SendRequest, SkillAnswer,
    SkillRequest, TerminalOutput, Ui, UiError,
};
use termx_core::session::ReplayBuffer;
use termx_core::socket::{Hangup, Server, ServerConfig};
use termx_core::workspace::{
    LaunchMode, NewSession, Session, SessionKey, SessionKind, Workspace, WorkspaceConfig,
};
use termx_protocol::control::SkillChange;

pub const BINARY: &str = env!("CARGO_BIN_EXE_termx-cli");

/// How long the user has to allow a send, in these tests.
pub const CONFIRM: Duration = Duration::from_secs(2);

/// A window with no notifications nor preview pane, whose terminals print
/// what a test says, and whose user answers sends as a test says.
#[derive(Default)]
pub struct Window {
    pub outputs: Mutex<HashMap<u64, ReplayBuffer>>,
    pub processes: Mutex<HashMap<u64, u32>>,
    pub typed: Mutex<Vec<(u64, Vec<u8>)>>,
    pub asked: Mutex<Vec<SendRequest>>,
    /// `None`: the user never answers.
    pub answer: Mutex<Option<Confirmation>>,
    /// How many questions were withdrawn because their client went away.
    pub withdrawn: Mutex<usize>,
    /// The setups the user was asked about.
    pub skills_asked: Mutex<Vec<SkillRequest>>,
    /// What the user answers to a setup; `None`: never.
    pub skill_answer: Mutex<Option<SkillAnswer>>,
}

/// What a setup of the window of the tests changes.
pub fn skill_changes() -> Vec<SkillChange> {
    vec![SkillChange {
        path: "~/.claude/settings.json".to_owned(),
        description: "Set \"termx@termx\" to true in \"enabledPlugins\".".to_owned(),
    }]
}

impl Ui for Window {
    fn notify(&self, _: &str, _: &str, _: Option<&SessionKey>) {}

    fn open_preview(&self, _: &SessionKey, _: &str) -> Result<OpenedPreview, UiError> {
        Err(UiError::Unavailable(
            "this termx has no window to show the file in".to_owned(),
        ))
    }

    fn terminal_output(&self, terminal: u64) -> Option<TerminalOutput> {
        let outputs = self.outputs.lock().unwrap();
        let buffer = outputs.get(&terminal)?;
        Some(TerminalOutput {
            output: buffer.output(),
            total: buffer.total(),
            cols: 80,
            rows: 6,
        })
    }

    fn terminal_output_since(&self, terminal: u64, total: u64) -> Option<(Vec<u8>, u64)> {
        let outputs = self.outputs.lock().unwrap();
        let buffer = outputs.get(&terminal)?;
        Some((buffer.since(total), buffer.total()))
    }

    fn terminal_process(&self, terminal: u64) -> Option<u32> {
        self.processes.lock().unwrap().get(&terminal).copied()
    }

    fn type_into(&self, terminal: u64, bytes: &[u8]) -> Result<(), UiError> {
        self.typed.lock().unwrap().push((terminal, bytes.to_vec()));
        Ok(())
    }

    fn confirm_send(
        &self,
        request: &SendRequest,
        timeout: Duration,
        hangup: &Hangup,
    ) -> Confirmation {
        self.asked.lock().unwrap().push(request.clone());
        let answer = self.answer.lock().unwrap().clone();
        if let Some(answer) = answer {
            return answer;
        }
        let deadline = std::time::Instant::now() + timeout;
        while std::time::Instant::now() < deadline {
            if hangup.is_set() {
                *self.withdrawn.lock().unwrap() += 1;
                return Confirmation::Cancelled;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Confirmation::TimedOut
    }

    fn skill_status(&self) -> Result<termx_protocol::control::SkillStatus, UiError> {
        Ok(termx_protocol::control::SkillStatus {
            source: None,
            harnesses: vec![termx_protocol::control::Harness {
                id: "claude-code".to_owned(),
                detected: true,
                items: vec![termx_protocol::control::SkillItem {
                    kind: "plugin".to_owned(),
                    path: "~/as-the-window-sees-it/settings.json".to_owned(),
                    state: "current".to_owned(),
                    message: None,
                }],
            }],
        })
    }

    fn skill_changes(&self, _: &str, _: bool) -> Result<Vec<SkillChange>, UiError> {
        Ok(skill_changes())
    }

    fn setup_skill(
        &self,
        request: &SkillRequest,
        timeout: Duration,
        hangup: &Hangup,
    ) -> SkillAnswer {
        self.skills_asked.lock().unwrap().push(request.clone());
        if let Some(answer) = self.skill_answer.lock().unwrap().clone() {
            return answer;
        }
        let deadline = std::time::Instant::now() + timeout;
        while std::time::Instant::now() < deadline {
            if hangup.is_set() {
                *self.withdrawn.lock().unwrap() += 1;
                return SkillAnswer::Cancelled;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        SkillAnswer::TimedOut
    }
}

pub struct Termx {
    pub controller: Arc<Controller>,
    pub server: Server,
    pub workspace: Arc<Workspace>,
    pub config: Arc<Recording<termx_core::config::ConfigService>>,
    pub session: Session,
    pub home: tempfile::TempDir,
    pub window: Arc<Window>,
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
    let window = Arc::new(Window::default());
    let controller = Controller::new(
        &workspace,
        Some(Arc::new(TermxConfig::new(Arc::clone(&config))) as Arc<dyn ConfigService>),
        Arc::clone(&window) as Arc<dyn Ui>,
    )
    .with_home(Some(home.path().to_owned()))
    .with_supervision_timing(
        Duration::from_millis(10),
        Duration::from_millis(100),
        CONFIRM,
    );
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut server_config = ServerConfig::default();
    #[cfg(unix)]
    {
        server_config.dir = Some(home.path().join("run"));
    }
    let controller = Arc::new(controller);
    let server = Server::start(
        Arc::clone(&controller) as Arc<dyn termx_core::socket::Handler>,
        server_config,
    )
    .unwrap();
    let session = workspace
        .create_session(NewSession::new(SessionKind::Claude, home.path()))
        .unwrap();
    Termx {
        controller,
        server,
        workspace,
        config,
        session,
        home,
        window,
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

    /// Starts `session` on the terminal `terminal`, whose process is
    /// `process`: this test, for the session the commands run in.
    pub fn start(&self, session: &Session, terminal: u64, process: u32) -> Session {
        let launch = self
            .workspace
            .begin_launch(&session.id, LaunchMode::Fresh)
            .unwrap();
        assert!(
            self.workspace
                .terminal_started(&session.id, launch.generation, terminal)
        );
        self.window
            .processes
            .lock()
            .unwrap()
            .insert(terminal, process);
        self.print(terminal, b"");
        self.workspace.session(&session.id).unwrap()
    }

    /// A new session of `kind`, started on `terminal` by a process that is
    /// none of this test's.
    pub fn other(&self, kind: SessionKind, terminal: u64) -> Session {
        let session = self
            .workspace
            .create_session(NewSession::new(kind, self.home.path()))
            .unwrap();
        self.start(&session, terminal, u32::MAX - 7)
    }

    /// `bytes`, printed by the terminal `terminal`.
    pub fn print(&self, terminal: u64, bytes: &[u8]) {
        self.window
            .outputs
            .lock()
            .unwrap()
            .entry(terminal)
            .or_default()
            .push(bytes);
    }

    /// Turns typing into other sessions on, in the file and confirmed in
    /// the window.
    pub fn allow_sends(&self) {
        self.user_config("[mcp]\nallow_send = true\n");
        self.controller.mcp_approval().set(McpApproved {
            allow_send: true,
            read_all: false,
        });
    }

    /// Writes `text` as config.toml, as the user would, and reloads it.
    pub fn user_config(&self, text: &str) {
        let dir = self.home.path().join(".config").join("termx");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.toml"), text).unwrap();
        self.config.inner().reload();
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
    let mut child = spawn(args, env, cwd);
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

/// Starts the program as [`run`] does, and leaves it running.
pub fn spawn(args: &[&str], env: &[(&str, String)], cwd: &std::path::Path) -> std::process::Child {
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
    command.spawn().unwrap()
}

pub fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

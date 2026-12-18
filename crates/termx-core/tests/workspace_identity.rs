//! Which agent runs in a session (`Session::agent_id`), as the workspace
//! puts it together from the hooks, `OSC 7501`, the foreground process of
//! the terminal and the kind of the session.

#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use termx_core::agent_identity::{AgentId, Foreground};
use termx_core::session::OutputFilter;
use termx_core::workspace::{
    InputOrigin, LaunchMode, NewSession, SessionKey, SessionKind, Workspace, WorkspaceConfig,
};
use termx_protocol::HookEvent;

/// A probe the test sets: what the foreground of every terminal is.
#[derive(Clone, Default)]
struct Probe {
    foreground: Arc<Mutex<Option<Foreground>>>,
    calls: Arc<AtomicUsize>,
}

impl Probe {
    fn set(&self, foreground: Option<Foreground>) {
        *self.foreground.lock().unwrap() = foreground;
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn install(&self, workspace: &Workspace) {
        let probe = self.clone();
        workspace.set_foreground_probe(Some(Arc::new(move |_terminal| {
            probe.calls.fetch_add(1, Ordering::SeqCst);
            *probe.foreground.lock().unwrap()
        })));
    }
}

fn workspace() -> Workspace {
    let mut config = WorkspaceConfig::in_memory();
    config.activity_coalesce = Duration::from_millis(10);
    config.identity_sample_interval = Duration::from_millis(40);
    Workspace::open(config)
}

/// A running session of `kind`, with the filter its output goes through.
fn running(
    workspace: &Workspace,
    kind: SessionKind,
    dir: &std::path::Path,
) -> (SessionKey, Box<dyn OutputFilter>) {
    let mut new = NewSession::new(kind, dir);
    if kind == SessionKind::Background {
        new.command = Some("codex".to_owned());
    }
    let session = workspace.create_session(new).unwrap();
    let launch = workspace
        .begin_launch(&session.id, LaunchMode::Fresh)
        .unwrap();
    let filter = workspace.output_filter(&session.id, &launch).unwrap();
    assert!(workspace.terminal_started(&session.id, launch.generation, 1));
    (session.id, filter)
}

fn agent_id(workspace: &Workspace, key: &SessionKey) -> Option<AgentId> {
    workspace.session(key).unwrap().agent_id
}

/// Prints something in the session, as its terminal would.
fn output(workspace: &Workspace, key: &SessionKey) {
    workspace.activity_handle(key).unwrap().touch();
}

/// Waits until the session shows `expected`, printing meanwhile.
fn wait_for(workspace: &Workspace, key: &SessionKey, expected: Option<AgentId>) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while agent_id(workspace, key) != expected {
        assert!(
            Instant::now() < deadline,
            "still {:?}, not {expected:?}",
            agent_id(workspace, key)
        );
        output(workspace, key);
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn hook(name: &str) -> HookEvent {
    HookEvent {
        name: name.to_owned(),
        claude_session_id: Some("0b9d6f7e-3c1a-4f3e-9a55-2f6f1f0f8a10".to_owned()),
        notification_type: None,
        tool: None,
        source: None,
        reason: None,
        agent: None,
        pid: None,
        at: termx_core::workspace::now_ms() * 1000,
    }
}

const CODEX: Foreground = Foreground::Agent {
    group: 4242,
    agent: AgentId::Codex,
};

#[test]
fn the_foreground_process_of_a_shell_session_names_its_agent() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = workspace();
    let probe = Probe::default();
    probe.install(&workspace);
    let (key, _filter) = running(&workspace, SessionKind::Shell, dir.path());
    assert_eq!(agent_id(&workspace, &key), None);

    probe.set(Some(CODEX));
    wait_for(&workspace, &key, Some(AgentId::Codex));

    // The shell is back in front: the run ended.
    probe.set(Some(Foreground::Shell));
    wait_for(&workspace, &key, None);

    // Another program in front is not an agent.
    probe.set(Some(Foreground::Other { group: 7 }));
    output(&workspace, &key);
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(agent_id(&workspace, &key), None);
}

#[test]
fn the_process_is_only_looked_at_when_something_happens() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = workspace();
    let probe = Probe::default();
    probe.set(Some(CODEX));
    probe.install(&workspace);
    let (key, _filter) = running(&workspace, SessionKind::Shell, dir.path());

    // Nothing printed, nothing shown: not looked at.
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(probe.calls(), 0);
    assert_eq!(agent_id(&workspace, &key), None);

    // Shown in the focused pane: looked at, without any output.
    let pane = workspace.layout().focused();
    workspace.show_session(pane, Some(key.clone())).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while agent_id(&workspace, &key) != Some(AgentId::Codex) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    let calls = probe.calls();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(probe.calls(), calls, "looked at again without a reason");
}

#[test]
fn a_recognised_process_beats_what_a_program_says_of_itself_and_the_hooks_beat_both() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = workspace();
    let probe = Probe::default();
    probe.set(Some(CODEX));
    probe.install(&workspace);
    let (key, mut filter) = running(&workspace, SessionKind::Shell, dir.path());
    wait_for(&workspace, &key, Some(AgentId::Codex));

    // Codex claims to be Gemini CLI: the process says otherwise.
    filter.filter(b"\x1b]7501;state=working:app=gemini\x07".to_vec());
    assert_eq!(agent_id(&workspace, &key), Some(AgentId::Codex));

    // An unknown program in front: the app is all there is.
    probe.set(Some(Foreground::Other { group: 77 }));
    wait_for(&workspace, &key, Some(AgentId::GeminiCli));

    workspace
        .report_hook(&key, &hook("UserPromptSubmit"))
        .unwrap();
    assert_eq!(agent_id(&workspace, &key), Some(AgentId::ClaudeCode));
    workspace.report_hook(&key, &hook("SessionEnd")).unwrap();
    assert_eq!(agent_id(&workspace, &key), Some(AgentId::GeminiCli));
}

#[test]
fn a_claude_code_session_stays_claude_code_whatever_it_reports() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = workspace();
    let (key, mut filter) = running(&workspace, SessionKind::Claude, dir.path());
    filter.filter(b"\x1b]7501;state=working:app=codex\x07".to_vec());
    assert_eq!(agent_id(&workspace, &key), Some(AgentId::ClaudeCode));
}

#[test]
fn an_app_the_alias_table_does_not_know_shows_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = workspace();
    let (key, mut filter) = running(&workspace, SessionKind::Shell, dir.path());
    filter.filter(b"\x1b]7501;state=working:app=brew\x07".to_vec());
    assert!(workspace.session(&key).unwrap().agent.is_some());
    assert_eq!(agent_id(&workspace, &key), None);
    filter.filter(b"\x1b]7501;state=working:app=Codex\x07".to_vec());
    assert_eq!(agent_id(&workspace, &key), Some(AgentId::Codex));
}

#[test]
fn a_new_prompt_ends_the_run_and_a_result_keeps_its_agent_until_seen() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = workspace();
    let (key, mut filter) = running(&workspace, SessionKind::Shell, dir.path());

    filter.filter(b"\x1b]7501;state=working:app=codex\x07".to_vec());
    filter.filter(b"\x1b]133;A\x07".to_vec());
    assert_eq!(agent_id(&workspace, &key), None);

    filter.filter(b"\x1b]7501;state=done:app=codex\x07".to_vec());
    filter.filter(b"\x1b]133;A\x07".to_vec());
    assert_eq!(agent_id(&workspace, &key), Some(AgentId::Codex));
    // A key the user pressed: seen.
    workspace.report_input(&key, b"l", InputOrigin::User);
    assert_eq!(agent_id(&workspace, &key), None);
}

#[test]
fn the_exit_of_the_process_ends_the_run() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = workspace();
    let (key, mut filter) = running(&workspace, SessionKind::Shell, dir.path());
    filter.filter(b"\x1b]7501;state=error:app=aider\x07".to_vec());
    assert_eq!(agent_id(&workspace, &key), Some(AgentId::Aider));
    let launch = workspace.begin_launch(&key, LaunchMode::Fresh).unwrap();
    // A restart forgets everything.
    assert_eq!(agent_id(&workspace, &key), None);
    let mut filter = workspace.output_filter(&key, &launch).unwrap();
    assert!(workspace.terminal_started(&key, launch.generation, 2));
    filter.filter(b"\x1b]7501;state=working:app=aider\x07".to_vec());
    assert_eq!(agent_id(&workspace, &key), Some(AgentId::Aider));
    workspace.terminal_exited(
        &key,
        launch.generation,
        &termx_core::pty::ExitStatus::from_code(0),
    );
    assert_eq!(agent_id(&workspace, &key), None);
}

#[test]
fn a_claude_code_session_is_claude_code_and_a_background_one_is_never_probed() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = workspace();
    let probe = Probe::default();
    probe.set(Some(CODEX));
    probe.install(&workspace);

    let (claude, _f1) = running(&workspace, SessionKind::Claude, dir.path());
    let (background, _f2) = running(&workspace, SessionKind::Background, dir.path());
    assert_eq!(agent_id(&workspace, &claude), Some(AgentId::ClaudeCode));
    for _ in 0..10 {
        output(&workspace, &claude);
        output(&workspace, &background);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(probe.calls(), 0);
    assert_eq!(agent_id(&workspace, &claude), Some(AgentId::ClaudeCode));
    assert_eq!(agent_id(&workspace, &background), None);

    // Stopped, it is still a Claude Code session.
    workspace.stop_session(&claude).unwrap();
    assert_eq!(agent_id(&workspace, &claude), Some(AgentId::ClaudeCode));
}

#[test]
fn only_the_id_reaches_the_frontend() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = workspace();
    let (key, mut filter) = running(&workspace, SessionKind::Shell, dir.path());
    filter.filter(b"\x1b]7501;state=working:app=gemini-cli\x07".to_vec());
    let json = serde_json::to_value(workspace.session(&key).unwrap()).unwrap();
    assert_eq!(json["agentId"], "gemini-cli");
}

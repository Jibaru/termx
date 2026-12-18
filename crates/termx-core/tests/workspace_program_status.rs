//! What programs report about their status in their output (`OSC 7501`),
//! as the workspace reads it from the output filter of a session: without
//! the Claude Code plugin, together with its hooks, and for as long as the
//! lifetime rules keep it.

#![allow(clippy::unwrap_used)]

use termx_core::pty::ExitStatus;
use termx_core::session::OutputFilter;
use termx_core::workspace::layout::Placement;
use termx_core::workspace::{
    AgentSource, AgentState, AgentStatus, Direction, InputOrigin, LaunchMode, NewSession,
    SessionKey, SessionKind, Workspace, WorkspaceConfig,
};
use termx_protocol::HookEvent;

/// A running session of `kind`, with the filter its output goes through.
fn running(
    workspace: &Workspace,
    kind: SessionKind,
    dir: &std::path::Path,
) -> (SessionKey, u64, Box<dyn OutputFilter>) {
    let mut new = NewSession::new(kind, dir);
    if kind == SessionKind::Background {
        new.command = Some("brew upgrade".to_owned());
    }
    let session = workspace.create_session(new).unwrap();
    let launch = workspace
        .begin_launch(&session.id, LaunchMode::Fresh)
        .unwrap();
    let filter = workspace.output_filter(&session.id, &launch).unwrap();
    assert!(workspace.terminal_started(&session.id, launch.generation, 1));
    (session.id, launch.generation, filter)
}

fn agent_of(workspace: &Workspace, key: &SessionKey) -> Option<AgentState> {
    workspace.session(key).unwrap().agent
}

fn status(workspace: &Workspace, key: &SessionKey) -> Option<AgentStatus> {
    agent_of(workspace, key).map(|agent| agent.status)
}

fn hook(name: &str, at_ms: u64) -> HookEvent {
    HookEvent {
        name: name.to_owned(),
        claude_session_id: Some("0b9d6f7e-3c1a-4f3e-9a55-2f6f1f0f8a10".to_owned()),
        notification_type: None,
        tool: None,
        source: None,
        reason: None,
        agent: None,
        pid: None,
        at: at_ms * 1000,
    }
}

#[test]
fn a_shell_program_reports_without_the_plugin_and_its_output_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(WorkspaceConfig::in_memory());
    let (key, _, mut filter) = running(&workspace, SessionKind::Shell, dir.path());

    // "Installing updates", cut in two by the batching of the output.
    let output = b"$ brew upgrade\r\n\x1b]7501;state=working:app=brew:progress=40:msg=SW5zdGFsbGluZyB1cGRhdGVz\x1b\\";
    let (first, second) = output.split_at(30);
    let mut passed = filter.filter(first.to_vec());
    passed.extend(filter.filter(second.to_vec()));
    assert_eq!(passed, output, "the output is passed on unchanged");

    let agent = agent_of(&workspace, &key).unwrap();
    assert_eq!(agent.status, AgentStatus::Working);
    assert_eq!(agent.source, AgentSource::ProgramStatus);
    assert_eq!(agent.progress, Some(40));
    assert_eq!(agent.app.as_deref(), Some("brew"));
    assert_eq!(agent.message.as_deref(), Some("Installing updates"));
    assert_eq!(filter.take_reply(), None);

    filter.filter(b"\x1b]7501;state=blocked:kind=auth:app=brew\x07".to_vec());
    assert_eq!(status(&workspace, &key), Some(AgentStatus::WaitingForAuth));
}

#[test]
fn the_feature_query_is_answered_once_and_like_it_was_asked() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(WorkspaceConfig::in_memory());
    let (key, _, mut filter) = running(&workspace, SessionKind::Background, dir.path());

    filter.filter(b"\x1b]7501;?\x07\x1b]7501;?\x07".to_vec());
    assert_eq!(
        filter.take_reply().unwrap(),
        b"\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x07"
    );
    // Two queries at once get one answer, and a query is no state.
    assert_eq!(filter.take_reply(), None);
    assert_eq!(status(&workspace, &key), None);
}

#[test]
fn refused_reports_change_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(WorkspaceConfig::in_memory());
    let (key, _, mut filter) = running(&workspace, SessionKind::Shell, dir.path());

    let oversized = format!(
        "\x1b]7501;state=working:x={}\x07",
        "a".repeat(termx_core::program_status::parse::MAX_SEQUENCE_BYTES)
    );
    filter.filter(oversized.into_bytes());
    // "a\nb": a control character.
    filter.filter(b"\x1b]7501;state=working:msg=YQpi\x07".to_vec());
    filter.filter(b"\x1b]7501;state=working:msg=SR==\x07".to_vec());
    assert_eq!(status(&workspace, &key), None);
}

#[test]
fn done_outlives_the_process_until_the_user_has_seen_it() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(WorkspaceConfig::in_memory());
    let (key, generation, mut filter) = running(&workspace, SessionKind::Background, dir.path());
    filter.filter(
        b"\x1b]7501;state=working:id=build\x07\x1b]7501;state=done:msg=VXBncmFkZWQgMTIgcGFja2FnZXM=\x07"
            .to_vec(),
    );
    assert_eq!(status(&workspace, &key), Some(AgentStatus::Working));

    workspace.terminal_exited(&key, generation, &ExitStatus::from_code(0));
    let agent = agent_of(&workspace, &key).unwrap();
    assert_eq!((agent.status, agent.seen), (AgentStatus::Done, false));
    assert_eq!(agent.message.as_deref(), Some("Upgraded 12 packages"));
    // A late report of the terminal that is gone changes nothing.
    filter.filter(b"\x1b]7501;state=working\x07".to_vec());
    assert_eq!(status(&workspace, &key), Some(AgentStatus::Done));

    // The user shows it in the focused pane: seen, and dimmed.
    let pane = workspace.layout().focused();
    workspace.show_session(pane, Some(key.clone())).unwrap();
    let agent = agent_of(&workspace, &key).unwrap();
    assert_eq!((agent.status, agent.seen), (AgentStatus::Done, true));

    // Starting it again forgets it.
    workspace.begin_launch(&key, LaunchMode::Fresh).unwrap();
    assert_eq!(status(&workspace, &key), None);
}

#[test]
fn a_key_pressed_in_the_terminal_means_the_user_has_seen_it() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(WorkspaceConfig::in_memory());
    let (key, _, mut filter) = running(&workspace, SessionKind::Shell, dir.path());
    filter.filter(b"\x1b]7501;state=error\x07".to_vec());
    // The terminal answering a query of the program is not the user.
    workspace.report_input(&key, b"\x1b[24;1R", InputOrigin::User);
    assert!(!agent_of(&workspace, &key).unwrap().seen);
    workspace.report_input(&key, b"q", InputOrigin::User);
    let agent = agent_of(&workspace, &key).unwrap();
    assert_eq!((agent.status, agent.seen), (AgentStatus::Error, true));
}

#[test]
fn a_new_shell_prompt_ends_what_worked() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(WorkspaceConfig::in_memory());
    let (key, _, mut filter) = running(&workspace, SessionKind::Shell, dir.path());
    filter.filter(b"\x1b]7501;state=blocked:kind=permission\x07".to_vec());
    assert_eq!(
        status(&workspace, &key),
        Some(AgentStatus::WaitingForPermission)
    );
    // The program was killed; the shell prints its prompt.
    filter.filter(b"^C\r\n\x1b]133;A\x07$ ".to_vec());
    assert_eq!(status(&workspace, &key), None);
}

#[test]
fn a_stray_idle_and_a_new_prompt_never_hide_a_permission_wait() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(WorkspaceConfig::in_memory());
    let (key, _, mut filter) = running(&workspace, SessionKind::Claude, dir.path());
    let t = termx_core::workspace::now_ms();

    filter.filter(b"\x1b]7501;id=tool:state=idle\x07".to_vec());
    assert_eq!(status(&workspace, &key), Some(AgentStatus::Idle));
    filter.filter(b"\x1b]133;A\x07$ ".to_vec());
    assert_eq!(status(&workspace, &key), None);
    workspace
        .report_hook(&key, &hook("PermissionRequest", t))
        .unwrap();
    let agent = agent_of(&workspace, &key).unwrap();
    assert_eq!(
        (agent.status, agent.source),
        (AgentStatus::WaitingForPermission, AgentSource::Hooks)
    );
}

#[test]
fn the_program_speaks_for_itself_once_it_reports() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(WorkspaceConfig::in_memory());
    let (key, _, mut filter) = running(&workspace, SessionKind::Claude, dir.path());
    let t = termx_core::workspace::now_ms();

    workspace
        .report_hook(&key, &hook("UserPromptSubmit", t - 50))
        .unwrap();
    assert_eq!(
        agent_of(&workspace, &key).unwrap().source,
        AgentSource::Hooks
    );
    filter.filter(b"\x1b]7501;state=working\x07\x1b]7501;state=idle\x07".to_vec());
    assert_eq!(status(&workspace, &key), Some(AgentStatus::Idle));
    // A hook that ran after the idle (the interrupted tool failing) does
    // not bring back a working that nothing would end.
    workspace
        .report_hook(&key, &hook("PostToolUseFailure", t + 10))
        .unwrap();
    let agent = agent_of(&workspace, &key).unwrap();
    assert_eq!(
        (agent.status, agent.source),
        (AgentStatus::Idle, AgentSource::ProgramStatus)
    );
}

#[test]
fn only_focusing_or_picking_a_session_sees_it() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(WorkspaceConfig::in_memory());
    let (key, generation, mut filter) = running(&workspace, SessionKind::Shell, dir.path());
    filter.filter(b"\x1b]7501;state=done\x07".to_vec());
    let pane = workspace.layout().focused();

    // A split moves the focus to the new, empty pane; dragging the divider
    // says nothing of where the user looks.
    let other = workspace
        .split_pane(pane, Direction::Row, Placement::After, None)
        .unwrap();
    let split = match workspace.layout().root() {
        termx_core::workspace::Node::Split { id, .. } => *id,
        termx_core::workspace::Node::Pane { .. } => panic!("no split"),
    };
    workspace.resize_split(split, 0.3).unwrap();
    assert!(!agent_of(&workspace, &key).unwrap().seen);
    // A key the terminal sends on its own is not the user either.
    workspace.report_input(&key, b"\x1b[I", InputOrigin::User);
    assert!(!agent_of(&workspace, &key).unwrap().seen);

    // The session ends; the user clicks into its pane: seen.
    workspace.terminal_exited(&key, generation, &ExitStatus::from_code(0));
    assert!(!agent_of(&workspace, &key).unwrap().seen);
    workspace.focus_pane(pane).unwrap();
    assert!(agent_of(&workspace, &key).unwrap().seen);
    let _ = other;
}

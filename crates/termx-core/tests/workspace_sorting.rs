//! When the user last used each session (`Session::last_used_at`), what
//! counts as a use and what does not, how it is saved, and the order of the
//! sidebar built from it (`sidebar.sort = "recent"`).

// The helpers below are test code too: a failed `unwrap` is a failed test.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use termx_core::workspace::layout::Placement;
use termx_core::workspace::order::{SortMode, sidebar_order};
use termx_core::workspace::project::normalize;
use termx_core::workspace::store::STATE_FILE;
use termx_core::workspace::{
    Direction, InputOrigin, LaunchMode, NewSession, Session, SessionKey, SessionKind, USE_COALESCE,
    Workspace, WorkspaceConfig,
};
use termx_protocol::HookEvent;

/// A long time for the things a test does not want to happen on their own.
const NEVER: Duration = Duration::from_secs(3600);

/// A workspace in which nothing is saved or polled on its own.
fn quiet(state_dir: Option<&Path>) -> WorkspaceConfig {
    let mut config = match state_dir {
        Some(dir) => WorkspaceConfig::new(dir),
        None => WorkspaceConfig::in_memory(),
    };
    config.activity_coalesce = Duration::from_millis(1);
    config.save_debounce = NEVER;
    config.save_max_wait = NEVER;
    config.git_poll_interval = NEVER;
    config.lock_wait = Duration::ZERO;
    config
}

/// Lets the clock of milliseconds move on, so that two uses are told apart.
fn tick() {
    std::thread::sleep(Duration::from_millis(5));
}

fn folder(root: &tempfile::TempDir, name: &str) -> PathBuf {
    let folder = normalize(root.path()).join(name);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn create(workspace: &Workspace, kind: SessionKind, cwd: &Path) -> Session {
    let mut new = NewSession::new(kind, cwd);
    if kind == SessionKind::Background {
        new.command = Some("pnpm dev".to_owned());
    }
    workspace.create_session(new).unwrap()
}

/// A session that runs, as the application starts one.
fn running(workspace: &Workspace, kind: SessionKind, cwd: &Path) -> Session {
    let session = create(workspace, kind, cwd);
    let launch = workspace
        .begin_launch(&session.id, LaunchMode::Fresh)
        .unwrap();
    assert!(workspace.terminal_started(&session.id, launch.generation, 1));
    workspace.session(&session.id).unwrap()
}

fn used(workspace: &Workspace, key: &SessionKey) -> u64 {
    workspace.session(key).unwrap().last_used_at
}

fn show(workspace: &Workspace, key: &SessionKey) {
    let pane = workspace.layout().focused();
    workspace.show_session(pane, Some(key.clone())).unwrap();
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

// --- What counts as a use ------------------------------------------------------

#[test]
fn a_new_session_counts_as_used_when_it_was_created() {
    let root = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(quiet(None));
    let session = create(&workspace, SessionKind::Shell, &folder(&root, "app"));
    assert_eq!(session.last_used_at, session.created_at);
}

#[test]
fn showing_or_focusing_a_session_uses_it() {
    let root = tempfile::tempdir().unwrap();
    let app = folder(&root, "app");
    let workspace = Workspace::open(quiet(None));
    let a = create(&workspace, SessionKind::Shell, &app);
    let b = create(&workspace, SessionKind::Shell, &app);

    tick();
    let before = used(&workspace, &a.id);
    show(&workspace, &a.id);
    let shown = used(&workspace, &a.id);
    assert!(shown > before, "showing it in the focused pane uses it");

    // A new pane with `b`, which takes the focus: `b` is used. Focusing
    // the first pane again uses `a`, then `b` again, even within the
    // same second; focusing the pane that has the focus changes nothing.
    let first = workspace.layout().focused();
    tick();
    let second = workspace
        .split_pane(first, Direction::Row, Placement::After, Some(b.id.clone()))
        .unwrap();
    let split = used(&workspace, &b.id);
    assert!(split > shown);
    tick();
    workspace.focus_pane(first).unwrap();
    let a_used = used(&workspace, &a.id);
    assert!(a_used > split);
    tick();
    workspace.focus_pane(second).unwrap();
    let b_used = used(&workspace, &b.id);
    assert!(b_used > a_used);
    tick();
    workspace.focus_pane(second).unwrap();
    assert_eq!(used(&workspace, &b.id), b_used);
    assert_eq!(used(&workspace, &a.id), a_used);
}

#[test]
fn putting_back_what_was_shown_at_start_is_not_a_use() {
    let root = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(quiet(None));
    let session = create(&workspace, SessionKind::Shell, &folder(&root, "app"));
    tick();
    let pane = workspace.layout().focused();
    workspace
        .restore_session(pane, Some(session.id.clone()))
        .unwrap();
    assert_eq!(
        workspace.layout().session_of(pane).unwrap(),
        Some(&session.id)
    );
    assert_eq!(used(&workspace, &session.id), session.created_at);
}

#[test]
fn a_use_after_the_clock_went_back_counts() {
    let root = tempfile::tempdir().unwrap();
    let state = root.path().join("state");
    let app = folder(&root, "app");
    std::fs::create_dir_all(&state).unwrap();
    // Used, as far as the file says, an hour from now.
    let future = termx_core::workspace::now_ms() + 3_600_000;
    let file = serde_json::json!({
        "version": 1,
        "sessions": [{ "id": "s-a", "kind": "shell", "cwd": app, "createdAt": 1_000, "lastUsedAt": future }],
    });
    std::fs::write(state.join(STATE_FILE), file.to_string()).unwrap();
    let workspace = Workspace::open(quiet(Some(&state)));
    let key = SessionKey::from_raw("s-a").unwrap();
    let launch = workspace.begin_launch(&key, LaunchMode::Fresh).unwrap();
    assert!(workspace.terminal_started(&key, launch.generation, 1));

    workspace.report_input(&key, b"l", InputOrigin::User);
    let typed = used(&workspace, &key);
    assert!(typed < future, "typing is a use now");
}

#[test]
fn typing_uses_a_session_but_answers_of_the_terminal_do_not() {
    let root = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(quiet(None));
    let session = running(&workspace, SessionKind::Shell, &folder(&root, "app"));
    let key = session.id;
    let created = used(&workspace, &key);

    // A cursor position report, device attributes, a colour, the focus
    // coming in or going out: the terminal speaks, not the user.
    for answer in [
        &b"\x1b[24;1R"[..],
        b"\x1b[?62;22c",
        b"\x1b]11;rgb:1818/1818/1b1b\x07",
        b"\x1b[I",
        b"\x1b[O",
    ] {
        tick();
        workspace.report_input(&key, answer, InputOrigin::User);
        assert_eq!(used(&workspace, &key), created, "{answer:?}");
    }

    // A key typed by a program on the user's behalf (`sessionSend`).
    tick();
    workspace.report_input(&key, b"ls\r", InputOrigin::Program);
    assert_eq!(used(&workspace, &key), created);

    // A key the user pressed, more than a second after the last use.
    std::thread::sleep(USE_COALESCE + Duration::from_millis(10));
    workspace.report_input(&key, b"l", InputOrigin::User);
    let typed = used(&workspace, &key);
    assert!(typed > created);

    // More keys within a second are the same use: no change for each key.
    let subscription = workspace.subscribe();
    tick();
    workspace.report_input(&key, b"s", InputOrigin::User);
    assert_eq!(used(&workspace, &key), typed);
    assert_eq!(subscription.try_recv(), None);
}

#[test]
fn what_the_agent_or_the_program_does_is_not_a_use() {
    let root = tempfile::tempdir().unwrap();
    let workspace = Workspace::open(quiet(None));
    let session = running(&workspace, SessionKind::Claude, &folder(&root, "app"));
    let key = session.id;
    let created = used(&workspace, &key);

    for name in [
        "SessionStart",
        "UserPromptSubmit",
        "PermissionRequest",
        "Stop",
    ] {
        tick();
        workspace.report_hook(&key, &hook(name)).unwrap();
    }
    // Output, and a title the program sets.
    let activity = workspace.activity_handle(&key).unwrap();
    activity.touch();
    workspace.report_title(&key, "✳ Fix the login").unwrap();
    std::thread::sleep(Duration::from_millis(50));

    let after = workspace.session(&key).unwrap();
    assert!(after.agent.is_some(), "the hooks were heard");
    assert_eq!(after.last_used_at, created);
}

// --- Saving -------------------------------------------------------------------

#[test]
fn the_last_use_is_saved_and_restored() {
    let root = tempfile::tempdir().unwrap();
    let app = folder(&root, "app");
    let state = root.path().join("state");
    let (a, b) = {
        let workspace = Workspace::open(quiet(Some(&state)));
        let a = create(&workspace, SessionKind::Shell, &app);
        let b = create(&workspace, SessionKind::Shell, &app);
        tick();
        show(&workspace, &a.id);
        workspace.shutdown();
        (
            workspace.session(&a.id).unwrap(),
            workspace.session(&b.id).unwrap(),
        )
    };
    assert!(a.last_used_at > b.last_used_at);

    let workspace = Workspace::open(quiet(Some(&state)));
    assert_eq!(used(&workspace, &a.id), a.last_used_at);
    assert_eq!(used(&workspace, &b.id), b.last_used_at);
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(state.join(STATE_FILE)).unwrap()).unwrap();
    assert_eq!(saved["sessions"][0]["lastUsedAt"], a.last_used_at);
}

#[test]
fn a_session_saved_before_the_last_use_was_kept_counts_as_used_when_created() {
    let root = tempfile::tempdir().unwrap();
    let app = folder(&root, "app");
    let state = root.path().join("state");
    std::fs::create_dir_all(&state).unwrap();
    let file = serde_json::json!({
        "version": 1,
        "sessions": [{
            "id": "s-old",
            "kind": "shell",
            "cwd": app,
            "createdAt": 1_000,
            "lastActivityAt": 9_000,
        }],
    });
    std::fs::write(state.join(STATE_FILE), file.to_string()).unwrap();

    let workspace = Workspace::open(quiet(Some(&state)));
    let session = workspace
        .session(&SessionKey::from_raw("s-old").unwrap())
        .unwrap();
    // Not its activity: what its program did is not a use.
    assert_eq!(session.last_used_at, 1_000);
}

// --- The order of the sidebar -------------------------------------------------------

/// Titles of the sessions in the order of the sidebar.
fn titles(workspace: &Workspace, mode: SortMode) -> Vec<String> {
    let snapshot = workspace.snapshot();
    sidebar_order(&snapshot.sessions, &snapshot.projects, mode)
        .into_iter()
        .map(|session| session.title.clone())
        .collect()
}

fn named(workspace: &Workspace, kind: SessionKind, cwd: &Path, name: &str) -> SessionKey {
    let session = create(workspace, kind, cwd);
    workspace.rename_session(&session.id, Some(name)).unwrap();
    session.id
}

#[test]
fn recent_sorts_within_each_project_then_the_projects_with_background_last() {
    let root = tempfile::tempdir().unwrap();
    let app = folder(&root, "app");
    let notes = folder(&root, "notes");
    let workspace = Workspace::open(quiet(None));
    let app1 = named(&workspace, SessionKind::Shell, &app, "app 1");
    let app2 = named(&workspace, SessionKind::Shell, &app, "app 2");
    let notes1 = named(&workspace, SessionKind::Shell, &notes, "notes 1");
    let server = named(&workspace, SessionKind::Background, &app, "server");
    let tunnel = named(&workspace, SessionKind::Background, &notes, "tunnel");
    let notes2 = named(&workspace, SessionKind::Shell, &notes, "notes 2");

    let manual = ["app 1", "app 2", "notes 1", "notes 2", "server", "tunnel"];
    assert_eq!(titles(&workspace, SortMode::Manual), manual);

    for key in [&app2, &notes1, &tunnel, &server, &app1] {
        tick();
        show(&workspace, key);
    }
    // `app 1` was used last: its project first. Within `notes`, `notes 1`
    // was used after `notes 2` was created. The background commands stay
    // last, the one used last first.
    assert_eq!(
        titles(&workspace, SortMode::Recent),
        ["app 1", "app 2", "notes 1", "notes 2", "server", "tunnel"]
    );

    tick();
    show(&workspace, &notes2);
    assert_eq!(
        titles(&workspace, SortMode::Recent),
        ["notes 2", "notes 1", "app 1", "app 2", "server", "tunnel"]
    );
    // The order the user gave is untouched, for when they go back to it.
    assert_eq!(titles(&workspace, SortMode::Manual), manual);
}

#[test]
fn sessions_used_at_the_same_time_keep_the_order_of_the_user() {
    let root = tempfile::tempdir().unwrap();
    let state = root.path().join("state");
    let app = folder(&root, "app");
    std::fs::create_dir_all(&state).unwrap();
    let session = |id: &str| {
        serde_json::json!({
            "id": id, "kind": "shell", "cwd": app, "name": id,
            "createdAt": 1_000, "lastUsedAt": 5_000,
        })
    };
    let file = serde_json::json!({
        "version": 1,
        "sessions": [session("s-c"), session("s-a"), session("s-b")],
    });
    std::fs::write(state.join(STATE_FILE), file.to_string()).unwrap();

    let workspace = Workspace::open(quiet(Some(&state)));
    assert_eq!(titles(&workspace, SortMode::Recent), ["s-c", "s-a", "s-b"]);
}

#[test]
fn the_order_shown_can_be_kept_as_the_order_of_the_user() {
    let root = tempfile::tempdir().unwrap();
    let app = folder(&root, "app");
    let notes = folder(&root, "notes");
    let workspace = Workspace::open(quiet(None));
    let app1 = named(&workspace, SessionKind::Shell, &app, "app 1");
    let app2 = named(&workspace, SessionKind::Shell, &app, "app 2");
    let notes1 = named(&workspace, SessionKind::Shell, &notes, "notes 1");
    tick();
    show(&workspace, &app2);
    tick();
    show(&workspace, &notes1);
    let shown = titles(&workspace, SortMode::Recent);
    assert_eq!(shown, ["notes 1", "app 2", "app 1"]);

    let snapshot = workspace.snapshot();
    let order: Vec<SessionKey> =
        sidebar_order(&snapshot.sessions, &snapshot.projects, SortMode::Recent)
            .into_iter()
            .map(|session| session.id.clone())
            .collect();
    let notes_project = workspace.session(&notes1).unwrap().project.key;
    let app_project = workspace.session(&app1).unwrap().project.key;
    let subscription = workspace.subscribe();
    workspace.set_order(&order, &[notes_project, app_project]);
    assert_eq!(titles(&workspace, SortMode::Manual), shown);
    assert!(subscription.try_recv().is_some(), "the change is published");

    // Keys that name nothing are ignored; those not named keep their order,
    // after the others.
    let ghost = SessionKey::from_raw("s-ghost").unwrap();
    workspace.set_order(&[ghost, app1], &["nowhere".to_owned()]);
    assert_eq!(
        titles(&workspace, SortMode::Manual),
        ["notes 1", "app 1", "app 2"]
    );
}

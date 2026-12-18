//! Guards the shapes the frontend and the Rust side exchange.
//!
//! `apps/desktop/src/lib/ipc.contract.json` holds one example of everything
//! that crosses the boundary: sessions in every state, a snapshot, deltas,
//! the answers of commands and the requests the frontend sends. The test
//! below builds those examples from the real types and fails when the file
//! differs; `ipc.contract.test.ts` checks the TypeScript types of
//! `lib/ipc.ts` against the same file. A change on one side that is not
//! made on the other fails one of the two.
//!
//! After changing a type on purpose, write the file again and review the
//! difference:
//!
//! ```sh
//! TERMX_UPDATE_CONTRACT=1 cargo test -p termx-desktop contract
//! ```

use std::path::PathBuf;

use serde_json::{Value, json};
use termx_core::pty::ExitStatus;
use termx_core::workspace::launch::CLAUDE_MISSING_EXIT_CODE;
use termx_core::workspace::{
    AgentSource, AgentState, AgentStatus, Delta, Direction, Edge, GitInfo, LaunchFailure,
    LaunchMode, Layout, PersistenceMode, Placement, Project, ProjectKind, ResumeBlock, Session,
    SessionKey, SessionKind, SessionState, Snapshot,
};

use termx_core::agent_identity::AgentId;
use termx_core::claude::{
    Change, Consent, IntegrationError, IntegrationErrorKind, IntegrationStatus, PluginStatus,
};

use termx_core::config::{
    Diagnostic, DiagnosticKind, Effective, PatchOp, Platform, Severity, Snapshot as ConfigSnapshot,
    ThemeListing, theme,
};
use termx_core::preview::git::{ChangeStatus, DiffLine, FileDiff, Hunk, LineKind, Unavailable};
use termx_core::preview::{
    ChangedFile, Dimensions, DirEntry, EntryKind, FoundKind, Opened, Preview, PreviewKind,
    RepoChanges, Resolution, Resolved, TextEncoding,
};

use crate::appearance::{self, Accessibility, Appearance, Conditions};
use crate::claude::{SendEnded, SendRequested, SkillEnded, SkillRequested};
use crate::commands::claude::ClaudePreview;
use crate::commands::config::{ConfigChange, ImportedPrefs};
use crate::commands::error::{CommandError, ErrorKind};
use crate::commands::preview::OpenedExternal;
use crate::commands::session::{CreateSessionRequest, StartSessionRequest, StartedSession};
use crate::config::ConfigView;
use crate::notify::NotificationClicked;
use crate::notify::permission::NotificationPermission;
use crate::preview::PreviewChanged;
use crate::terminal::SessionEvent;
use crate::updates::{RestartAnswer, Status as UpdateStatus};
use termx_core::control::McpApproved;

/// Where the contract is kept, next to the types it guards.
const CONTRACT_FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../src/lib/ipc.contract.json");

fn key(name: &str) -> SessionKey {
    SessionKey::from_raw(name).unwrap()
}

fn git_project() -> Project {
    Project {
        key: "/work/app".to_owned(),
        name: "app".to_owned(),
        root: PathBuf::from("/work/app"),
        kind: ProjectKind::Git,
    }
}

fn folder_project() -> Project {
    Project {
        key: "/work/notes".to_owned(),
        name: "notes".to_owned(),
        root: PathBuf::from("/work/notes"),
        kind: ProjectKind::Folder,
    }
}

fn diagnostic(severity: Severity, kind: DiagnosticKind, key: &str, message: &str) -> Diagnostic {
    Diagnostic {
        severity,
        kind,
        file: "config.toml".to_owned(),
        key: Some(key.to_owned()),
        line: Some(3),
        column: Some(8),
        message: message.to_owned(),
    }
}

/// The configuration as the window gets it: the defaults of macOS, a file
/// with an error that was not used, and a warning.
fn config_view() -> ConfigView {
    ConfigView {
        snapshot: ConfigSnapshot {
            effective: std::sync::Arc::new(Effective::defaults(Platform::Macos)),
            errors: vec![diagnostic(
                Severity::Error,
                DiagnosticKind::Invalid,
                "font.size",
                "expected a number from 6 to 72, found the string \"big\"",
            )],
            warnings: vec![Diagnostic {
                key: None,
                line: None,
                column: None,
                ..diagnostic(
                    Severity::Warning,
                    DiagnosticKind::UnknownKey,
                    "",
                    "termx has no option \"fnot\": it is ignored. Did you mean \"font\"?",
                )
            }],
            set_keys: vec!["version".to_owned(), "font.size".to_owned()],
            file_exists: true,
            generation: 3,
            previewing: false,
        },
        path: "~/.config/termx/config.toml".to_owned(),
        available: true,
    }
}

/// The integration in each state the frontend shows.
fn claude_integration() -> Vec<IntegrationStatus> {
    vec![
        IntegrationStatus {
            claude_installed: true,
            plugin: PluginStatus::NotInstalled,
            version: None,
            consent: Consent::Unasked,
            error: None,
        },
        IntegrationStatus {
            claude_installed: true,
            plugin: PluginStatus::Installed,
            version: Some("0.1.0+plugin.1".to_owned()),
            consent: Consent::Accepted,
            error: None,
        },
        IntegrationStatus {
            claude_installed: true,
            plugin: PluginStatus::Outdated,
            version: Some("0.0.9+plugin.1".to_owned()),
            consent: Consent::Accepted,
            error: None,
        },
        IntegrationStatus {
            claude_installed: true,
            plugin: PluginStatus::Conflict,
            version: None,
            consent: Consent::Accepted,
            error: Some(IntegrationError {
                kind: IntegrationErrorKind::Conflict,
                message: "The termx plugin is turned off in ~/.claude/settings.json".to_owned(),
            }),
        },
        IntegrationStatus {
            claude_installed: true,
            plugin: PluginStatus::Blocked,
            version: Some("0.1.0+plugin.1".to_owned()),
            consent: Consent::Accepted,
            error: Some(IntegrationError {
                kind: IntegrationErrorKind::Blocked,
                message: "The managed settings of Claude Code allow managed hooks only".to_owned(),
            }),
        },
        IntegrationStatus {
            claude_installed: false,
            plugin: PluginStatus::Error,
            version: None,
            consent: Consent::Declined,
            error: Some(IntegrationError {
                kind: IntegrationErrorKind::InvalidSettings,
                message: "~/.claude/settings.json cannot be changed safely".to_owned(),
            }),
        },
    ]
}

/// A Claude Code session that runs in a linked worktree.
fn running_claude() -> Session {
    Session {
        id: key("s-claude"),
        kind: SessionKind::Claude,
        cwd: PathBuf::from("/work/app-review"),
        live_cwd: Some(PathBuf::from("/work/app-review/src")),
        command: None,
        title: "Login work".to_owned(),
        name: Some("Login work".to_owned()),
        task_title: None,
        auto_title: Some("Fix the login".to_owned()),
        project: git_project(),
        git: Some(GitInfo {
            branch: Some("review".to_owned()),
            commit: None,
            worktree: Some("app-review".to_owned()),
        }),
        state: SessionState::Running,
        terminal_id: Some(7),
        created_at: 1_795_716_000_000,
        last_activity_at: 1_795_716_005_340,
        last_used_at: 1_795_716_004_900,
        // What the hooks of Claude Code report.
        agent: Some(AgentState::new(
            AgentStatus::WaitingForPermission,
            Some(1_795_716_005_000),
            1_795_716_005_000,
        )),
        agent_id: Some(AgentId::ClaudeCode),
        claude_session_id: Some("0b9d6f7e-3c1a-4f3e-9a55-2f6f1f0f8a10".to_owned()),
        // The conversation it followed before the user started fresh.
        previous_claude_session_id: Some("5c1f2a9e-7b44-4d0e-8f3a-6e2b9d1c0a77".to_owned()),
        warning: None,
        // Created with `--model opus --dangerously-skip-permissions`.
        resume_args: vec!["--model".to_owned(), "opus".to_owned()],
        dropped_flags: vec!["--dangerously-skip-permissions".to_owned()],
        resume_block: None,
    }
}

/// A shell restored from the previous run, outside any repository.
fn dormant_shell() -> Session {
    Session {
        id: key("s-shell"),
        kind: SessionKind::Shell,
        cwd: PathBuf::from("/work/notes"),
        live_cwd: None,
        command: None,
        title: "Tidy the notes".to_owned(),
        name: None,
        task_title: Some("Tidy the notes".to_owned()),
        auto_title: None,
        project: folder_project(),
        git: None,
        state: SessionState::Dormant,
        terminal_id: None,
        created_at: 1_795_700_000_000,
        last_activity_at: 1_795_700_100_000,
        // Never used since it was created.
        last_used_at: 1_795_700_000_000,
        agent: None,
        agent_id: None,
        claude_session_id: None,
        previous_claude_session_id: None,
        warning: None,
        resume_args: Vec::new(),
        dropped_flags: Vec::new(),
        resume_block: None,
    }
}

/// A background command that is about to start, on a detached commit.
fn starting_background() -> Session {
    Session {
        id: key("s-tunnel"),
        kind: SessionKind::Background,
        command: Some("ngrok http 3000".to_owned()),
        title: "ngrok http 3000".to_owned(),
        git: Some(GitInfo {
            branch: None,
            commit: Some("0123456".to_owned()),
            worktree: None,
        }),
        state: SessionState::Starting,
        // Its shell profile has not let the command start yet.
        warning: Some(LaunchFailure::launch_unconfirmed()),
        cwd: PathBuf::from("/work/app"),
        project: git_project(),
        ..dormant_shell()
    }
}

/// A Claude Code session that ended because `claude` is not installed.
fn failed_claude() -> Session {
    Session {
        id: key("s-failed"),
        kind: SessionKind::Claude,
        title: "Claude Code".to_owned(),
        state: SessionState::Exited {
            code: Some(CLAUDE_MISSING_EXIT_CODE),
            signal: None,
            failure: Some(LaunchFailure::claude_not_found("claude")),
        },
        agent_id: Some(AgentId::ClaudeCode),
        ..dormant_shell()
    }
}

/// A Claude Code session restored from the previous run whose resume
/// failed: it is not resumed again.
fn blocked_claude() -> Session {
    Session {
        id: key("s-blocked"),
        kind: SessionKind::Claude,
        title: "Claude Code".to_owned(),
        claude_session_id: Some("7d2e4f61-0a9b-4c3d-b5e6-1f2a3b4c5d6e".to_owned()),
        resume_block: Some(ResumeBlock::resume_failed("Claude Code exited with code 1")),
        agent_id: Some(AgentId::ClaudeCode),
        ..dormant_shell()
    }
}

/// A background command that runs through `sudo`: never started again.
fn elevated_background() -> Session {
    Session {
        id: key("s-sudo"),
        kind: SessionKind::Background,
        command: Some("sudo tail -f /var/log/system.log".to_owned()),
        title: "sudo tail -f /var/log/system.log".to_owned(),
        resume_block: Some(ResumeBlock::elevated(Some("sudo"))),
        ..dormant_shell()
    }
}

/// The kinds of [`ResumeBlock`], as the frontend sees them.
fn resume_block_kinds() -> Vec<Value> {
    [
        ResumeBlock::folder_missing(),
        ResumeBlock::conversation_not_found(),
        ResumeBlock::resume_failed("x"),
        ResumeBlock::elevated(None),
    ]
    .iter()
    .map(|block| serde_json::to_value(block).unwrap()["kind"].clone())
    .collect()
}

/// A shell that was ended by a signal.
fn killed_shell() -> Session {
    Session {
        id: key("s-killed"),
        state: SessionState::Exited {
            code: None,
            signal: Some("Hangup".to_owned()),
            failure: None,
        },
        ..dormant_shell()
    }
}

/// A shell whose program reports its status itself (`OSC 7501`).
fn reporting_shell() -> Session {
    Session {
        id: key("s-brew"),
        state: SessionState::Running,
        terminal_id: Some(9),
        agent: Some(
            AgentState::new(AgentStatus::Working, None, 1_795_700_090_000).from_program(
                Some(40),
                Some("Installing updates".to_owned()),
                Some("brew".to_owned()),
            ),
        ),
        ..dormant_shell()
    }
}

/// A shell where Codex runs, recognised by its process.
fn codex_shell() -> Session {
    Session {
        id: key("s-codex"),
        state: SessionState::Running,
        terminal_id: Some(11),
        agent_id: Some(AgentId::Codex),
        ..dormant_shell()
    }
}

/// Two panes side by side, the second one stacked on an empty third.
fn layout() -> Layout {
    let mut layout = Layout::default();
    let first = layout.focused();
    layout.show(first, Some(key("s-claude"))).unwrap();
    let second = layout
        .split(
            first,
            Direction::Row,
            Placement::After,
            Some(key("s-shell")),
        )
        .unwrap();
    layout
        .split(second, Direction::Column, Placement::After, None)
        .unwrap();
    layout.focus(second).unwrap();
    layout
}

fn snapshot() -> Snapshot {
    Snapshot {
        revision: 42,
        sessions: vec![
            running_claude(),
            dormant_shell(),
            starting_background(),
            failed_claude(),
            killed_shell(),
            reporting_shell(),
            codex_shell(),
            blocked_claude(),
            elevated_background(),
        ],
        projects: vec![git_project(), folder_project()],
        layout: layout(),
        recent_folders: vec![PathBuf::from("/work/app"), PathBuf::from("/work/notes")],
        persistence: PersistenceMode::Primary,
    }
}

/// A token as the Rust side gives them.
const TOKEN: &str = "6f1c0d2e9a4b47c8b3e5f60718293a4b";

/// What `preview_resolve_paths` answers: a file at a line, a folder, and a
/// text that names nothing.
fn resolutions() -> Vec<Resolution> {
    vec![
        Resolution {
            candidate: "src/main.rs:42:7".to_owned(),
            resolved: Some(Resolved {
                path: "/work/app/src/main.rs".to_owned(),
                display_path: "src/main.rs".to_owned(),
                kind: FoundKind::File,
                outside: false,
                line: Some(42),
                column: Some(7),
                token: TOKEN.to_owned(),
            }),
        },
        Resolution {
            candidate: "/etc/nginx".to_owned(),
            resolved: Some(Resolved {
                path: "/etc/nginx".to_owned(),
                display_path: "/etc/nginx".to_owned(),
                kind: FoundKind::Directory,
                outside: true,
                line: None,
                column: None,
                token: "0a1b2c3d4e5f60718293a4b5c6d7e8f9".to_owned(),
            }),
        },
        Resolution {
            candidate: "missing.rs".to_owned(),
            resolved: None,
        },
    ]
}

fn preview(kind: PreviewKind) -> Preview {
    Preview {
        path: "/work/app/README.md".to_owned(),
        display_path: "README.md".to_owned(),
        kind,
        language: None,
        text: None,
        encoding: None,
        lossy: false,
        truncated: false,
        size_bytes: 1834,
        image_url: None,
        entries: None,
        modified_at: 1_795_716_005_000,
        media_type: None,
        dimensions: None,
    }
}

/// What `preview_read` answers, for each kind.
fn previews() -> Vec<Preview> {
    vec![
        Preview {
            language: Some("markdown"),
            text: Some("# termx\n".to_owned()),
            encoding: Some(TextEncoding::Utf8),
            ..preview(PreviewKind::Markdown)
        },
        Preview {
            path: "/work/app/src/main.rs".to_owned(),
            display_path: "src/main.rs".to_owned(),
            language: Some("rust"),
            text: Some("fn main() {}\n".to_owned()),
            encoding: Some(TextEncoding::Utf8),
            truncated: true,
            size_bytes: 3_145_728,
            ..preview(PreviewKind::Code)
        },
        Preview {
            path: "/work/app/docs/logo.png".to_owned(),
            display_path: "docs/logo.png".to_owned(),
            image_url: Some(format!("termx-preview://localhost/{TOKEN}?v=1795716005000")),
            media_type: Some("image/png"),
            dimensions: Some(Dimensions {
                width: 1280,
                height: 640,
            }),
            ..preview(PreviewKind::Image)
        },
        Preview {
            path: "/work/app/notes.txt".to_owned(),
            display_path: "notes.txt".to_owned(),
            text: Some("caf\u{fffd}\n".to_owned()),
            encoding: Some(TextEncoding::Utf16le),
            lossy: true,
            ..preview(PreviewKind::Text)
        },
        Preview {
            path: "/work/app/app.db".to_owned(),
            display_path: "app.db".to_owned(),
            media_type: Some("application/vnd.sqlite3"),
            ..preview(PreviewKind::Binary)
        },
        Preview {
            path: "/work/app/src".to_owned(),
            display_path: "src".to_owned(),
            size_bytes: 0,
            entries: Some(vec![
                DirEntry {
                    name: "bin".to_owned(),
                    kind: EntryKind::Directory,
                },
                DirEntry {
                    name: "main.rs".to_owned(),
                    kind: EntryKind::File,
                },
                DirEntry {
                    name: "current".to_owned(),
                    kind: EntryKind::Symlink,
                },
                DirEntry {
                    name: "socket".to_owned(),
                    kind: EntryKind::Other,
                },
            ]),
            ..preview(PreviewKind::Directory)
        },
        Preview {
            path: "/work/app/docs/design.pdf".to_owned(),
            display_path: "docs/design.pdf".to_owned(),
            media_type: Some("application/pdf"),
            size_bytes: 482_133,
            ..preview(PreviewKind::Pdf)
        },
    ]
}

/// What `git_file_diff` answers: a diff, and none.
fn file_diffs() -> Vec<FileDiff> {
    vec![
        FileDiff {
            available: true,
            reason: None,
            reason_kind: None,
            hunks: vec![Hunk {
                header: "@@ -1,3 +1,3 @@ fn main".to_owned(),
                lines: vec![
                    DiffLine {
                        kind: LineKind::Context,
                        old_line: Some(1),
                        new_line: Some(1),
                        text: "one".to_owned(),
                    },
                    DiffLine {
                        kind: LineKind::Del,
                        old_line: Some(2),
                        new_line: None,
                        text: "two".to_owned(),
                    },
                    DiffLine {
                        kind: LineKind::Add,
                        old_line: None,
                        new_line: Some(2),
                        text: "deux".to_owned(),
                    },
                ],
            }],
            truncated: false,
            binary: false,
            status: Some(ChangeStatus::Modified),
        },
        FileDiff {
            available: false,
            reason: Some(Unavailable::NotARepository.message().to_owned()),
            reason_kind: Some(Unavailable::NotARepository),
            hunks: vec![],
            truncated: false,
            binary: false,
            status: None,
        },
    ]
}

/// What `git_repo_changes` answers: the changes, and none.
fn repo_changes() -> Vec<RepoChanges> {
    vec![
        RepoChanges {
            available: true,
            reason: None,
            reason_kind: None,
            root: "/work/app-review".to_owned(),
            files: vec![
                ChangedFile {
                    path: "src/main.rs".to_owned(),
                    status: ChangeStatus::Modified,
                    old_path: None,
                    token: TOKEN.to_owned(),
                },
                ChangedFile {
                    path: "docs/new name.md".to_owned(),
                    status: ChangeStatus::Renamed,
                    old_path: Some("docs/old name.md".to_owned()),
                    token: "0a1b2c3d4e5f60718293a4b5c6d7e8f9".to_owned(),
                },
            ],
            truncated: false,
        },
        RepoChanges {
            available: false,
            reason: Some(Unavailable::GitMissing.message().to_owned()),
            reason_kind: Some(Unavailable::GitMissing),
            root: String::new(),
            files: vec![],
            truncated: false,
        },
    ]
}

/// The window on each platform, and on a Mac set to reduce transparency.
fn window_appearances() -> Vec<Appearance> {
    let none = Conditions::default();
    vec![
        Appearance::new(&appearance::plan(appearance::Platform::Macos, None), none),
        Appearance::new(
            &appearance::plan(appearance::Platform::Macos, None),
            Conditions {
                accessibility: Accessibility {
                    reduce_transparency: true,
                    increase_contrast: true,
                },
                page_opaque: false,
                fullscreen: true,
            },
        ),
        Appearance::new(
            &appearance::plan(appearance::Platform::Windows, Some(22_631)),
            none,
        ),
        Appearance::new(&appearance::plan(appearance::Platform::Linux, None), none),
    ]
}

/// Everything that crosses the boundary, as the frontend receives or
/// sends it.
fn contract() -> Value {
    let full_delta = Delta {
        revision: 43,
        sessions: vec![running_claude()],
        removed: vec![key("s-killed")],
        session_order: Some(vec![key("s-claude"), key("s-shell")]),
        projects: Some(vec![git_project()]),
        layout: Some(layout()),
        recent_folders: Some(vec![PathBuf::from("/work/app")]),
        persistence: Some(PersistenceMode::Failing {
            reason: "No space left on device (os error 28)".to_owned(),
            since: 1_795_716_005_000,
        }),
    };
    let empty_delta = Delta {
        revision: 44,
        sessions: vec![],
        removed: vec![],
        session_order: None,
        projects: None,
        layout: None,
        recent_folders: None,
        persistence: None,
    };
    let mut missing_claude = SessionEvent::from(&ExitStatus::from_code(CLAUDE_MISSING_EXIT_CODE));
    let SessionEvent::Exit { failure, .. } = &mut missing_claude;
    *failure = Some(LaunchFailure::claude_not_found("claude"));

    let command_errors: Vec<CommandError> = [
        ErrorKind::ClaudeNotFound,
        ErrorKind::FolderMissing,
        ErrorKind::InvalidCommand,
        ErrorKind::SpawnFailed,
        ErrorKind::LaunchUnconfirmed,
        ErrorKind::StorageFull,
        ErrorKind::NotFound,
        ErrorKind::InvalidArgument,
        ErrorKind::SessionRunning,
        ErrorKind::ResumeBlocked,
        ErrorKind::InvalidSettings,
        ErrorKind::Conflict,
        ErrorKind::PermissionDenied,
        ErrorKind::SenderMissing,
        ErrorKind::TokenExpired,
        ErrorKind::NotPermitted,
        ErrorKind::TooLarge,
        ErrorKind::Internal,
    ]
    .into_iter()
    .map(|kind| CommandError {
        command: "session_start",
        kind,
        message: "what happened, for the user".to_owned(),
    })
    .collect();

    let mut contract = json!({
        "comment": "Examples of what the frontend and the Rust side exchange. Written by \
                    `TERMX_UPDATE_CONTRACT=1 cargo test -p termx-desktop contract`; do not \
                    edit by hand. See src-tauri/src/contract.rs.",
        "snapshot": snapshot(),
        "deltas": [full_delta, empty_delta],
        "persistence": [
            PersistenceMode::Primary,
            PersistenceMode::Secondary,
            PersistenceMode::Disabled { reason: "the state file cannot be read".to_owned() },
            PersistenceMode::Memory,
            PersistenceMode::Failing {
                reason: "No space left on device (os error 28)".to_owned(),
                since: 1_795_716_005_000,
            },
        ],
        "launchFailures": [
            LaunchFailure::claude_not_found("claude"),
            LaunchFailure::folder_missing(),
            LaunchFailure::InvalidCommand {
                message: "This background session has no command to run.".to_owned(),
            },
            LaunchFailure::spawn_failed("too many open files"),
            LaunchFailure::launch_unconfirmed(),
        ],
        "commandErrors": command_errors,
        "claudeIntegration": claude_integration(),
        "claudePreview": ClaudePreview {
            changes: vec![
                Change {
                    path: "~/Library/Application Support/termx/claude-plugin".to_owned(),
                    description: "Write the termx plugin for Claude Code.".to_owned(),
                },
                Change {
                    path: "~/.claude/settings.json".to_owned(),
                    description: "Set \"termx@termx\" to true in \"enabledPlugins\".".to_owned(),
                },
            ],
            note: Some("Your existing settings and hooks are kept as they are: termx adds two entries to settings.json.".to_owned()),
        },
        "notificationClicked": NotificationClicked {
            session_id: "s-claude".to_owned(),
        },
        "sendRequested": SendRequested {
            id: 3,
            session_id: "s-shell".to_owned(),
            session_title: "Dev server".to_owned(),
            session_project: "app".to_owned(),
            session_kind: "shell".to_owned(),
            caller_id: Some("s-claude".to_owned()),
            caller_title: Some("Login work".to_owned()),
            text: "npm test".to_owned(),
            keys: vec!["enter".to_owned()],
            timeout_ms: 60_000,
        },
        "sendEnded": SendEnded { id: 3 },
        "skillRequested": SkillRequested {
            id: 4,
            agent: "claude".to_owned(),
            action: "setup".to_owned(),
            caller_id: Some("s-claude".to_owned()),
            caller_title: Some("Login work".to_owned()),
            caller_kind: Some("claude".to_owned()),
            changes: vec![Change {
                path: "~/.claude/settings.json".to_owned(),
                description: "Set \"termx@termx\" to true in \"enabledPlugins\".".to_owned(),
            }],
            timeout_ms: 120_000,
        },
        "skillEnded": SkillEnded { id: 4 },
        "mcpApproved": McpApproved { allow_send: true, read_all: false },
        "notificationPermission": [
            NotificationPermission::Granted,
            NotificationPermission::Denied,
            NotificationPermission::Prompt,
            NotificationPermission::Unbundled,
        ],
        "windowAppearances": window_appearances(),
        "updateStatuses": [
            UpdateStatus::Idle,
            UpdateStatus::Checking { manual: true },
            UpdateStatus::UpToDate { version: "0.1.0".to_owned() },
            UpdateStatus::Downloading {
                version: "0.2.0".to_owned(),
                received: 1_048_576,
                total: Some(12_582_912),
            },
            UpdateStatus::Ready {
                version: "0.2.0".to_owned(),
                install_on_quit: true,
            },
            UpdateStatus::Available {
                version: "0.2.0".to_owned(),
                url: crate::updates::release_url("0.2.0"),
            },
            UpdateStatus::Failed {
                message: "error sending request".to_owned(),
                manual: true,
            },
            UpdateStatus::Unavailable {
                reason: "development builds do not update themselves".to_owned(),
            },
        ],
        "restartAnswers": [
            RestartAnswer::Restarting,
            RestartAnswer::SessionsRunning { running: 2 },
        ],
        "startedSession": StartedSession {
            terminal: 7,
            ack_batch_bytes: 8192,
            windows_build_number: Some(22631),
        },
        "exitEvents": [
            SessionEvent::from(&ExitStatus::from_code(3)),
            missing_claude,
        ],
        "config": config_view(),
        "configChange": ConfigChange {
            applied: false,
            problems: vec![diagnostic(
                Severity::Error,
                DiagnosticKind::Keybinding,
                "keybindings.new_session",
                "\"ctrl+c\" is kept for the program in the terminal",
            )],
            config: config_view(),
        },
        "themeListings": [
            ThemeListing {
                id: "termx-light".to_owned(),
                theme: theme::builtin("termx-light"),
                error: None,
            },
            ThemeListing {
                id: "broken".to_owned(),
                theme: None,
                error: Some("themes/broken.toml:2:10: ui.accent: \"blue\" is not a colour".to_owned()),
            },
        ],
        "enums": {
            "sessionKind": [SessionKind::Claude, SessionKind::Shell, SessionKind::Background],
            "sessionStatus": ["dormant", "starting", "running", "exited"],
            "projectKind": [ProjectKind::Git, ProjectKind::Folder],
            "launchMode": [LaunchMode::Fresh, LaunchMode::Resume],
            "direction": [Direction::Row, Direction::Column],
            "placement": [Placement::Before, Placement::After],
            "edge": [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom, Edge::Center],
            "pluginStatus": [
                PluginStatus::NotInstalled,
                PluginStatus::Installed,
                PluginStatus::Outdated,
                PluginStatus::Conflict,
                PluginStatus::Blocked,
                PluginStatus::Error,
            ],
            "integrationErrorKind": [
                IntegrationErrorKind::InvalidSettings,
                IntegrationErrorKind::Conflict,
                IntegrationErrorKind::Blocked,
                IntegrationErrorKind::SenderMissing,
                IntegrationErrorKind::PermissionDenied,
                IntegrationErrorKind::StorageFull,
                IntegrationErrorKind::NotFound,
                IntegrationErrorKind::Io,
            ],
            "consent": [Consent::Unasked, Consent::Accepted, Consent::Declined],
            "severity": [Severity::Error, Severity::Warning],
            "diagnosticKind": [
                DiagnosticKind::Io,
                DiagnosticKind::Syntax,
                DiagnosticKind::Invalid,
                DiagnosticKind::UnknownKey,
                DiagnosticKind::Deprecated,
                DiagnosticKind::Keybinding,
                DiagnosticKind::Theme,
                DiagnosticKind::Contrast,
                DiagnosticKind::Version,
                DiagnosticKind::RequiresUser,
                DiagnosticKind::More,
            ],
            "agentStatus": [
                AgentStatus::Working,
                AgentStatus::WaitingForPermission,
                AgentStatus::WaitingForAuth,
                AgentStatus::WaitingForInput,
                AgentStatus::Done,
                AgentStatus::Error,
                AgentStatus::Idle,
                AgentStatus::Unknown,
            ],
            "agentSource": [AgentSource::Hooks, AgentSource::ProgramStatus],
            "agentId": AgentId::ALL,
            "resumeBlockKind": resume_block_kinds(),
        },
        // What the frontend sends. The test checks that the Rust side reads
        // each of them as intended.
        "requests": {
            "createSession": [
                { "kind": "shell" },
                {
                    "kind": "background",
                    "cwd": "/work/app",
                    "command": "pnpm dev",
                    "name": "dev server",
                    "show": false,
                },
                {
                    "kind": "claude",
                    "cwd": "/work/app",
                    "args": "--model opus --add-dir '../shared lib'",
                },
            ],
            "startSession": [
                { "cols": 120, "rows": 40 },
                { "mode": "resume", "cols": 80, "rows": 24 },
            ],
            "configChanges": [
                { "op": "set", "key": "font.size", "value": 15 },
                { "op": "set", "key": "keybindings.close_pane", "value": { "macos": "cmd+alt+w" } },
                { "op": "unset", "key": "terminal.renderer" },
            ],
            "importPrefs": [
                { "sidebarWidth": 320, "sidebarVisible": false, "notifyWhenWaiting": true, "notifyWhenDone": true },
                {},
            ],
        },
    });
    // In parts: one `json!` with all of it is past the recursion limit of
    // the macro.
    if let (Value::Object(all), Value::Object(previews)) = (&mut contract, preview_examples()) {
        all.extend(previews);
    }
    if let (Value::Object(enums), Value::Object(more)) = (&mut contract["enums"], preview_enums()) {
        enums.extend(more);
    }
    contract
}

/// The links and previews, as the frontend receives them.
fn preview_examples() -> Value {
    json!({
        "previewResolutions": resolutions(),
        "previews": previews(),
        "fileDiffs": file_diffs(),
        "repoChanges": repo_changes(),
        "openedExternal": [
            OpenedExternal { opened: Opened::Editor },
            OpenedExternal { opened: Opened::Vscode },
            OpenedExternal { opened: Opened::Default },
            OpenedExternal { opened: Opened::Revealed },
        ],
        "previewChanged": PreviewChanged { token: TOKEN.to_owned() },
        "previewUnwatched": PreviewChanged { token: TOKEN.to_owned() },
    })
}

/// The enumerations of the links and previews.
fn preview_enums() -> Value {
    json!({
        "foundKind": [FoundKind::File, FoundKind::Directory],
        "previewKind": [
            PreviewKind::Markdown,
            PreviewKind::Code,
            PreviewKind::Image,
            PreviewKind::Text,
            PreviewKind::Binary,
            PreviewKind::Directory,
            PreviewKind::Pdf,
        ],
        "textEncoding": [TextEncoding::Utf8, TextEncoding::Utf16le, TextEncoding::Utf16be],
        "entryKind": [EntryKind::File, EntryKind::Directory, EntryKind::Symlink, EntryKind::Other],
        "diffLineKind": [LineKind::Context, LineKind::Add, LineKind::Del],
        "changeStatus": [
            ChangeStatus::Modified,
            ChangeStatus::Added,
            ChangeStatus::Deleted,
            ChangeStatus::Renamed,
            ChangeStatus::Untracked,
        ],
        "gitUnavailable": [
            Unavailable::GitMissing,
            Unavailable::NotARepository,
            Unavailable::Directory,
            Unavailable::TimedOut,
            Unavailable::Failed,
            Unavailable::UnsafeRepository,
        ],
        "opened": [Opened::Editor, Opened::Vscode, Opened::Default, Opened::Revealed],
    })
}

#[test]
fn the_contract_file_matches_the_types_of_the_rust_side() {
    let contract = contract();
    if std::env::var_os("TERMX_UPDATE_CONTRACT").is_some() {
        let mut text = serde_json::to_string_pretty(&contract).unwrap();
        text.push('\n');
        std::fs::write(CONTRACT_FILE, text).unwrap();
    }

    let text = std::fs::read_to_string(CONTRACT_FILE)
        .expect("the contract file is missing: see src-tauri/src/contract.rs");
    let on_disk: Value = serde_json::from_str(&text).expect("the contract file is not JSON");

    assert_eq!(
        on_disk, contract,
        "the shapes sent to the frontend changed: update lib/ipc.ts, then write the contract \
         again with TERMX_UPDATE_CONTRACT=1 (see src-tauri/src/contract.rs)"
    );
}

#[test]
fn the_configuration_requests_are_read_as_intended() {
    let contract = contract();
    let changes: Vec<PatchOp> =
        serde_json::from_value(contract["requests"]["configChanges"].clone()).unwrap();
    assert_eq!(
        changes,
        [
            PatchOp::Set {
                key: "font.size".into(),
                value: json!(15)
            },
            PatchOp::Set {
                key: "keybindings.close_pane".into(),
                value: json!({ "macos": "cmd+alt+w" })
            },
            PatchOp::Unset {
                key: "terminal.renderer".into()
            },
        ]
    );
    let prefs: Vec<ImportedPrefs> =
        serde_json::from_value(contract["requests"]["importPrefs"].clone()).unwrap();
    assert_eq!(prefs[0].sidebar_width, Some(320));
    assert_eq!(prefs[0].sidebar_visible, Some(false));
    assert_eq!(prefs[1], ImportedPrefs::default());
}

#[test]
fn the_statuses_listed_are_those_of_the_states() {
    let statuses: Vec<Value> = [
        SessionState::Dormant,
        SessionState::Starting,
        SessionState::Running,
        SessionState::Exited {
            code: None,
            signal: None,
            failure: None,
        },
    ]
    .iter()
    .map(|state| serde_json::to_value(state).unwrap()["status"].clone())
    .collect();

    assert_eq!(contract()["enums"]["sessionStatus"], Value::from(statuses));
}

#[test]
fn the_requests_of_the_frontend_are_read_as_intended() {
    let contract = contract();
    let create: Vec<CreateSessionRequest> =
        serde_json::from_value(contract["requests"]["createSession"].clone()).unwrap();
    let start: Vec<StartSessionRequest> =
        serde_json::from_value(contract["requests"]["startSession"].clone()).unwrap();

    assert_eq!(
        create,
        [
            CreateSessionRequest {
                kind: SessionKind::Shell,
                cwd: None,
                command: None,
                name: None,
                show: None,
                args: None,
            },
            CreateSessionRequest {
                kind: SessionKind::Background,
                cwd: Some(PathBuf::from("/work/app")),
                command: Some("pnpm dev".to_owned()),
                name: Some("dev server".to_owned()),
                show: Some(false),
                args: None,
            },
            CreateSessionRequest {
                kind: SessionKind::Claude,
                cwd: Some(PathBuf::from("/work/app")),
                command: None,
                name: None,
                show: None,
                args: Some("--model opus --add-dir '../shared lib'".to_owned()),
            },
        ]
    );
    assert_eq!(
        start,
        [
            StartSessionRequest {
                mode: LaunchMode::Fresh,
                cols: 120,
                rows: 40
            },
            StartSessionRequest {
                mode: LaunchMode::Resume,
                cols: 80,
                rows: 24
            },
        ]
    );
}

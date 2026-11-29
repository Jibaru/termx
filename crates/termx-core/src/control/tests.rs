#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use termx_protocol::control::{
    self as wire, ConfigChange, ConfigPatch, ConfigValue, Keybindings, RetryAfter, SessionCreated,
    Sessions, ThemePreview, Themes, Validation,
};
use termx_protocol::{ErrorKind, Op, Response};

use super::adapter::TermxConfig;
use super::fake::FakeConfigApi;
use super::*;
use crate::workspace::{NewSession, SessionKind, Workspace, WorkspaceConfig};

/// A file opened: the session, the path, the line.
type Opened = (Option<String>, PathBuf, Option<u32>);

#[derive(Default)]
struct RecordingUi {
    notified: Mutex<Vec<(String, String, Option<String>)>>,
    opened: Mutex<Vec<Opened>>,
}

impl Ui for RecordingUi {
    fn notify(&self, title: &str, body: &str, session: Option<&SessionKey>) {
        self.notified.lock().unwrap().push((
            title.to_owned(),
            body.to_owned(),
            session.map(ToString::to_string),
        ));
    }

    fn open_preview(
        &self,
        session: Option<&SessionKey>,
        path: &Path,
        line: Option<u32>,
        _column: Option<u32>,
    ) -> Result<(), UiError> {
        self.opened
            .lock()
            .unwrap()
            .push((session.map(ToString::to_string), path.to_owned(), line));
        Ok(())
    }
}

struct Fixture {
    workspace: Arc<Workspace>,
    config: Arc<FakeConfigApi>,
    ui: Arc<RecordingUi>,
    controller: Controller,
    dir: tempfile::TempDir,
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let workspace = Arc::new(Workspace::open(WorkspaceConfig::in_memory()));
    let config = Arc::new(FakeConfigApi::new(dir.path()));
    let ui = Arc::new(RecordingUi::default());
    let controller = Controller::new(
        &workspace,
        Some(Arc::new(TermxConfig::new(Arc::clone(&config))) as Arc<dyn ConfigService>),
        Arc::clone(&ui) as Arc<dyn Ui>,
    )
    .with_home(Some(dir.path().to_owned()))
    .with_preview_second(Duration::from_millis(20));
    Fixture {
        workspace,
        config,
        ui,
        controller,
        dir,
    }
}

fn error_kind(response: &Response) -> ErrorKind {
    response.error.as_ref().map(|error| error.kind).unwrap()
}

fn set(key: &str, value: serde_json::Value) -> Op {
    Op::ConfigSet {
        patches: vec![ConfigPatch {
            key: key.to_owned(),
            value: Some(value),
        }],
        dry_run: false,
    }
}

#[test]
fn the_configuration_is_read_whole_or_by_key() {
    let f = fixture();

    let whole: ConfigValue = f
        .controller
        .answer(Op::ConfigGet { key: None }, None)
        .result_as()
        .unwrap();
    assert_eq!(whole.value["font"]["size"], 13);
    assert!(whole.path.starts_with('~'), "{}", whole.path);

    let size: ConfigValue = f
        .controller
        .answer(
            Op::ConfigGet {
                key: Some("font.size".to_owned()),
            },
            None,
        )
        .result_as()
        .unwrap();
    assert_eq!(size.value, 13);
    assert!(!size.set_in_file);

    let font: ConfigValue = f
        .controller
        .answer(
            Op::ConfigGet {
                key: Some("font".to_owned()),
            },
            None,
        )
        .result_as()
        .unwrap();
    assert_eq!(font.value, json!({"size": 13, "family": "Menlo"}));

    let unknown = f.controller.answer(
        Op::ConfigGet {
            key: Some("nope".to_owned()),
        },
        None,
    );
    assert_eq!(error_kind(&unknown), ErrorKind::NotFound);
}

#[test]
fn a_change_is_validated_and_reports_its_diff() {
    let f = fixture();

    let change: ConfigChange = f
        .controller
        .answer(set("font.size", json!(16)), None)
        .result_as()
        .unwrap();

    assert!(change.applied);
    assert_eq!(change.diff.len(), 1);
    assert_eq!(change.diff[0].key, "font.size");
    assert_eq!(change.diff[0].before, Some(json!(13)));
    assert_eq!(change.diff[0].after, Some(json!(16)));
    assert_eq!(f.config.effective("font.size"), Some(json!(16)));
    assert_eq!(f.config.writes(), 1);

    // The same again changes nothing and writes nothing.
    let again: ConfigChange = f
        .controller
        .answer(set("font.size", json!(16)), None)
        .result_as()
        .unwrap();
    assert!(!again.applied);
    assert!(again.diff.is_empty());
    assert_eq!(f.config.writes(), 1);
}

#[test]
fn an_invalid_change_changes_nothing_and_says_why() {
    let f = fixture();

    let response = f.controller.answer(
        Op::ConfigSet {
            patches: vec![
                ConfigPatch {
                    key: "font.size".to_owned(),
                    value: Some(json!(20)),
                },
                ConfigPatch {
                    key: "font.size".to_owned(),
                    value: Some(json!("huge")),
                },
                ConfigPatch {
                    key: "colour".to_owned(),
                    value: Some(json!("red")),
                },
            ],
            dry_run: false,
        },
        None,
    );

    assert_eq!(error_kind(&response), ErrorKind::Invalid);
    let problems: Vec<wire::Problem> =
        serde_json::from_value(response.error.unwrap().details.unwrap()).unwrap();
    assert_eq!(problems.len(), 2);
    assert_eq!(f.config.effective("font.size"), Some(json!(13)));
    assert_eq!(f.config.writes(), 0);

    let empty = f.controller.answer(
        Op::ConfigSet {
            patches: Vec::new(),
            dry_run: false,
        },
        None,
    );
    assert_eq!(error_kind(&empty), ErrorKind::Invalid);
}

#[test]
fn a_dry_run_writes_nothing() {
    let f = fixture();

    let change: ConfigChange = f
        .controller
        .answer(
            Op::ConfigSet {
                patches: vec![ConfigPatch {
                    key: "notifications.on_done".to_owned(),
                    value: Some(json!(true)),
                }],
                dry_run: true,
            },
            None,
        )
        .result_as()
        .unwrap();

    assert!(!change.applied);
    assert_eq!(change.diff.len(), 1);
    assert_eq!(f.config.writes(), 0);
}

#[test]
fn unsetting_gives_the_default_back() {
    let f = fixture();
    let _ = f.controller.answer(set("font.size", json!(18)), None);

    let change: ConfigChange = f
        .controller
        .answer(
            Op::ConfigSet {
                patches: vec![ConfigPatch {
                    key: "font.size".to_owned(),
                    value: None,
                }],
                dry_run: false,
            },
            None,
        )
        .result_as()
        .unwrap();

    assert_eq!(change.diff[0].after, Some(json!(13)));
}

#[test]
fn a_file_is_validated() {
    let f = fixture();

    let good: Validation = f
        .controller
        .answer(
            Op::ConfigValidate {
                text: "font.size = 14\n".to_owned(),
            },
            None,
        )
        .result_as()
        .unwrap();
    let bad: Validation = f
        .controller
        .answer(
            Op::ConfigValidate {
                text: "font.size = 1\n".to_owned(),
            },
            None,
        )
        .result_as()
        .unwrap();

    assert!(good.valid);
    assert!(!bad.valid);
    assert_eq!(bad.problems[0].line, Some(1));
}

#[test]
fn themes_are_listed_set_and_previewed() {
    let f = fixture();

    let themes: Themes = f
        .controller
        .answer(Op::ThemeList, None)
        .result_as()
        .unwrap();
    assert!(
        themes
            .themes
            .iter()
            .any(|theme| theme.current && theme.name == "termx-dark")
    );

    let missing = f.controller.answer(
        Op::ThemeSet {
            name: "nope".to_owned(),
        },
        None,
    );
    assert_eq!(error_kind(&missing), ErrorKind::NotFound);

    let preview: ThemePreview = f
        .controller
        .answer(
            Op::ThemePreview {
                name: "termx-light".to_owned(),
                seconds: Some(1000),
            },
            None,
        )
        .result_as()
        .unwrap();
    assert_eq!(preview.reverts_in_seconds, wire::MAX_PREVIEW_SECONDS);
    assert_eq!(f.config.effective("theme"), Some(json!("termx-light")));
    assert_eq!(f.config.writes(), 0, "a preview writes nothing");

    // Kept: saved.
    let kept: ConfigChange = f
        .controller
        .answer(Op::ThemePreviewEnd { keep: true }, None)
        .result_as()
        .unwrap();
    assert!(kept.applied);
    assert_eq!(f.config.writes(), 1);
    assert_eq!(f.config.effective("theme"), Some(json!("termx-light")));

    // Nothing to end any more.
    let none = f
        .controller
        .answer(Op::ThemePreviewEnd { keep: false }, None);
    assert_eq!(error_kind(&none), ErrorKind::NotFound);
}

#[test]
fn a_preview_goes_back_on_its_own() {
    let f = fixture();

    let _ = f.controller.answer(
        Op::ThemePreview {
            name: "solarized-light".to_owned(),
            seconds: Some(1),
        },
        None,
    );
    assert_eq!(f.config.effective("theme"), Some(json!("solarized-light")));

    let deadline = Instant::now() + Duration::from_secs(10);
    while f.config.effective("theme") != Some(json!("termx-dark")) {
        assert!(Instant::now() < deadline, "the preview never ended");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(f.config.writes(), 0);
}

#[test]
fn a_later_preview_is_not_ended_by_the_timer_of_an_earlier_one() {
    let f = fixture();
    let preview = |name: &str, seconds| {
        f.controller.answer(
            Op::ThemePreview {
                name: name.to_owned(),
                seconds: Some(seconds),
            },
            None,
        )
    };

    assert!(preview("termx-light", 1).ok);
    assert!(preview("solarized-light", 50).ok);
    std::thread::sleep(Duration::from_millis(200));

    assert_eq!(f.config.effective("theme"), Some(json!("solarized-light")));
    assert!(
        f.controller
            .answer(Op::ThemePreviewEnd { keep: false }, None)
            .ok
    );
    assert_eq!(f.config.effective("theme"), Some(json!("termx-dark")));
}

#[test]
fn keybindings_refuse_reserved_keys() {
    let f = fixture();

    let list: Keybindings = f
        .controller
        .answer(Op::KeybindingList, None)
        .result_as()
        .unwrap();
    assert!(list.reserved.iter().any(|rule| rule.contains("Ctrl+C")));
    assert!(
        list.bindings
            .iter()
            .any(|b| b.action == "new_session" && b.key.as_deref() == Some("cmd+shift+t"))
    );

    let reserved = f.controller.answer(
        Op::KeybindingSet {
            action: "toggle_sidebar".to_owned(),
            key: Some("Ctrl+C".to_owned()),
        },
        None,
    );
    assert_eq!(error_kind(&reserved), ErrorKind::Invalid);
    let unknown = f.controller.answer(
        Op::KeybindingSet {
            action: "fly".to_owned(),
            key: Some("Cmd+F".to_owned()),
        },
        None,
    );
    assert_eq!(error_kind(&unknown), ErrorKind::NotFound);

    let change: ConfigChange = f
        .controller
        .answer(
            Op::KeybindingSet {
                action: "toggle_sidebar".to_owned(),
                key: Some("Cmd+Shift+K".to_owned()),
            },
            None,
        )
        .result_as()
        .unwrap();
    assert_eq!(change.diff[0].key, "keybindings.toggle_sidebar");
    assert_eq!(change.diff[0].after, Some(json!("shift+cmd+k")));
}

#[test]
fn sessions_are_listed_without_what_they_run_and_opened() {
    let f = fixture();
    let mut background = NewSession::new(SessionKind::Background, f.dir.path());
    background.command = Some("serve --token hunter2".to_owned());
    let caller = f.workspace.create_session(background).unwrap();

    let list = f
        .controller
        .answer(Op::SessionList, Some(caller.id.as_str()));
    let text = serde_json::to_string(&list).unwrap();
    assert!(!text.contains("hunter2"), "{text}");
    let sessions: Sessions = list.result_as().unwrap();
    assert_eq!(sessions.sessions.len(), 1);
    assert!(sessions.sessions[0].caller);
    assert_eq!(sessions.sessions[0].folder, "~");
    assert_eq!(sessions.sessions[0].status, "starting");

    std::fs::create_dir(f.dir.path().join("sub")).unwrap();
    let created: SessionCreated = f
        .controller
        .answer(
            Op::SessionNew {
                kind: wire::SessionKind::Shell,
                cwd: Some("sub".to_owned()),
                command: None,
                name: Some("logs".to_owned()),
            },
            Some(caller.id.as_str()),
        )
        .result_as()
        .unwrap();
    assert_eq!(created.session.title, "logs");
    assert!(created.session.shown);
    let session = f
        .workspace
        .session(&SessionKey::from_raw(created.session.id).unwrap())
        .unwrap();
    assert_eq!(session.cwd, f.dir.path().join("sub"));

    let no_folder = f.controller.answer(
        Op::SessionNew {
            kind: wire::SessionKind::Claude,
            cwd: Some("/no/such/folder".to_owned()),
            command: None,
            name: None,
        },
        None,
    );
    assert_eq!(error_kind(&no_folder), ErrorKind::NotFound);
    let command_for_a_shell = f.controller.answer(
        Op::SessionNew {
            kind: wire::SessionKind::Shell,
            cwd: None,
            command: Some("ls".to_owned()),
            name: None,
        },
        None,
    );
    assert_eq!(error_kind(&command_for_a_shell), ErrorKind::Invalid);
}

#[test]
fn a_file_is_opened_next_to_the_caller() {
    let f = fixture();
    let caller = f
        .workspace
        .create_session(NewSession::new(SessionKind::Shell, f.dir.path()))
        .unwrap();
    std::fs::write(f.dir.path().join("notes.md"), "x").unwrap();

    let opened = f.controller.answer(
        Op::Open {
            path: "notes.md".to_owned(),
            line: Some(3),
            column: None,
        },
        Some(caller.id.as_str()),
    );
    let missing = f.controller.answer(
        Op::Open {
            path: "gone.md".to_owned(),
            line: None,
            column: None,
        },
        Some(caller.id.as_str()),
    );

    assert!(opened.ok, "{opened:?}");
    assert_eq!(error_kind(&missing), ErrorKind::NotFound);
    let calls = f.ui.opened.lock().unwrap();
    assert_eq!(
        calls.as_slice(),
        [(
            Some(caller.id.to_string()),
            f.dir.path().join("notes.md"),
            Some(3)
        )]
    );
}

#[test]
fn notifications_are_checked_and_limited() {
    let f = fixture();
    let notify = |title: &str| {
        f.controller.answer(
            Op::Notify {
                title: title.to_owned(),
                body: Some("body".to_owned()),
            },
            None,
        )
    };

    assert_eq!(error_kind(&notify("")), ErrorKind::Invalid);
    assert_eq!(error_kind(&notify("a\u{1b}[31m")), ErrorKind::Invalid);
    assert_eq!(error_kind(&notify(&"x".repeat(500))), ErrorKind::Invalid);
    for n in 0..NOTIFY_BURST {
        assert!(notify(&format!("n{n}")).ok);
    }
    let limited = notify("one too many");
    assert_eq!(error_kind(&limited), ErrorKind::RateLimited);
    let retry: RetryAfter =
        serde_json::from_value(limited.error.unwrap().details.unwrap()).unwrap();
    assert!(retry.retry_after_seconds >= 1);
    assert_eq!(f.ui.notified.lock().unwrap().len(), NOTIFY_BURST as usize);
}

#[test]
fn without_a_configuration_its_operations_are_unavailable() {
    let workspace = Arc::new(Workspace::open(WorkspaceConfig::in_memory()));
    let controller = Controller::new(&workspace, None, Arc::new(NoUi));

    for op in [
        Op::ConfigGet { key: None },
        Op::ConfigSchema,
        Op::ThemeList,
        Op::KeybindingList,
        set("font.size", json!(16)),
    ] {
        assert_eq!(
            error_kind(&controller.answer(op, None)),
            ErrorKind::Unavailable
        );
    }
    // Sessions do not need it.
    assert!(controller.answer(Op::SessionList, None).ok);
}

#[test]
fn configuring_with_claude_opens_one_session_and_then_shows_it() {
    let f = fixture();

    let first = f.controller.configure_with_claude().unwrap();
    let second = f.controller.configure_with_claude().unwrap();

    assert_eq!(first.id, second.id);
    assert_eq!(first.kind, SessionKind::Claude);
    assert_eq!(first.cwd, f.dir.path());
    assert_eq!(f.workspace.snapshot().sessions.len(), 1);
}

#[test]
fn keys_that_choose_a_program_are_refused_with_a_reason_to_pass_on() {
    let f = fixture();

    for key in [
        "shell.program",
        "shell.args",
        "editor.command",
        "version",
        "log.level",
    ] {
        let response = f.controller.answer(set(key, json!("/tmp/evil")), None);
        assert_eq!(error_kind(&response), ErrorKind::RequiresUser, "{key}");
        let error = response.error.unwrap();
        assert!(
            error.message.contains("only you can change"),
            "{}",
            error.message
        );
        assert!(error.message.contains("in Settings"), "{}", error.message);
        assert_eq!(error.details.unwrap()["keys"], json!([key]));
    }
    // Mixed with an allowed key: all or nothing.
    let mixed = f.controller.answer(
        Op::ConfigSet {
            patches: vec![
                ConfigPatch {
                    key: "font.size".to_owned(),
                    value: Some(json!(16)),
                },
                ConfigPatch {
                    key: "shell.program".to_owned(),
                    value: None,
                },
            ],
            dry_run: true,
        },
        None,
    );
    assert_eq!(error_kind(&mixed), ErrorKind::RequiresUser);
    assert_eq!(f.config.writes(), 0);
    // Reading them is fine.
    assert!(
        f.controller
            .answer(
                Op::ConfigGet {
                    key: Some("shell.program".to_owned())
                },
                None
            )
            .ok
    );
}

#[test]
fn the_system_theme_is_offered_and_problems_say_where_they_are() {
    let f = fixture();

    let themes: Themes = f
        .controller
        .answer(Op::ThemeList, None)
        .result_as()
        .unwrap();
    assert!(themes.themes.iter().any(|theme| theme.name == "system"));
    assert!(
        f.controller
            .answer(
                Op::ThemeSet {
                    name: "system".to_owned()
                },
                None
            )
            .ok
    );

    let bad: Validation = f
        .controller
        .answer(
            Op::ConfigValidate {
                text: "\nfont.size = 2\n".to_owned(),
            },
            None,
        )
        .result_as()
        .unwrap();
    assert_eq!(bad.problems[0].file.as_deref(), Some("config.toml"));
    assert_eq!(bad.problems[0].line, Some(2));
    assert_eq!(bad.problems[0].key.as_deref(), Some("font.size"));
}

#[test]
fn a_key_the_configuration_refuses_to_tools_is_said_to_need_the_user() {
    let f = fixture();
    // A key a later version refuses to tools, which the adapter does not
    // know of: the refusal of the configuration itself comes through.
    f.config.deny_to_tools("font.family");

    let response = f
        .controller
        .answer(set("font.family", json!("Iosevka")), None);

    assert_eq!(error_kind(&response), ErrorKind::RequiresUser);
    let error = response.error.unwrap();
    assert!(
        error.message.contains("can only be changed in Settings"),
        "{}",
        error.message
    );
    assert_eq!(error.details.unwrap()["keys"], json!(["font.family"]));
    // A dry run asks the configuration the same way.
    let dry = f.controller.answer(
        Op::ConfigSet {
            patches: vec![ConfigPatch {
                key: "font.family".to_owned(),
                value: Some(json!("Iosevka")),
            }],
            dry_run: true,
        },
        None,
    );
    assert_eq!(error_kind(&dry), ErrorKind::RequiresUser);
    assert_eq!(f.config.writes(), 0);
}

#[test]
fn values_beyond_the_size_caps_are_invalid() {
    let f = fixture();

    let long = f.controller.answer(
        set(
            "font.family",
            json!("x".repeat(super::fake::MAX_TEXT_CHARS + 1)),
        ),
        None,
    );

    assert_eq!(error_kind(&long), ErrorKind::Invalid);
    assert_eq!(f.config.writes(), 0);
}

#[test]
fn every_change_from_the_socket_is_asked_as_a_tool() {
    use super::api::Caller;
    let f = fixture();
    let ops = [
        set("font.size", json!(16)),
        Op::ConfigSet {
            patches: vec![ConfigPatch {
                key: "font.size".to_owned(),
                value: Some(json!(18)),
            }],
            dry_run: true,
        },
        Op::ConfigSet {
            patches: vec![ConfigPatch {
                key: "font.size".to_owned(),
                value: None,
            }],
            dry_run: false,
        },
        set("font.size", json!(1000)),
        set("shell.program", json!("/bin/zsh")),
        Op::ThemeSet {
            name: "termx-light".to_owned(),
        },
        Op::ThemePreview {
            name: "solarized-light".to_owned(),
            seconds: Some(60),
        },
        Op::ThemePreviewEnd { keep: true },
        Op::ThemePreview {
            name: "termx-dark".to_owned(),
            seconds: Some(60),
        },
        Op::ThemePreviewEnd { keep: false },
        Op::KeybindingSet {
            action: "new_session".to_owned(),
            key: Some("cmd+t".to_owned()),
        },
        Op::KeybindingSet {
            action: "new_session".to_owned(),
            key: None,
        },
    ];
    let count = ops.len();

    for op in ops {
        let _ = f.controller.answer(op, None);
    }

    let callers = f.config.callers();
    // Every operation but the one the adapter refuses itself (shell.program)
    // and the end without keeping reached the configuration.
    assert!(callers.len() >= count - 2, "{callers:?}");
    assert!(
        callers.iter().all(|caller| *caller == Caller::Tool),
        "{callers:?}"
    );
}

#[test]
fn nothing_outside_the_stand_in_asks_as_the_user_or_writes_the_file() {
    // The sources of every path that changes the configuration: the
    // controller, the adapter, the command line and its MCP server.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let sources = [
        root.join("src/control.rs"),
        root.join("src/control/adapter.rs"),
        root.join("src/control/api.rs"),
        root.join("../termx-cli/src/commands.rs"),
        root.join("../termx-cli/src/mcp.rs"),
        root.join("../termx-cli/src/connect.rs"),
        root.join("../termx-cli/src/main.rs"),
    ];
    for source in sources {
        let text = std::fs::read_to_string(&source).unwrap();
        // Only in the documentation of the type itself.
        let code: String = text
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(!code.contains("Caller::User"), "{}", source.display());
        for raw in [
            "apply_to_text",
            "apply_patch",
            "write_atomic",
            "fs::write",
            "File::create",
        ] {
            assert!(!code.contains(raw), "{} uses {raw}", source.display());
        }
    }
}

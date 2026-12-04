//! Tests of the service: resolving against real folders, the scope of the
//! tokens, the limits of reading, Git against real repositories, the
//! external editor and watching.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use super::*;
use crate::workspace::project::normalize;

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
    previews: Previews,
    alive: Arc<Mutex<HashSet<String>>>,
    changes: mpsc::Receiver<String>,
    unwatched: Arc<Mutex<Vec<String>>>,
}

fn key(name: &str) -> SessionKey {
    SessionKey::from_raw(name).unwrap()
}

impl Fixture {
    fn new() -> Self {
        Self::with_ttl(GRANT_TTL)
    }

    fn with_ttl(ttl: Duration) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = normalize(dir.path());
        let alive = Arc::new(Mutex::new(HashSet::from([
            "s-1".to_owned(),
            "s-2".to_owned(),
        ])));
        let (tx, changes) = mpsc::channel();
        let tx = Mutex::new(tx);
        let known = Arc::clone(&alive);
        let unwatched = Arc::new(Mutex::new(Vec::new()));
        let stopped = Arc::clone(&unwatched);
        let previews = Previews::new(PreviewConfig {
            grant_ttl: ttl,
            image_url_base: "termx-preview://localhost/".to_owned(),
            session_exists: Box::new(move |key| lock(&known).contains(key.as_str())),
            on_change: Box::new(move |token| {
                let _ = lock(&tx).send(token.to_owned());
            }),
            on_unwatched: Box::new(move |token| {
                lock(&stopped).push(token.to_owned());
            }),
        });
        previews.set_editor(None);
        Self {
            _dir: dir,
            root,
            previews,
            alive,
            changes,
            unwatched,
        }
    }

    fn write(&self, relative: &str, content: impl AsRef<[u8]>) -> PathBuf {
        let path = self.root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, content).unwrap();
        path
    }

    fn places(&self) -> Places {
        Places {
            cwd: Some(self.root.clone()),
            project_root: Some(self.root.clone()),
            home: Some(self.root.join("home")),
            ..Places::default()
        }
    }

    fn resolve_in(&self, places: &Places, candidate: &str) -> Option<Resolved> {
        self.previews
            .resolve(&key("s-1"), places, &[candidate.to_owned()])
            .remove(0)
            .resolved
    }

    fn resolve(&self, candidate: &str) -> Option<Resolved> {
        self.resolve_in(&self.places(), candidate)
    }

    fn token(&self, candidate: &str) -> String {
        self.resolve(candidate)
            .unwrap_or_else(|| panic!("{candidate:?} was not found"))
            .token
    }

    fn close(&self, session: &str) {
        lock(&self.alive).remove(session);
    }
}

#[test]
fn printed_paths_are_found_with_their_line_and_column() {
    let f = Fixture::new();
    let main = f.write("src/main.rs", "fn main() {}\n");
    let readme = f.write("README.md", "# x\n");
    let notes = f.write("docs/my notes.md", "x");
    let spanish = f.write("docs/ñandú.md", "x");
    let japanese = f.write("docs/日本語.md", "x");
    let home_file = f.write("home/notes.md", "x");
    let main_text = main.to_string_lossy().into_owned();

    let mut table: Vec<(String, &Path, Option<u32>, Option<u32>)> = vec![
        ("src/main.rs:42:7".into(), &main, Some(42), Some(7)),
        ("src/main.rs".into(), &main, None, None),
        ("./README.md".into(), &readme, None, None),
        ("README.md.".into(), &readme, None, None),
        ("`docs/my notes.md`".into(), &notes, None, None),
        ("(src/main.rs:3)".into(), &main, Some(3), None),
        ("\"src/main.rs\",".into(), &main, None, None),
        ("docs/ñandú.md:3.".into(), &spanish, Some(3), None),
        ("docs/日本語.md".into(), &japanese, None, None),
        ("~/notes.md".into(), &home_file, None, None),
        ("a/src/main.rs".into(), &main, None, None),
        ("b/src/main.rs:9".into(), &main, Some(9), None),
        (format!("{main_text}:12"), &main, Some(12), None),
        (format!("{main_text}(12,3)"), &main, Some(12), Some(3)),
        (
            format!("File \"{main_text}\", line 12, in f"),
            &main,
            Some(12),
            None,
        ),
        ("src/main.rs\", line 4".into(), &main, Some(4), None),
    ];
    let uri = url::Url::from_file_path(&main).unwrap().to_string();
    table.push((format!("{uri}#L5"), &main, Some(5), None));
    if cfg!(windows) {
        table.push((main_text.replace('\\', "/"), &main, None, None));
        table.push((r"src\main.rs:8".into(), &main, Some(8), None));
    }

    for (candidate, path, line, column) in &table {
        let resolved = f
            .resolve(candidate)
            .unwrap_or_else(|| panic!("{candidate:?} was not found"));
        assert_eq!(Path::new(&resolved.path), *path, "{candidate:?}");
        assert_eq!(resolved.kind, FoundKind::File, "{candidate:?}");
        assert_eq!(
            (resolved.line, resolved.column),
            (*line, *column),
            "{candidate:?}"
        );
        assert!(is_token(&resolved.token));
    }
}

#[test]
fn folders_are_found_and_missing_paths_are_not() {
    let f = Fixture::new();
    f.write("src/main.rs", "");

    let folder = f.resolve("src/").unwrap();
    assert_eq!(folder.kind, FoundKind::Directory);
    assert_eq!(Path::new(&folder.path), f.root.join("src"));
    for missing in [
        "missing.rs",
        "src/missing.rs:3",
        "",
        "   ",
        "~/missing",
        "\u{1b}[0m",
    ] {
        assert_eq!(f.resolve(missing), None, "{missing:?}");
    }
}

#[test]
fn the_live_folder_comes_first_then_the_start_then_the_project() {
    let f = Fixture::new();
    for dir in ["live", "start", "project"] {
        f.write(&format!("{dir}/x.txt"), dir);
    }
    f.write("project/only-here.txt", "");
    let places = Places {
        live_cwd: Some(f.root.join("live")),
        cwd: Some(f.root.join("start")),
        project_root: Some(f.root.join("project")),
        ..Places::default()
    };
    let found = |candidate: &str| PathBuf::from(f.resolve_in(&places, candidate).unwrap().path);
    assert_eq!(found("x.txt"), f.root.join("live").join("x.txt"));
    assert_eq!(
        found("only-here.txt"),
        f.root.join("project").join("only-here.txt")
    );

    let without_live = Places {
        live_cwd: None,
        ..places.clone()
    };
    assert_eq!(
        PathBuf::from(f.resolve_in(&without_live, "x.txt").unwrap().path),
        f.root.join("start").join("x.txt")
    );
    // Shown relative to the project.
    assert_eq!(
        f.resolve_in(&places, "only-here.txt").unwrap().display_path,
        "only-here.txt"
    );
}

#[test]
fn paths_outside_the_project_are_shown_from_home() {
    let f = Fixture::new();
    f.write("home/a/b.md", "");
    f.write("project/x", "");
    let places = Places {
        project_root: Some(f.root.join("project")),
        ..f.places()
    };
    let resolved = f.resolve_in(&places, "~/a/b.md").unwrap();
    let separator = std::path::MAIN_SEPARATOR;
    assert_eq!(
        resolved.display_path,
        format!("~{separator}a{separator}b.md")
    );
}

#[test]
fn a_batch_is_bounded() {
    let f = Fixture::new();
    f.write("x.txt", "");
    let candidates: Vec<String> = (0..MAX_BATCH + 10).map(|_| "x.txt".to_owned()).collect();
    let answers = f.previews.resolve(&key("s-1"), &f.places(), &candidates);
    assert_eq!(answers.len(), candidates.len());
    assert!(answers[..MAX_BATCH].iter().all(|a| a.resolved.is_some()));
    assert!(answers[MAX_BATCH..].iter().all(|a| a.resolved.is_none()));
}

#[test]
fn answers_are_remembered_for_a_moment() {
    let f = Fixture::new();
    assert_eq!(f.resolve("later.txt"), None);
    f.write("later.txt", "");
    // Still the remembered answer...
    assert_eq!(f.resolve("later.txt"), None);
    // ...but not for long, and another session asks afresh.
    let other = f
        .previews
        .resolve(&key("s-2"), &f.places(), &["later.txt".to_owned()]);
    assert!(other[0].resolved.is_some());
}

#[test]
fn resolving_is_quick() {
    let f = Fixture::new();
    for i in 0..20 {
        f.write(&format!("src/file{i}.rs"), "");
    }
    let candidates: Vec<String> = (0..40).map(|i| format!("src/file{i}.rs:{i}:2")).collect();
    let started = Instant::now();
    let answers = f.previews.resolve(&key("s-1"), &f.places(), &candidates);
    let cold = started.elapsed();
    let started = Instant::now();
    let _ = f.previews.resolve(&key("s-1"), &f.places(), &candidates);
    let warm = started.elapsed();
    assert_eq!(answers.iter().filter(|a| a.resolved.is_some()).count(), 20);
    // Printed for the record of the pull request; generous bounds only.
    println!("resolve 40 candidates: cold {cold:?}, cached {warm:?}");
    assert!(cold < RESOLVE_BUDGET, "{cold:?}");
}

#[cfg(unix)]
#[test]
fn symbolic_links_are_followed_to_what_they_point_at() {
    let f = Fixture::new();
    let target = f.write("real/target.md", "x");
    std::os::unix::fs::symlink(&target, f.root.join("link.md")).unwrap();
    std::os::unix::fs::symlink(f.root.join("nowhere"), f.root.join("dangling.md")).unwrap();
    std::os::unix::fs::symlink("/dev/null", f.root.join("null.md")).unwrap();

    assert_eq!(PathBuf::from(f.resolve("link.md").unwrap().path), target);
    assert_eq!(f.resolve("dangling.md"), None);
    assert_eq!(f.resolve("null.md"), None);
}

#[cfg(unix)]
#[test]
fn devices_pipes_and_sockets_are_never_resolved() {
    let f = Fixture::new();
    assert_eq!(f.resolve("/dev/null"), None);
    assert_eq!(f.resolve("/dev/zero"), None);
    let fifo = f.root.join("pipe");
    let made = Command::new("mkfifo").arg(&fifo).status().unwrap();
    assert!(made.success());
    assert_eq!(f.resolve("pipe"), None);
    let socket = f.root.join("sock");
    let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    assert_eq!(f.resolve("sock"), None);
}

#[cfg(windows)]
#[test]
fn devices_and_other_machines_are_never_resolved() {
    let f = Fixture::new();
    for candidate in [
        "NUL",
        r"\\.\NUL",
        r"\\?\C:\Windows",
        r"\\server\share\x.md",
        "//server/share/x.md",
        "CON",
    ] {
        assert_eq!(f.resolve(candidate), None, "{candidate:?}");
    }
}

#[test]
fn network_and_device_paths_are_refused_before_any_file_system_call() {
    let f = Fixture::new();
    let refused: &[&str] = if cfg!(windows) {
        &[
            r"\\host\share\x.md",
            "//host/share/x.md",
            r"/\host\share\x.md",
            r"\/host/share/x.md",
            r"\\?\C:\Windows\win.ini",
            r"\\?\UNC\host\share\x.md",
            r"\\.\NUL",
            r"\\.\pipe\x",
            r"C:\x\NUL",
            r"C:\x\nul.txt",
            "COM1",
            "con",
            "CONOUT$",
            r"\\host\share\..\..\..\x.md",
            r"//host/share/../../x.md",
            r"C:\x\..\NUL",
            r"%5C%5Chost%5Cshare%5Cx.md",
            "%2F%2Fhost%2Fshare",
        ]
    } else {
        &[
            "/net/host/share/x.md",
            "//net/host/x.md",
            "/Network/Servers/host/x.md",
            "/proc/self/environ",
            "/proc/kmsg",
            "/sys/kernel/notes",
            "/dev/null",
            "/dev/stdin",
            "/tmp/../net/h/x",
            "/private/../Network/Servers/h",
            "/x/../dev/fd/0",
            "/x/./../proc/self/environ",
            "/a/b/../../net/h",
            "/%6Eet/h/x",
            "/tmp/%2E%2E/net/h",
        ]
    };
    for path in refused {
        assert!(is_refused_path(Path::new(path)), "{path:?}");
    }
    let mut hostile: Vec<String> = refused.iter().map(|p| (*p).to_owned()).collect();
    hostile.extend(
        [
            r"`\\host\share\x.md`",
            r"(\\host\share\x.md:12)",
            "File \"\\\\host\\share\\x.py\", line 3",
            "file://host/share/x.md",
            "file:////host/share/x.md",
            "file:///%5C%5Chost/share/x.md",
            "%5C%5Chost%5Cshare%5Cx.md",
            "%2F%2Fhost%2Fshare",
            "../../../../../../../../../../net/h/x",
            "./../../../../../../../../../../dev/fd/0",
        ]
        .map(str::to_owned),
    );
    for candidate in &hostile {
        assert_eq!(f.resolve(candidate), None, "{candidate:?}");
    }
    // What is only local is not refused.
    for path in ["src/main.rs", "/home/user/net/x", "/srv/proc/x"] {
        assert!(!is_refused_path(Path::new(path)), "{path:?}");
    }
}

#[cfg(unix)]
#[test]
fn links_in_a_repository_to_network_places_are_never_followed() {
    let f = Fixture::new();
    std::os::unix::fs::symlink("/net/host/share", f.root.join("share")).unwrap();
    std::os::unix::fs::symlink("/Network/Servers/host", f.root.join("servers")).unwrap();
    std::os::unix::fs::symlink("../../../../../../../../../../net/h", f.root.join("up")).unwrap();
    for candidate in ["share", "share/x.md", "servers/x", "up", "up/x.md"] {
        assert_eq!(f.resolve(candidate), None, "{candidate:?}");
    }
}

#[cfg(windows)]
#[test]
fn drive_relative_paths_are_refused() {
    let f = Fixture::new();
    f.write("x.md", "");
    let drive = &f.root.to_string_lossy()[..2];
    for candidate in [format!("{drive}x.md"), r"\x.md".to_owned()] {
        assert_eq!(f.resolve(&candidate), None, "{candidate:?}");
    }
}

#[test]
fn secrets_under_home_are_marked_outside() {
    let f = Fixture::new();
    f.write("home/.ssh/config", "x");
    f.write("home/.aws/credentials", "x");
    f.write("home/notes.md", "x");
    f.write("project/.env", "SECRET=1");
    f.write("project/certs/server.pem", "x");
    f.write("project/src/main.rs", "x");
    let places = Places {
        cwd: Some(f.root.join("project")),
        project_root: Some(f.root.join("project")),
        home: Some(f.root.join("home")),
        ..Places::default()
    };
    for (candidate, outside) in [
        ("~/.ssh/config", true),
        ("~/.aws/credentials", true),
        ("~/notes.md", false),
        (".env", true),
        ("certs/server.pem", true),
        ("src/main.rs", false),
    ] {
        assert_eq!(
            f.resolve_in(&places, candidate).unwrap().outside,
            outside,
            "{candidate:?}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_folder_swapped_after_the_token_is_caught_on_the_handle() {
    let f = Fixture::new();
    f.write("dir/notes.md", "mine");
    let token = f.token("dir/notes.md");
    // The same path, now another file: a folder renamed away and another
    // put in its place.
    std::fs::rename(f.root.join("dir"), f.root.join("old")).unwrap();
    f.write("dir/notes.md", "other");
    assert!(matches!(
        f.previews.read(&token, None),
        Err(PreviewError::NotPermitted(_))
    ));
}

#[test]
fn paths_outside_the_session_and_home_are_marked() {
    let f = Fixture::new();
    f.write("src/inside.rs", "");
    let elsewhere = tempfile::tempdir().unwrap();
    let outside = normalize(elsewhere.path()).join("system.conf");
    std::fs::write(&outside, "x").unwrap();

    assert!(!f.resolve("src/inside.rs").unwrap().outside);
    let found = f.resolve(&outside.to_string_lossy()).unwrap();
    assert!(found.outside);
    // Still readable: on an explicit click, with a warning.
    assert!(f.previews.read(&found.token, None).is_ok());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, f.root.join("link.conf")).unwrap();
        assert!(
            f.resolve("link.conf").unwrap().outside,
            "a link out of the project"
        );
    }
}

#[test]
fn reading_needs_a_token_of_a_live_session() {
    let f = Fixture::new();
    let path = f.write("notes.md", "# notes\n");
    let token = f.token("notes.md");

    assert!(f.previews.read(&token, None).is_ok());
    assert!(f.previews.read(&token, Some(&key("s-1"))).is_ok());
    for not_a_token in [
        "",
        "notes.md",
        &path.to_string_lossy(),
        &format!("{token}/../../etc/passwd"),
        &format!("../{token}"),
        &token.to_uppercase(),
    ] {
        assert!(
            matches!(
                f.previews.read(not_a_token, None),
                Err(PreviewError::NotPermitted(_))
            ),
            "{not_a_token:?}"
        );
    }
    // A token that was never given.
    assert!(matches!(
        f.previews.read(&"0".repeat(32), None),
        Err(PreviewError::TokenExpired)
    ));
    // Another session's.
    assert!(matches!(
        f.previews.read(&token, Some(&key("s-2"))),
        Err(PreviewError::NotPermitted(_))
    ));
    // Its session closed.
    f.close("s-1");
    assert!(matches!(
        f.previews.read(&token, None),
        Err(PreviewError::TokenExpired)
    ));
    assert!(matches!(
        f.previews.image(&token),
        Err(PreviewError::TokenExpired)
    ));
}

#[test]
fn tokens_expire() {
    let f = Fixture::with_ttl(Duration::from_millis(50));
    f.write("notes.md", "x");
    let token = f.token("notes.md");
    std::thread::sleep(Duration::from_millis(150));
    assert!(matches!(
        f.previews.read(&token, None),
        Err(PreviewError::TokenExpired)
    ));
}

#[cfg(unix)]
#[test]
fn a_path_that_now_leads_elsewhere_is_refused() {
    let f = Fixture::new();
    f.write("dir/notes.md", "mine");
    f.write("secret/notes.md", "secret");
    let token = f.token("dir/notes.md");

    std::fs::rename(f.root.join("dir"), f.root.join("old")).unwrap();
    std::os::unix::fs::symlink(f.root.join("secret"), f.root.join("dir")).unwrap();

    assert!(matches!(
        f.previews.read(&token, None),
        Err(PreviewError::NotPermitted(_))
    ));
}

#[cfg(unix)]
#[test]
fn a_file_replaced_by_a_pipe_is_not_read() {
    let f = Fixture::new();
    let path = f.write("notes.md", "x");
    let token = f.token("notes.md");
    std::fs::remove_file(&path).unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success()
    );

    let started = Instant::now();
    assert!(matches!(
        f.previews.read(&token, None),
        Err(PreviewError::NotPermitted(_))
    ));
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn files_are_read_for_their_kind() {
    let f = Fixture::new();
    f.write("README.md", "# Title\n");
    f.write("src/lib.rs", "pub fn x() {}\n");
    f.write("script", "#!/usr/bin/env python3\nprint(1)\n");
    f.write("notes.txt", "plain\n");
    f.write("data.bin", b"\x00\x01\x02\x03");
    f.write("logo.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01");
    f.write("fake.png", "not an image");

    let read = |name: &str| f.previews.read(&f.token(name), None).unwrap();

    let markdown = read("README.md");
    assert_eq!(markdown.kind, PreviewKind::Markdown);
    assert_eq!(markdown.text.as_deref(), Some("# Title\n"));
    assert_eq!(markdown.display_path, "README.md");
    assert_eq!(markdown.size_bytes, 8);
    assert!(markdown.modified_at > 0);

    let code = read("src/lib.rs");
    assert_eq!(
        (code.kind, code.language),
        (PreviewKind::Code, Some("rust"))
    );
    let script = read("script");
    assert_eq!(
        (script.kind, script.language),
        (PreviewKind::Code, Some("python"))
    );
    assert_eq!(read("notes.txt").kind, PreviewKind::Text);

    let binary = read("data.bin");
    assert_eq!((binary.kind, binary.text), (PreviewKind::Binary, None));

    let token = f.token("logo.png");
    let image = f.previews.read(&token, None).unwrap();
    assert_eq!(image.kind, PreviewKind::Image);
    let url = image.image_url.unwrap();
    assert!(
        url.starts_with(&format!("termx-preview://localhost/{token}?v=")),
        "{url}"
    );
    let (bytes, mime) = f.previews.image(&token).unwrap();
    assert_eq!((bytes.len(), mime), (20, "image/png"));

    assert_eq!(read("fake.png").kind, PreviewKind::Text);
    assert!(matches!(
        f.previews.image(&f.token("fake.png")),
        Err(PreviewError::NotPermitted(_))
    ));
    assert!(matches!(
        f.previews.image(&f.token("README.md")),
        Err(PreviewError::NotPermitted(_))
    ));
}

#[test]
fn large_files_are_cut_and_large_images_are_not_served() {
    let f = Fixture::new();
    let line = "abcdefghijklmnopqrstuvwxyz0123456789\n";
    let big = line.repeat(usize::try_from(read::MAX_TEXT_BYTES).unwrap() / line.len() + 100);
    f.write("big.log", &big);
    let preview = f.previews.read(&f.token("big.log"), None).unwrap();
    assert!(preview.truncated);
    assert_eq!(preview.size_bytes, big.len() as u64);
    assert_eq!(preview.text.unwrap().len() as u64, read::MAX_TEXT_BYTES);

    let image = f.write("huge.png", b"\x89PNG\r\n\x1a\n");
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&image)
        .unwrap();
    file.set_len(read::MAX_IMAGE_BYTES + 1).unwrap();
    drop(file);
    let token = f.token("huge.png");
    let preview = f.previews.read(&token, None).unwrap();
    assert_eq!(preview.kind, PreviewKind::Image);
    assert!(preview.truncated);
    assert_eq!(preview.image_url, None);
    assert!(matches!(
        f.previews.image(&token),
        Err(PreviewError::TooLarge { .. })
    ));
}

#[test]
fn encodings_are_said() {
    let f = Fixture::new();
    let utf16: Vec<u8> = [0xff, 0xfe]
        .into_iter()
        .chain("héllo\n".encode_utf16().flat_map(u16::to_le_bytes))
        .collect();
    f.write("utf16.txt", utf16);
    f.write("latin1.txt", b"caf\xe9\n");

    let utf16 = f.previews.read(&f.token("utf16.txt"), None).unwrap();
    assert_eq!(utf16.text.as_deref(), Some("héllo\n"));
    assert_eq!(
        (utf16.encoding, utf16.lossy),
        (Some(TextEncoding::Utf16le), false)
    );
    let latin1 = f.previews.read(&f.token("latin1.txt"), None).unwrap();
    assert!(latin1.lossy);
}

#[test]
fn folders_list_their_entries() {
    let f = Fixture::new();
    f.write("dir/b.txt", "");
    f.write("dir/A.txt", "");
    f.write("dir/sub/x", "");
    let preview = f.previews.read(&f.token("dir"), None).unwrap();
    assert_eq!(preview.kind, PreviewKind::Directory);
    let entries: Vec<_> = preview
        .entries
        .unwrap()
        .into_iter()
        .map(|e| (e.name, e.kind))
        .collect();
    assert_eq!(
        entries,
        [
            ("sub".to_owned(), EntryKind::Directory),
            ("A.txt".to_owned(), EntryKind::File),
            ("b.txt".to_owned(), EntryKind::File),
        ]
    );
}

/// A PNG of `width` by `height` pixels, as far as its header goes.
fn png_header(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    bytes.extend_from_slice(&width.to_be_bytes());
    bytes.extend_from_slice(&height.to_be_bytes());
    bytes.extend_from_slice(b"\x08\x06\0\0\0");
    bytes
}

#[test]
fn the_card_shown_on_hover_reads_only_the_start() {
    let f = Fixture::new();
    let line = "let x = 1;\n";
    let big = line.repeat(10_000);
    f.write("big.rs", &big);
    for index in 0..60 {
        f.write(&format!("many/file-{index:02}.txt"), "");
    }
    f.write("many/sub/x", "");

    let peek = f.previews.peek(&f.token("big.rs"), None).unwrap();
    assert_eq!(peek.kind, PreviewKind::Code);
    assert!(peek.truncated);
    assert_eq!(peek.size_bytes, big.len() as u64);
    assert_eq!(peek.text.unwrap().len() as u64, PEEK_LIMITS.text_bytes);
    // The pane still reads it all.
    let full = f.previews.read(&f.token("big.rs"), None).unwrap();
    assert!(!full.truncated);

    let folder = f.previews.peek(&f.token("many"), None).unwrap();
    let entries = folder.entries.unwrap();
    assert!(folder.truncated);
    assert_eq!(entries.len(), PEEK_LIMITS.entries);
    // Sorted before they are cut: the folder comes first.
    assert_eq!(entries[0].name, "sub");
    assert_eq!(entries[1].name, "file-00.txt");
    let all = f.previews.read(&f.token("many"), None).unwrap();
    assert_eq!(all.entries.unwrap().len(), 61);
}

#[test]
fn the_card_shown_on_hover_never_reads_outside_the_session() {
    let f = Fixture::new();
    f.write("notes.md", "# notes\n");
    f.write("project/.env", "SECRET=1");
    let elsewhere = tempfile::tempdir().unwrap();
    let outside = normalize(elsewhere.path()).join("system.conf");
    std::fs::write(&outside, "x").unwrap();

    let found = f.resolve(&outside.to_string_lossy()).unwrap();
    assert!(found.outside);
    assert!(matches!(
        f.previews.peek(&found.token, None),
        Err(PreviewError::NotPermitted(_))
    ));
    // A click still shows it.
    assert!(f.previews.read(&found.token, None).is_ok());
    // Nor a secret of the project.
    let secret = f.resolve("project/.env").unwrap();
    assert!(secret.outside);
    assert!(matches!(
        f.previews.peek(&secret.token, None),
        Err(PreviewError::NotPermitted(_))
    ));

    // The same checks of the token as every read.
    let token = f.token("notes.md");
    assert!(f.previews.peek(&token, Some(&key("s-1"))).is_ok());
    assert!(matches!(
        f.previews.peek(&token, Some(&key("s-2"))),
        Err(PreviewError::NotPermitted(_))
    ));
    for not_a_token in ["", "notes.md", &format!("../{token}")] {
        assert!(
            matches!(
                f.previews.peek(not_a_token, None),
                Err(PreviewError::NotPermitted(_))
            ),
            "{not_a_token:?}"
        );
    }
    assert!(matches!(
        f.previews.peek(&"0".repeat(32), None),
        Err(PreviewError::TokenExpired)
    ));
    f.close("s-1");
    assert!(matches!(
        f.previews.peek(&token, None),
        Err(PreviewError::TokenExpired)
    ));
}

#[test]
fn the_card_shown_on_hover_loads_only_small_images() {
    let f = Fixture::new();
    f.write("small.png", png_header(320, 240));
    f.write("vast.png", png_header(20_000, 20_000));
    let heavy = f.write("heavy.png", png_header(100, 100));
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&heavy)
        .unwrap();
    file.set_len(MAX_PEEK_IMAGE_BYTES + 1).unwrap();
    drop(file);

    let small = f.previews.peek(&f.token("small.png"), None).unwrap();
    assert_eq!(small.kind, PreviewKind::Image);
    assert_eq!(small.media_type, Some("image/png"));
    assert_eq!(
        small.dimensions,
        Some(Dimensions {
            width: 320,
            height: 240
        })
    );
    assert!(small.image_url.is_some());
    assert!(!small.truncated);

    for name in ["vast.png", "heavy.png"] {
        let peek = f.previews.peek(&f.token(name), None).unwrap();
        assert_eq!(peek.kind, PreviewKind::Image, "{name}");
        assert_eq!(peek.image_url, None, "{name}");
        assert!(peek.truncated, "{name}");
        // The pane shows them.
        assert!(
            f.previews
                .read(&f.token(name), None)
                .unwrap()
                .image_url
                .is_some(),
            "{name}"
        );
    }
}

#[test]
fn the_size_of_a_jpeg_is_found_past_its_metadata() {
    let f = Fixture::new();
    // SOI, then an APP1 (EXIF) segment of 60 KiB, then the frame header.
    let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe1];
    let exif = 60 * 1024u16;
    jpeg.extend_from_slice(&exif.to_be_bytes());
    jpeg.resize(jpeg.len() + usize::from(exif) - 2, 0);
    jpeg.extend_from_slice(&[0xff, 0xc0, 0x00, 0x11, 0x08, 0x02, 0x58, 0x03, 0x20]);
    f.write("photo.jpg", &jpeg);
    let preview = f.previews.read(&f.token("photo.jpg"), None).unwrap();
    assert_eq!(preview.media_type, Some("image/jpeg"));
    assert_eq!(
        preview.dimensions,
        Some(Dimensions {
            width: 800,
            height: 600
        })
    );
}

#[test]
fn pdf_documents_are_served_by_token_and_by_their_bytes() {
    let f = Fixture::new();
    let pdf = b"%PDF-1.7\n1 0 obj << >> endobj\ntrailer << >>\n%%EOF\n";
    f.write("report.pdf", pdf);
    f.write("fake.pdf", "just text");
    f.write("renamed.txt", pdf);

    let token = f.token("report.pdf");
    let preview = f.previews.read(&token, None).unwrap();
    assert_eq!(preview.kind, PreviewKind::Pdf);
    assert_eq!(preview.media_type, Some("application/pdf"));
    assert_eq!(preview.text, None);
    assert!(!preview.truncated);
    assert_eq!(
        f.previews.peek(&token, None).unwrap().kind,
        PreviewKind::Pdf
    );
    assert_eq!(f.previews.pdf(&token, None, false).unwrap(), pdf);
    assert_eq!(
        f.previews.pdf(&token, Some(&key("s-1")), false).unwrap(),
        pdf
    );

    // Only a PDF, by its name and by its bytes.
    assert_eq!(
        f.previews.read(&f.token("fake.pdf"), None).unwrap().kind,
        PreviewKind::Text
    );
    for name in ["fake.pdf", "renamed.txt", "notes"] {
        if name == "notes" {
            f.write("notes", "x");
        }
        assert!(
            matches!(
                f.previews.pdf(&f.token(name), None, false),
                Err(PreviewError::NotPermitted(_))
            ),
            "{name}"
        );
    }
    // And by a token of the session.
    assert!(matches!(
        f.previews.pdf(&token, Some(&key("s-2")), false),
        Err(PreviewError::NotPermitted(_))
    ));
    assert!(matches!(
        f.previews.pdf("report.pdf", None, false),
        Err(PreviewError::NotPermitted(_))
    ));
    assert!(matches!(
        f.previews.pdf(&"0".repeat(32), None, false),
        Err(PreviewError::TokenExpired)
    ));
    // Nor a folder.
    std::fs::create_dir(f.root.join("folder.pdf")).unwrap();
    assert!(matches!(
        f.previews.pdf(&f.token("folder.pdf"), None, false),
        Err(PreviewError::NotPermitted(_))
    ));

    let huge = f.write("huge.pdf", pdf);
    let file = std::fs::OpenOptions::new().write(true).open(&huge).unwrap();
    file.set_len(read::MAX_PDF_BYTES + 1).unwrap();
    drop(file);
    let token = f.token("huge.pdf");
    let preview = f.previews.read(&token, None).unwrap();
    assert_eq!(preview.kind, PreviewKind::Pdf);
    assert!(preview.truncated);
    assert!(matches!(
        f.previews.pdf(&token, None, false),
        Err(PreviewError::TooLarge { .. })
    ));

    f.close("s-1");
    assert!(matches!(
        f.previews.pdf(&token, None, false),
        Err(PreviewError::TokenExpired)
    ));
}

#[test]
fn the_card_shown_on_hover_loads_no_image_whose_size_it_cannot_tell() {
    let f = Fixture::new();
    // A JPEG whose EXIF runs past what is read for its size.
    let mut jpeg = vec![0xff, 0xd8];
    for _ in 0..5 {
        jpeg.extend_from_slice(&[0xff, 0xe1, 0xff, 0xff]);
        jpeg.resize(jpeg.len() + 0xffff - 2, 0);
    }
    jpeg.extend_from_slice(&[0xff, 0xc0, 0x00, 0x11, 0x08, 0x00, 0x10, 0x00, 0x10]);
    assert!(jpeg.len() as u64 > read::IMAGE_HEADER_BYTES);
    f.write("deep.jpg", &jpeg);
    // A PNG whose header is broken.
    f.write("broken.png", b"\x89PNG\r\n\x1a\n\0\0\0\rXXXX");
    f.write("small.svg", "<svg xmlns=\"http://www.w3.org/2000/svg\"/>");
    let mut big = String::from("<svg xmlns=\"http://www.w3.org/2000/svg\">");
    big.push_str(&"<!-- padding -->".repeat(80_000));
    big.push_str("</svg>");
    f.write("big.svg", &big);

    for name in ["deep.jpg", "broken.png", "big.svg"] {
        let peek = f.previews.peek(&f.token(name), None).unwrap();
        assert_eq!(peek.kind, PreviewKind::Image, "{name}");
        assert_eq!(peek.dimensions, None, "{name}");
        assert_eq!(peek.image_url, None, "{name}");
        assert!(peek.truncated, "{name}");
    }
    let svg = f.previews.peek(&f.token("small.svg"), None).unwrap();
    assert!(svg.image_url.is_some());
}

#[test]
fn a_pdf_outside_the_session_is_served_only_for_a_click() {
    let f = Fixture::new();
    let elsewhere = tempfile::tempdir().unwrap();
    let outside = normalize(elsewhere.path()).join("report.pdf");
    std::fs::write(&outside, b"%PDF-1.7\n").unwrap();
    let found = f.resolve(&outside.to_string_lossy()).unwrap();
    assert!(found.outside);
    assert!(matches!(
        f.previews.pdf(&found.token, None, false),
        Err(PreviewError::NotPermitted(_))
    ));
    assert!(f.previews.pdf(&found.token, None, true).is_ok());
}

#[cfg(unix)]
#[test]
fn a_pdf_replaced_by_a_pipe_or_a_link_is_not_served() {
    let f = Fixture::new();
    let pipe = f.write("pipe.pdf", b"%PDF-1.7\n");
    let link = f.write("link.pdf", b"%PDF-1.7\n");
    f.write("other.pdf", b"%PDF-1.7\nother");
    let pipe_token = f.token("pipe.pdf");
    let link_token = f.token("link.pdf");

    std::fs::remove_file(&pipe).unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success()
    );
    let started = Instant::now();
    assert!(matches!(
        f.previews.pdf(&pipe_token, None, false),
        Err(PreviewError::NotPermitted(_))
    ));
    assert!(started.elapsed() < Duration::from_secs(5));

    std::fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(f.root.join("other.pdf"), &link).unwrap();
    assert!(matches!(
        f.previews.pdf(&link_token, None, false),
        Err(PreviewError::NotPermitted(_))
    ));
}

#[cfg(unix)]
#[test]
fn a_pdf_swapped_for_a_link_is_not_served() {
    let f = Fixture::new();
    f.write("dir/report.pdf", b"%PDF-1.7\n");
    f.write("secret/report.pdf", b"%PDF-1.7\nsecret");
    let token = f.token("dir/report.pdf");
    std::fs::rename(f.root.join("dir"), f.root.join("old")).unwrap();
    std::os::unix::fs::symlink(f.root.join("secret"), f.root.join("dir")).unwrap();
    assert!(matches!(
        f.previews.pdf(&token, None, false),
        Err(PreviewError::NotPermitted(_))
    ));
}

#[test]
fn media_files_say_what_they_are_without_being_read_as_text() {
    let f = Fixture::new();
    let mut mp4 = b"\0\0\0\x18ftypisom\0\0\x02\0isomiso2".to_vec();
    mp4.resize(4 * 1024 * 1024, b'a');
    f.write("clip.mp4", &mp4);
    f.write("song.mp3", b"ID3\x04\0\0\0\0\0\0more");
    let clip = f.previews.read(&f.token("clip.mp4"), None).unwrap();
    assert_eq!(
        (clip.kind, clip.media_type, clip.text),
        (PreviewKind::Binary, Some("video/mp4"), None)
    );
    assert_eq!(clip.size_bytes, mp4.len() as u64);
    let song = f.previews.peek(&f.token("song.mp3"), None).unwrap();
    assert_eq!(
        (song.kind, song.media_type),
        (PreviewKind::Binary, Some("audio/mpeg"))
    );
}

#[test]
fn a_deleted_file_is_not_found() {
    let f = Fixture::new();
    let path = f.write("gone.md", "x");
    let token = f.token("gone.md");
    std::fs::remove_file(path).unwrap();
    assert!(matches!(
        f.previews.read(&token, None),
        Err(PreviewError::NotFound)
    ));
}

#[test]
fn watched_previews_are_told_of_changes_until_unwatched() {
    let f = Fixture::new();
    let path = f.write("watched.md", "1");
    let token = f.token("watched.md");
    f.previews.watch(&token, None).unwrap();
    assert_eq!(f.previews.watched(), std::slice::from_ref(&token));
    std::thread::sleep(Duration::from_millis(200));

    let deadline = Instant::now() + Duration::from_secs(20);
    let mut told = None;
    while told.is_none() && Instant::now() < deadline {
        std::fs::write(&path, "2").unwrap();
        told = f.changes.recv_timeout(Duration::from_secs(2)).ok();
    }
    assert_eq!(told, Some(token.clone()));

    f.previews.unwatch(&token);
    assert!(f.previews.watched().is_empty());
}

#[test]
fn watches_end_with_their_session() {
    let f = Fixture::new();
    f.write("watched.md", "1");
    let token = f.token("watched.md");
    f.previews.watch(&token, None).unwrap();
    f.close("s-1");
    std::thread::sleep(SWEEP_INTERVAL + Duration::from_millis(100));
    let _ = f.previews.resolve(&key("s-2"), &f.places(), &[]);
    assert!(f.previews.watched().is_empty());
    assert_eq!(*lock(&f.unwatched), [token]);
}

#[test]
fn watching_past_the_bound_stops_the_oldest_and_says_so() {
    let f = Fixture::new();
    let mut tokens = Vec::new();
    for i in 0..=watch::MAX_WATCHES {
        f.write(&format!("w/{i}.md"), "x");
        let token = f.token(&format!("w/{i}.md"));
        f.previews.watch(&token, None).unwrap();
        tokens.push(token);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(*lock(&f.unwatched), [tokens[0].clone()]);
    assert_eq!(f.previews.watched().len(), watch::MAX_WATCHES);
    // No longer watched, so it expires again like any other token.
    assert!(!lock(&f.previews.grants).is_watched(&tokens[0]));
    assert!(lock(&f.previews.grants).is_watched(&tokens[1]));
}

#[test]
fn without_vscode_the_system_opens_the_file_or_shows_a_program() {
    let f = Fixture::new();
    let notes = f.write("notes.md", "x");
    let installer = f.write("setup.exe", "MZ");
    let asked = Mutex::new(Vec::new());
    let system = |path: &Path, how: SystemOpen| {
        lock(&asked).push((path.to_owned(), how));
        Ok(())
    };

    let opened = f
        .previews
        .open_external(&f.token("notes.md"), None, Some(3), None, system)
        .unwrap();
    assert_eq!(opened, Opened::Default);
    let opened = f
        .previews
        .open_external(&f.token("setup.exe"), None, None, None, system)
        .unwrap();
    assert_eq!(opened, Opened::Revealed);
    assert_eq!(
        *lock(&asked),
        [(notes, SystemOpen::Open), (installer, SystemOpen::Reveal)]
    );
    assert!(
        f.previews
            .open_external("nope", None, None, None, |_, _| Ok(()))
            .is_err()
    );
}

#[cfg(unix)]
#[test]
fn vscode_is_started_with_the_line_and_no_shell() {
    use std::os::unix::fs::PermissionsExt;

    let f = Fixture::new();
    let file = f.write("src/a b;$(x).rs", "x");
    let out = f.root.join("args.txt");
    let code = f.write(
        "bin/code",
        format!(
            "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\"; done > '{}.tmp'\nmv '{0}.tmp' '{0}'\n",
            out.display()
        ),
    );
    std::fs::set_permissions(&code, std::fs::Permissions::from_mode(0o755)).unwrap();
    f.previews.set_editor(Some(code));

    let token = f
        .previews
        .resolve(
            &key("s-1"),
            &f.places(),
            &["\"src/a b;$(x).rs\":7:2".to_owned()],
        )
        .remove(0)
        .resolved
        .unwrap()
        .token;
    let opened = f
        .previews
        .open_external(&token, None, Some(7), Some(2), |_, _| {
            panic!("the system must not be asked")
        })
        .unwrap();
    assert_eq!(opened, Opened::Vscode);

    let deadline = Instant::now() + Duration::from_secs(20);
    while !out.exists() {
        assert!(Instant::now() < deadline, "the editor never ran");
        std::thread::sleep(Duration::from_millis(20));
    }
    let args = std::fs::read_to_string(&out).unwrap();
    assert_eq!(args, format!("--goto\n{}:7:2\n", file.display()));
}

#[cfg(unix)]
#[test]
fn the_editor_of_the_configuration_comes_first_with_its_placeholders() {
    use std::os::unix::fs::PermissionsExt;

    let f = Fixture::new();
    let file = f.write("notes.md", "x");
    let out = f.root.join("editor-args.txt");
    let editor = f.write(
        "bin/my-editor",
        format!(
            "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\"; done > '{}.tmp'\nmv '{0}.tmp' '{0}'\n",
            out.display()
        ),
    );
    std::fs::set_permissions(&editor, std::fs::Permissions::from_mode(0o755)).unwrap();
    // VS Code would be found, but the configuration wins.
    f.previews.set_editor(Some(PathBuf::from("/nowhere/code")));
    f.previews.set_editor_command(vec![
        editor.display().to_string(),
        "--line={line}".to_owned(),
        "{file}:{line}:{column}".to_owned(),
    ]);
    let opened = f
        .previews
        .open_external(&f.token("notes.md"), None, Some(9), None, |_, _| {
            panic!("the system must not be asked")
        })
        .unwrap();
    assert_eq!(opened, Opened::Editor);
    let deadline = Instant::now() + Duration::from_secs(20);
    while !out.exists() {
        assert!(Instant::now() < deadline, "the editor never ran");
        std::thread::sleep(Duration::from_millis(20));
    }
    let args = std::fs::read_to_string(&out).unwrap();
    assert_eq!(args, format!("--line=9\n{}:9:1\n", file.display()));
}

#[test]
fn an_editor_that_cannot_be_found_falls_back_to_the_system() {
    let f = Fixture::new();
    f.write("notes.md", "x");
    f.previews.set_editor(None);
    f.previews
        .set_editor_command(vec!["termx-no-such-editor".to_owned(), "{file}".to_owned()]);
    let opened = f
        .previews
        .open_external(&f.token("notes.md"), None, None, None, |_, _| Ok(()))
        .unwrap();
    assert_eq!(opened, Opened::Default);
}

mod git_repositories {
    use super::*;

    /// Runs `git` to set up a repository, with none of the configuration
    /// of whoever runs the tests.
    fn git(dir: &Path, args: &[&str]) {
        let output = Command::new("git")
            .current_dir(dir)
            .args([
                "-c",
                "user.name=termx",
                "-c",
                "user.email=termx@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "init.defaultBranch=main",
                "-c",
                "core.autocrlf=false",
                "-c",
                "protocol.file.allow=always",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .output()
            .expect("git is needed by these tests");
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn repo(f: &Fixture, name: &str) -> PathBuf {
        let dir = f.root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q"]);
        dir
    }

    fn commit(dir: &Path) {
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-q", "--no-verify", "-m", "commit"]);
    }

    fn places(dir: &Path) -> Places {
        Places {
            cwd: Some(dir.to_owned()),
            ..Places::default()
        }
    }

    fn token_in(f: &Fixture, dir: &Path, candidate: &str) -> String {
        f.resolve_in(&places(dir), candidate)
            .unwrap_or_else(|| panic!("{candidate:?} not found"))
            .token
    }

    fn lines(diff: &FileDiff) -> Vec<(git::LineKind, String)> {
        diff.hunks
            .iter()
            .flat_map(|hunk| hunk.lines.iter())
            .map(|line| (line.kind, line.text.clone()))
            .collect()
    }

    use git::{ChangeStatus, LineKind};

    #[test]
    fn a_modified_file_has_its_hunks() {
        let f = Fixture::new();
        let dir = repo(&f, "app");
        std::fs::write(dir.join("a.txt"), "one\ntwo\nthree\n").unwrap();
        commit(&dir);
        std::fs::write(dir.join("a.txt"), "one\ndeux\nthree\n").unwrap();

        let diff = f
            .previews
            .file_diff(&token_in(&f, &dir, "a.txt"), None)
            .unwrap();
        assert!(diff.available, "{diff:?}");
        assert_eq!(diff.status, Some(ChangeStatus::Modified));
        assert_eq!(
            lines(&diff),
            [
                (LineKind::Context, "one".to_owned()),
                (LineKind::Del, "two".to_owned()),
                (LineKind::Add, "deux".to_owned()),
                (LineKind::Context, "three".to_owned()),
            ]
        );
        let del = &diff.hunks[0].lines[1];
        assert_eq!((del.old_line, del.new_line), (Some(2), None));
        assert!(!diff.binary && !diff.truncated);
    }

    #[test]
    fn staged_and_unstaged_changes_are_one_diff_against_the_commit() {
        let f = Fixture::new();
        let dir = repo(&f, "app");
        std::fs::write(dir.join("a.txt"), "1\n2\n3\n").unwrap();
        commit(&dir);
        std::fs::write(dir.join("a.txt"), "1\nstaged\n3\n").unwrap();
        git(&dir, &["add", "a.txt"]);
        std::fs::write(dir.join("a.txt"), "1\nstaged\n3\nunstaged\n").unwrap();

        let diff = f
            .previews
            .file_diff(&token_in(&f, &dir, "a.txt"), None)
            .unwrap();
        let added: Vec<_> = lines(&diff)
            .into_iter()
            .filter(|(kind, _)| *kind == LineKind::Add)
            .map(|(_, text)| text)
            .collect();
        assert_eq!(added, ["staged", "unstaged"]);
    }

    #[test]
    fn a_changed_secret_is_never_read_on_hover() {
        let f = Fixture::new();
        let dir = repo(&f, "app");
        std::fs::write(dir.join("notes.md"), "a\n").unwrap();
        std::fs::write(dir.join(".env.local"), "TOKEN=1\n").unwrap();
        let changes = f.previews.repo_changes(&key("s-1"), &places(&dir));
        let token = |path: &str| {
            changes
                .files
                .iter()
                .find(|c| c.path == path)
                .unwrap()
                .token
                .clone()
        };
        assert!(f.previews.peek(&token("notes.md"), None).is_ok());
        assert!(matches!(
            f.previews.peek(&token(".env.local"), None),
            Err(PreviewError::NotPermitted(_))
        ));
        // The pane still shows it, as for a click.
        assert!(f.previews.read(&token(".env.local"), None).is_ok());
    }

    #[test]
    fn the_changes_of_a_repository_are_listed_with_tokens() {
        let f = Fixture::new();
        let dir = repo(&f, "app");
        std::fs::write(dir.join("modified.txt"), "a\n").unwrap();
        std::fs::write(dir.join("deleted.txt"), "gone\n").unwrap();
        std::fs::write(dir.join("old name.txt"), "same content\nfor a rename\n").unwrap();
        commit(&dir);
        std::fs::write(dir.join("modified.txt"), "b\n").unwrap();
        std::fs::remove_file(dir.join("deleted.txt")).unwrap();
        git(&dir, &["mv", "old name.txt", "new name.txt"]);
        std::fs::write(dir.join("added.txt"), "new\n").unwrap();
        git(&dir, &["add", "added.txt"]);
        std::fs::create_dir(dir.join("dir")).unwrap();
        std::fs::write(dir.join("dir").join("untracked.md"), "hello\n").unwrap();

        let changes = f
            .previews
            .repo_changes(&key("s-1"), &places(&dir.join("dir")));
        assert!(changes.available, "{changes:?}");
        assert_eq!(PathBuf::from(&changes.root), dir);
        let mut files: Vec<_> = changes
            .files
            .iter()
            .map(|c| (c.path.as_str(), c.status, c.old_path.as_deref()))
            .collect();
        files.sort_unstable_by_key(|(path, _, _)| *path);
        assert_eq!(
            files,
            [
                ("added.txt", ChangeStatus::Added, None),
                ("deleted.txt", ChangeStatus::Deleted, None),
                ("dir/untracked.md", ChangeStatus::Untracked, None),
                ("modified.txt", ChangeStatus::Modified, None),
                ("new name.txt", ChangeStatus::Renamed, Some("old name.txt")),
            ]
        );
        let token = |path: &str| {
            changes
                .files
                .iter()
                .find(|c| c.path == path)
                .unwrap()
                .token
                .clone()
        };

        // A token of the changes reads the file as well as its diff.
        let modified = f.previews.read(&token("modified.txt"), None).unwrap();
        assert_eq!(modified.text.as_deref(), Some("b\n"));
        assert_eq!(modified.display_path, "modified.txt");
        let diff = f.previews.file_diff(&token("modified.txt"), None).unwrap();
        assert_eq!(diff.status, Some(ChangeStatus::Modified));

        let deleted = f.previews.file_diff(&token("deleted.txt"), None).unwrap();
        assert_eq!(lines(&deleted), [(LineKind::Del, "gone".to_owned())]);
        assert!(matches!(
            f.previews.read(&token("deleted.txt"), None),
            Err(PreviewError::NotFound)
        ));

        let untracked = f
            .previews
            .file_diff(&token("dir/untracked.md"), None)
            .unwrap();
        assert_eq!(untracked.status, Some(ChangeStatus::Untracked));
        assert_eq!(lines(&untracked), [(LineKind::Add, "hello".to_owned())]);
        assert_eq!(untracked.hunks[0].lines[0].new_line, Some(1));

        let added = f.previews.file_diff(&token("added.txt"), None).unwrap();
        assert_eq!(added.status, Some(ChangeStatus::Added));
        assert_eq!(lines(&added), [(LineKind::Add, "new".to_owned())]);

        let renamed = f.previews.file_diff(&token("new name.txt"), None).unwrap();
        assert!(renamed.available, "{renamed:?}");
        assert_eq!(renamed.status, Some(ChangeStatus::Renamed));
        assert!(renamed.hunks.is_empty(), "a pure rename has no lines");

        // The tokens are the session's only.
        assert!(matches!(
            f.previews
                .file_diff(&token("modified.txt"), Some(&key("s-2"))),
            Err(PreviewError::NotPermitted(_))
        ));
    }

    #[test]
    fn binary_files_and_line_endings() {
        let f = Fixture::new();
        let dir = repo(&f, "app");
        std::fs::write(dir.join("image.bin"), b"\x00\x01\x02").unwrap();
        std::fs::write(dir.join("crlf.txt"), "one\r\ntwo\r\n").unwrap();
        commit(&dir);
        std::fs::write(dir.join("image.bin"), b"\x00\x01\x03").unwrap();
        std::fs::write(dir.join("crlf.txt"), "one\r\ndeux\r\n").unwrap();

        let binary = f
            .previews
            .file_diff(&token_in(&f, &dir, "image.bin"), None)
            .unwrap();
        assert!(binary.binary, "{binary:?}");
        assert!(binary.hunks.is_empty());

        let crlf = f
            .previews
            .file_diff(&token_in(&f, &dir, "crlf.txt"), None)
            .unwrap();
        assert_eq!(
            lines(&crlf),
            [
                (LineKind::Context, "one".to_owned()),
                (LineKind::Del, "two".to_owned()),
                (LineKind::Add, "deux".to_owned()),
            ]
        );
    }

    #[test]
    fn huge_diffs_are_cut() {
        let f = Fixture::new();
        let dir = repo(&f, "app");
        std::fs::write(dir.join("big.txt"), "x\n").unwrap();
        commit(&dir);
        let big: String = (0..git::MAX_DIFF_LINES + 500)
            .map(|i| format!("line {i}\n"))
            .collect();
        std::fs::write(dir.join("big.txt"), big).unwrap();

        let diff = f
            .previews
            .file_diff(&token_in(&f, &dir, "big.txt"), None)
            .unwrap();
        assert!(diff.truncated);
        assert_eq!(lines(&diff).len(), git::MAX_DIFF_LINES);
    }

    #[test]
    fn a_repository_without_a_commit_compares_with_nothing() {
        let f = Fixture::new();
        let dir = repo(&f, "fresh");
        std::fs::write(dir.join("first.txt"), "hello\n").unwrap();
        git(&dir, &["add", "first.txt"]);

        let diff = f
            .previews
            .file_diff(&token_in(&f, &dir, "first.txt"), None)
            .unwrap();
        assert!(diff.available, "{diff:?}");
        assert_eq!(lines(&diff), [(LineKind::Add, "hello".to_owned())]);
    }

    #[test]
    fn an_unchanged_file_has_no_hunks() {
        let f = Fixture::new();
        let dir = repo(&f, "app");
        std::fs::write(dir.join("a.txt"), "same\n").unwrap();
        commit(&dir);
        let diff = f
            .previews
            .file_diff(&token_in(&f, &dir, "a.txt"), None)
            .unwrap();
        assert!(diff.available);
        assert!(diff.hunks.is_empty());
        assert_eq!(diff.status, None);
    }

    #[test]
    fn outside_a_repository_or_without_git_there_is_no_diff() {
        let f = Fixture::new();
        f.write("plain/notes.md", "x");
        let plain = f.root.join("plain");
        let diff = f
            .previews
            .file_diff(&token_in(&f, &plain, "notes.md"), None)
            .unwrap();
        // The temporary folder may itself be inside a repository on some
        // machines; it is not on CI, nor usually.
        if !diff.available {
            assert_eq!(diff.reason_kind, Some(Unavailable::NotARepository));
            assert!(diff.reason.is_some());
            let changes = f.previews.repo_changes(&key("s-1"), &places(&plain));
            assert!(!changes.available);
            assert_eq!(changes.reason_kind, Some(Unavailable::NotARepository));
        }
        let folder = f
            .previews
            .file_diff(&token_in(&f, &f.root, "plain"), None)
            .unwrap();
        assert_eq!(folder.reason_kind, Some(Unavailable::Directory));

        let empty = tempfile::tempdir().unwrap();
        f.previews
            .set_search_path(Some(empty.path().as_os_str().to_owned()));
        let diff = f
            .previews
            .file_diff(&token_in(&f, &plain, "notes.md"), None)
            .unwrap();
        assert_eq!(diff.reason_kind, Some(Unavailable::GitMissing));
        let changes = f.previews.repo_changes(&key("s-1"), &places(&plain));
        assert_eq!(changes.reason_kind, Some(Unavailable::GitMissing));
    }

    #[test]
    fn a_linked_worktree_is_its_own_working_tree() {
        let f = Fixture::new();
        let dir = repo(&f, "app");
        std::fs::write(dir.join("a.txt"), "main\n").unwrap();
        commit(&dir);
        git(
            &dir,
            &["worktree", "add", "-q", "-b", "review", "../app-review"],
        );
        let worktree = f.root.join("app-review");
        std::fs::write(worktree.join("a.txt"), "review\n").unwrap();

        let session = Places {
            cwd: Some(worktree.clone()),
            work_tree: crate::workspace::project::work_tree_of(&worktree),
            project_root: Some(dir.clone()),
            ..Places::default()
        };
        let resolved = f.resolve_in(&session, "a.txt").unwrap();
        assert_eq!(PathBuf::from(&resolved.path), worktree.join("a.txt"));
        assert_eq!(resolved.display_path, "a.txt");
        let diff = f.previews.file_diff(&resolved.token, None).unwrap();
        assert_eq!(
            lines(&diff),
            [
                (LineKind::Del, "main".to_owned()),
                (LineKind::Add, "review".to_owned())
            ]
        );
        let changes = f.previews.repo_changes(&key("s-1"), &session);
        assert_eq!(PathBuf::from(&changes.root), worktree);
        assert_eq!(changes.files.len(), 1);
    }

    #[test]
    fn a_file_of_a_submodule_is_diffed_in_the_submodule() {
        let f = Fixture::new();
        let library = repo(&f, "library");
        std::fs::write(library.join("lib.txt"), "v1\n").unwrap();
        commit(&library);
        let app = repo(&f, "app");
        std::fs::write(app.join("app.txt"), "app\n").unwrap();
        commit(&app);
        git(
            &app,
            &["submodule", "add", "-q", &library.to_string_lossy(), "lib"],
        );
        commit(&app);
        std::fs::write(app.join("lib").join("lib.txt"), "v2\n").unwrap();

        let diff = f
            .previews
            .file_diff(&token_in(&f, &app, "lib/lib.txt"), None)
            .unwrap();
        assert_eq!(
            lines(&diff),
            [
                (LineKind::Del, "v1".to_owned()),
                (LineKind::Add, "v2".to_owned())
            ]
        );
        // The work tree of a submodule is not looked into from the
        // superproject (its own configuration would apply): only a new
        // commit in it shows.
        let changes = f.previews.repo_changes(&key("s-1"), &places(&app));
        assert!(changes.files.is_empty(), "{changes:?}");
        commit(&app.join("lib"));
        let changes = f.previews.repo_changes(&key("s-1"), &places(&app));
        let files: Vec<_> = changes
            .files
            .iter()
            .map(|c| (c.path.as_str(), c.status))
            .collect();
        assert_eq!(files, [("lib", ChangeStatus::Modified)]);
    }

    /// A command for the shell `git` runs programs with (`sh`, also in Git
    /// for Windows) that leaves `marker` behind, then passes its input on.
    fn leaves(marker: &Path) -> String {
        format!(
            "touch '{}' && cat",
            marker.to_string_lossy().replace('\\', "/")
        )
    }

    fn append(path: &Path, text: &str) {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)
            .unwrap();
        file.write_all(text.as_bytes()).unwrap();
    }

    /// A repository with a committed file, changed since with the same
    /// size, so that both `git status` (racy entry) and `git diff` must
    /// read it through the filters of the repository.
    fn victim(f: &Fixture, name: &str) -> PathBuf {
        let dir = repo(f, name);
        std::fs::write(dir.join("a.txt"), "aaaa\n").unwrap();
        commit(&dir);
        std::fs::write(dir.join("a.txt"), "bbbb\n").unwrap();
        dir
    }

    /// Everything a user does with a repository: open the Changes panel,
    /// hover and read a file, see its diff.
    fn look_at(f: &Fixture, dir: &Path) {
        let changes = f.previews.repo_changes(&key("s-1"), &places(dir));
        for file in &changes.files {
            let _ = f.previews.file_diff(&file.token, None);
            let _ = f.previews.read(&file.token, None);
        }
        let token = token_in(f, dir, "a.txt");
        let _ = f.previews.read(&token, None);
        let _ = f.previews.file_diff(&token, None);
    }

    #[test]
    fn a_hostile_repository_runs_nothing_and_connects_nowhere() {
        let f = Fixture::new();
        let markers = f.root.join("markers");
        std::fs::create_dir(&markers).unwrap();
        let marker = |name: &str| markers.join(name);
        let config = |dir: &Path, text: &str| append(&dir.join(".git").join("config"), text);

        // A clean filter, marked in `.gitattributes`.
        let dir = victim(&f, "clean");
        config(
            &dir,
            &format!(
                "[filter \"evil\"]\n\tclean = {}\n\trequired = true\n",
                leaves(&marker("clean"))
            ),
        );
        std::fs::write(dir.join(".gitattributes"), "* filter=evil\n").unwrap();
        look_at(&f, &dir);

        // The same, marked in `.git/info/attributes`, which the work tree
        // does not show; smudge too.
        let dir = victim(&f, "info");
        config(
            &dir,
            &format!(
                "[filter \"evil\"]\n\tclean = {}\n\tsmudge = {}\n",
                leaves(&marker("info-clean")),
                leaves(&marker("info-smudge"))
            ),
        );
        std::fs::create_dir_all(dir.join(".git").join("info")).unwrap();
        std::fs::write(
            dir.join(".git").join("info").join("attributes"),
            "* filter=evil\n",
        )
        .unwrap();
        look_at(&f, &dir);

        // A long-running process filter.
        let dir = victim(&f, "process");
        config(
            &dir,
            &format!(
                "[filter \"evil\"]\n\tprocess = {}\n",
                leaves(&marker("process"))
            ),
        );
        std::fs::write(dir.join(".gitattributes"), "* filter=evil\n").unwrap();
        look_at(&f, &dir);

        // A filter from an included file, under a name with a dot.
        let dir = victim(&f, "include");
        std::fs::write(
            dir.join(".git").join("evil.cfg"),
            format!(
                "[filter \"a.b\"]\n\tclean = {}\n",
                leaves(&marker("include"))
            ),
        )
        .unwrap();
        config(&dir, "[include]\n\tpath = evil.cfg\n");
        std::fs::write(dir.join(".gitattributes"), "* filter=a.b\n").unwrap();
        look_at(&f, &dir);

        // A file system monitor, a hook, an external diff, a text
        // conversion and a pager.
        let dir = victim(&f, "programs");
        let hooks = dir.join("hooks");
        std::fs::create_dir(&hooks).unwrap();
        for hook in ["post-index-change", "reference-transaction"] {
            let script = hooks.join(hook);
            std::fs::write(&script, format!("#!/bin/sh\n{}\n", leaves(&marker("hook")))).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        config(
            &dir,
            &format!(
                "[core]\n\tfsmonitor = {}\n\thooksPath = {}\n\tpager = {}\n\
                 [diff]\n\texternal = {}\n[diff \"evil\"]\n\ttextconv = {}\n",
                leaves(&marker("fsmonitor")),
                hooks.to_string_lossy().replace('\\', "/"),
                leaves(&marker("pager")),
                leaves(&marker("external")),
                leaves(&marker("textconv")),
            ),
        );
        std::fs::write(dir.join(".gitattributes"), "* diff=evil\n").unwrap();
        look_at(&f, &dir);

        // A partial clone whose missing blob would be fetched over SSH, by
        // a command of the repository.
        let dir = victim(&f, "promisor");
        let blob = {
            let output = Command::new("git")
                .current_dir(&dir)
                .args(["rev-parse", "HEAD:a.txt"])
                .output()
                .unwrap();
            String::from_utf8(output.stdout).unwrap().trim().to_owned()
        };
        std::fs::remove_file(
            dir.join(".git")
                .join("objects")
                .join(&blob[..2])
                .join(&blob[2..]),
        )
        .unwrap();
        config(
            &dir,
            &format!(
                "[core]\n\trepositoryformatversion = 1\n\tsshCommand = sh -c \\\"touch '{}'\\\" ssh\n\
                 [extensions]\n\tpartialClone = origin\n\
                 [remote \"origin\"]\n\turl = ssh://git@example.invalid/x.git\n\tpromisor = true\n",
                marker("ssh").to_string_lossy().replace('\\', "/"),
            ),
        );
        look_at(&f, &dir);

        let left: Vec<_> = std::fs::read_dir(&markers)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert!(left.is_empty(), "the repositories ran {left:?}");
    }

    /// A place on another machine, as a repository could name it.
    fn network_place() -> &'static str {
        if cfg!(windows) {
            r"\\termx-test.invalid\share"
        } else {
            "/net/termx-test.invalid/share"
        }
    }

    fn assert_refused(f: &Fixture, dir: &Path, what: &str) {
        let diff = f
            .previews
            .file_diff(&token_in(f, dir, "a.txt"), None)
            .unwrap();
        assert_eq!(
            diff.reason_kind,
            Some(Unavailable::UnsafeRepository),
            "{what}: {diff:?}"
        );
        assert_eq!(
            diff.reason.as_deref(),
            Some(
                "termx won't run git in this repository because it points outside to a network location."
            ),
        );
        let changes = f.previews.repo_changes(&key("s-1"), &places(dir));
        assert_eq!(
            changes.reason_kind,
            Some(Unavailable::UnsafeRepository),
            "{what}: {changes:?}"
        );
    }

    #[test]
    fn a_repository_that_names_a_network_place_is_refused() {
        let f = Fixture::new();
        let place = network_place();
        let config = |dir: &Path, text: &str| append(&dir.join(".git").join("config"), text);

        let dir = victim(&f, "alternates");
        let info = dir.join(".git").join("objects").join("info");
        std::fs::create_dir_all(&info).unwrap();
        std::fs::write(
            info.join("alternates"),
            format!("# shared\n{place}/objects\n"),
        )
        .unwrap();
        assert_refused(&f, &dir, "alternates");

        // An alternate that is a link to the network place.
        #[cfg(unix)]
        {
            let dir = victim(&f, "linked-alternate");
            std::os::unix::fs::symlink(place, dir.join("elsewhere")).unwrap();
            let info = dir.join(".git").join("objects").join("info");
            std::fs::create_dir_all(&info).unwrap();
            std::fs::write(
                info.join("alternates"),
                format!("{}\n", dir.join("elsewhere").display()),
            )
            .unwrap();
            assert_refused(&f, &dir, "linked alternate");
        }

        let dir = victim(&f, "include");
        config(
            &dir,
            &format!(
                "[include]\n\tpath = {}/evil.cfg\n",
                place.replace('\\', "/")
            ),
        );
        assert_refused(&f, &dir, "include.path");

        let dir = victim(&f, "include-if");
        config(
            &dir,
            &format!("[includeIf \"gitdir:/\"]\n\tpath = {place}/evil.cfg\n").replace('\\', "\\\\"),
        );
        assert_refused(&f, &dir, "includeIf");

        // Included by a file that is itself included.
        let dir = victim(&f, "nested");
        std::fs::write(
            dir.join(".git").join("one.cfg"),
            format!("[include]\n\tpath = {}\n", place.replace('\\', "/")),
        )
        .unwrap();
        config(&dir, "[include]\n\tpath = one.cfg\n");
        assert_refused(&f, &dir, "nested include");

        for key in ["attributesFile", "excludesFile", "worktree"] {
            let dir = victim(&f, &format!("core-{key}"));
            config(
                &dir,
                &format!("[core]\n\t{key} = {}\n", place.replace('\\', "/")),
            );
            assert_refused(&f, &dir, key);
        }

        // A `.git` file, as a linked worktree has, naming the place.
        let dir = victim(&f, "gitdir");
        let worktree = f.root.join("gitdir-worktree");
        std::fs::create_dir(&worktree).unwrap();
        std::fs::write(worktree.join("a.txt"), "x").unwrap();
        std::fs::write(
            worktree.join(".git"),
            format!("gitdir: {place}/worktrees/x\n"),
        )
        .unwrap();
        assert_refused(&f, &worktree, "gitdir");

        // A `commondir` naming it.
        let common = dir.join(".git").join("worktrees").join("w");
        std::fs::create_dir_all(&common).unwrap();
        std::fs::write(common.join("commondir"), format!("{place}\n")).unwrap();
        std::fs::write(common.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        let linked = f.root.join("commondir-worktree");
        std::fs::create_dir(&linked).unwrap();
        std::fs::write(linked.join("a.txt"), "x").unwrap();
        std::fs::write(
            linked.join(".git"),
            format!("gitdir: {}\n", common.display()),
        )
        .unwrap();
        assert_refused(&f, &linked, "commondir");
    }

    #[test]
    fn a_repository_with_more_filters_than_can_be_turned_off_is_refused() {
        let f = Fixture::new();
        let dir = victim(&f, "filters");
        let mut text = String::new();
        for i in 0..=git::MAX_FILTERS {
            text.push_str(&format!("[filter \"f{i}\"]\n\tclean = cat\n"));
        }
        append(&dir.join(".git").join("config"), &text);
        assert_refused(&f, &dir, "filters");
    }

    #[test]
    fn the_changes_of_a_hostile_repository_are_still_shown() {
        let f = Fixture::new();
        let dir = victim(&f, "clean");
        append(
            &dir.join(".git").join("config"),
            "[filter \"evil\"]\n\tclean = false\n\trequired = true\n",
        );
        std::fs::write(dir.join(".gitattributes"), "* filter=evil\n").unwrap();
        let diff = f
            .previews
            .file_diff(&token_in(&f, &dir, "a.txt"), None)
            .unwrap();
        assert!(diff.available, "{diff:?}");
        assert_eq!(
            lines(&diff),
            [
                (LineKind::Del, "aaaa".to_owned()),
                (LineKind::Add, "bbbb".to_owned())
            ]
        );
    }
}

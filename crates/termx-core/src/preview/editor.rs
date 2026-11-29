//! Opening a file in the user's editor: Visual Studio Code at the line,
//! when it is installed, else the application the system opens such files
//! with.
//!
//! VS Code is started as a program with its arguments as data
//! (`code --goto <path>:<line>:<column>`), never through a shell. On
//! Windows the `code` on the `PATH` is a batch file, which only `cmd.exe`
//! can run, so the `Code.exe` next to it is started instead, with the same
//! arguments.
//!
//! Opening with the default application runs a program when the file is
//! one, and the list of the types that do (`.exe`, `.desktop`, `.webloc`,
//! `.search-ms`, `.appinstaller`, `.jnlp`, disk images, ...) has no end. So
//! only the types on a short list of documents are opened
//! ([`is_safe_to_open`]); everything else is shown in the file manager.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::program;

/// How a path is to be opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opening {
    /// Start VS Code: the program and its arguments.
    VsCode {
        /// The program.
        program: PathBuf,
        /// Its arguments.
        args: Vec<OsString>,
    },
    /// Open it with the application of the system.
    Default,
    /// Show it in the file manager: opening it would run it.
    Reveal,
}

/// Finds VS Code: `code` on `search_path` (`code.cmd` on Windows, whose
/// `Code.exe` is used), else where its installers put it.
#[must_use]
pub fn find_vscode(search_path: Option<&OsStr>, home: Option<&Path>) -> Option<PathBuf> {
    let on_path: Option<PathBuf> = if cfg!(windows) {
        search_path.and_then(|path| {
            std::env::split_paths(path)
                .filter(|dir| dir.is_absolute())
                .find(|dir| dir.join("code.cmd").is_file())
                .and_then(|bin| Some(bin.parent()?.join("Code.exe")))
                .filter(|exe| exe.is_file())
        })
    } else {
        program::find_program("code", search_path)
    };
    on_path.or_else(|| {
        known_locations(home)
            .into_iter()
            .find(|candidate| program::is_runnable(candidate))
    })
}

/// Where the installers of VS Code put it.
fn known_locations(home: Option<&Path>) -> Vec<PathBuf> {
    let mut found = Vec::new();
    if cfg!(target_os = "macos") {
        let app = Path::new("Visual Studio Code.app/Contents/Resources/app/bin/code");
        found.push(Path::new("/Applications").join(app));
        if let Some(home) = home {
            found.push(home.join("Applications").join(app));
        }
    } else if cfg!(windows) {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            found.push(
                Path::new(&local)
                    .join("Programs")
                    .join("Microsoft VS Code")
                    .join("Code.exe"),
            );
        }
        for variable in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(dir) = std::env::var_os(variable) {
                found.push(Path::new(&dir).join("Microsoft VS Code").join("Code.exe"));
            }
        }
    } else {
        found.push(PathBuf::from("/usr/bin/code"));
        found.push(PathBuf::from("/usr/share/code/bin/code"));
        found.push(PathBuf::from("/snap/bin/code"));
        found.push(PathBuf::from(
            "/var/lib/flatpak/exports/bin/com.visualstudio.code",
        ));
    }
    found
}

/// How to open `path`, a file (or a folder when `is_dir`), at `line` and
/// `column`: with `vscode` when it is known, else with the system.
#[must_use]
pub fn opening(
    vscode: Option<&Path>,
    path: &Path,
    is_dir: bool,
    line: Option<u32>,
    column: Option<u32>,
) -> Opening {
    if let Some(program) = vscode {
        return Opening::VsCode {
            program: program.to_owned(),
            args: vscode_args(path, is_dir, line, column),
        };
    }
    if is_risky_to_open(path, is_dir) {
        Opening::Reveal
    } else {
        Opening::Default
    }
}

/// The program and the arguments of the editor of `editor.command` for
/// `path`, at `line` and `column`: `{file}`, `{line}` and `{column}` in an
/// argument are replaced (line and column 1 when unknown); without
/// `{file}` anywhere, the path is the last argument. The program is an
/// absolute path, or a name looked for on `search_path`.
///
/// `None` when no command is set, or its program cannot be found: VS Code
/// or the application of the system then. The arguments are given to the
/// program as they are, never to a shell.
#[must_use]
pub fn configured(
    command: &[String],
    path: &Path,
    line: Option<u32>,
    column: Option<u32>,
    search_path: Option<&OsStr>,
) -> Option<(PathBuf, Vec<OsString>)> {
    let (name, rest) = command.split_first()?;
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let candidate = Path::new(name);
    let program = if candidate.is_absolute() {
        program::is_runnable(candidate).then(|| candidate.to_owned())?
    } else {
        program::find_program(name, search_path)?
    };
    let file = path.to_string_lossy();
    let line = line.unwrap_or(1).max(1).to_string();
    let column = column.unwrap_or(1).max(1).to_string();
    let mut has_file = false;
    let mut args: Vec<OsString> = rest
        .iter()
        .map(|arg| {
            if arg.contains("{file}") {
                has_file = true;
                if arg == "{file}" {
                    // As it is: a path that is not valid UTF-8 stays right.
                    return path.as_os_str().to_owned();
                }
            }
            OsString::from(
                arg.replace("{file}", &file)
                    .replace("{line}", &line)
                    .replace("{column}", &column),
            )
        })
        .collect();
    if !has_file {
        args.push(path.as_os_str().to_owned());
    }
    Some((program, args))
}

/// The arguments of VS Code for `path`: `--goto <path>:<line>:<column>`
/// for a file, which opens it at the line in the window of its folder if
/// there is one, and the folder itself for a folder. The path is absolute,
/// so it can never be read as an option.
#[must_use]
pub fn vscode_args(
    path: &Path,
    is_dir: bool,
    line: Option<u32>,
    column: Option<u32>,
) -> Vec<OsString> {
    if is_dir {
        return vec![path.as_os_str().to_owned()];
    }
    let mut target = path.as_os_str().to_owned();
    // `--goto` reads the last `:<n>` as the line: one is always given, so
    // that a `:` in the name is never mistaken for it.
    target.push(format!(":{}", line.unwrap_or(1).max(1)));
    if let Some(column) = column {
        target.push(format!(":{}", column.max(1)));
    }
    vec![OsString::from("--goto"), target]
}

/// Starts VS Code (or the editor of `editor.command`), detached from
/// termx, and does not wait for it.
///
/// # Errors
///
/// When it cannot be started.
pub fn start(
    program: &Path,
    args: &[OsString],
    search_path: Option<&OsStr>,
) -> std::io::Result<()> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // A VS Code started from inside a terminal of VS Code would run as
        // Node.js otherwise.
        .env_remove("ELECTRON_RUN_AS_NODE")
        .env_remove("VSCODE_IPC_HOOK_CLI");
    if let Some(path) = program::path_value(search_path) {
        command.env("PATH", path);
    }
    program::detach(&mut command);
    let mut child = command.spawn()?;
    // The `code` command hands the file to VS Code and exits: wait for it
    // on a thread, so that it leaves no zombie behind.
    let _ = std::thread::Builder::new()
        .name("termx-editor".to_owned())
        .spawn(move || {
            let _ = child.wait();
        });
    Ok(())
}

/// Whether opening `path` with the application of the system would run
/// it, or anything else: the opposite of [`is_safe_to_open`]. Such a path
/// is shown in the file manager instead.
#[must_use]
pub fn is_risky_to_open(path: &Path, is_dir: bool) -> bool {
    !is_safe_to_open(path, is_dir)
}

/// The types the application of the system may open: plain text and
/// Markdown, data in text formats, PDF, and images other than SVG. Their
/// default applications on the three systems (a text editor, Preview or a
/// PDF reader, an image viewer) show them and run nothing. Left out on
/// purpose: HTML, SVG and XML (opened by a browser, which runs scripts),
/// office documents (macros), RTF (embedded objects), source code (`.js`
/// is run by Windows Script Host, `.py` by Python), archives and disk
/// images (mounted or unpacked), and every shortcut, installer and
/// settings type.
///
/// Only a regular file is ever opened: a folder, which on macOS may be a
/// package or carry the bundle flag (and so be an application, whatever
/// its name), is always shown in the file manager. A file with the
/// executable bit (Unix) is never opened, whatever its name.
#[must_use]
pub fn is_safe_to_open(path: &Path, is_dir: bool) -> bool {
    let extension = path
        .extension()
        .and_then(OsStr::to_str)
        .map(str::to_ascii_lowercase);
    let regular = std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file());
    if is_dir || !regular {
        return false;
    }
    let Some(extension) = extension else {
        return false;
    };
    let document = matches!(
        extension.as_str(),
        "txt"
            | "text"
            | "md"
            | "markdown"
            | "rst"
            | "log"
            | "csv"
            | "tsv"
            | "json"
            | "yaml"
            | "yml"
            | "toml"
            | "pdf"
            | "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "bmp"
            | "tif"
            | "tiff"
            | "heic"
            | "avif"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        document
            && !std::fs::symlink_metadata(path)
                .is_ok_and(|metadata| metadata.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        document
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(args: &[OsString]) -> Vec<String> {
        args.iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn the_configured_editor_gets_its_placeholders_or_the_path_last() {
        let program = std::env::current_exe().unwrap();
        let name = program.display().to_string();
        let file = std::env::temp_dir().join("a b.rs");
        let (found, args) = configured(
            &[name.clone(), "+{line}".to_owned(), "{file}".to_owned()],
            &file,
            Some(12),
            Some(3),
            None,
        )
        .unwrap();
        assert_eq!(found, program);
        assert_eq!(texts(&args), ["+12".to_owned(), file.display().to_string()]);
        let (_, args) =
            configured(&[name.clone(), "-n".to_owned()], &file, None, None, None).unwrap();
        assert_eq!(texts(&args), ["-n".to_owned(), file.display().to_string()]);
        let (_, args) = configured(
            &[name, "{file}:{line}:{column}".to_owned()],
            &file,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(texts(&args), [format!("{}:1:1", file.display())]);
        assert!(configured(&[], &file, None, None, None).is_none());
        assert!(configured(&[" ".to_owned()], &file, None, None, None).is_none());
        assert!(
            configured(
                &["termx-no-such-editor".to_owned()],
                &file,
                None,
                None,
                None
            )
            .is_none()
        );
    }

    #[test]
    fn vscode_is_asked_to_go_to_the_line() {
        let file = if cfg!(windows) {
            PathBuf::from(r"C:\work\my app\src\a b.rs")
        } else {
            PathBuf::from("/work/my app/src/a b.rs")
        };
        let shown = file.to_string_lossy().into_owned();

        assert_eq!(
            texts(&vscode_args(&file, false, Some(42), Some(7))),
            ["--goto".to_owned(), format!("{shown}:42:7")]
        );
        assert_eq!(
            texts(&vscode_args(&file, false, Some(3), None)),
            ["--goto".to_owned(), format!("{shown}:3")]
        );
        assert_eq!(
            texts(&vscode_args(&file, false, None, None)),
            ["--goto".to_owned(), format!("{shown}:1")]
        );
        assert_eq!(texts(&vscode_args(&file, true, Some(3), None)), [shown]);
    }

    #[test]
    fn characters_of_a_shell_are_only_characters() {
        // One argument, as it is: nothing interprets it.
        let file = PathBuf::from("/tmp/$(touch pwned); rm -rf ~ `x` & | > 'q'.txt");
        let args = vscode_args(&file, false, Some(1), None);
        assert_eq!(args.len(), 2);
        assert_eq!(
            args[1].to_string_lossy(),
            "/tmp/$(touch pwned); rm -rf ~ `x` & | > 'q'.txt:1"
        );
        let opening = opening(
            Some(Path::new("/usr/bin/code")),
            &file,
            false,
            Some(1),
            None,
        );
        assert_eq!(
            opening,
            Opening::VsCode {
                program: PathBuf::from("/usr/bin/code"),
                args,
            }
        );
    }

    #[test]
    fn without_vscode_the_system_opens_it_unless_that_would_run_it() {
        let dir = tempfile::tempdir().unwrap();
        let notes = dir.path().join("notes.md");
        std::fs::write(&notes, b"# hi").unwrap();
        assert_eq!(opening(None, &notes, false, None, None), Opening::Default);
        for name in ["a.txt", "a.PDF", "a.png", "a.json", "a.csv"] {
            let path = dir.path().join(name);
            std::fs::write(&path, b"").unwrap();
            assert_eq!(
                opening(None, &path, false, None, None),
                Opening::Default,
                "{name}"
            );
        }
        // A folder is only ever shown: on macOS one without an extension
        // can still be an application, by its bundle flag.
        assert_eq!(opening(None, dir.path(), true, None, None), Opening::Reveal);
        let folder = dir.path().join("Plain folder");
        std::fs::create_dir(&folder).unwrap();
        assert_eq!(opening(None, &folder, true, None, None), Opening::Reveal);
        // Nor is a path that is no regular file opened, whatever its name.
        assert_eq!(
            opening(None, &dir.path().join("missing.txt"), false, None, None),
            Opening::Reveal
        );
        for name in [
            "setup.exe",
            "run.bat",
            "x.lnk",
            "x.desktop",
            "x.command",
            "x.sh",
        ] {
            let path = dir.path().join(name);
            std::fs::write(&path, b"").unwrap();
            assert_eq!(
                opening(None, &path, false, None, None),
                Opening::Reveal,
                "{name}"
            );
        }
        assert_eq!(
            opening(None, &dir.path().join("Some.app"), true, None, None),
            Opening::Reveal
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let script = dir.path().join("script");
            std::fs::write(&script, b"#!/bin/sh\n").unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert_eq!(opening(None, &script, false, None, None), Opening::Reveal);
        }
    }

    #[test]
    fn vscode_is_found_on_the_path() {
        let dir = tempfile::tempdir().unwrap();
        if cfg!(windows) {
            let bin = dir.path().join("bin");
            std::fs::create_dir(&bin).unwrap();
            std::fs::write(bin.join("code.cmd"), b"").unwrap();
            std::fs::write(dir.path().join("Code.exe"), b"").unwrap();
            assert_eq!(
                find_vscode(Some(bin.as_os_str()), None),
                Some(dir.path().join("Code.exe"))
            );
        } else {
            let code = dir.path().join("code");
            std::fs::write(&code, b"#!/bin/sh\n").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&code, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            assert_eq!(find_vscode(Some(dir.path().as_os_str()), None), Some(code));
        }
    }
}

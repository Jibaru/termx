//! Finding the user's programs (`git`, `code`) and running them: never
//! through a shell, with their arguments as data, bounded in time and in
//! what is read of their output.

use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Finds `name` in the folders of `search_path`, as a shell would: the
/// first regular file of that name that may be run. On Windows `name` is
/// looked for with `.exe` only: a `.cmd` or `.bat` would be run by
/// `cmd.exe`, which is a shell.
#[must_use]
pub fn find_program(name: &str, search_path: Option<&OsStr>) -> Option<PathBuf> {
    let search_path = search_path?;
    let file = if cfg!(windows) && Path::new(name).extension().is_none() {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    std::env::split_paths(search_path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(&file))
        .find(|candidate| is_runnable(candidate))
}

/// Whether `path` is a regular file that may be run.
#[must_use]
pub fn is_runnable(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        metadata.is_file()
    }
}

/// What a program printed, as far as it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    /// Whether it exited with 0.
    pub success: bool,
    /// What it wrote on its standard output, up to the limit asked for.
    pub stdout: Vec<u8>,
    /// The start of what it wrote on its standard error.
    pub stderr: Vec<u8>,
    /// The output went past the limit: the program was ended there.
    pub truncated: bool,
}

/// Why a program gave no [`Output`].
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    /// It could not be started.
    #[error("the program could not be started: {0}")]
    Spawn(#[source] io::Error),
    /// It did not finish in time, and was ended.
    #[error("the program did not answer in time")]
    TimedOut,
}

/// Most of the standard error that is kept.
const MAX_STDERR: u64 = 8 * 1024;

/// Runs `command` with nothing on its input and waits for it, at most
/// `timeout`. Reads at most `max_stdout` bytes of its output: past that the
/// program is ended and the output is [`truncated`](Output::truncated).
///
/// On Unix the program runs in a process group of its own, which is ended
/// with it when it times out. On Windows it gets no console window.
///
/// # Errors
///
/// [`RunError`] when it cannot be started or does not finish in time.
pub fn run(mut command: Command, timeout: Duration, max_stdout: u64) -> Result<Output, RunError> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    detach(&mut command);
    let mut child = command.spawn().map_err(RunError::Spawn)?;
    let deadline = Instant::now() + timeout;

    let (stdout_tx, stdout_rx) = mpsc::channel();
    if let Some(stdout) = child.stdout.take() {
        reader(
            "termx-program-out",
            stdout,
            max_stdout + 1,
            false,
            stdout_tx,
        );
    }
    let (stderr_tx, stderr_rx) = mpsc::channel();
    if let Some(stderr) = child.stderr.take() {
        reader("termx-program-err", stderr, MAX_STDERR, true, stderr_tx);
    }

    let Ok(mut stdout) = stdout_rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))
    else {
        end(&mut child);
        return Err(RunError::TimedOut);
    };
    let truncated = stdout.len() as u64 > max_stdout;
    if truncated {
        stdout.truncate(usize::try_from(max_stdout).unwrap_or(usize::MAX));
        end(&mut child);
    }
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(1)),
            Ok(None) | Err(_) => break None,
        }
    };
    let Some(status) = status else {
        end(&mut child);
        return Err(RunError::TimedOut);
    };
    let stderr = stderr_rx
        .recv_timeout(Duration::from_millis(100))
        .unwrap_or_default();
    Ok(Output {
        success: status.success() && !truncated,
        stdout,
        stderr,
        truncated,
    })
}

/// Reads up to `limit` bytes of `from` on a thread of its own, and sends
/// them once it stops: at the end, at the limit or on an error. With
/// `drain`, the rest is then read and dropped, so that the program is never
/// stuck writing it.
fn reader(
    name: &str,
    from: impl Read + Send + 'static,
    limit: u64,
    drain: bool,
    to: mpsc::Sender<Vec<u8>>,
) {
    let spawned = std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || {
            let mut bytes = Vec::new();
            let mut from = from;
            let _ = (&mut from).take(limit).read_to_end(&mut bytes);
            if drain {
                let _ = io::copy(&mut from, &mut io::sink());
            }
            let _ = to.send(bytes);
        });
    // Without the thread nothing is sent, which reads as a timeout.
    drop(spawned);
}

/// Ends a program that took too long, and what it started.
fn end(child: &mut Child) {
    #[cfg(unix)]
    if let Some(group) = i32::try_from(child.id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    {
        let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Starts the program apart from termx: in a process group of its own on
/// Unix, without a console window on Windows.
pub(crate) fn detach(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// `CREATE_NO_WINDOW`.
        const NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(NO_WINDOW);
    }
}

/// The `PATH` to give a program: `search_path` when known, else termx's.
pub(crate) fn path_value(search_path: Option<&OsStr>) -> Option<OsString> {
    search_path
        .map(OsStr::to_owned)
        .or_else(|| std::env::var_os("PATH"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_found_on_the_path() {
        let dir = tempfile::tempdir().unwrap();
        let name = if cfg!(windows) { "tool.exe" } else { "tool" };
        let tool = dir.path().join(name);
        std::fs::write(&tool, b"").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let other = tempfile::tempdir().unwrap();
        let path = std::env::join_paths([other.path(), dir.path()]).unwrap();

        assert_eq!(find_program("tool", Some(&path)), Some(tool));
        assert_eq!(find_program("missing", Some(&path)), None);
        assert_eq!(find_program("tool", None), None);
        // A relative folder of the PATH is not looked in.
        assert_eq!(find_program("tool", Some(OsStr::new("relative"))), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_run_is_not_a_program() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("tool"), b"").unwrap();
        assert_eq!(find_program("tool", Some(dir.path().as_os_str())), None);
    }

    #[cfg(windows)]
    #[test]
    fn a_batch_file_is_never_a_program() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("tool.cmd"), b"").unwrap();
        std::fs::write(dir.path().join("tool.bat"), b"").unwrap();
        assert_eq!(find_program("tool", Some(dir.path().as_os_str())), None);
    }

    fn sh(script: &str) -> Command {
        if cfg!(windows) {
            let mut command = Command::new("cmd.exe");
            command.args(["/D", "/C", script]);
            command
        } else {
            let mut command = Command::new("/bin/sh");
            command.args(["-c", script]);
            command
        }
    }

    #[test]
    fn output_is_read_up_to_the_limit() {
        let output = run(sh("echo hello"), Duration::from_secs(30), 1024).unwrap();
        assert!(output.success);
        assert!(!output.truncated);
        assert!(String::from_utf8_lossy(&output.stdout).starts_with("hello"));

        let output = run(sh("echo hello world"), Duration::from_secs(30), 4).unwrap();
        assert!(output.truncated);
        assert!(!output.success);
        assert_eq!(output.stdout, b"hell");
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_hangs_is_ended() {
        let started = Instant::now();
        let result = run(sh("sleep 30"), Duration::from_millis(200), 1024);
        assert!(matches!(result, Err(RunError::TimedOut)));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_missing_program_is_an_error() {
        let result = run(
            Command::new("termx-no-such-program"),
            Duration::from_secs(5),
            10,
        );
        assert!(matches!(result, Err(RunError::Spawn(_))));
    }
}

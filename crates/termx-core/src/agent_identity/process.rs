//! What runs in the foreground of a terminal, as far as its agent goes.
//!
//! The pseudo-terminal layer gives the foreground process group of a
//! terminal ([`Pty::foreground_group`](crate::pty::Pty::foreground_group));
//! its leader is looked at here, through a [`ProcSource`]: the system one
//! ([`SystemProc`]) reads the executable and the arguments of a process on
//! macOS (`proc_pidpath`, `KERN_PROCARGS2`) and on Linux (`/proc`), and
//! nothing on Windows, where termx does not detect agents by their
//! process. Tests give a fake one.
//!
//! What is read is bounded ([`MAX_ARGS_BYTES`], [`super::MAX_ARGS`]) and
//! never leaves this module: only the [`AgentId`] it leads to does.

use std::path::PathBuf;

use super::{AgentId, identify};

/// Most bytes of the arguments of a process read.
pub const MAX_ARGS_BYTES: usize = 256 * 1024;

/// What the foreground of a terminal is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Foreground {
    /// The process of the terminal itself, usually the shell, and not an
    /// agent.
    Shell,
    /// A process group led by a known agent.
    Agent {
        /// The process group.
        group: u32,
        /// The agent.
        agent: AgentId,
    },
    /// Another program.
    Other {
        /// Its process group.
        group: u32,
    },
}

/// Reads what a process runs. See [`SystemProc`].
pub trait ProcSource {
    /// The path of its executable.
    fn exe(&self, pid: u32) -> Option<PathBuf>;
    /// Its arguments, the first ([`super::MAX_ARGS`]) of them.
    fn args(&self, pid: u32) -> Option<Vec<String>>;
}

/// What the foreground process group `group` of a terminal whose own
/// process is `leader` runs.
#[must_use]
pub fn foreground(group: u32, leader: Option<u32>, source: &dyn ProcSource) -> Foreground {
    let exe = source.exe(group);
    let args = source.args(group).unwrap_or_default();
    match identify(exe.as_deref(), &args) {
        Some(agent) => Foreground::Agent { group, agent },
        None if leader == Some(group) => Foreground::Shell,
        None => Foreground::Other { group },
    }
}

/// The processes of this system. On Windows it knows nothing.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemProc;

/// Whether [`SystemProc`] can read processes on this platform.
pub const SUPPORTED: bool = cfg!(any(target_os = "macos", target_os = "linux"));

impl ProcSource for SystemProc {
    fn exe(&self, pid: u32) -> Option<PathBuf> {
        imp::exe(pid)
    }

    fn args(&self, pid: u32) -> Option<Vec<String>> {
        imp::args(pid)
    }
}

/// Splits NUL-separated arguments, the first [`super::MAX_ARGS`] of them.
#[cfg_attr(
    not(any(target_os = "linux", target_os = "macos")),
    allow(dead_code, reason = "only read where processes are")
)]
fn split_args(bytes: &[u8], count: usize) -> Vec<String> {
    bytes
        .split(|&b| b == 0)
        .take(count.min(super::MAX_ARGS))
        .map(|arg| String::from_utf8_lossy(arg).into_owned())
        .collect()
}

#[cfg(target_os = "linux")]
mod imp {
    use std::io::Read;
    use std::path::PathBuf;

    pub(super) fn exe(pid: u32) -> Option<PathBuf> {
        std::fs::read_link(format!("/proc/{pid}/exe")).ok()
    }

    pub(super) fn args(pid: u32) -> Option<Vec<String>> {
        let file = std::fs::File::open(format!("/proc/{pid}/cmdline")).ok()?;
        let mut bytes = Vec::new();
        file.take(super::MAX_ARGS_BYTES as u64)
            .read_to_end(&mut bytes)
            .ok()?;
        // Each argument ends with a NUL, the last one too.
        let bytes = bytes.strip_suffix(b"\0").unwrap_or(&bytes);
        if bytes.is_empty() {
            return None;
        }
        Some(super::split_args(bytes, usize::MAX))
    }
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod imp {
    use std::ffi::{OsString, c_int, c_void};
    use std::os::unix::ffi::OsStringExt;
    use std::path::PathBuf;

    pub(super) fn exe(pid: u32) -> Option<PathBuf> {
        let pid = c_int::try_from(pid).ok()?;
        let mut buffer = vec![0u8; 4 * 1024];
        let size = u32::try_from(buffer.len()).ok()?;
        // SAFETY: the buffer is valid for `size` bytes; `proc_pidpath`
        // writes at most that many and returns how many it wrote.
        let written =
            unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast::<c_void>(), size) };
        let written = usize::try_from(written).ok().filter(|&n| n > 0)?;
        buffer.truncate(written.min(buffer.len()));
        Some(PathBuf::from(OsString::from_vec(buffer)))
    }

    pub(super) fn args(pid: u32) -> Option<Vec<String>> {
        let pid = c_int::try_from(pid).ok()?;
        let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid];
        let mut size: libc::size_t = 0;
        // SAFETY: a null buffer asks for the size only; `size` is valid.
        let asked = unsafe {
            libc::sysctl(
                mib.as_mut_ptr(),
                3,
                std::ptr::null_mut(),
                &raw mut size,
                std::ptr::null_mut(),
                0,
            )
        };
        // A smaller buffer would get the end of the area, not its start:
        // an area larger than the bound is not read at all.
        if asked != 0 || size == 0 || size > super::MAX_ARGS_BYTES {
            return None;
        }
        let mut buffer = vec![0u8; size];
        // SAFETY: the buffer is valid for `size` bytes; the kernel writes
        // at most that many and sets `size` to how many it wrote.
        let read = unsafe {
            libc::sysctl(
                mib.as_mut_ptr(),
                3,
                buffer.as_mut_ptr().cast::<c_void>(),
                &raw mut size,
                std::ptr::null_mut(),
                0,
            )
        };
        if read != 0 {
            return None;
        }
        buffer.truncate(size.min(buffer.len()));
        parse_procargs2(&buffer)
    }

    /// `argc`, the path of the executable and its NUL, NUL padding to a
    /// multiple of 8 bytes from the start of the path, then `argc`
    /// arguments, each ended by a NUL (then the environment, not read).
    /// The padding is counted, not skipped: an empty `argv[0]` is a NUL
    /// too, and must stay the first argument.
    pub(super) fn parse_procargs2(buffer: &[u8]) -> Option<Vec<String>> {
        let (count, rest) = buffer.split_first_chunk::<4>()?;
        let count = usize::try_from(i32::from_ne_bytes(*count)).ok()?;
        let path_end = rest.iter().position(|&b| b == 0)?;
        let start = (path_end + 1).next_multiple_of(8);
        let padding = rest.get(path_end..start)?;
        if padding.iter().any(|&b| b != 0) {
            // Not the layout this was written for: read nothing rather than
            // arguments shifted by one.
            return None;
        }
        Some(super::split_args(&rest[start..], count))
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod imp {
    use std::path::PathBuf;

    // Agents are not detected by their process here: the hooks, the
    // `app` of `OSC 7501` and the kind of the session say it.
    pub(super) fn exe(_pid: u32) -> Option<PathBuf> {
        None
    }

    pub(super) fn args(_pid: u32) -> Option<Vec<String>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    /// Processes made up by a test.
    #[derive(Default)]
    struct FakeProc(HashMap<u32, (Option<&'static str>, Vec<&'static str>)>);

    impl FakeProc {
        fn with(mut self, pid: u32, exe: Option<&'static str>, args: &[&'static str]) -> Self {
            self.0.insert(pid, (exe, args.to_vec()));
            self
        }
    }

    impl ProcSource for FakeProc {
        fn exe(&self, pid: u32) -> Option<PathBuf> {
            self.0.get(&pid)?.0.map(PathBuf::from)
        }
        fn args(&self, pid: u32) -> Option<Vec<String>> {
            Some(
                self.0
                    .get(&pid)?
                    .1
                    .iter()
                    .map(|arg| (*arg).to_owned())
                    .collect(),
            )
        }
    }

    #[test]
    fn the_foreground_is_the_shell_an_agent_or_another_program() {
        let procs = FakeProc::default()
            .with(100, Some("/bin/zsh"), &["-zsh"])
            .with(
                200,
                Some("/opt/homebrew/bin/node"),
                &["node", "/opt/homebrew/bin/gemini"],
            )
            .with(300, Some("/usr/bin/vim"), &["vim", "notes.md"])
            .with(400, None, &[]);
        assert_eq!(foreground(100, Some(100), &procs), Foreground::Shell);
        assert_eq!(
            foreground(200, Some(100), &procs),
            Foreground::Agent {
                group: 200,
                agent: AgentId::GeminiCli
            }
        );
        assert_eq!(
            foreground(300, Some(100), &procs),
            Foreground::Other { group: 300 }
        );
        // Unreadable: nothing is guessed.
        assert_eq!(
            foreground(400, Some(100), &procs),
            Foreground::Other { group: 400 }
        );
        assert_eq!(
            foreground(500, Some(100), &procs),
            Foreground::Other { group: 500 }
        );
    }

    #[test]
    fn an_agent_that_replaced_the_shell_is_the_agent() {
        // `exec codex`, or a session whose script execs Claude Code.
        let procs = FakeProc::default().with(100, Some("/x/codex"), &["codex"]);
        assert_eq!(
            foreground(100, Some(100), &procs),
            Foreground::Agent {
                group: 100,
                agent: AgentId::Codex
            }
        );
    }

    #[test]
    fn arguments_are_split_and_bounded() {
        assert_eq!(
            split_args(b"node\0/x/gemini\0--yolo\0", 3),
            ["node", "/x/gemini", "--yolo"]
        );
        assert_eq!(split_args(b"a\0b\0c\0", 2), ["a", "b"]);
        let many = "x\0".repeat(100);
        assert_eq!(
            split_args(many.as_bytes(), usize::MAX).len(),
            super::super::MAX_ARGS
        );
        assert_eq!(split_args(b"\xff\xfe\0b", 2)[0], "\u{fffd}\u{fffd}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_arguments_of_kern_procargs2_are_parsed() {
        // As macOS lays it out (seen with /bin/sleep and
        // /usr/bin/caffeinate): the path, padded to 8 bytes.
        let mut buffer = 2i32.to_ne_bytes().to_vec();
        buffer.extend_from_slice(b"/usr/local/bin/node\0\0\0\0\0node\0/x/codex\0HOME=/secret\0");
        assert_eq!(imp::parse_procargs2(&buffer).unwrap(), ["node", "/x/codex"]);
        // An empty argv[0] is kept, not taken for padding.
        let mut empty = 2i32.to_ne_bytes().to_vec();
        empty.extend_from_slice(b"/bin/sleep\0\0\0\0\0\0\x003\0COLORTERM=x\0");
        assert_eq!(imp::parse_procargs2(&empty).unwrap(), ["", "3"]);
        assert_eq!(imp::parse_procargs2(b"\x01\x00"), None);
        let mut negative = (-1i32).to_ne_bytes().to_vec();
        negative.extend_from_slice(b"/x\0a\0");
        assert_eq!(imp::parse_procargs2(&negative), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_empty_argv0_of_a_real_process_stays_first() {
        use std::os::unix::process::CommandExt;
        let mut child = std::process::Command::new("/bin/sleep")
            .arg0("")
            .arg("5")
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let args = loop {
            let args = SystemProc.args(child.id());
            // Until it has replaced the test process's image.
            if args
                .as_ref()
                .is_some_and(|args| args.last().map(String::as_str) == Some("5"))
            {
                break args.unwrap();
            }
            assert!(std::time::Instant::now() < deadline, "{args:?}");
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(args, ["", "5"]);
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn the_system_knows_this_process() {
        const { assert!(SUPPORTED) };
        let pid = std::process::id();
        let exe = SystemProc.exe(pid).unwrap();
        assert!(exe.is_absolute());
        let args = SystemProc.args(pid).unwrap();
        assert!(!args.is_empty());
        assert!(args.len() <= super::super::MAX_ARGS);
        // Not an agent.
        assert_eq!(identify(Some(&exe), &args), None);
    }

    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    #[test]
    fn processes_are_not_read_on_this_platform() {
        const { assert!(!SUPPORTED) };
        let pid = std::process::id();
        assert_eq!(SystemProc.exe(pid), None);
        assert_eq!(SystemProc.args(pid), None);
    }
}

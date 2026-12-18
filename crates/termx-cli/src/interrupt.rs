//! Ctrl+C for the commands that wait (`session wait`, `events`, a setup
//! waiting for the user): instead of ending the process at once, it sets a
//! flag the command looks at, so that it closes its connection (termx then
//! stops what it does for it, and withdraws a question it asked the user)
//! and exits with status 130.

use std::sync::atomic::{AtomicBool, Ordering};

/// Set by Ctrl+C once [`catch`] was called.
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

/// What Ctrl+C sets, from now on: [`catch`] installs the handler.
#[must_use]
pub fn flag() -> &'static AtomicBool {
    &INTERRUPTED
}

/// Makes Ctrl+C (and, on macOS and Linux, `SIGTERM`) set [`flag`] instead
/// of ending the process. Returns whether it could.
pub fn catch() -> bool {
    imp::install()
}

/// Whether Ctrl+C was pressed.
#[must_use]
pub fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::Acquire)
}

#[cfg(unix)]
#[allow(unsafe_code)]
mod imp {
    use std::sync::atomic::Ordering;

    extern "C" fn on_signal(_: libc::c_int) {
        // Only an atomic store: safe in a signal handler.
        super::INTERRUPTED.store(true, Ordering::Release);
    }

    pub(super) fn install() -> bool {
        let handler = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
        // SAFETY: the handler only stores to an atomic, which is
        // async-signal-safe; `signal` has no other precondition.
        unsafe {
            libc::signal(libc::SIGINT, handler) != libc::SIG_ERR
                && libc::signal(libc::SIGTERM, handler) != libc::SIG_ERR
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod imp {
    use std::sync::atomic::Ordering;

    use windows_sys::Win32::Foundation::{FALSE, TRUE};
    use windows_sys::Win32::System::Console::{
        CTRL_BREAK_EVENT, CTRL_C_EVENT, SetConsoleCtrlHandler,
    };
    use windows_sys::core::BOOL;

    unsafe extern "system" fn on_control(kind: u32) -> BOOL {
        if kind == CTRL_C_EVENT || kind == CTRL_BREAK_EVENT {
            super::INTERRUPTED.store(true, Ordering::Release);
            return TRUE;
        }
        FALSE
    }

    pub(super) fn install() -> bool {
        // SAFETY: the handler only stores to an atomic; it stays valid for
        // the life of the process.
        unsafe { SetConsoleCtrlHandler(Some(on_control), TRUE) != 0 }
    }
}

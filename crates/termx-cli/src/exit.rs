//! The exit statuses of `termx`, in one table: the help of the command,
//! the guide and the code all read it.

use termx_protocol::ErrorKind;

/// Done.
pub const OK: u8 = 0;
/// Refused or failed; also a wait that ran out of time.
pub const FAILED: u8 = 1;
/// Wrong arguments.
pub const USAGE: u8 = 2;
/// Not inside termx, or termx cannot be reached.
pub const OUTSIDE: u8 = 3;
/// The configuration would not be valid.
pub const INVALID: u8 = 4;
/// Asked too often.
pub const RATE_LIMITED: u8 = 5;
/// Only the user may do it, in the settings of termx or on a terminal.
pub const REQUIRES_USER: u8 = 6;
/// The target names no session, or several.
pub const TARGET: u8 = 7;
/// The user was asked, and said no or did not answer.
pub const DENIED: u8 = 8;
/// Interrupted (Ctrl+C).
pub const INTERRUPTED: u8 = 130;

/// Every status: `(status, name, meaning)`.
pub const STATUSES: &[(u8, &str, &str)] = &[
    (OK, "ok", "done"),
    (
        FAILED,
        "failed",
        "refused or failed; a wait whose time ran out (outcome timedOut)",
    ),
    (USAGE, "usage", "wrong arguments"),
    (
        OUTSIDE,
        "outsideTermx",
        "not inside termx, or termx cannot be reached",
    ),
    (
        INVALID,
        "invalid",
        "the configuration would not be valid: nothing was written",
    ),
    (
        RATE_LIMITED,
        "rateLimited",
        "asked too often: wait and try again (details.retryAfterSeconds)",
    ),
    (
        REQUIRES_USER,
        "requiresUser",
        "only the user may do it: a setting of Settings (`shell.*`, `editor.*`, `version`, `log.*`, `updates.*`, `mcp.*`), a session the user named, a setup without a terminal",
    ),
    (
        TARGET,
        "unknownSession, ambiguous",
        "the target names no session, or several (details.candidates)",
    ),
    (
        DENIED,
        "denied",
        "the user was asked and said no, or did not answer in time",
    ),
    (INTERRUPTED, "interrupted", "interrupted with Ctrl+C"),
];

/// The status for a refusal of `kind`.
#[must_use]
pub fn of(kind: ErrorKind) -> u8 {
    match kind {
        ErrorKind::Invalid => INVALID,
        ErrorKind::RateLimited => RATE_LIMITED,
        ErrorKind::RequiresUser => REQUIRES_USER,
        ErrorKind::UnknownSession | ErrorKind::Ambiguous => TARGET,
        ErrorKind::Denied => DENIED,
        _ => FAILED,
    }
}

/// The statuses, as the help of `termx` lists them.
#[must_use]
pub fn help() -> String {
    let mut text = "Exit status:".to_owned();
    for (status, _, meaning) in STATUSES {
        text.push_str(&format!("\n  {status:>3}  {meaning}"));
    }
    text.push_str(
        "\n  With `session wait --exit`, the status of the program of the session (modulo 256, 1 for\n  a nonzero multiple of 256); it can be one of these too: read `exitCode` with --json.",
    );
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_are_listed_once_and_in_order() {
        let codes: Vec<u8> = STATUSES.iter().map(|(code, _, _)| *code).collect();
        let mut sorted = codes.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(codes, sorted);
        assert_eq!(codes, [0, 1, 2, 3, 4, 5, 6, 7, 8, 130]);
    }

    #[test]
    fn refusals_have_their_status() {
        assert_eq!(of(ErrorKind::UnknownSession), 7);
        assert_eq!(of(ErrorKind::Ambiguous), 7);
        assert_eq!(of(ErrorKind::Denied), 8);
        assert_eq!(of(ErrorKind::RequiresUser), 6);
        assert_eq!(of(ErrorKind::Unauthorized), 1);
        assert_eq!(of(ErrorKind::Other), 1);
    }
}

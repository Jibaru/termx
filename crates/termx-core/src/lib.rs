//! Core library of the termx terminal emulator.
//!
//! This crate holds everything that does not depend on a user interface:
//! pseudo-terminal handling, session management and configuration. It must
//! never depend on Tauri or on any other UI toolkit, so that it can be tested
//! and reused on its own.
//!
//! # Layout
//!
//! - [`pty`]: spawning and driving pseudo-terminals.
//! - [`session`]: running terminal sessions and the path of their output.
//! - [`workspace`]: the sessions as the user sees them, their projects,
//!   their layout and what is remembered of them between two runs.
//! - [`preview`]: links to files in the output of a session, and their
//!   read-only preview: reading, Git diffs, the external editor, watching.
//! - [`program_status`]: what programs say they are doing, in their output
//!   (the Program Status Protocol, `OSC 7501`).
//! - [`agent_identity`]: which coding agent runs in a session, by name.
//! - [`claude`]: the termx plugin of Claude Code: installing and removing it.
//! - [`socket`]: the local socket that the hooks of Claude Code, the `termx`
//!   command and its MCP server talk to.
//! - [`control`]: what termx does with what they ask.
//! - [`config`]: user configuration (the `termx-config` crate).
//! - [`diagnostics`]: persistent logging and the diagnostics bundle.

#![warn(missing_docs)]

pub mod agent_identity;
pub use termx_claude as claude;
pub use termx_config as config;
pub mod control;
pub mod diagnostics;
pub mod preview;
pub mod program_status;
pub mod pty;
pub mod session;
pub mod socket;
pub mod workspace;

/// Returns the version of the termx core library.
///
/// The value comes from the crate manifest at compile time, so it always
/// matches the version the binary was built from.
///
/// # Examples
///
/// ```
/// assert!(!termx_core::version().is_empty());
/// ```
#[must_use]
pub const fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::version;

    #[test]
    fn version_matches_the_crate_manifest() {
        assert_eq!(version(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn version_is_a_semver_triple() {
        let core = version().split(['-', '+']).next().unwrap();
        let parts: Vec<&str> = core.split('.').collect();

        assert_eq!(parts.len(), 3, "expected MAJOR.MINOR.PATCH in {core:?}");
        for part in parts {
            part.parse::<u64>().unwrap();
        }
    }
}

//! The Program Status Protocol (`OSC 7501`): what a program running in a
//! terminal says it is doing, in its own output.
//!
//! A program writes `ESC ] 7501 ; <pairs> ST` to report a state (`idle`,
//! `working`, `blocked`, `done`, `error`) for a record of its terminal,
//! identified by an optional hierarchical `id`, with an optional progress,
//! program name, label and message. Claude Code reports this way since
//! version 2.1.295, and so can any other program: termx reads it in the
//! output of every session, with or without its Claude Code plugin.
//!
//! - [`parse`]: one sequence, with the limits of the protocol.
//! - [`scan`]: finds the sequences, the shell prompts (`OSC 133;A`) and the
//!   full resets (`ESC c`) in a stream of output, without changing it.
//! - [`records`]: the records of one terminal and their lifetime.
//!
//! What termx makes of the records, and how they combine with the hooks of
//! Claude Code, is in [`workspace::agent`](crate::workspace::agent).
//!
//! The output of a terminal is untrusted. A sequence that breaks a limit
//! (4096 bytes, the length of a field), carries invalid base64, or text
//! with a control character, is refused whole. A terminal keeps at most
//! [`records::MAX_RECORDS`] records. Text is only ever shown as text,
//! through [`parse::display_text`].

pub mod parse;
pub mod records;
pub mod scan;

pub use parse::{BlockKind, Rejection, Report, Sequence, State};
pub use records::{MAX_RECORDS, Records, Summary};
pub use scan::{Event, Scanner, Terminator, query_reply};

//! Finds what matters to the program status in a stream of terminal
//! output: `OSC 7501` sequences, the start of a shell prompt (`OSC 133;A`)
//! and a full reset (`ESC c`).
//!
//! The [`Scanner`] only looks: it never changes, holds back or drops a
//! byte, and keeps its state between two calls, so a sequence cut in two
//! by the batching of the output is still found whole. It keeps the body
//! of an `OSC 7501` and nothing else, at most [`MAX_SEQUENCE_BYTES`] of it.

use super::parse::{self, MAX_SEQUENCE_BYTES, Rejection, Sequence};

const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;
const CAN: u8 = 0x18;
const SUB: u8 = 0x1a;

/// How the sequence ended, to answer a query the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Terminator {
    /// `BEL`.
    Bel,
    /// `ESC \`.
    St,
}

impl Terminator {
    /// The bytes of the terminator.
    #[must_use]
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Self::Bel => b"\x07",
            Self::St => b"\x1b\\",
        }
    }
}

/// What the scanner found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// An `OSC 7501` sequence, parsed or refused.
    Status(Result<Sequence, Rejection>, Terminator),
    /// A shell prompt starts (`OSC 133;A`).
    PromptStart,
    /// A full reset of the terminal (`RIS`, `ESC c`).
    FullReset,
}

/// What the OSC being read is, as far as its number told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Osc {
    /// The number is still being read.
    Number,
    /// `7501`: its body is kept.
    Status,
    /// `133`: only its first parameter byte matters.
    Prompt,
    /// Anything else: skipped to its end.
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum State {
    #[default]
    Ground,
    /// After `ESC`.
    Escape,
    /// After `ESC` and intermediate bytes: the next final byte ends it.
    EscapeIntermediate,
    /// Inside an OSC.
    Osc,
    /// After `ESC` inside an OSC.
    OscEscape,
}

/// Follows a stream of output. See the [module documentation](self).
#[derive(Debug, Default)]
pub struct Scanner {
    state: State,
    osc: Option<Osc>,
    /// The OSC so far, after `ESC ]`: its number, then (for `7501`) its
    /// body, at most [`MAX_SEQUENCE_BYTES`].
    buffer: Vec<u8>,
    /// The length of the OSC so far, introducer included.
    length: usize,
}

impl Scanner {
    /// Follows `bytes`, and adds what it found to `events`.
    pub fn feed(&mut self, bytes: &[u8], events: &mut Vec<Event>) {
        for &byte in bytes {
            self.advance(byte, events);
        }
    }

    fn advance(&mut self, byte: u8, events: &mut Vec<Event>) {
        match self.state {
            State::Ground => {
                if byte == ESC {
                    self.state = State::Escape;
                }
            }
            State::Escape => self.after_escape(byte, events),
            State::EscapeIntermediate => {
                self.state = match byte {
                    ESC => State::Escape,
                    0x20..=0x2f => State::EscapeIntermediate,
                    _ => State::Ground,
                };
            }
            State::Osc => match byte {
                BEL => self.end_osc(Terminator::Bel, events),
                ESC => self.state = State::OscEscape,
                CAN | SUB => self.abort_osc(),
                _ => self.push(byte),
            },
            State::OscEscape => {
                if byte == b'\\' {
                    self.end_osc(Terminator::St, events);
                } else {
                    // Another sequence starts: the OSC was never ended.
                    self.abort_osc();
                    self.after_escape(byte, events);
                }
            }
        }
    }

    fn after_escape(&mut self, byte: u8, events: &mut Vec<Event>) {
        self.state = match byte {
            b']' => {
                self.osc = Some(Osc::Number);
                self.buffer.clear();
                self.length = 2;
                State::Osc
            }
            b'c' => {
                events.push(Event::FullReset);
                State::Ground
            }
            ESC => State::Escape,
            0x20..=0x2f => State::EscapeIntermediate,
            _ => State::Ground,
        };
    }

    fn push(&mut self, byte: u8) {
        self.length = self.length.saturating_add(1);
        match self.osc {
            Some(Osc::Number) => {
                if byte == b';' {
                    self.osc = Some(match self.buffer.as_slice() {
                        b"7501" => Osc::Status,
                        b"133" => Osc::Prompt,
                        _ => Osc::Other,
                    });
                    self.buffer.clear();
                } else if byte.is_ascii_digit() && self.buffer.len() < 8 {
                    self.buffer.push(byte);
                } else {
                    self.osc = Some(Osc::Other);
                    self.buffer.clear();
                }
            }
            Some(Osc::Status) => {
                // One byte more than the limit is enough to know it is too
                // long.
                if self.length <= MAX_SEQUENCE_BYTES {
                    self.buffer.push(byte);
                }
            }
            Some(Osc::Prompt) => {
                if self.buffer.len() < 2 {
                    self.buffer.push(byte);
                }
            }
            Some(Osc::Other) | None => {}
        }
    }

    fn end_osc(&mut self, terminator: Terminator, events: &mut Vec<Event>) {
        self.state = State::Ground;
        let length = self.length.saturating_add(terminator.bytes().len());
        match self.osc.take() {
            Some(Osc::Status) => {
                let parsed = if length > MAX_SEQUENCE_BYTES {
                    Err(Rejection::TooLong)
                } else {
                    parse::parse(&self.buffer)
                };
                events.push(Event::Status(parsed, terminator));
            }
            // `133;A`, alone or with parameters.
            Some(Osc::Prompt) if matches!(self.buffer.as_slice(), [b'A'] | [b'A', b';']) => {
                events.push(Event::PromptStart);
            }
            _ => {}
        }
        self.buffer.clear();
        self.buffer.shrink_to(64);
    }

    fn abort_osc(&mut self) {
        self.state = State::Ground;
        self.osc = None;
        self.buffer.clear();
        self.buffer.shrink_to(64);
    }
}

/// The answer to the feature query, ended like the query was.
#[must_use]
pub fn query_reply(terminator: Terminator) -> Vec<u8> {
    let mut reply = b"\x1b]".to_vec();
    reply.extend_from_slice(parse::QUERY_REPLY_BODY.as_bytes());
    reply.extend_from_slice(terminator.bytes());
    reply
}

#[cfg(test)]
mod tests {
    use super::super::parse::{Report, State as Status};
    use super::*;

    fn scan(chunks: &[&[u8]]) -> Vec<Event> {
        let mut scanner = Scanner::default();
        let mut events = Vec::new();
        for chunk in chunks {
            scanner.feed(chunk, &mut events);
        }
        events
    }

    fn working() -> Event {
        Event::Status(
            Ok(Sequence::Report(Report {
                id: String::new(),
                state: Status::Working,
                kind: None,
                progress: None,
                app: None,
                title: None,
                msg: None,
            })),
            Terminator::St,
        )
    }

    #[test]
    fn a_report_is_found_with_either_terminator() {
        assert_eq!(
            scan(&[b"text\x1b]7501;state=working\x1b\\more"]),
            [working()]
        );
        let Event::Status(Ok(_), Terminator::Bel) = &scan(&[b"\x1b]7501;state=done\x07"])[0] else {
            panic!("not found with BEL");
        };
    }

    #[test]
    fn a_report_cut_anywhere_is_found_whole() {
        let whole: &[u8] = b"a\x1b]7501;state=working\x1b\\b";
        for cut in 0..whole.len() {
            assert_eq!(
                scan(&[&whole[..cut], &whole[cut..]]),
                [working()],
                "cut at {cut}"
            );
        }
        let bytes: Vec<&[u8]> = whole.chunks(1).collect();
        assert_eq!(scan(&bytes), [working()]);
    }

    #[test]
    fn other_sequences_are_not_reports() {
        assert!(
            scan(&[b"\x1b]0;title 7501;state=working\x07\x1b]75010;state=done\x07\x1b[31m"])
                .is_empty()
        );
        // An OSC that is interrupted is never dispatched.
        assert!(scan(&[b"\x1b]7501;state=working\x18"]).is_empty());
        assert!(scan(&[b"\x1b]7501;state=working\x1b[0m"]).is_empty());
    }

    #[test]
    fn the_query_is_found_and_answered_like_it_was_asked() {
        assert_eq!(
            scan(&[b"\x1b]7501;?\x07"]),
            [Event::Status(Ok(Sequence::Query), Terminator::Bel)]
        );
        assert_eq!(
            query_reply(Terminator::St),
            b"\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\"
        );
        assert!(query_reply(Terminator::Bel).ends_with(b"auth\x07"));
    }

    #[test]
    fn an_oversized_sequence_is_refused_and_not_kept() {
        let mut scanner = Scanner::default();
        let mut events = Vec::new();
        scanner.feed(b"\x1b]7501;state=working:x=", &mut events);
        for _ in 0..100 {
            scanner.feed(&[b'a'; 1024], &mut events);
        }
        assert!(scanner.buffer.len() <= MAX_SEQUENCE_BYTES);
        scanner.feed(b"\x1b\\", &mut events);
        assert_eq!(
            events,
            [Event::Status(Err(Rejection::TooLong), Terminator::St)]
        );

        // Exactly at the limit, terminator included, it is read.
        let body_len = MAX_SEQUENCE_BYTES - b"\x1b]7501;".len() - 2 - "state=working:x=".len();
        let fits = format!("\x1b]7501;state=working:x={}\x1b\\", "a".repeat(body_len));
        assert_eq!(fits.len(), MAX_SEQUENCE_BYTES);
        assert!(matches!(
            scan(&[fits.as_bytes()])[0],
            Event::Status(Ok(_), _)
        ));
        let over = format!(
            "\x1b]7501;state=working:x={}\x1b\\",
            "a".repeat(body_len + 1)
        );
        assert!(matches!(
            scan(&[over.as_bytes()])[0],
            Event::Status(Err(Rejection::TooLong), _)
        ));
    }

    #[test]
    fn prompts_and_resets_are_found() {
        assert_eq!(
            scan(&[b"\x1b]133;A\x07$ \x1b]133;B\x07ls\x1b]133;A;cl=m\x1b\\"]),
            [Event::PromptStart, Event::PromptStart]
        );
        assert!(scan(&[b"\x1b]133;D;0\x07\x1b]133;AB\x07"]).is_empty());
        assert_eq!(scan(&[b"\x1bc"]), [Event::FullReset]);
        // `c` as the final byte of another escape sequence is not a reset.
        assert!(scan(&[b"\x1b(c\x1b#c"]).is_empty());
    }
}

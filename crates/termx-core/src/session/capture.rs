//! What a terminal shows, as plain text, from the output it recorded
//! ([`ReplayBuffer::output`](super::ReplayBuffer::output)): for the
//! operations that let a program supervise another session (`sessionRead`,
//! `sessionWait`, see [`crate::control`]).
//!
//! [`screen`] runs the output through a terminal emulator of the size of
//! the terminal and reads back its screen and the lines above it, the way
//! the user sees them: a program that redraws in place (Claude Code, a
//! progress bar) shows its last frame, not every frame it drew.
//! [`plain_lines`] only removes the escape sequences, to look for a
//! pattern in what a program printed since some point.
//!
//! **Never log what these return**: it is the content of the user's
//! terminal.

use std::num::NonZeroU16;

/// The widest terminal [`screen`] emulates; a wider one is read as this
/// wide.
pub const MAX_COLS: u16 = 1000;

/// The tallest terminal [`screen`] emulates.
pub const MAX_ROWS: u16 = 500;

/// What [`screen`] read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    /// The rows of the screen, trailing blanks removed, without the blank
    /// rows at its bottom.
    pub screen: Vec<String>,
    /// The lines above the screen, oldest first: at most as many as asked.
    pub scrollback: Vec<String>,
}

/// The screen of a terminal of `cols` by `rows` that printed `output`, and
/// at most `lines` lines of its scrollback.
#[must_use]
pub fn screen(output: &[u8], cols: u16, rows: u16, lines: usize) -> Screen {
    let one = NonZeroU16::MIN;
    let rows = NonZeroU16::new(rows.min(MAX_ROWS)).unwrap_or(one);
    let cols = NonZeroU16::new(cols.min(MAX_COLS)).unwrap_or(one);
    let mut parser = vt100::Parser::new(rows, cols, lines);
    parser.process(output);
    let width = cols.get();
    let height = usize::from(rows.get());
    let trimmed = |row: String| row.trim_end().to_owned();

    let mut screen: Vec<String> = parser.screen().rows(0, width).map(trimmed).collect();
    while screen.last().is_some_and(String::is_empty) {
        screen.pop();
    }

    // The scrollback is read a screen at a time, from the oldest line kept:
    // a view `offset` lines up starts with the line `offset` above the
    // screen.
    let mut scrollback = Vec::new();
    parser.screen_mut().set_scrollback(lines);
    let mut offset = parser.screen().scrollback();
    while offset > 0 {
        parser.screen_mut().set_scrollback(offset);
        let take = offset.min(height);
        scrollback.extend(parser.screen().rows(0, width).take(take).map(trimmed));
        offset -= take;
    }
    Screen { screen, scrollback }
}

/// The lines of `output` with every escape sequence and control character
/// removed: a line ends at a line feed or a carriage return, and blank
/// lines are dropped.
#[must_use]
pub fn plain_lines(output: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(output);
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut state = Strip::Text;
    for c in text.chars() {
        state = match (state, c) {
            (Strip::Text, '\u{1b}') => Strip::Escape,
            (Strip::Text, '\n' | '\r') => {
                push_line(&mut lines, &mut line);
                Strip::Text
            }
            (Strip::Text, '\t') => {
                line.push(' ');
                Strip::Text
            }
            // C1 controls start sequences of their own.
            (Strip::Text, '\u{9b}') => Strip::Csi,
            (Strip::Text, '\u{9d}') => Strip::String,
            (Strip::Text, c) if c.is_control() => Strip::Text,
            (Strip::Text, c) => {
                line.push(c);
                Strip::Text
            }
            (Strip::Escape, '[') => Strip::Csi,
            (Strip::Escape, ']' | 'P' | 'X' | '^' | '_') => Strip::String,
            // `ESC ( B` and the like: an intermediate, then a final.
            (Strip::Escape, ' '..='/') => Strip::Intermediate,
            (Strip::Escape | Strip::Intermediate | Strip::Csi, '\u{1b}') => Strip::Escape,
            (Strip::Escape | Strip::Intermediate, _) => Strip::Text,
            (Strip::Csi, '@'..='~') => Strip::Text,
            (Strip::Csi, _) => Strip::Csi,
            // A string ends at BEL or at `ESC \`.
            (Strip::String, '\u{7}' | '\u{9c}') => Strip::Text,
            (Strip::String, '\u{1b}') => Strip::StringEscape,
            (Strip::String, _) => Strip::String,
            (Strip::StringEscape, '\\') => Strip::Text,
            (Strip::StringEscape, _) => Strip::String,
        };
    }
    push_line(&mut lines, &mut line);
    lines
}

/// Where [`plain_lines`] is.
#[derive(Debug, Clone, Copy)]
enum Strip {
    Text,
    /// After ESC.
    Escape,
    /// After `ESC` and an intermediate byte.
    Intermediate,
    /// Inside `ESC [`.
    Csi,
    /// Inside a string: `ESC ]`, `ESC P`...
    String,
    /// After ESC inside a string.
    StringEscape,
}

fn push_line(lines: &mut Vec<String>, line: &mut String) {
    let text = line.trim();
    if !text.is_empty() {
        lines.push(text.to_owned());
    }
    line.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screen_is_what_is_shown_after_redraws() {
        // A progress line drawn over itself, then cleared and redrawn.
        let output = b"build\r\n\x1b[32m10%\x1b[0m\r50%\r\x1b[2K100% done\r\n$ ";
        let read = screen(output, 40, 5, 10);
        assert_eq!(read.screen, ["build", "100% done", "$"]);
        assert!(read.scrollback.is_empty());
    }

    #[test]
    fn the_scrollback_is_the_lines_above_the_screen_oldest_first() {
        let output: Vec<u8> = (1..=20)
            .flat_map(|n| format!("line {n}\r\n").into_bytes())
            .collect();
        let read = screen(&output, 20, 5, 7);
        // 20 lines and an empty one for the cursor: 16 went above the
        // screen, the last 7 of which are kept.
        assert_eq!(read.screen, ["line 17", "line 18", "line 19", "line 20"]);
        let expected: Vec<String> = (10..=16).map(|n| format!("line {n}")).collect();
        assert_eq!(read.scrollback, expected);
        assert!(screen(&output, 20, 5, 0).scrollback.is_empty());
    }

    #[test]
    fn a_full_screen_program_shows_its_last_frame() {
        let output = b"shell\r\n\x1b[?1049h\x1b[H\x1b[2Jframe 1\x1b[H\x1b[2Jframe 2";
        let read = screen(output, 20, 3, 10);
        assert_eq!(read.screen, ["frame 2"]);
    }

    #[test]
    fn huge_terminals_are_read_at_a_bounded_size() {
        let read = screen(b"x", u16::MAX, u16::MAX, 10);
        assert_eq!(read.screen, ["x"]);
    }

    #[test]
    fn nonsense_sizes_and_bytes_do_not_fail() {
        let read = screen(&[0xff, 0x1b, b'[', 0xfe, b'x'], 0, 0, 5);
        assert!(read.screen.len() <= 1);
    }

    #[test]
    fn plain_lines_have_no_escapes_or_controls() {
        let output = b"\x1b]0;title\x07\x1b[1;31mError:\x1b[0m failed\r\n\x1b(Bnext\x1b]8;;http://x\x1b\\link\x1b]8;;\x1b\\\tend\x08\r\n\r\n";
        assert_eq!(plain_lines(output), ["Error: failed", "nextlink end"]);
        assert_eq!(plain_lines(b"half \x1b["), ["half"]);
        assert_eq!(plain_lines("é\u{9b}31mx".as_bytes()), ["éx"]);
    }
}

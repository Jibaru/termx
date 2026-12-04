//! Parses the body of one `OSC 7501` sequence: a report, a `clear`, or the
//! feature query.
//!
//! The body is what follows `7501;` and precedes the terminator. It is
//! untrusted output of whatever runs in the terminal, so every limit is
//! checked before anything is decoded, and a report that breaks one is
//! refused whole: nothing of it is applied.

use std::fmt;

/// Longest sequence accepted, from `ESC ]` to the terminator included.
pub const MAX_SEQUENCE_BYTES: usize = 4096;
/// Longest key.
pub const MAX_KEY_BYTES: usize = 16;
/// Longest `msg`, encoded and decoded.
pub const MAX_MSG_ENCODED_BYTES: usize = 2732;
/// See [`MAX_MSG_ENCODED_BYTES`].
pub const MAX_MSG_BYTES: usize = 2048;
/// Longest `title`, encoded and decoded.
pub const MAX_TITLE_ENCODED_BYTES: usize = 256;
/// See [`MAX_TITLE_ENCODED_BYTES`].
pub const MAX_TITLE_BYTES: usize = 192;
/// Longest `app`.
pub const MAX_APP_BYTES: usize = 32;
/// Longest `id`, whole.
pub const MAX_ID_BYTES: usize = 128;
/// Longest segment of an `id`.
pub const MAX_ID_SEGMENT_BYTES: usize = 32;
/// Deepest `id`, in segments.
pub const MAX_ID_DEPTH: usize = 8;

/// The answer to the feature query, without its introducer and terminator.
pub const QUERY_REPLY_BODY: &str =
    "7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth";

/// What a program says it is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    /// Running, and doing nothing in particular.
    Idle,
    /// Busy.
    Working,
    /// It cannot go on without the user.
    Blocked,
    /// It finished what it was doing.
    Done,
    /// It failed.
    Error,
}

/// What a [`State::Blocked`] program waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockKind {
    /// The user's leave to do something.
    Permission,
    /// An answer.
    Question,
    /// The user to sign in, or to type a password.
    Auth,
}

/// One report: it replaces the record of its `id` completely.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// The record it is about: `""` for the root record.
    pub id: String,
    /// What the program does.
    pub state: State,
    /// What it waits for, when it is blocked and said so.
    pub kind: Option<BlockKind>,
    /// How far along it is, 0 to 100, when it works or is blocked and said
    /// so.
    pub progress: Option<u8>,
    /// Which program it is, when it said so (not inherited yet).
    pub app: Option<String>,
    /// A short label, decoded, free of control characters.
    pub title: Option<String>,
    /// One line about what it does, decoded, free of control characters.
    pub msg: Option<String>,
}

/// One `OSC 7501` sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sequence {
    /// A report.
    Report(Report),
    /// Remove the record `id` and every record beneath it, or every record
    /// when `id` is `None`.
    Clear {
        /// The record to remove, with its descendants.
        id: Option<String>,
    },
    /// The program asks whether the terminal speaks the protocol.
    Query,
}

/// Why a sequence was refused whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    /// Longer than [`MAX_SEQUENCE_BYTES`].
    TooLong,
    /// A key, or the value of `msg`, `title`, `app` or `id`, is longer than
    /// its limit.
    FieldTooLong,
    /// No `state`.
    MissingState,
    /// A `state` this version does not know.
    UnknownState,
    /// An `id` that is not a path of valid segments.
    InvalidId,
    /// A `msg` or a `title` that is not standard base64.
    InvalidBase64,
    /// A `msg` or a `title` that is not UTF-8.
    InvalidUtf8,
    /// A `msg` or a `title` with a control character.
    ControlCharacter,
}

impl fmt::Display for Rejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLong => "the sequence is too long",
            Self::FieldTooLong => "a field is too long",
            Self::MissingState => "no state",
            Self::UnknownState => "an unknown state",
            Self::InvalidId => "an invalid id",
            Self::InvalidBase64 => "invalid base64",
            Self::InvalidUtf8 => "text that is not UTF-8",
            Self::ControlCharacter => "a control character in text",
        })
    }
}

/// Parses `body`, the bytes between `7501;` and the terminator.
///
/// # Errors
///
/// The [`Rejection`] of a sequence refused whole. Pairs that are only
/// malformed (no `=`, a key that is not lowercase letters, a byte outside
/// the characters a value may have) are skipped instead, and unknown keys
/// are ignored.
pub fn parse(body: &[u8]) -> Result<Sequence, Rejection> {
    if body.len() > MAX_SEQUENCE_BYTES {
        return Err(Rejection::TooLong);
    }
    if trim(body) == b"?" {
        return Ok(Sequence::Query);
    }
    let pairs = pairs(body)?;
    let get = |key: &str| {
        pairs
            .iter()
            .rev()
            .find(|(k, _)| *k == key.as_bytes())
            .map(|(_, v)| *v)
    };

    let id = match get("id") {
        Some(id) => Some(parse_id(id)?),
        None => None,
    };
    let state = match get("state").ok_or(Rejection::MissingState)? {
        b"idle" => State::Idle,
        b"working" => State::Working,
        b"blocked" => State::Blocked,
        b"done" => State::Done,
        b"error" => State::Error,
        b"clear" => {
            // Limits still apply to what is ignored.
            check_text_limits(&get)?;
            return Ok(Sequence::Clear { id });
        }
        _ => return Err(Rejection::UnknownState),
    };
    let kind = match (state, get("kind")) {
        (State::Blocked, Some(b"permission")) => Some(BlockKind::Permission),
        (State::Blocked, Some(b"question")) => Some(BlockKind::Question),
        (State::Blocked, Some(b"auth")) => Some(BlockKind::Auth),
        _ => None,
    };
    let progress = match state {
        State::Working | State::Blocked => get("progress").and_then(parse_progress),
        _ => None,
    };
    let app = match get("app") {
        Some(app) if app.len() > MAX_APP_BYTES => return Err(Rejection::FieldTooLong),
        Some(app) if !app.is_empty() && app.iter().all(|&b| is_segment_byte(b)) => {
            Some(String::from_utf8_lossy(app).into_owned())
        }
        _ => None,
    };
    let title = text(get("title"), MAX_TITLE_ENCODED_BYTES, MAX_TITLE_BYTES)?;
    let msg = text(get("msg"), MAX_MSG_ENCODED_BYTES, MAX_MSG_BYTES)?;
    Ok(Sequence::Report(Report {
        id: id.unwrap_or_default(),
        state,
        kind,
        progress,
        app,
        title,
        msg,
    }))
}

/// A key and its value.
type Pair<'a> = (&'a [u8], &'a [u8]);

/// The pairs of `body`, the last of a repeated key last. Malformed pairs
/// are left out.
fn pairs(body: &[u8]) -> Result<Vec<Pair<'_>>, Rejection> {
    let mut pairs = Vec::new();
    for pair in body.split(|&b| b == b':') {
        let Some(equals) = pair.iter().position(|&b| b == b'=') else {
            continue;
        };
        let key = trim(&pair[..equals]);
        let value = trim(&pair[equals + 1..]);
        if key.len() > MAX_KEY_BYTES {
            return Err(Rejection::FieldTooLong);
        }
        if key.is_empty()
            || !key.iter().all(u8::is_ascii_lowercase)
            || !value.iter().all(|&b| is_value_byte(b))
        {
            continue;
        }
        pairs.push((key, value));
    }
    Ok(pairs)
}

/// Checks the limits of `msg`, `title` and `app` without decoding them.
fn check_text_limits<'a>(get: &impl Fn(&str) -> Option<&'a [u8]>) -> Result<(), Rejection> {
    for (key, limit) in [
        ("msg", MAX_MSG_ENCODED_BYTES),
        ("title", MAX_TITLE_ENCODED_BYTES),
        ("app", MAX_APP_BYTES),
    ] {
        if get(key).is_some_and(|value| value.len() > limit) {
            return Err(Rejection::FieldTooLong);
        }
    }
    Ok(())
}

/// Decodes a `msg` or a `title`. An empty one is absent.
fn text(
    value: Option<&[u8]>,
    max_encoded: usize,
    max_decoded: usize,
) -> Result<Option<String>, Rejection> {
    let Some(value) = value else {
        return Ok(None);
    };
    if value.len() > max_encoded {
        return Err(Rejection::FieldTooLong);
    }
    let bytes = decode_base64(value).ok_or(Rejection::InvalidBase64)?;
    if bytes.len() > max_decoded {
        return Err(Rejection::FieldTooLong);
    }
    let text = String::from_utf8(bytes).map_err(|_| Rejection::InvalidUtf8)?;
    if text.chars().any(is_control) {
        return Err(Rejection::ControlCharacter);
    }
    Ok((!text.is_empty()).then_some(text))
}

/// Whether `c` is a control character the protocol forbids in text: C0,
/// DEL and C1. Newlines and tabs included.
#[must_use]
pub fn is_control(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}')
}

/// An `id`: segments of `[A-Za-z0-9_.+-]{1,32}` joined by `/`, at most
/// [`MAX_ID_DEPTH`] of them and [`MAX_ID_BYTES`] in all.
fn parse_id(id: &[u8]) -> Result<String, Rejection> {
    if id.len() > MAX_ID_BYTES {
        return Err(Rejection::FieldTooLong);
    }
    let mut depth = 0;
    for segment in id.split(|&b| b == b'/') {
        depth += 1;
        if segment.is_empty()
            || segment.len() > MAX_ID_SEGMENT_BYTES
            || !segment.iter().all(|&b| is_segment_byte(b))
            || depth > MAX_ID_DEPTH
        {
            return Err(Rejection::InvalidId);
        }
    }
    Ok(String::from_utf8_lossy(id).into_owned())
}

/// `0` to `100`, in decimal digits. Anything else is absent.
fn parse_progress(value: &[u8]) -> Option<u8> {
    if value.is_empty() || value.len() > 3 || !value.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let number = value
        .iter()
        .fold(0u16, |n, &d| n * 10 + u16::from(d - b'0'));
    u8::try_from(number).ok().filter(|&n| n <= 100)
}

fn is_segment_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'+' | b'-')
}

fn is_value_byte(b: u8) -> bool {
    is_segment_byte(b) || matches!(b, b',' | b'/' | b'=')
}

fn trim(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|&b| b != b' ' && b != b'\t')
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|&b| b != b' ' && b != b'\t')
        .map_or(start, |end| end + 1);
    &bytes[start..end]
}

/// Decodes standard base64 (`+` and `/`), with or without its padding.
/// `None` for anything else, including bits left over at the end.
fn decode_base64(input: &[u8]) -> Option<Vec<u8>> {
    let unpadded = match input {
        [rest @ .., b'=', b'='] | [rest @ .., b'='] => {
            if !input.len().is_multiple_of(4) {
                return None;
            }
            rest
        }
        _ => input,
    };
    if unpadded.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(unpadded.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0;
    for &byte in unpadded {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buffer = ((buffer << 6) | u32::from(value)) & 0xffff;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((buffer >> bits) & 0xff).ok()?);
        }
    }
    // What is left must be padding bits, all zero.
    if buffer & ((1 << bits) - 1) != 0 {
        return None;
    }
    Some(out)
}

/// `text` as it may be shown outside the terminal: without the characters
/// that reorder or hide text (bidirectional overrides and isolates,
/// zero-width and invisible characters, soft hyphens, fillers, variation
/// selectors, tag characters, line and paragraph separators), and cut to
/// `max_chars` characters with an ellipsis.
#[must_use]
pub fn display_text(text: &str, max_chars: usize) -> String {
    let mut shown: String = text
        .chars()
        .filter(|&c| {
            !is_control(c)
                && !matches!(
                    c,
                    '\u{00ad}'
                        | '\u{034f}'
                        | '\u{061c}'
                        | '\u{180e}'
                        | '\u{200b}'..='\u{200f}'
                        | '\u{2028}'..='\u{202e}'
                        | '\u{2060}'..='\u{206f}'
                        | '\u{3164}'
                        | '\u{fe00}'..='\u{fe0f}'
                        | '\u{feff}'
                        | '\u{ffa0}'
                        | '\u{fff9}'..='\u{fffb}'
                        | '\u{e0000}'..='\u{e007f}'
                        | '\u{e0100}'..='\u{e01ef}'
                )
        })
        .collect();
    if shown.chars().count() > max_chars {
        shown = shown.chars().take(max_chars.saturating_sub(1)).collect();
        shown.push('\u{2026}');
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b64(text: &str) -> String {
        // Standard base64, for building reports in tests.
        const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let bytes = text.as_bytes();
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let n = chunk
                .iter()
                .enumerate()
                .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
            for i in 0..=chunk.len() {
                out.push(char::from(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize]));
            }
            for _ in chunk.len()..3 {
                out.push('=');
            }
        }
        out
    }

    fn report(body: &str) -> Report {
        match parse(body.as_bytes()) {
            Ok(Sequence::Report(report)) => report,
            other => panic!("{body}: {other:?}"),
        }
    }

    #[test]
    fn a_full_report_is_read() {
        let body = format!(
            "state=blocked:kind=auth:app=brew:id=build/test:progress=40:title={}:msg={}",
            b64("Build"),
            b64("Password required")
        );
        assert_eq!(
            report(&body),
            Report {
                id: "build/test".to_owned(),
                state: State::Blocked,
                kind: Some(BlockKind::Auth),
                progress: Some(40),
                app: Some("brew".to_owned()),
                title: Some("Build".to_owned()),
                msg: Some("Password required".to_owned()),
            }
        );
    }

    #[test]
    fn every_state_and_kind_is_known() {
        for (state, expected) in [
            ("idle", State::Idle),
            ("working", State::Working),
            ("blocked", State::Blocked),
            ("done", State::Done),
            ("error", State::Error),
        ] {
            assert_eq!(report(&format!("state={state}")).state, expected);
        }
        for (kind, expected) in [
            ("permission", BlockKind::Permission),
            ("question", BlockKind::Question),
            ("auth", BlockKind::Auth),
        ] {
            assert_eq!(
                report(&format!("state=blocked:kind={kind}")).kind,
                Some(expected)
            );
        }
        // Unknown kinds are absent; kinds only go with blocked.
        assert_eq!(report("state=blocked:kind=coffee").kind, None);
        assert_eq!(report("state=working:kind=auth").kind, None);
    }

    #[test]
    fn whitespace_is_trimmed_and_the_last_repeat_wins() {
        let r = report(" state = working : app = a : app = b ");
        assert_eq!((r.state, r.app.as_deref()), (State::Working, Some("b")));
    }

    #[test]
    fn malformed_pairs_and_unknown_keys_are_skipped() {
        let r = report("state=working:nokey:=x:Bad=1:app=a!b:future=1:progress=7");
        assert_eq!(r.state, State::Working);
        assert_eq!(r.app, None);
        assert_eq!(r.progress, Some(7));
    }

    #[test]
    fn a_report_without_a_known_state_is_refused() {
        assert_eq!(parse(b"app=x"), Err(Rejection::MissingState));
        assert_eq!(parse(b""), Err(Rejection::MissingState));
        assert_eq!(parse(b"state=sleeping"), Err(Rejection::UnknownState));
        // A state with a forbidden byte is a malformed pair: no state.
        assert_eq!(parse(b"state=work\x01ing"), Err(Rejection::MissingState));
    }

    #[test]
    fn progress_is_zero_to_one_hundred_and_only_while_busy() {
        for (value, expected) in [
            ("0", Some(0)),
            ("100", Some(100)),
            ("007", Some(7)),
            ("101", None),
            ("-1", None),
            ("1.5", None),
            ("1000", None),
            ("", None),
        ] {
            assert_eq!(
                report(&format!("state=working:progress={value}")).progress,
                expected,
                "{value}"
            );
        }
        assert_eq!(report("state=blocked:progress=5").progress, Some(5));
        assert_eq!(report("state=done:progress=5").progress, None);
    }

    #[test]
    fn ids_are_paths_of_valid_segments() {
        assert_eq!(report("state=idle").id, "");
        assert_eq!(report("state=idle:id=a/b.c/d-e_f+g").id, "a/b.c/d-e_f+g");
        for bad in ["a//b", "/a", "a/", "a,b", "a=b"] {
            assert_eq!(
                parse(format!("state=idle:id={bad}").as_bytes()),
                Err(Rejection::InvalidId),
                "{bad}"
            );
        }
        let deep = ["a"; MAX_ID_DEPTH + 1].join("/");
        assert_eq!(
            parse(format!("state=idle:id={deep}").as_bytes()),
            Err(Rejection::InvalidId)
        );
        let long_segment = "a".repeat(MAX_ID_SEGMENT_BYTES + 1);
        assert_eq!(
            parse(format!("state=idle:id={long_segment}").as_bytes()),
            Err(Rejection::InvalidId)
        );
        let long = vec!["a".repeat(30); 5].join("/");
        assert_eq!(
            parse(format!("state=idle:id={long}").as_bytes()),
            Err(Rejection::FieldTooLong)
        );
    }

    #[test]
    fn clear_takes_an_optional_id() {
        assert_eq!(parse(b"state=clear"), Ok(Sequence::Clear { id: None }));
        assert_eq!(
            parse(b"state=clear:id=us-east"),
            Ok(Sequence::Clear {
                id: Some("us-east".to_owned())
            })
        );
        assert_eq!(parse(b"state=clear:id=a//b"), Err(Rejection::InvalidId));
    }

    #[test]
    fn the_feature_query_is_recognised() {
        assert_eq!(parse(b"?"), Ok(Sequence::Query));
        assert_eq!(parse(b" ? "), Ok(Sequence::Query));
        // A reply echoed back is not a query.
        assert!(parse(&QUERY_REPLY_BODY.as_bytes()["7501;".len()..]).is_err());
    }

    #[test]
    fn text_is_base64_of_utf8_with_or_without_padding() {
        assert_eq!(
            report("state=working:msg=SW5zdGFsbGluZyB1cGRhdGVz")
                .msg
                .as_deref(),
            Some("Installing updates")
        );
        assert_eq!(
            report("state=done:msg=VXBncmFkZWQgMTIgcGFja2FnZXM=")
                .msg
                .as_deref(),
            Some("Upgraded 12 packages")
        );
        assert_eq!(
            report("state=done:msg=VXBncmFkZWQgMTIgcGFja2FnZXM")
                .msg
                .as_deref(),
            Some("Upgraded 12 packages")
        );
        assert_eq!(
            report(&format!("state=done:title={}", b64("Café ✓")))
                .title
                .as_deref(),
            Some("Café ✓")
        );
        assert_eq!(report("state=done:msg=").msg, None);
    }

    #[test]
    fn bad_base64_refuses_the_whole_report() {
        for bad in [
            "SW5=zd",
            "S",
            "SW5zdA=",
            "SW5zdA===",
            "SW5z_A",
            "SW5z-A",
            "SR==",
        ] {
            assert_eq!(
                parse(format!("state=working:msg={bad}").as_bytes()),
                Err(Rejection::InvalidBase64),
                "{bad}"
            );
        }
        // Not UTF-8.
        assert_eq!(
            parse(b"state=working:msg=/w=="),
            Err(Rejection::InvalidUtf8)
        );
    }

    #[test]
    fn control_characters_in_text_refuse_the_whole_report() {
        for bad in [
            "a\nb",
            "tab\there",
            "\u{1b}[31mred",
            "del\u{7f}",
            "c1\u{85}",
        ] {
            assert_eq!(
                parse(format!("state=working:msg={}", b64(bad)).as_bytes()),
                Err(Rejection::ControlCharacter),
                "{bad:?}"
            );
            assert_eq!(
                parse(format!("state=working:title={}", b64(bad)).as_bytes()),
                Err(Rejection::ControlCharacter),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn oversized_fields_refuse_the_whole_report() {
        let long_msg = b64(&"x".repeat(MAX_MSG_BYTES + 1));
        assert_eq!(
            parse(format!("state=working:msg={long_msg}").as_bytes()),
            Err(Rejection::FieldTooLong)
        );
        let fits = b64(&"x".repeat(MAX_MSG_BYTES));
        assert!(parse(format!("state=working:msg={fits}").as_bytes()).is_ok());
        let long_title = b64(&"x".repeat(MAX_TITLE_BYTES + 1));
        assert_eq!(
            parse(format!("state=working:title={long_title}").as_bytes()),
            Err(Rejection::FieldTooLong)
        );
        let long_app = "a".repeat(MAX_APP_BYTES + 1);
        assert_eq!(
            parse(format!("state=working:app={long_app}").as_bytes()),
            Err(Rejection::FieldTooLong)
        );
        let long_key = "k".repeat(MAX_KEY_BYTES + 1);
        assert_eq!(
            parse(format!("state=working:{long_key}=1").as_bytes()),
            Err(Rejection::FieldTooLong)
        );
        let longer_msg = "A".repeat(MAX_MSG_ENCODED_BYTES + 4);
        assert_eq!(
            parse(format!("state=clear:msg={longer_msg}").as_bytes()),
            Err(Rejection::FieldTooLong)
        );
        let huge = format!("state=working:x={}", "a".repeat(MAX_SEQUENCE_BYTES));
        assert_eq!(parse(huge.as_bytes()), Err(Rejection::TooLong));
    }

    #[test]
    fn text_shown_outside_the_terminal_is_disarmed_and_cut() {
        assert_eq!(display_text("a\u{202e}b\u{200b}c\u{2066}d", 10), "abcd");
        assert_eq!(
            display_text(
                "p\u{ad}a\u{34f}s\u{180e}s\u{3164}w\u{fe0f}o\u{e0041}r\u{e0100}d",
                20
            ),
            "password"
        );
        assert_eq!(display_text("abcdef", 4), "abc\u{2026}");
        assert_eq!(display_text("abc", 3), "abc");
    }
}

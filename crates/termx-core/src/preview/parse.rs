//! Turning the text of a link, as the frontend found it in the output of a
//! terminal, into the paths it may stand for.
//!
//! The text is what a program printed: `src/main.rs:42:7`, `./README.md`,
//! `~/notes.md`, `C:\x\y.ts(12,3)`, `File "a/b.py", line 12`, a `file://`
//! address, often wrapped in quotes, backticks or brackets and followed by
//! punctuation. [`parse`] gives the paths it may name, the most likely
//! first, each with the line and column it points at. Nothing here reads
//! the disk: [`resolve`](super::resolve) checks which one exists.
//!
//! The line and column forms are those of the terminal links of VS Code
//! (`terminalLinkParsing.ts`, MIT): find the suffix first, then take what
//! comes before it as the path.

/// Longest text that is parsed, in bytes. A path is rarely longer, and a
/// longer text is not looked at: it costs time and is never a link.
pub const MAX_CANDIDATE_BYTES: usize = 1024;

/// A path the text may name, with where in the file it points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// The path, as written: relative, absolute, or starting with `~`.
    pub path: String,
    /// The line, counted from 1.
    pub line: Option<u32>,
    /// The column, counted from 1.
    pub column: Option<u32>,
}

impl Candidate {
    fn new(path: &str, line: Option<u32>, column: Option<u32>) -> Self {
        Self {
            path: path.to_owned(),
            line,
            column,
        }
    }
}

/// The paths `raw` may name, the most likely first. Empty when it cannot be
/// a path: empty, too long, or with control characters in it.
#[must_use]
pub fn parse(raw: &str) -> Vec<Candidate> {
    let text = raw.trim();
    if text.is_empty() || text.len() > MAX_CANDIDATE_BYTES || text.chars().any(char::is_control) {
        return Vec::new();
    }
    let mut found: Vec<Candidate> = Vec::new();
    let mut push = |candidate: Candidate| {
        if !candidate.path.is_empty() && !found.contains(&candidate) {
            found.push(candidate);
        }
    };

    if let Some(candidate) = python_frame(text) {
        push(candidate);
    }
    let unwrapped = unwrap(text);
    if unwrapped
        .get(..7)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file://"))
    {
        if let Some(candidate) = file_uri(unwrapped) {
            push(candidate);
        }
    } else {
        let (path, line, column) = split_suffix(unwrapped);
        let path = trim_trailing(path);
        push(Candidate::new(path, line, column));
        // A path with a `:` of its own, or one whose suffix was not one.
        if line.is_some() {
            push(Candidate::new(trim_trailing(unwrapped), None, None));
        }
        // `git diff` prints `a/src/x.rs` and `b/src/x.rs`.
        if let Some(rest) = path.strip_prefix("a/").or_else(|| path.strip_prefix("b/")) {
            push(Candidate::new(rest, line, column));
        }
    }
    found
}

/// `File "a/b.py", line 12, in f` (a traceback of Python) and the shorter
/// `"a/b.py", line 12` or `a/b.py", line 12, col 3`.
fn python_frame(text: &str) -> Option<Candidate> {
    let at = text.find("\", line ")?;
    let before = &text[..at];
    let path = match before.rfind('"') {
        Some(quote) => &before[quote + 1..],
        None => before.strip_prefix("File ").unwrap_or(before),
    };
    let rest = &text[at + "\", line ".len()..];
    let (line, rest) = leading_number(rest)?;
    let column = rest
        .strip_prefix(", col ")
        .or_else(|| rest.strip_prefix(", column "))
        .and_then(leading_number)
        .map(|(column, _)| column);
    Some(Candidate::new(path.trim(), Some(line), column))
}

/// A `file://` address: the path it names, with a `#L12` or `#L12C3`
/// fragment as the line and column.
fn file_uri(text: &str) -> Option<Candidate> {
    let url = url::Url::parse(text).ok()?;
    if url.scheme() != "file" {
        return None;
    }
    if let Some(host) = url.host_str()
        && !host.is_empty()
        && !host.eq_ignore_ascii_case("localhost")
    {
        // A file on another machine.
        return None;
    }
    let (line, column) = url.fragment().map_or((None, None), fragment_position);
    let mut url = url;
    url.set_fragment(None);
    url.set_query(None);
    let path = url.to_file_path().ok()?;
    Some(Candidate {
        path: path.to_string_lossy().into_owned(),
        line,
        column,
    })
}

/// `L12`, `L12C3`, `L12-L20` or `12` as a line and column.
fn fragment_position(fragment: &str) -> (Option<u32>, Option<u32>) {
    let rest = fragment.strip_prefix('L').unwrap_or(fragment);
    let Some((line, rest)) = leading_number(rest) else {
        return (None, None);
    };
    let column = rest
        .strip_prefix('C')
        .and_then(leading_number)
        .map(|(column, _)| column);
    (Some(line), column)
}

/// Removes what surrounds a path when it is quoted or bracketed:
/// `"x"`, `'x'`, `` `x` ``, `(x)`, `[x]`, `<x>`, `{x}`, and an opening one
/// that is left alone.
fn unwrap(text: &str) -> &str {
    let mut text = text;
    loop {
        let before = text;
        text = trim_trailing_punctuation(text);
        if let Some(first) = text.chars().next()
            && let Some(close) = closing(first)
        {
            let inner = &text[first.len_utf8()..];
            text = match inner.strip_suffix(close) {
                Some(inner) => inner,
                // `(src/a.rs:3` with nothing to close it, or `(12,3)` at
                // the end of what it opens: only the opening one goes.
                None => inner,
            };
        }
        if text == before {
            return text;
        }
    }
}

/// The character that closes `open`, for the characters that wrap paths.
fn closing(open: char) -> Option<char> {
    Some(match open {
        '"' => '"',
        '\'' => '\'',
        '`' => '`',
        '(' => ')',
        '[' => ']',
        '<' => '>',
        '{' => '}',
        _ => return None,
    })
}

/// Removes the punctuation that follows a path in a sentence: `.`, `,`,
/// `;`, `:`, `!`, `?`, closing quotes, and closing brackets that close
/// nothing in the path (`app/(group)/page.tsx` keeps its own).
fn trim_trailing_punctuation(text: &str) -> &str {
    let mut text = text;
    loop {
        let Some(last) = text.chars().last() else {
            return text;
        };
        let strip = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '"' | '\'' | '`' => true,
            ')' => count(text, '(') < count(text, ')'),
            ']' => count(text, '[') < count(text, ']'),
            '}' => count(text, '{') < count(text, '}'),
            '>' => !text.contains('<'),
            _ => false,
        };
        // `(12,3)` and `(12)` are a position, not punctuation.
        if !strip || (last == ')' && position_in_parens(text).is_some()) {
            return text;
        }
        text = &text[..text.len() - last.len_utf8()];
    }
}

/// [`trim_trailing_punctuation`], keeping a lone `.` or `..`.
fn trim_trailing(text: &str) -> &str {
    if text == "." || text == ".." {
        return text;
    }
    let trimmed = trim_trailing_punctuation(text);
    if trimmed.is_empty() { text } else { trimmed }
}

fn count(text: &str, c: char) -> usize {
    text.chars().filter(|&x| x == c).count()
}

/// Splits a line and column suffix from a path:
///
/// - `path:12`, `path:12:3`, `path:12.3`, `path:12-14`, `path:12:3-14:2`
/// - `path(12)`, `path(12,3)`, `path (12:3)` (compilers of Microsoft)
/// - `path#12`, `path#L12`, `path#L12C3`
/// - `path:line 12` (stack traces of .NET), `path line 12`
fn split_suffix(text: &str) -> (&str, Option<u32>, Option<u32>) {
    let text = text.strip_suffix(':').unwrap_or(text);
    if let Some((at, line, column)) = position_in_parens(text) {
        return (text[..at].trim_end(), Some(line), column);
    }
    for marker in [":line ", " line "] {
        if let Some(at) = text.rfind(marker)
            && let Some((line, "")) = leading_number(&text[at + marker.len()..])
        {
            return (&text[..at], Some(line), None);
        }
    }
    if let Some(at) = text.rfind('#') {
        let (line, column) = fragment_position(&text[at + 1..]);
        if line.is_some() && is_position(&text[at + 1..]) {
            return (&text[..at], line, column);
        }
    }
    colon_position(text)
}

/// Whether a fragment is only a position (`12`, `L12`, `L12C3`, `L12-L20`).
fn is_position(fragment: &str) -> bool {
    fragment
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, 'L' | 'C' | '-'))
}

/// `(12)` or `(12,3)` or `(12:3)` at the end of `text`: where the `(` is,
/// and the line and column.
fn position_in_parens(text: &str) -> Option<(usize, u32, Option<u32>)> {
    let inner = text.strip_suffix(')')?;
    let open = inner.rfind('(')?;
    let inside = &inner[open + 1..];
    let (line, rest) = leading_number(inside)?;
    let column = match rest {
        "" => None,
        _ => {
            let rest = rest.strip_prefix(',').or_else(|| rest.strip_prefix(':'))?;
            let (column, rest) = leading_number(rest.trim_start())?;
            if !rest.is_empty() {
                return None;
            }
            Some(column)
        }
    };
    (open > 0).then_some((open, line, column))
}

/// `path:12`, `path:12:3`, `path:12.3`, with an optional range after it
/// (`-14`, `-14:2`), of which only the start counts. Anything else is all
/// path.
fn colon_position(text: &str) -> (&str, Option<u32>, Option<u32>) {
    let whole = (text, None, None);
    let mut body = text;
    if let Some(dash) = body.rfind('-') {
        let range_end = &body[dash + 1..];
        if !range_end.is_empty()
            && range_end
                .chars()
                .all(|c| c.is_ascii_digit() || c == ':' || c == '.')
            && body[..dash].ends_with(|c: char| c.is_ascii_digit())
        {
            body = &body[..dash];
        }
    }
    let Some((before, last)) = trailing_number(body) else {
        return whole;
    };
    let (path, line, column) = if let Some(before) = before.strip_suffix(':') {
        match trailing_number(before) {
            Some((path, line)) if path.ends_with(':') => {
                (&path[..path.len() - 1], line, Some(last))
            }
            _ => (before, last, None),
        }
    } else if let Some(before) = before.strip_suffix('.') {
        // `12.3` is a line and a column only after a `:`.
        match trailing_number(before) {
            Some((path, line)) if path.ends_with(':') => {
                (&path[..path.len() - 1], line, Some(last))
            }
            _ => return whole,
        }
    } else {
        return whole;
    };
    // `C:` is a drive, not a line; a path cannot be empty.
    if path.chars().count() <= 1 && !path.starts_with('.') && !path.starts_with('/') {
        return whole;
    }
    (
        path,
        Some(line).filter(|&l| l > 0),
        column.filter(|&c| c > 0),
    )
}

/// The number at the end of `text` and what comes before it.
fn trailing_number(text: &str) -> Option<(&str, u32)> {
    let digits = text.len() - text.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    if digits == 0 {
        return None;
    }
    let start = text.len() - digits;
    let number = text[start..].parse::<u32>().ok()?;
    Some((&text[..start], number))
}

/// A number at the start of `text` and what follows it. `None` when it
/// does not start with a digit or the number is too large.
fn leading_number(text: &str) -> Option<(u32, &str)> {
    let digits = text.len() - text.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits == 0 {
        return None;
    }
    let number = text[..digits].parse::<u32>().ok()?;
    Some((number, &text[digits..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(raw: &str) -> (String, Option<u32>, Option<u32>) {
        let candidates = parse(raw);
        let candidate = candidates
            .first()
            .unwrap_or_else(|| panic!("nothing parsed from {raw:?}"));
        (candidate.path.clone(), candidate.line, candidate.column)
    }

    fn expect(raw: &str, path: &str, line: Option<u32>, column: Option<u32>) {
        assert_eq!(
            first(raw),
            (path.to_owned(), line, column),
            "parsing {raw:?}"
        );
    }

    #[test]
    fn paths_with_a_line_and_a_column() {
        let table: &[(&str, &str, Option<u32>, Option<u32>)] = &[
            ("src/main.rs", "src/main.rs", None, None),
            ("src/main.rs:42", "src/main.rs", Some(42), None),
            ("src/main.rs:42:7", "src/main.rs", Some(42), Some(7)),
            ("src/main.rs:42:7:", "src/main.rs", Some(42), Some(7)),
            ("src/main.rs:42.7", "src/main.rs", Some(42), Some(7)),
            ("src/main.rs:42-50", "src/main.rs", Some(42), None),
            ("src/main.rs:42:7-50:2", "src/main.rs", Some(42), Some(7)),
            ("src/main.rs#42", "src/main.rs", Some(42), None),
            ("src/main.rs#L42", "src/main.rs", Some(42), None),
            ("src/main.rs#L42C7", "src/main.rs", Some(42), Some(7)),
            ("./README.md", "./README.md", None, None),
            ("../up/x.ts", "../up/x.ts", None, None),
            ("~/notes.md", "~/notes.md", None, None),
            ("/abs/path", "/abs/path", None, None),
            ("/abs/path:3", "/abs/path", Some(3), None),
            (r"C:\x\y.ts(12,3)", r"C:\x\y.ts", Some(12), Some(3)),
            (r"C:\x\y.ts(12)", r"C:\x\y.ts", Some(12), None),
            (r"C:\x\y.ts (12:3)", r"C:\x\y.ts", Some(12), Some(3)),
            (r"C:\x\y.ts:12:3", r"C:\x\y.ts", Some(12), Some(3)),
            (r"C:\x\y.ts", r"C:\x\y.ts", None, None),
            ("C:/x/y.ts", "C:/x/y.ts", None, None),
            (
                r"in C:\x\Program.cs:line 42",
                r"in C:\x\Program.cs",
                Some(42),
                None,
            ),
            ("x.rs:0", "x.rs", None, None),
            ("x.rs:99999999999", "x.rs:99999999999", None, None),
            ("v1.2.3", "v1.2.3", None, None),
        ];
        for (raw, path, line, column) in table {
            expect(raw, path, *line, *column);
        }
    }

    #[test]
    fn tracebacks_of_python() {
        expect(
            r#"File "a/b.py", line 12, in main"#,
            "a/b.py",
            Some(12),
            None,
        );
        expect(r#""a/b.py", line 12"#, "a/b.py", Some(12), None);
        expect(r#"a/b.py", line 12, col 3"#, "a/b.py", Some(12), Some(3));
        expect(
            r#"File "/srv/my app/x.py", line 7"#,
            "/srv/my app/x.py",
            Some(7),
            None,
        );
    }

    #[test]
    fn quotes_brackets_and_punctuation_around_the_path() {
        let table: &[(&str, &str, Option<u32>)] = &[
            ("\"src/a.rs\"", "src/a.rs", None),
            ("'src/a.rs'", "src/a.rs", None),
            ("`src/a.rs:3`", "src/a.rs", Some(3)),
            ("(src/a.rs:3)", "src/a.rs", Some(3)),
            ("(src/a.rs:3", "src/a.rs", Some(3)),
            ("[src/a.rs]", "src/a.rs", None),
            ("<src/a.rs>", "src/a.rs", None),
            ("src/a.rs.", "src/a.rs", None),
            ("src/a.rs:3,", "src/a.rs", Some(3)),
            ("src/a.rs:3:", "src/a.rs", Some(3)),
            ("src/a.rs!", "src/a.rs", None),
            ("see src/a.rs?", "see src/a.rs", None),
            ("\"src/a.rs\".", "src/a.rs", None),
            ("app/(group)/page.tsx", "app/(group)/page.tsx", None),
            ("(app/(group)/page.tsx)", "app/(group)/page.tsx", None),
            ("pages/[id].tsx", "pages/[id].tsx", None),
            ("`docs/my notes.md`", "docs/my notes.md", None),
            ("docs/ñandú/über.md:4", "docs/ñandú/über.md", Some(4)),
            ("docs/日本語.md", "docs/日本語.md", None),
        ];
        for (raw, path, line) in table {
            let (parsed, parsed_line, _) = first(raw);
            assert_eq!(
                (parsed.as_str(), parsed_line),
                (*path, *line),
                "parsing {raw:?}"
            );
        }
    }

    #[test]
    fn file_addresses() {
        if cfg!(windows) {
            expect("file:///C:/x/y.md", r"C:\x\y.md", None, None);
            expect("file:///C:/my%20x/y.md#L3", r"C:\my x\y.md", Some(3), None);
        } else {
            expect("file:///abs/my%20file.md", "/abs/my file.md", None, None);
            expect("file:///abs/x.rs#L12C4", "/abs/x.rs", Some(12), Some(4));
            expect("file://localhost/abs/x.rs", "/abs/x.rs", None, None);
            expect("<file:///abs/x.rs>", "/abs/x.rs", None, None);
        }
        assert!(parse("file://server/share/x.md").is_empty());
    }

    #[test]
    fn alternatives_follow_the_most_likely_reading() {
        let candidates = parse("a/src/x.rs:3");
        let paths: Vec<_> = candidates
            .iter()
            .map(|c| (c.path.as_str(), c.line))
            .collect();
        assert_eq!(
            paths,
            [
                ("a/src/x.rs", Some(3)),
                ("a/src/x.rs:3", None),
                ("src/x.rs", Some(3))
            ]
        );
    }

    #[test]
    fn what_cannot_be_a_path_gives_nothing() {
        assert!(parse("").is_empty());
        assert!(parse("   ").is_empty());
        assert!(parse("a\u{0}b").is_empty());
        assert!(parse("a\nb").is_empty());
        assert!(parse("a\u{1b}[31mb").is_empty());
        assert!(parse(&"x".repeat(MAX_CANDIDATE_BYTES + 1)).is_empty());
        assert!(parse("\"\"").is_empty());
        assert!(parse("()").is_empty());
    }
}

//! The registry of the files the frontend may read: each entry is a path
//! that was found from what a session printed, behind a token drawn at
//! random.
//!
//! The frontend never names a file to read. It names a token, which only
//! [`resolve`](super::Previews::resolve) and
//! [`repo_changes`](super::Previews::repo_changes) hand out, and which
//! stands for one path of one session for a limited time.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::workspace::SessionKey;

/// How long a token is good for after it was last used, unless its
/// preview is watched. Long enough for a preview left open while the user
/// reads; the frontend asks again (hovering the link resolves it anew)
/// after that.
pub const GRANT_TTL: Duration = Duration::from_secs(15 * 60);

/// Most tokens kept at once. The oldest go first past that: hovering
/// thousands of paths must not grow the memory of termx without bound.
pub const MAX_GRANTS: usize = 8192;

/// Where a granted path came from, which decides what Git is asked about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitChange {
    /// The working tree the path is in, as Git reported it.
    pub root: PathBuf,
    /// The path relative to `root`, with `/` between its parts.
    pub relative: String,
    /// The path it was renamed from, relative to `root`.
    pub old_relative: Option<String>,
}

/// What a token gives access to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    /// The session whose output named the path. The token dies with it.
    pub session: SessionKey,
    /// The path, absolute and with its symbolic links resolved.
    pub path: PathBuf,
    /// The path as it is shown: relative to the project, or with `~`.
    pub display_path: String,
    /// Set when the path came from the changes of a repository: it may be
    /// a file that was deleted.
    pub git: Option<GitChange>,
    /// What the path was when the token was given (device and inode, or
    /// volume and file index). The file opened later must be the same.
    /// `None` for a path that did not exist then.
    pub identity: Option<super::guard::FileId>,
    /// The path is outside the folders of the session, its project and the
    /// home directory, as it was last found: it is read only on a click,
    /// never for the card shown on hover.
    pub outside: bool,
}

#[derive(Debug)]
struct Entry {
    grant: Grant,
    last_used: Instant,
    watched: bool,
}

/// The tokens that are valid now.
#[derive(Debug)]
pub(crate) struct Grants {
    entries: HashMap<String, Entry>,
    /// The token already given for a path of a session, to give it again.
    by_path: HashMap<(SessionKey, PathBuf), String>,
    ttl: Duration,
    capacity: usize,
}

impl Grants {
    pub(crate) fn new(ttl: Duration, capacity: usize) -> Self {
        Self {
            entries: HashMap::new(),
            by_path: HashMap::new(),
            ttl,
            capacity: capacity.max(1),
        }
    }

    /// A token for `grant`: the one already given for its path in its
    /// session, if any, which is then good for longer.
    pub(crate) fn issue(&mut self, grant: Grant, now: Instant) -> String {
        let key = (grant.session.clone(), grant.path.clone());
        if let Some(token) = self.by_path.get(&key)
            && let Some(entry) = self.entries.get_mut(token)
            && entry.grant.git == grant.git
            && entry.grant.identity == grant.identity
        {
            entry.last_used = now;
            entry.grant.display_path = grant.display_path;
            entry.grant.outside = grant.outside;
            return token.clone();
        }
        if self.entries.len() >= self.capacity {
            self.expire(now);
        }
        while self.entries.len() >= self.capacity {
            let oldest = self
                .entries
                .iter()
                .filter(|(_, entry)| !entry.watched)
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(token, _)| token.clone());
            match oldest {
                Some(token) => self.remove(&token),
                None => break,
            }
        }
        let token = new_token();
        self.by_path.insert(key, token.clone());
        self.entries.insert(
            token.clone(),
            Entry {
                grant,
                last_used: now,
                watched: false,
            },
        );
        token
    }

    /// The grant behind `token`, which is then good for longer. `None`
    /// when there is no such token, or it has expired.
    pub(crate) fn use_token(&mut self, token: &str, now: Instant) -> Option<Grant> {
        let ttl = self.ttl;
        let entry = self.entries.get_mut(token)?;
        if !entry.watched && now.duration_since(entry.last_used) > ttl {
            self.remove(token);
            return None;
        }
        entry.last_used = now;
        Some(entry.grant.clone())
    }

    /// Marks the preview of `token` as watched (it never expires while it
    /// is) or not. Returns whether the token exists.
    pub(crate) fn set_watched(&mut self, token: &str, watched: bool, now: Instant) -> bool {
        match self.entries.get_mut(token) {
            Some(entry) => {
                entry.watched = watched;
                entry.last_used = now;
                true
            }
            None => false,
        }
    }

    pub(crate) fn remove(&mut self, token: &str) {
        if let Some(entry) = self.entries.remove(token) {
            let key = (entry.grant.session, entry.grant.path);
            if self.by_path.get(&key).is_some_and(|known| known == token) {
                self.by_path.remove(&key);
            }
        }
    }

    /// Removes the tokens that expired, and returns those that were removed.
    pub(crate) fn expire(&mut self, now: Instant) -> Vec<String> {
        let ttl = self.ttl;
        let expired: Vec<String> = self
            .entries
            .iter()
            .filter(|(_, entry)| !entry.watched && now.duration_since(entry.last_used) > ttl)
            .map(|(token, _)| token.clone())
            .collect();
        for token in &expired {
            self.remove(token);
        }
        expired
    }

    /// Removes the tokens of the sessions `alive` says are gone, watched or
    /// not, and returns them.
    pub(crate) fn retain_sessions(&mut self, alive: impl Fn(&SessionKey) -> bool) -> Vec<String> {
        let mut known: HashMap<SessionKey, bool> = HashMap::new();
        let gone: Vec<String> = self
            .entries
            .iter()
            .filter(|(_, entry)| {
                !*known
                    .entry(entry.grant.session.clone())
                    .or_insert_with(|| alive(&entry.grant.session))
            })
            .map(|(token, _)| token.clone())
            .collect();
        for token in &gone {
            self.remove(token);
        }
        gone
    }

    #[cfg(test)]
    pub(crate) fn is_watched(&self, token: &str) -> bool {
        self.entries.get(token).is_some_and(|entry| entry.watched)
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }
}

/// 32 hexadecimal digits from the random generator of the system: a token
/// that cannot be guessed.
fn new_token() -> String {
    let mut bytes = [0u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        // Never seen in practice; still unguessable from the webview,
        // which knows neither the time nor the process.
        let a = crate::workspace::random_hex();
        let b = crate::workspace::random_hex();
        return format!("{a}{b}");
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether `token` has the shape of one: 32 lower-case hexadecimal digits.
/// Anything else is refused before it is looked up.
#[must_use]
pub fn is_token(token: &str) -> bool {
    token.len() == 32
        && token
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `path` relative to the first of `roots` it is in, else with the home
/// directory as `~`, else as it is.
#[must_use]
pub fn display_path(path: &Path, roots: &[&Path], home: Option<&Path>) -> String {
    for root in roots {
        if let Ok(rest) = path.strip_prefix(root) {
            if rest.as_os_str().is_empty() {
                return root.file_name().map_or_else(
                    || path.to_string_lossy().into_owned(),
                    |name| name.to_string_lossy().into_owned(),
                );
            }
            return rest.to_string_lossy().into_owned();
        }
    }
    if let Some(home) = home
        && let Ok(rest) = path.strip_prefix(home)
    {
        if rest.as_os_str().is_empty() {
            return "~".to_owned();
        }
        let separator = std::path::MAIN_SEPARATOR;
        return format!("~{separator}{}", rest.to_string_lossy());
    }
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grant(session: &str, path: &str) -> Grant {
        Grant {
            session: SessionKey::from_raw(session).unwrap(),
            path: PathBuf::from(path),
            display_path: path.to_owned(),
            git: None,
            identity: None,
            outside: false,
        }
    }

    #[test]
    fn tokens_are_random_and_given_again_for_the_same_path() {
        let mut grants = Grants::new(GRANT_TTL, 16);
        let now = Instant::now();
        let a = grants.issue(grant("s-1", "/a"), now);
        let again = grants.issue(grant("s-1", "/a"), now);
        let other_session = grants.issue(grant("s-2", "/a"), now);
        let other_path = grants.issue(grant("s-1", "/b"), now);

        assert!(is_token(&a));
        assert_eq!(a, again);
        assert_ne!(a, other_session);
        assert_ne!(a, other_path);
        assert_eq!(grants.use_token(&a, now).unwrap().path, Path::new("/a"));
    }

    #[test]
    fn tokens_expire_unless_used_or_watched() {
        let ttl = Duration::from_secs(10);
        let mut grants = Grants::new(ttl, 16);
        let start = Instant::now();
        let used = grants.issue(grant("s-1", "/used"), start);
        let idle = grants.issue(grant("s-1", "/idle"), start);
        let watched = grants.issue(grant("s-1", "/watched"), start);
        assert!(grants.set_watched(&watched, true, start));

        assert!(grants.use_token(&used, start + ttl / 2).is_some());
        let later = start + ttl + Duration::from_secs(1);
        assert!(grants.use_token(&used, later).is_some(), "used since");
        assert!(grants.use_token(&idle, later).is_none(), "expired");
        assert!(grants.use_token(&watched, later).is_some(), "watched");
        assert!(grants.use_token(&idle, start).is_none(), "gone for good");
    }

    #[test]
    fn the_oldest_tokens_go_first_past_the_capacity() {
        let mut grants = Grants::new(GRANT_TTL, 3);
        let start = Instant::now();
        let tokens: Vec<String> = (0..5)
            .map(|i| {
                grants.issue(
                    grant("s-1", &format!("/{i}")),
                    start + Duration::from_millis(i),
                )
            })
            .collect();
        assert_eq!(grants.len(), 3);
        let now = start + Duration::from_secs(1);
        assert!(grants.use_token(&tokens[0], now).is_none());
        assert!(grants.use_token(&tokens[1], now).is_none());
        assert!(grants.use_token(&tokens[4], now).is_some());
    }

    #[test]
    fn tokens_of_closed_sessions_are_removed() {
        let mut grants = Grants::new(GRANT_TTL, 16);
        let now = Instant::now();
        let kept = grants.issue(grant("s-1", "/a"), now);
        let gone = grants.issue(grant("s-2", "/a"), now);
        grants.set_watched(&gone, true, now);

        let removed = grants.retain_sessions(|key| key.as_str() == "s-1");

        assert_eq!(removed, std::slice::from_ref(&gone));
        assert!(grants.use_token(&kept, now).is_some());
        assert!(grants.use_token(&gone, now).is_none());
    }

    #[test]
    fn only_tokens_are_looked_up() {
        assert!(!is_token(""));
        assert!(!is_token("/etc/passwd"));
        assert!(!is_token("../../../../etc/passwd"));
        assert!(!is_token(&"A".repeat(32)));
        assert!(!is_token(&"a".repeat(33)));
        assert!(is_token(&"0a".repeat(16)));
    }

    #[test]
    fn paths_are_shown_relative_to_the_project_or_home() {
        let root = Path::new("/work/app");
        let home = Path::new("/home/u");
        assert_eq!(
            display_path(Path::new("/work/app/src/a.rs"), &[root], Some(home)),
            "src/a.rs"
        );
        assert_eq!(
            display_path(Path::new("/work/app"), &[root], Some(home)),
            "app"
        );
        assert_eq!(
            display_path(Path::new("/home/u/notes.md"), &[root], Some(home)),
            format!("~{}notes.md", std::path::MAIN_SEPARATOR)
        );
        assert_eq!(
            display_path(Path::new("/etc/x"), &[root], Some(home)),
            "/etc/x"
        );
    }
}

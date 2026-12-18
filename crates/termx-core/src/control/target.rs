//! Naming a session: the targets of the operations on another session
//! (`sessionRead`, `sessionWait`, `sessionSend`, `sessionInspect`,
//! `eventsSubscribe`). See [`TARGET_FORMS`] for what a target may be.
//!
//! A target is resolved before anything is done, to exactly one session:
//! a target that names none is refused `unknownSession`, one that names
//! several `ambiguous`, both with the sessions it could mean
//! (`details.candidates`). `self` is the session termx finds the process
//! that asks in ([`Who`]); `TERMX_SESSION_ID` alone never makes it, so an
//! unverified program has no `self`. The operations that read keep their
//! project scope: a title or a part of an identifier is only looked for
//! among the sessions of the reader's project, and so for typing into one.
//! A title is a name the user gave. A task title (which any program can give
//! its own session) names a session only when no other session shows the
//! same text; the title a program sets for its terminal never does.

use termx_protocol::ErrorKind;
use termx_protocol::control::{Candidate, Candidates, MAX_CANDIDATES, MIN_TARGET_SUFFIX};

use super::supervise::Who;
use super::{Controller, Refusal};
use crate::workspace::{Session, SessionKey, Workspace};

/// The target that names the session of the program that asks.
pub const SELF_TARGET: &str = "self";

/// The target that names the session of the focused pane.
pub const FOCUSED_TARGET: &str = "focused";

/// What a title or a name is compared as: without case, trimmed.
fn folded(text: &str) -> String {
    text.trim().to_lowercase()
}

/// Whether `target` could be the end of an identifier: at least
/// [`MIN_TARGET_SUFFIX`] hexadecimal digits.
fn is_suffix(target: &str) -> bool {
    target.len() >= MIN_TARGET_SUFFIX && target.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Controller {
    /// The one session `target` names, for `who`. With `project` (the key
    /// of the reader's project), a title or the end of an identifier is
    /// only looked for among the sessions started in that project; a full
    /// identifier, `self` and `focused` name the session whatever its
    /// project, and the caller checks the scope.
    pub(super) fn resolve_target(
        &self,
        workspace: &Workspace,
        target: &str,
        who: &Who,
        project: Option<&str>,
    ) -> Result<Session, Refusal> {
        let target = target.trim();
        if target.is_empty() {
            return Err(Refusal::new(
                ErrorKind::Invalid,
                "say which session: an identifier, the end of one, a title, self or focused",
            ));
        }
        match target {
            SELF_TARGET => {
                return match who {
                    Who::Session(session) => Ok(session.clone()),
                    Who::Unverified => Err(not_found(
                        "`self` names the session this program runs in, and termx cannot tell which one that is: it only trusts the processes it started, never TERMX_SESSION_ID alone",
                        Vec::new(),
                    )),
                };
            }
            FOCUSED_TARGET => {
                let layout = workspace.layout();
                let focused = layout
                    .session_of(layout.focused())
                    .ok()
                    .flatten()
                    .and_then(|key| workspace.session(key));
                return focused
                    .ok_or_else(|| not_found("the focused pane shows no session", Vec::new()));
            }
            _ => {}
        }
        if let Ok(key) = SessionKey::from_raw(target)
            && let Some(session) = workspace.session(&key)
        {
            return Ok(session);
        }
        let sessions = workspace.snapshot().sessions;
        let wanted = folded(target);
        let suffix = is_suffix(target).then(|| target.to_ascii_lowercase());
        let in_scope = |session: &Session| {
            project.is_none_or(|project| workspace.project_of(&session.cwd).key == project)
        };
        let ends_with = |session: &Session| {
            let id = session.id.as_str();
            suffix.as_ref().is_some_and(|suffix| {
                id.strip_prefix("s-")
                    .unwrap_or(id)
                    .to_ascii_lowercase()
                    .ends_with(suffix.as_str())
            })
        };
        let named = |session: &Session| {
            session
                .name
                .as_deref()
                .is_some_and(|name| folded(name) == wanted)
        };
        // A name only the user gives, or the end of an identifier: these
        // name a session. A title a program sets for its terminal (OSC 0 and
        // 2) never does, and a task title (which any program gives its own
        // session) only when no other session shows the same text: an
        // impostor could otherwise take the name of the one meant.
        let mut matches: Vec<Session> = sessions
            .iter()
            .filter(|session| (ends_with(session) || named(session)) && in_scope(session))
            .cloned()
            .collect();
        if matches.is_empty() {
            let tasks: Vec<&Session> = sessions
                .iter()
                .filter(|session| {
                    session.name.is_none()
                        && session
                            .task_title
                            .as_deref()
                            .is_some_and(|title| folded(title) == wanted)
                        && in_scope(session)
                })
                .collect();
            if !tasks.is_empty() {
                // Every session that shows this text, wherever it comes
                // from, and in any project: a copy elsewhere is a copy.
                let showing: Vec<Session> = sessions
                    .iter()
                    .filter(|session| folded(&self.info(session, &[], None).title) == wanted)
                    .cloned()
                    .collect();
                matches = if tasks.len() == 1 && showing.len() <= 1 {
                    tasks.into_iter().cloned().collect()
                } else {
                    let mut all: Vec<Session> = tasks.into_iter().cloned().collect();
                    for session in showing {
                        if !all.iter().any(|known| known.id == session.id) {
                            all.push(session);
                        }
                    }
                    all
                };
            }
        }
        match matches.len() {
            1 => Ok(matches.remove(0)),
            0 => {
                // Every session it may name: as matching does, by the
                // project each was started in.
                let candidates = sessions
                    .iter()
                    .filter(|session| in_scope(session))
                    .take(MAX_CANDIDATES)
                    .map(|session| self.candidate(session))
                    .collect();
                Err(not_found(
                    &format!(
                        "no session is named {target:?}{}: give its identifier (termx session list), the end of it (4 or more digits), its name, self or focused",
                        if project.is_some() {
                            " in this project"
                        } else {
                            ""
                        }
                    ),
                    candidates,
                ))
            }
            count => {
                let candidates = matches
                    .iter()
                    .map(|session| self.candidate(session))
                    .collect();
                Err(Refusal {
                    kind: ErrorKind::Ambiguous,
                    message: format!(
                        "{target:?} names {count} sessions: give the identifier of the one you mean"
                    ),
                    details: candidates_details(candidates),
                })
            }
        }
    }

    /// `session` as a candidate.
    fn candidate(&self, session: &Session) -> Candidate {
        Candidate {
            id: session.id.to_string(),
            title: self.info(session, &[], None).title,
            project: session.project.name.clone(),
        }
    }
}

/// The details of a refusal that lists `candidates`, at most
/// [`MAX_CANDIDATES`].
fn candidates_details(mut candidates: Vec<Candidate>) -> Option<serde_json::Value> {
    candidates.truncate(MAX_CANDIDATES);
    serde_json::to_value(Candidates { candidates }).ok()
}

/// A target that names no session.
fn not_found(message: &str, candidates: Vec<Candidate>) -> Refusal {
    Refusal {
        kind: ErrorKind::UnknownSession,
        message: message.to_owned(),
        details: candidates_details(candidates),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_four_hexadecimal_digits_or_more_are_the_end_of_an_identifier() {
        assert!(is_suffix("beef"));
        assert!(is_suffix("0123456789ABCDEF"));
        assert!(!is_suffix("bee"));
        assert!(!is_suffix("beefy"));
        assert!(!is_suffix("s-beef"));
    }

    #[test]
    fn titles_are_compared_without_case_or_surrounding_blanks() {
        assert_eq!(folded("  Dev Server "), folded("dev server"));
        assert_ne!(folded("dev-server"), folded("dev server"));
    }
}

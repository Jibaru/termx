//! The order the sidebar shows the sessions in: `sidebar.sort` of
//! `config.toml`.
//!
//! The sidebar groups the sessions by project, the projects in the order
//! the user gave them, and puts the background commands last, in a section
//! of their own. Within a group, the sessions keep the order the user gave
//! them. That is [`SortMode::Manual`].
//!
//! With [`SortMode::Recent`], the sessions of each group are sorted by when
//! the user last used them ([`Session::last_used_at`]), the most recent
//! first, and the groups by their most recently used session. The
//! background section stays last, sorted the same way within: a background
//! command runs on its own, and moving it among the projects would make the
//! sidebar jump for something the user did not look at. Ties keep the order
//! the user gave, so a sort is always stable.
//!
//! Sorting never changes the order the user gave: it is kept, and shown
//! again when the sort goes back to [`SortMode::Manual`].
//!
//! The window sorts the same way on its side (`workspace/sorting.ts`); the
//! cases of `apps/desktop/src/workspace/sorting.cases.json` are checked on
//! both sides, so the two cannot drift apart. This is the order programs get
//! when they list the sessions (`sessionList`): always the live one, while
//! the window may hold the order it shows still for a moment, until the
//! pointer leaves the sidebar.

use std::cmp::Reverse;

use super::model::{Session, SessionKind};
use super::project::Project;

/// How the sidebar sorts the sessions within their group, and the groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortMode {
    /// In the order the user gave, by dragging.
    #[default]
    Manual,
    /// The most recently used first.
    Recent,
}

impl SortMode {
    /// The mode `sidebar.sort` names: `"recent"`, or anything else for
    /// [`Manual`](Self::Manual), the default.
    #[must_use]
    pub fn from_setting(value: Option<&str>) -> Self {
        match value {
            Some("recent") => Self::Recent,
            _ => Self::Manual,
        }
    }
}

/// The sessions in the order the sidebar shows them, collapsed groups
/// included. `sessions` and `projects` are in the order the user gave them,
/// as in a [`Snapshot`](super::Snapshot); a project that `projects` does
/// not name goes after those it names.
#[must_use]
pub fn sidebar_order<'a>(
    sessions: &'a [Session],
    projects: &[Project],
    mode: SortMode,
) -> Vec<&'a Session> {
    let mut groups: Vec<(&str, Vec<&Session>)> = projects
        .iter()
        .map(|project| (project.key.as_str(), Vec::new()))
        .collect();
    let mut background = Vec::new();
    for session in sessions {
        if session.kind == SessionKind::Background {
            background.push(session);
            continue;
        }
        let key = session.project.key.as_str();
        match groups.iter_mut().find(|(group, _)| *group == key) {
            Some((_, members)) => members.push(session),
            None => groups.push((key, vec![session])),
        }
    }
    groups.retain(|(_, members)| !members.is_empty());
    if mode == SortMode::Recent {
        // `sort_by_key` is stable: ties keep the order the user gave.
        for (_, members) in &mut groups {
            members.sort_by_key(|session| Reverse(session.last_used_at));
        }
        background.sort_by_key(|session| Reverse(session.last_used_at));
        groups.sort_by_key(|(_, members)| {
            Reverse(members.first().map_or(0, |session| session.last_used_at))
        });
    }
    groups
        .into_iter()
        .flat_map(|(_, members)| members)
        .chain(background)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde::Deserialize;

    use super::{SortMode, sidebar_order};
    use crate::workspace::{Project, ProjectKind, Session, SessionKey, SessionKind, SessionState};

    /// The cases the window checks too.
    const CASES: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../apps/desktop/src/workspace/sorting.cases.json"
    ));

    #[derive(Deserialize)]
    struct Cases {
        cases: Vec<Case>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Case {
        name: String,
        projects: Vec<String>,
        sessions: Vec<Spec>,
        manual: Vec<String>,
        recent: Vec<String>,
    }

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Spec {
        id: String,
        project: String,
        kind: SessionKind,
        last_used_at: u64,
    }

    fn project(key: &str) -> Project {
        Project {
            key: key.to_owned(),
            name: key.rsplit('/').next().unwrap_or(key).to_owned(),
            root: PathBuf::from(key),
            kind: ProjectKind::Git,
        }
    }

    fn session(spec: &Spec) -> Session {
        let mut session = Session {
            id: SessionKey::from_raw(spec.id.clone()).expect("a valid id"),
            kind: spec.kind,
            cwd: PathBuf::from(&spec.project),
            live_cwd: None,
            command: None,
            title: String::new(),
            name: None,
            task_title: None,
            auto_title: None,
            project: project(&spec.project),
            git: None,
            state: SessionState::Dormant,
            terminal_id: None,
            created_at: 0,
            last_activity_at: 0,
            last_used_at: spec.last_used_at,
            agent: None,
            agent_id: None,
            claude_session_id: None,
            previous_claude_session_id: None,
            warning: None,
            resume_args: Vec::new(),
            dropped_flags: Vec::new(),
            resume_block: None,
        };
        session.refresh_title();
        session
    }

    #[test]
    fn the_cases_shared_with_the_window_hold() {
        let cases: Cases = serde_json::from_str(CASES).expect("the cases are valid");
        assert!(!cases.cases.is_empty());
        for case in &cases.cases {
            let sessions: Vec<Session> = case.sessions.iter().map(session).collect();
            let projects: Vec<Project> = case.projects.iter().map(|key| project(key)).collect();
            for (mode, expected) in [
                (SortMode::Manual, &case.manual),
                (SortMode::Recent, &case.recent),
            ] {
                let order: Vec<&str> = sidebar_order(&sessions, &projects, mode)
                    .into_iter()
                    .map(|session| session.id.as_str())
                    .collect();
                assert_eq!(order, *expected, "{} ({mode:?})", case.name);
            }
        }
    }

    #[test]
    fn the_mode_is_read_from_the_setting() {
        assert_eq!(SortMode::from_setting(Some("recent")), SortMode::Recent);
        assert_eq!(SortMode::from_setting(Some("manual")), SortMode::Manual);
        assert_eq!(SortMode::from_setting(None), SortMode::Manual);
    }
}

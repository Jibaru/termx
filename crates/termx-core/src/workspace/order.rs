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
//! The window sorts the same way on its side (`workspace/sorting.ts`), with
//! a delay so that rows do not move under the pointer; this is the order
//! programs get when they list the sessions (`sessionList`).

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

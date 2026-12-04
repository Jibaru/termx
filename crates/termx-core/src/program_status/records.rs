//! The records of one terminal, and their lifetime.

use std::collections::BTreeMap;

use super::parse::{BlockKind, Report, Sequence, State};

/// Most records one terminal keeps. A report that would create one more
/// removes the record updated least recently.
pub const MAX_RECORDS: usize = 256;

/// What one record says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// The last report of its id. `app` is not inherited here.
    pub report: Report,
    /// Orders the updates: a larger value is more recent.
    updated: u64,
    /// The user has seen this `done` or `error`.
    pub seen: bool,
}

/// The record that speaks for the terminal. See [`Records::summary`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    /// Its state.
    pub state: State,
    /// What it waits for, when blocked.
    pub kind: Option<BlockKind>,
    /// How far along it is.
    pub progress: Option<u8>,
    /// Its program, inherited from the nearest ancestor that has one.
    pub app: Option<String>,
    /// Its label.
    pub title: Option<String>,
    /// Its message.
    pub msg: Option<String>,
    /// The user has seen this `done` or `error`.
    pub seen: bool,
}

/// The records of one terminal: one per id, the root one included.
#[derive(Debug, Clone, Default)]
pub struct Records {
    records: BTreeMap<String, Record>,
    counter: u64,
}

impl Records {
    /// Applies a report or a `clear`. A query changes nothing. Returns
    /// whether a record changed.
    pub fn apply(&mut self, sequence: &Sequence) -> bool {
        match sequence {
            Sequence::Report(report) => self.report(report.clone()),
            Sequence::Clear { id } => self.clear(id.as_deref()),
            Sequence::Query => false,
        }
    }

    fn report(&mut self, report: Report) -> bool {
        self.counter += 1;
        let updated = self.counter;
        if let Some(record) = self.records.get_mut(&report.id) {
            let changed = record.report != report || record.seen;
            record.report = report;
            record.updated = updated;
            record.seen = false;
            return changed;
        }
        if self.records.len() >= MAX_RECORDS
            && let Some(oldest) = self
                .records
                .iter()
                .min_by_key(|(_, record)| record.updated)
                .map(|(id, _)| id.clone())
        {
            self.records.remove(&oldest);
        }
        self.records.insert(
            report.id.clone(),
            Record {
                report,
                updated,
                seen: false,
            },
        );
        true
    }

    /// Removes the record `id` and those beneath it, or every record.
    fn clear(&mut self, id: Option<&str>) -> bool {
        let before = self.records.len();
        match id {
            None => self.records.clear(),
            Some(id) => self
                .records
                .retain(|key, _| !(key == id || is_beneath(key, id))),
        }
        self.records.len() != before
    }

    /// Drops the `working` and `blocked` records: the process they belong
    /// to is gone. Returns whether any was dropped.
    pub fn end_activity(&mut self) -> bool {
        let before = self.records.len();
        self.records
            .retain(|_, record| !matches!(record.report.state, State::Working | State::Blocked));
        self.records.len() != before
    }

    /// Drops the `working`, `blocked` and `idle` records: a new shell
    /// prompt started, so the program that reported them is no longer in
    /// the foreground. What finished stays until the user has seen it.
    /// Returns whether any was dropped.
    pub fn end_prompt(&mut self) -> bool {
        let before = self.records.len();
        self.records.retain(|_, record| {
            !matches!(
                record.report.state,
                State::Working | State::Blocked | State::Idle
            )
        });
        self.records.len() != before
    }

    /// Drops every record but `done` and `error`: the process of the
    /// terminal exited, so nothing works, waits or idles in it any more,
    /// while what finished stays until the user has seen it. Returns
    /// whether any was dropped.
    pub fn end_process(&mut self) -> bool {
        let before = self.records.len();
        self.records
            .retain(|_, record| matches!(record.report.state, State::Done | State::Error));
        self.records.len() != before
    }

    /// Forgets every record: a full reset of the terminal.
    pub fn reset(&mut self) -> bool {
        let had = !self.records.is_empty();
        self.records.clear();
        had
    }

    /// The user has seen the terminal: its `done` and `error` records are
    /// dimmed. Returns whether any was not seen yet.
    pub fn mark_seen(&mut self) -> bool {
        let mut changed = false;
        for record in self.records.values_mut() {
            if matches!(record.report.state, State::Done | State::Error) && !record.seen {
                record.seen = true;
                changed = true;
            }
        }
        changed
    }

    /// Whether there is no record.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// How many records there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// The record of `id`.
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Record> {
        self.records.get(id)
    }

    /// The record that speaks for the terminal: the one that matters most
    /// to the user, and among equals the most recent. From the most to the
    /// least: blocked, error, working, done, idle; a `done` or an `error`
    /// the user has seen comes after `working`. A program can be idle while
    /// one of its workers is blocked: the terminal is then blocked.
    #[must_use]
    pub fn summary(&self) -> Option<Summary> {
        let (id, record) = self
            .records
            .iter()
            .max_by_key(|(_, record)| (rank(record), record.updated))?;
        let report = &record.report;
        Some(Summary {
            state: report.state,
            kind: report.kind,
            progress: report.progress,
            app: self.app_of(id),
            title: report.title.clone(),
            msg: report.msg.clone(),
            seen: record.seen,
        })
    }

    /// The `app` of `id`, or of its nearest ancestor that has one.
    fn app_of(&self, id: &str) -> Option<String> {
        let mut current = Some(id);
        while let Some(id) = current {
            if let Some(app) = self
                .records
                .get(id)
                .and_then(|record| record.report.app.as_ref())
            {
                return Some(app.clone());
            }
            current = match id.rfind('/') {
                Some(slash) => Some(&id[..slash]),
                None if id.is_empty() => None,
                None => Some(""),
            };
        }
        None
    }
}

/// Whether `key` is a descendant of `id`.
fn is_beneath(key: &str, id: &str) -> bool {
    key.len() > id.len() && key.starts_with(id) && key.as_bytes()[id.len()] == b'/'
}

fn rank(record: &Record) -> u8 {
    match (record.report.state, record.seen) {
        (State::Blocked, _) => 6,
        (State::Error, false) => 5,
        (State::Working, _) => 4,
        (State::Done, false) => 3,
        (State::Error, true) => 2,
        (State::Done, true) => 1,
        (State::Idle, _) => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(id: &str, state: State) -> Sequence {
        Sequence::Report(Report {
            id: id.to_owned(),
            state,
            kind: None,
            progress: None,
            app: None,
            title: None,
            msg: None,
        })
    }

    fn with_app(id: &str, state: State, app: &str) -> Sequence {
        let Sequence::Report(mut r) = report(id, state) else {
            unreachable!()
        };
        r.app = Some(app.to_owned());
        Sequence::Report(r)
    }

    fn clear(id: Option<&str>) -> Sequence {
        Sequence::Clear {
            id: id.map(str::to_owned),
        }
    }

    fn state(records: &Records) -> Option<State> {
        records.summary().map(|s| s.state)
    }

    #[test]
    fn a_report_replaces_its_record_whole() {
        let mut records = Records::default();
        assert!(records.apply(&with_app("", State::Working, "brew")));
        assert!(records.apply(&report("", State::Done)));
        let summary = records.summary().unwrap();
        assert_eq!((summary.state, summary.app), (State::Done, None));
        // The same report again changes nothing.
        assert!(!records.apply(&report("", State::Done)));
    }

    #[test]
    fn clear_removes_a_record_and_what_is_beneath_it() {
        let mut records = Records::default();
        for id in [
            "",
            "build",
            "build/test",
            "build/test/unit",
            "builder",
            "deploy",
        ] {
            records.apply(&report(id, State::Working));
        }
        assert!(records.apply(&clear(Some("build"))));
        let left: Vec<&str> = records.records.keys().map(String::as_str).collect();
        assert_eq!(left, ["", "builder", "deploy"]);
        assert!(!records.apply(&clear(Some("nothing"))));
        assert!(records.apply(&clear(None)));
        assert!(records.is_empty());
    }

    #[test]
    fn the_least_recently_updated_record_makes_room() {
        let mut records = Records::default();
        for n in 0..MAX_RECORDS {
            records.apply(&report(&format!("r{n}"), State::Working));
        }
        // r0 is updated again: r1 is now the oldest.
        records.apply(&report("r0", State::Done));
        records.apply(&report("new", State::Working));
        assert_eq!(records.len(), MAX_RECORDS);
        assert!(records.get("r0").is_some());
        assert!(records.get("r1").is_none());
        assert!(records.get("new").is_some());
    }

    #[test]
    fn the_most_important_record_speaks_for_the_terminal() {
        let mut records = Records::default();
        records.apply(&report("", State::Idle));
        records.apply(&report("a", State::Done));
        assert_eq!(state(&records), Some(State::Done));
        records.apply(&report("b", State::Working));
        assert_eq!(state(&records), Some(State::Working));
        records.apply(&report("c", State::Error));
        assert_eq!(state(&records), Some(State::Error));
        records.apply(&report("d", State::Blocked));
        assert_eq!(state(&records), Some(State::Blocked));
    }

    #[test]
    fn app_is_inherited_from_the_nearest_ancestor() {
        let mut records = Records::default();
        records.apply(&with_app("", State::Idle, "deploy"));
        records.apply(&report("eu/west", State::Blocked));
        assert_eq!(records.summary().unwrap().app.as_deref(), Some("deploy"));
        records.apply(&with_app("eu", State::Idle, "kubectl"));
        assert_eq!(records.summary().unwrap().app.as_deref(), Some("kubectl"));
    }

    #[test]
    fn working_and_blocked_end_with_their_process_and_done_stays() {
        let mut records = Records::default();
        records.apply(&report("a", State::Working));
        records.apply(&report("b", State::Blocked));
        records.apply(&report("c", State::Done));
        records.apply(&report("d", State::Error));
        records.apply(&report("e", State::Idle));
        assert!(records.end_activity());
        let left: Vec<&str> = records.records.keys().map(String::as_str).collect();
        assert_eq!(left, ["c", "d", "e"]);
        assert!(!records.end_activity());
        assert!(records.end_process());
        let left: Vec<&str> = records.records.keys().map(String::as_str).collect();
        assert_eq!(left, ["c", "d"]);
    }

    #[test]
    fn a_new_prompt_also_drops_idle() {
        let mut records = Records::default();
        records.apply(&report("a", State::Working));
        records.apply(&report("b", State::Blocked));
        records.apply(&report("c", State::Done));
        records.apply(&report("d", State::Error));
        records.apply(&report("e", State::Idle));
        assert!(records.end_prompt());
        let left: Vec<&str> = records.records.keys().map(String::as_str).collect();
        assert_eq!(left, ["c", "d"]);
        assert!(!records.end_prompt());
    }

    #[test]
    fn done_and_error_are_dimmed_once_seen_and_until_reported_again() {
        let mut records = Records::default();
        records.apply(&report("", State::Done));
        assert!(!records.summary().unwrap().seen);
        assert!(records.mark_seen());
        assert!(records.summary().unwrap().seen);
        assert!(!records.mark_seen());
        // A seen done gives way to work.
        records.apply(&report("job", State::Working));
        assert_eq!(state(&records), Some(State::Working));
        // A new report is new news.
        assert!(records.apply(&report("", State::Done)));
        assert!(!records.get("").unwrap().seen);
    }

    #[test]
    fn a_full_reset_forgets_everything() {
        let mut records = Records::default();
        records.apply(&report("", State::Done));
        assert!(records.reset());
        assert!(records.summary().is_none());
        assert!(!records.reset());
    }
}

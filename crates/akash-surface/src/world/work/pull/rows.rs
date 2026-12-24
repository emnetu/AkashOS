//! The rows someone chooses from, and what they decided about each. Nothing moves while they
//! are at it: what GitHub knows by now changes in its place, and a new one comes last.

use akash_proto::{ProjectId, PullBack, PullRequest, PullRequests, PullTurn, PullWaiting, RunId};
use serde::{Deserialize, Serialize};

/// What someone can choose.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Which {
    Pull(u64),
    /// What this agent has that isn't on GitHub yet.
    Next(RunId),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub pull: PullRequest,
    /// Opened here, so it takes one of the person's places.
    pub is_mine: bool,
    /// It isn't in the list any more. Its row stays until they leave.
    pub is_gone: bool,
}

/// What somebody did about one while they were here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Did {
    pub number: u64,
    /// Its newest commit at that time.
    pub head: String,
    pub what: Done,
    pub at_ms: i64,
    pub back: Option<PullBack>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Done {
    Merged,
    Closed,
    /// Its agent reads what is missing.
    SentBack,
    Answered,
    /// Open once more, after it was closed.
    Reopened,
    /// Merged, and a second one that undoes it is on its way.
    TakenBack,
}

impl Did {
    /// Whether this list still knows less than whoever decided.
    pub fn stands(&self, list: &PullRequests) -> bool {
        let Some(pull) = find(list, self.number) else {
            return true;
        };
        let (Done::SentBack | Done::Answered) = self.what else {
            return list.as_of_ms.is_none_or(|ms| ms <= self.at_ms);
        };
        // With its next commit it is open to a decision again, and also when it comes back
        // without one.
        let standing = &pull.standing;
        let is_later = standing.since_ms.is_some_and(|ms| ms > self.at_ms);
        pull.head == self.head && !(is_later && standing.turn == PullTurn::Yours)
    }

    /// There is nothing to decide about it now.
    pub fn is_settled(&self) -> bool {
        self.what != Done::Reopened
    }
}

pub fn find(list: &PullRequests, number: u64) -> Option<&PullRequest> {
    let mut all = list.mine.iter().chain(&list.to_review);
    all.find(|pull| pull.number == number)
}

/// An explicit link needs the current list for exactly its project. The
/// ordinary first-row fallback is only for browsing a list.
pub fn check_link(
    list: Option<&PullRequests>,
    project: Option<&ProjectId>,
    heard: Option<u64>,
    number: u64,
) -> Result<(), String> {
    let Some(list) = list.filter(|list| {
        Some(&list.project_id) == project && heard.is_none_or(|version| version <= list.version)
    }) else {
        return Err(format!("Pull request {number} isn't available yet."));
    };
    if find(list, number).is_none() {
        return Err(format!(
            "Pull request {number} isn't in this project's list."
        ));
    }
    Ok(())
}

/// The rows after a newer list. What needs somebody most comes first, unless they are looking
/// at the rows: then every one keeps its place.
pub fn after(was: &[Row], list: &PullRequests, is_looking: bool) -> Vec<Row> {
    let row = |pull: &PullRequest, is_mine| Row {
        pull: pull.clone(),
        is_mine,
        is_gone: false,
    };
    let mine = list.mine.iter().map(|pull| row(pull, true));
    let mut now: Vec<Row> = mine
        .chain(list.to_review.iter().map(|pull| row(pull, false)))
        .collect();
    if !is_looking {
        return now;
    }
    let mut rows: Vec<Row> = was
        .iter()
        .map(|was| {
            let number = was.pull.number;
            match now.iter().position(|row| row.pull.number == number) {
                Some(at) => now.remove(at),
                None => Row {
                    is_gone: true,
                    ..was.clone()
                },
            }
        })
        .collect();
    rows.append(&mut now);
    rows
}

/// Everything there is to choose, from the top.
pub fn all(rows: &[Row], next: &[PullWaiting]) -> Vec<Which> {
    let pulls = rows.iter().map(|row| Which::Pull(row.pull.number));
    let next = next.iter().map(|next| Which::Next(next.run.run_id.clone()));
    pulls.chain(next).collect()
}

/// What was picked, as long as it is there, or else the first. One is always chosen, so that
/// its half is never empty. What waited for a place is chosen also as what it has become.
pub fn chosen(rows: &[Row], next: &[PullWaiting], picked: Option<&Which>) -> Option<Which> {
    let all = all(rows, next);
    let became = |run: &RunId| {
        let is_its = |row: &&Row| {
            row.pull
                .agent
                .as_ref()
                .is_some_and(|own| own.run_id == *run)
        };
        let row = rows.iter().rfind(is_its)?;
        Some(Which::Pull(row.pull.number))
    };
    match picked {
        Some(picked) if all.contains(picked) => Some(picked.clone()),
        Some(Which::Next(run)) => became(run).or_else(|| all.first().cloned()),
        _ => all.first().cloned(),
    }
}

/// The one that many further down, or up. The ends are ends.
pub fn beside(all: &[Which], chosen: &Which, by: isize) -> Option<Which> {
    let at = all.iter().position(|which| which == chosen)?;
    all.get(at.checked_add_signed(by)?).cloned()
}

#[cfg(test)]
mod tests {
    use super::super::samples::{list, next, pull};
    use super::*;

    #[test]
    fn a_link_needs_its_own_project_and_never_substitutes_the_first_row() {
        let mut pulls = list(&[1169, 1183]);
        let project = pulls.project_id.clone();
        let here = Some(&project);
        let other = ProjectId("other".into());
        assert!(check_link(None, here, None, 1183).is_err());
        assert!(check_link(Some(&pulls), Some(&other), None, 1183).is_err());
        assert!(check_link(Some(&pulls), here, Some(2), 1183).is_err());
        assert!(check_link(Some(&pulls), here, Some(1), 1183).is_ok());
        let second = pulls.mine.remove(1);
        assert!(check_link(Some(&pulls), here, None, 1183).is_err());
        pulls.to_review.push(second);
        assert!(check_link(Some(&pulls), here, None, 1183).is_ok());
    }

    fn numbers(rows: &[Row]) -> Vec<(u64, bool)> {
        let one = |row: &Row| (row.pull.number, row.is_gone);
        rows.iter().map(one).collect()
    }

    #[test]
    fn no_row_moves_while_somebody_looks_at_them() {
        let was = after(&[], &list(&[31, 32, 33]), false);
        assert_eq!(numbers(&was), [(31, false), (32, false), (33, false)]);

        let newer = list(&[40, 33, 31]);
        let stays = [(31, false), (32, true), (33, false), (40, false)];
        assert_eq!(numbers(&after(&was, &newer, true)), stays);
        let fresh = [(40, false), (33, false), (31, false)];
        assert_eq!(numbers(&after(&was, &newer, false)), fresh);
    }

    #[test]
    fn a_row_follows_what_is_known_and_one_that_is_back_is_open_again() {
        let was = after(&[], &list(&[31]), false);
        let gone = after(&was, &list(&[]), true);
        assert_eq!(numbers(&gone), [(31, true)]);

        let mut newer = list(&[31]);
        newer.mine[0].head = "newer".into();
        let back = after(&gone, &newer, true);
        assert_eq!(numbers(&back), [(31, false)]);
        assert_eq!(back[0].pull.head, "newer");
    }

    #[test]
    fn a_decision_stands_until_the_list_knows_more() {
        let did = |what| Did {
            number: 31,
            head: "a1".into(),
            what,
            at_ms: 5,
            back: None,
        };
        let mut list = list(&[31]);
        assert!(did(Done::SentBack).stands(&list));
        assert!(did(Done::Closed).stands(&list));
        list.as_of_ms = Some(6);
        assert!(!did(Done::Closed).stands(&list));
        assert!(did(Done::SentBack).stands(&list));

        let mut back = list.clone();
        back.mine[0].standing.turn = PullTurn::Yours;
        back.mine[0].standing.since_ms = Some(6);
        assert!(!did(Done::SentBack).stands(&back));
        list.mine[0].head = "b2".into();
        assert!(!did(Done::Answered).stands(&list));
        list.mine.clear();
        assert!(did(Done::Merged).stands(&list));
    }

    #[test]
    fn one_is_always_chosen_and_the_ends_are_ends() {
        let mut list = list(&[31, 32]);
        list.to_review.push(pull(7));
        let rows = after(&[], &list, false);
        let own: Vec<bool> = rows.iter().map(|row| row.is_mine).collect();
        assert_eq!(own, [true, true, false]);

        let (next, woad) = ([next("woad")], Which::Next(RunId("woad".into())));
        let chosen = |picked: Option<&Which>| chosen(&rows, &next, picked);
        assert_eq!(chosen(None), Some(Which::Pull(31)));
        assert_eq!(chosen(Some(&Which::Pull(32))), Some(Which::Pull(32)));
        assert_eq!(chosen(Some(&Which::Pull(99))), Some(Which::Pull(31)));
        assert_eq!(chosen(Some(&woad)), Some(woad.clone()));

        let all = all(&rows, &next);
        assert_eq!(beside(&all, &Which::Pull(31), -1), None);
        assert_eq!(beside(&all, &Which::Pull(31), 1), Some(Which::Pull(32)));
        assert_eq!(beside(&all, &Which::Pull(7), 1), Some(woad.clone()));
        assert_eq!(beside(&all, &woad, 1), None);
    }

    #[test]
    fn whoever_looks_at_what_waits_sees_it_go_in() {
        let woad = Which::Next(RunId("woad".into()));
        let mut list = list(&[31, 1190]);
        list.mine[1].agent = Some(next("woad").run);
        let rows = after(&[], &list, false);
        assert_eq!(chosen(&rows, &[], Some(&woad)), Some(Which::Pull(1190)));
        assert_eq!(chosen(&[], &[], Some(&woad)), None);
    }
}

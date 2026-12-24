//! The rows someone chooses from, and what they decided about each. Nothing moves while they
//! are at it: what GitHub knows by now changes in its place, and a new one comes last.

use akash_proto::{PullRequest, PullRequests};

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
    /// How to take it back, as it stood under the button.
    pub back: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Done {
    Merged,
    Closed,
    SentBack,
    Answered,
}

impl Did {
    /// Whether this list still knows less than whoever decided. What was sent back is open to
    /// a decision again with its next commit, and what was closed when it is open once more.
    pub fn stands(&self, list: &PullRequests) -> bool {
        let mut all = list.mine.iter().chain(&list.to_review);
        let Some(pull) = all.find(|pull| pull.number == self.number) else {
            return true;
        };
        match self.what {
            Done::SentBack | Done::Answered => pull.head == self.head,
            Done::Merged | Done::Closed => list.as_of_ms.is_none_or(|ms| ms <= self.at_ms),
        }
    }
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

/// The chosen one, or else the first. One is always chosen, so that its half is never empty.
pub fn chosen(rows: &[Row], picked: Option<u64>) -> Option<&Row> {
    let is_picked = |row: &&Row| Some(row.pull.number) == picked;
    rows.iter().find(is_picked).or_else(|| rows.first())
}

/// The number of the row that many further down, or up.
pub fn beside(rows: &[Row], picked: Option<u64>, by: isize) -> Option<u64> {
    let now = chosen(rows, picked)?.pull.number;
    let at = rows.iter().position(|row| row.pull.number == now)?;
    let next = rows.get(at.checked_add_signed(by)?)?;
    Some(next.pull.number)
}

#[cfg(test)]
mod tests {
    use super::super::samples::{list, pull};
    use super::*;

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
        list.mine[0].head = "b2".into();
        assert!(!did(Done::SentBack).stands(&list));
        list.mine.clear();
        assert!(did(Done::Merged).stands(&list));
    }

    #[test]
    fn one_is_always_chosen_and_the_ends_are_ends() {
        let mut list = list(&[31, 32]);
        list.to_review.push(pull(7));
        let rows = after(&[], &list, false);
        assert_eq!(chosen(&rows, None).unwrap().pull.number, 31);
        assert_eq!(chosen(&rows, Some(32)).unwrap().pull.number, 32);
        assert_eq!(chosen(&rows, Some(99)).unwrap().pull.number, 31);
        assert_eq!(chosen(&[], Some(31)), None);

        assert_eq!(beside(&rows, None, 1), Some(32));
        assert_eq!(beside(&rows, Some(32), 1), Some(7));
        assert_eq!(beside(&rows, Some(7), 1), None);
        assert_eq!(beside(&rows, None, -1), None);
        let own: Vec<bool> = rows.iter().map(|row| row.is_mine).collect();
        assert_eq!(own, [true, true, false]);
    }
}

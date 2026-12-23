//! What AkashOS says about a pull request in its own words. What comes from GitHub, such as a
//! name or a branch, stands beside such a sentence and never inside it.

use akash_proto::{
    DiffKind, DiffLineKind, FileDiff, MergeWay, PullCheck, PullCheckState as Check, PullForSame,
    PullMerging, PullPlaces, PullRequest, PullRequests, PullReview, PullSize, PullVerdict,
};

use super::super::{back, spot::quantity};
use crate::canvas::cards::format::Clock;

pub fn named(number: u64) -> String {
    format!("Pull request {number}")
}

/// "14:09", "yesterday", "Friday" or "20 December".
pub fn when(ms: i64, clock: &Clock) -> String {
    match clock.days_away(ms) {
        0 => clock.exact(ms),
        _ => back::day(ms, clock),
    }
}

/// How old all of this is.
pub fn read_at(list: &PullRequests, clock: &Clock) -> String {
    match list.as_of_ms {
        _ if list.looking => "Asking GitHub".to_owned(),
        Some(ms) => format!("From GitHub, {}", back::since(ms, clock)),
        None => "Not read from GitHub yet".to_owned(),
    }
}

/// A sentence, and whether the name of the branch it goes into ends it.
pub type Said = (String, bool);

pub fn merging(merging: PullMerging) -> Said {
    let (said, names) = match merging {
        PullMerging::Clean => ("No conflicts with", true),
        PullMerging::Conflicts => ("Conflicts with", true),
        PullMerging::Behind => ("It has to catch up with", true),
        PullMerging::Blocked => ("A rule of the repository isn't met yet", false),
        PullMerging::Unknown => ("GitHub is still looking for conflicts", false),
    };
    (said.to_owned(), names)
}

/// "1 of 4 checks failed". What didn't have to run doesn't count.
pub fn checks(checks: &[PullCheck]) -> String {
    let count = |states: &[Check]| {
        let is_one = |check: &&PullCheck| states.contains(&check.state);
        checks.iter().filter(is_one).count()
    };
    let all = checks.len() - count(&[Check::Skipped]);
    if all == 0 {
        return match checks.is_empty() {
            true => "No checks",
            false => "No check had to run",
        }
        .to_owned();
    }
    let (some, one, many) = [
        (&[Check::Failed][..], "failed", "failed"),
        (&[Check::NeedsApproval], "needs approval", "need approval"),
        (&[Check::Cancelled], "was cancelled", "were cancelled"),
        (&[Check::Running], "is running", "are running"),
        (&[Check::Waiting], "is waiting", "are waiting"),
        (
            &[Check::Unknown],
            "didn't say how it went",
            "didn't say how they went",
        ),
    ]
    .into_iter()
    .map(|(states, one, many)| (count(states), one, many))
    .find(|(some, ..)| *some > 0)
    .unwrap_or((all, "passed", "passed"));
    match (some, all) {
        (_, 1) => format!("Its only check {one}"),
        (some, all) if some == all => format!("All {all} checks {many}"),
        (1, all) => format!("1 of {all} checks {one}"),
        (some, all) => format!("{some} of {all} checks {many}"),
    }
}

/// How one check stands, and whether the repository insists on it.
pub fn check(check: &PullCheck) -> String {
    let state = match check.state {
        Check::Failed => "Failed",
        Check::NeedsApproval => "Needs approval",
        Check::Cancelled => "Cancelled",
        Check::Running => "Running",
        Check::Waiting => "Waiting",
        Check::Passed => return "Passed".to_owned(),
        Check::Skipped => return "Skipped".to_owned(),
        Check::Unknown => "Unknown",
    };
    match check.required {
        Some(true) => format!("{state} · required"),
        Some(false) => format!("{state} · not required"),
        None => state.to_owned(),
    }
}

/// Follows on the reviewer's name.
pub fn verdict(review: &PullReview) -> &'static str {
    match review.verdict {
        PullVerdict::Approved => "approved it",
        PullVerdict::ChangesRequested => "asks for changes",
        PullVerdict::Commented => "commented",
        PullVerdict::Dismissed => "reviewed it, but that no longer counts",
    }
}

/// Another one for the same issue.
pub fn same(other: &PullForSame, clock: &Clock) -> String {
    let when = when(other.at_ms, clock);
    match other.merged {
        true => format!("For the same issue, merged {when}"),
        false => format!("For the same issue, open since {when}"),
    }
}

/// "3 files, 118 lines added, 9 removed"
pub fn size(size: &PullSize) -> String {
    let files = quantity(size.files as usize, "file");
    let lines = |count: u32| quantity(count as usize, "line");
    match (size.added, size.removed) {
        (0, 0) => files,
        (added, 0) => format!("{files}, {} added", lines(added)),
        (0, removed) => format!("{files}, {} removed", lines(removed)),
        (added, removed) => format!("{files}, {} added, {removed} removed", lines(added)),
    }
}

/// How many lines a file gains and loses.
pub fn counts(file: &FileDiff) -> (usize, usize) {
    let count = |kind| {
        let lines = file.hunks.iter().flat_map(|hunk| &hunk.lines);
        lines.filter(|line| line.kind == kind).count()
    };
    (count(DiffLineKind::Addition), count(DiffLineKind::Removal))
}

pub fn kind(file: &FileDiff) -> Option<&'static str> {
    match file.kind {
        DiffKind::Added => Some("New"),
        DiffKind::Deleted => Some("Deleted"),
        DiffKind::Renamed => Some("Renamed"),
        _ => file.old_path.is_some().then_some("Renamed"),
    }
}

/// What a merge does, or what is in its way.
pub fn merge(pull: &PullRequest, ways: &[MergeWay]) -> Said {
    let stops = match pull.merging {
        _ if ways.is_empty() => Some("Somebody who looks after this repository does that."),
        _ if pull.draft => Some("Not while it's a draft."),
        PullMerging::Conflicts => Some("Not before its conflicts are solved."),
        PullMerging::Behind => return ("Not before it caught up with".to_owned(), true),
        PullMerging::Blocked => Some("Not before the repository's rules are met."),
        PullMerging::Clean | PullMerging::Unknown => None,
    };
    if let Some(stops) = stops {
        return (stops.to_owned(), false);
    }
    let count = pull.size.commits;
    let does = match (ways[0], count) {
        (MergeWay::Commit, 0 | 1) => "Adds its commit and one that joins it to".to_owned(),
        (MergeWay::Commit, _) => format!("Adds its {count} commits and one that joins them to"),
        (_, 0 | 1) => "Adds its commit to".to_owned(),
        (MergeWay::Squash, _) => format!("Adds its {count} commits as one to"),
        (MergeWay::Rebase, _) => format!("Adds its {count} commits one by one to"),
    };
    (does, true)
}

pub fn send_back(is_mine: bool) -> &'static str {
    match is_mine {
        true => "Adds your words as a comment. GitHub lets nobody review their own.",
        false => "Asks its author for changes, in your words.",
    }
}

/// Only one's own takes a place.
pub fn close(is_mine: bool, places: &PullPlaces) -> String {
    match places.most.filter(|_| is_mine) {
        Some(1) => "Without merging. That frees your only place.".to_owned(),
        Some(most) => format!("Without merging. That frees one of your {most} places."),
        None => "Without merging.".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use akash_proto::Foreign;

    use super::*;

    fn some(states: &[Check]) -> Vec<PullCheck> {
        let one = |state: &Check| PullCheck {
            name: Foreign("test".into()),
            group: None,
            state: *state,
            required: None,
            at_ms: None,
            address: None,
        };
        states.iter().map(one).collect()
    }

    #[test]
    fn the_worst_of_the_checks_is_what_counts() {
        use Check::*;
        let said = |states: &[Check]| checks(&some(states));
        assert_eq!(said(&[]), "No checks");
        assert_eq!(said(&[Skipped]), "No check had to run");
        assert_eq!(said(&[Passed]), "Its only check passed");
        assert_eq!(said(&[Passed, Passed, Skipped]), "All 2 checks passed");
        assert_eq!(said(&[Failed, Running, Passed]), "1 of 3 checks failed");
        assert_eq!(
            said(&[NeedsApproval, NeedsApproval]),
            "All 2 checks need approval"
        );
        assert_eq!(
            said(&[Running, Waiting, Passed]),
            "1 of 3 checks is running"
        );
        assert_eq!(
            said(&[Unknown, Passed]),
            "1 of 2 checks didn't say how it went"
        );
    }

    #[test]
    fn a_failed_check_says_whether_the_repository_insists_on_it() {
        let said = |state, required| {
            let one = PullCheck {
                required,
                ..some(&[state]).remove(0)
            };
            check(&one)
        };
        assert_eq!(said(Check::Failed, Some(true)), "Failed · required");
        assert_eq!(said(Check::Failed, Some(false)), "Failed · not required");
        assert_eq!(said(Check::Failed, None), "Failed");
        assert_eq!(said(Check::Passed, Some(true)), "Passed");
    }

    #[test]
    fn closing_frees_a_place_only_if_it_took_one() {
        let places = |most| PullPlaces { taken: 1, most };
        let freed = "Without merging. That frees one of your 3 places.";
        assert_eq!(close(true, &places(Some(3))), freed);
        assert_eq!(close(true, &places(None)), "Without merging.");
        assert_eq!(close(false, &places(Some(3))), "Without merging.");
    }

    #[test]
    fn the_size_leaves_out_what_there_is_none_of() {
        let said = |files, added, removed| {
            size(&PullSize {
                commits: 1,
                files,
                added,
                removed,
            })
        };
        assert_eq!(said(3, 118, 9), "3 files, 118 lines added, 9 removed");
        assert_eq!(said(1, 1, 0), "1 file, 1 line added");
        assert_eq!(said(2, 0, 40), "2 files, 40 lines removed");
        assert_eq!(said(1, 0, 0), "1 file");
    }
}

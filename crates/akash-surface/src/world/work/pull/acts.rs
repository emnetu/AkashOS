//! What somebody can do about a pull request, the likeliest first, and what each of it does.
//! What isn't possible yet stays visible and says what it waits for. What isn't theirs to
//! decide isn't there.

use akash_proto::{
    Foreign, MergeWay, PullAction, PullCheckState as Check, PullMerging, PullPlaces, PullRequest,
    PullTurn,
};

use super::{
    rows::{Did, Done, Row},
    says::{Part, number, own},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Does {
    Merge(MergeWay),
    /// Words for the agent that made it. Nothing appears on GitHub.
    SendBack,
    Close,
    /// Words that everybody at GitHub can read.
    Answer,
    /// Undoes what was decided.
    TakeBack,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Act {
    pub does: Does,
    pub label: String,
    /// What it is called while GitHub is at it.
    pub doing: String,
    /// What it does and who will read it, or what it waits for.
    pub says: Vec<Part>,
    /// It can't be done now, whatever the service can.
    pub waits: bool,
}

/// Nothing speaks against merging it, and the person may.
pub fn can_go_in(pull: &PullRequest, ways: &[MergeWay]) -> bool {
    !ways.is_empty() && stops(pull).is_none() && pull.standing.turn == PullTurn::Yours
}

/// All there is to press for this one. Empty once it was decided, until that is taken back.
pub fn acts(row: &Row, ways: &[MergeWay], places: &PullPlaces, did: Option<&Did>) -> Vec<Act> {
    let pull = &row.pull;
    let is_back = did.is_some_and(|did| did.what == Done::Reopened);
    if (row.is_gone && !is_back) || did.is_some_and(Did::is_settled) {
        return Vec::new();
    }
    let merge = ways.first().map(|way| merge(pull, *way));
    let back = pull.agent.as_ref().map(|agent| send_back(&agent.name));
    let close = row.is_mine.then(|| close(pull, places));
    let is_split = pull.merging == PullMerging::Conflicts;
    let is_solved = pull.same_work.iter().any(|other| other.merged);
    if is_solved && !is_split && close.is_some() {
        // Somebody else's went in, and there is nothing left to repair in this one.
        return close.into_iter().collect();
    }
    if is_split {
        return [back, merge, close].into_iter().flatten().collect();
    }
    // Whoever looks at it is waited for, not its agent.
    let is_looked_at = pull.standing.turn == PullTurn::Others && merge.is_none();
    let answer = (is_looked_at || back.is_none()).then(|| answer(pull));
    let back = back.filter(|_| !is_looked_at);
    [merge, back, answer, close].into_iter().flatten().collect()
}

fn merge(pull: &PullRequest, way: MergeWay) -> Act {
    let stops = stops(pull);
    Act {
        does: Does::Merge(way),
        label: format!("Merge {}", pull.number),
        doing: format!("Merging {} …", pull.number),
        waits: stops.is_some(),
        says: stops.unwrap_or_else(|| {
            let into = Part::Code(pull.into.0.clone());
            let count = pull.size.commits;
            let (does, how) = match way {
                MergeWay::Squash => ("Adds it to ".to_owned(), " as one commit."),
                _ if count < 2 => ("Adds its commit to ".to_owned(), "."),
                MergeWay::Rebase => (format!("Adds its {count} commits one by one to "), "."),
                MergeWay::Commit => (format!("Adds its {count} commits to "), "."),
            };
            let back = "A second pull request can take it back.";
            vec![own(does), into, own(format!("{how} {back}"))]
        }),
    }
}

/// What a merge waits for.
fn stops(pull: &PullRequest) -> Option<Vec<Part>> {
    let is_through = |state| matches!(state, Check::Passed | Check::Skipped);
    let mut waits = pull.checks.iter().filter(|check| !is_through(check.state));
    let says = match pull.merging {
        _ if pull.draft => "Once it isn't a draft any more.",
        PullMerging::Conflicts => "Once nothing conflicts any more.",
        PullMerging::Behind => {
            let into = Part::Code(pull.into.0.clone());
            return Some(vec![own("Once it has caught up with "), into, own(".")]);
        }
        _ if waits.any(|check| check.required != Some(false)) => "Once all checks have passed.",
        PullMerging::Blocked => "Once the rules of the repository are met.",
        PullMerging::Unknown => "Once GitHub has looked for conflicts.",
        PullMerging::Clean => return None,
    };
    Some(vec![own(says)])
}

fn send_back(agent: &str) -> Act {
    Act {
        does: Does::SendBack,
        label: "Send it back".to_owned(),
        doing: "Sending it back …".to_owned(),
        says: vec![
            own("Only "),
            Part::Name(agent.to_owned()),
            own(" reads it, nothing appears on GitHub."),
        ],
        waits: false,
    }
}

/// Whoever looks at it: who said something last, or else who was asked.
pub fn reader(pull: &PullRequest) -> Option<&Foreign> {
    let reviewer = pull.reviews.first().map(|review| &review.by.name);
    reviewer.or(pull.waits_for.first())
}

fn answer(pull: &PullRequest) -> Act {
    let says = match reader(pull) {
        Some(reader) => vec![
            own("Under your name. "),
            Part::Name(reader.0.clone()),
            own(" and everybody else can read it."),
        ],
        None => vec![own("Under your name. Everybody there can read it.")],
    };
    Act {
        does: Does::Answer,
        label: "Answer on GitHub".to_owned(),
        doing: "Publishing …".to_owned(),
        says,
        waits: false,
    }
}

/// A draft takes no place, so closing one frees none.
fn close(pull: &PullRequest, places: &PullPlaces) -> Act {
    let freed = match places.most.filter(|_| !pull.draft) {
        Some(1) => " That frees your only place.".to_owned(),
        Some(most) => format!(" That frees one of your {} places.", number(most as usize)),
        None => String::new(),
    };
    Act {
        does: Does::Close,
        label: format!("Close {}", pull.number),
        doing: format!("Closing {} …", pull.number),
        says: vec![own(format!("Without merging.{freed}"))],
        waits: false,
    }
}

/// What leads back from a decision, if anything does.
pub fn way_back(did: &Did) -> Option<Act> {
    let back = did.back.as_ref()?;
    let (label, doing, says) = match back.does {
        PullAction::Revert => {
            let says = vec![own(back.says.clone())];
            ("Take it back", "Taking it back …", says)
        }
        // That it can be opened again stands beside the button already.
        _ => ("Open it again", "Opening it again …", Vec::new()),
    };
    Some(Act {
        does: Does::TakeBack,
        label: label.to_owned(),
        doing: doing.to_owned(),
        says,
        waits: false,
    })
}

#[cfg(test)]
mod tests {
    use akash_proto::PullVerdict;

    use super::super::{
        rows::after,
        samples::{checks, list, pull, review, went_in},
    };
    use super::*;

    const THREE: PullPlaces = PullPlaces {
        taken: 3,
        most: Some(3),
    };

    fn row(pull: PullRequest) -> Row {
        let mut list = list(&[]);
        list.mine.push(pull);
        after(&[], &list, false).remove(0)
    }

    /// Every label, with an `x` behind it if it waits for something, and what it says.
    fn told(pull: PullRequest, ways: &[MergeWay], places: &PullPlaces) -> Vec<String> {
        let plain = |part: &Part| match part {
            Part::Own(text) => text.clone(),
            Part::Name(name) | Part::Code(name) => format!("<{name}>"),
        };
        let one = |act: Act| {
            let says: String = act.says.iter().map(plain).collect();
            let waits = if act.waits { " x" } else { "" };
            format!("{}{waits}: {says}", act.label)
        };
        let acts = acts(&row(pull), ways, places, None);
        acts.into_iter().map(one).collect()
    }

    #[test]
    fn a_finished_one_can_be_merged_and_says_what_that_does() {
        let free = PullPlaces::default();
        assert_eq!(
            told(pull(31), &[MergeWay::Squash], &free),
            [
                "Merge 31: Adds it to <main> as one commit. A second pull request can take it back.",
                "Send it back: Only <Dunlin> reads it, nothing appears on GitHub.",
                "Close 31: Without merging.",
            ]
        );
        assert!(can_go_in(&pull(31), &[MergeWay::Squash]));
        let commits = told(pull(31), &[MergeWay::Rebase], &free).remove(0);
        assert!(commits.starts_with("Merge 31: Adds its 3 commits one by one to <main>."));
    }

    #[test]
    fn what_a_merge_waits_for_is_said_and_it_stays_where_it_is() {
        let waits = |change: fn(&mut PullRequest)| {
            let mut one = pull(32);
            change(&mut one);
            assert!(!can_go_in(&one, &[MergeWay::Squash]));
            told(one, &[MergeWay::Squash], &PullPlaces::default()).remove(0)
        };
        let failed = waits(|one| one.checks = checks(&[Check::Failed, Check::Passed]));
        assert_eq!(failed, "Merge 32 x: Once all checks have passed.");
        let draft = waits(|one| one.draft = true);
        assert_eq!(draft, "Merge 32 x: Once it isn't a draft any more.");
        let behind = waits(|one| one.merging = PullMerging::Behind);
        assert_eq!(behind, "Merge 32 x: Once it has caught up with <main>.");
    }

    #[test]
    fn a_check_nobody_insists_on_holds_nothing_up() {
        let mut one = pull(32);
        one.checks = checks(&[Check::Failed, Check::Passed]);
        one.checks[0].required = Some(false);
        assert!(can_go_in(&one, &[MergeWay::Squash]));
    }

    #[test]
    fn a_conflict_goes_back_first_and_nobody_offers_a_merge_that_is_not_theirs() {
        let mut one = pull(1183);
        one.merging = PullMerging::Conflicts;
        one.same_work = vec![went_in(1188)];
        assert_eq!(
            told(one, &[], &THREE),
            [
                "Send it back: Only <Dunlin> reads it, nothing appears on GitHub.",
                "Close 1183: Without merging. That frees one of your three places.",
            ]
        );
    }

    #[test]
    fn what_is_solved_elsewhere_can_only_be_closed() {
        let mut one = pull(1169);
        one.same_work = vec![went_in(1181)];
        let says = "Close 1169: Without merging. That frees one of your three places.";
        assert_eq!(told(one.clone(), &[], &THREE), [says]);

        one.draft = true;
        assert_eq!(told(one, &[], &THREE), ["Close 1169: Without merging."]);
    }

    #[test]
    fn whoever_waits_for_a_maintainer_answers_there() {
        let mut one = pull(1176);
        one.standing.turn = PullTurn::Others;
        one.reviews = vec![review("Odile", PullVerdict::Commented, "Tomorrow.")];
        let answer = "Answer on GitHub: Under your name. <Odile> and everybody else can read it.";
        assert_eq!(told(one, &[], &THREE)[0], answer);

        let mut nobodys = pull(8);
        nobodys.agent = None;
        let labels = told(nobodys, &[], &PullPlaces::default());
        assert!(labels[0].starts_with("Answer on GitHub: Under your name. Everybody"));
        assert!(!labels.iter().any(|label| label.starts_with("Send")));
    }

    #[test]
    fn a_decision_leaves_nothing_to_press_until_it_is_taken_back() {
        let mut row = row(pull(31));
        row.is_gone = true;
        let after = |what| {
            let did = Did {
                number: 31,
                head: "a1".into(),
                what,
                at_ms: 0,
                back: None,
            };
            acts(
                &row,
                &[MergeWay::Squash],
                &PullPlaces::default(),
                Some(&did),
            )
            .len()
        };
        assert_eq!((after(Done::Closed), after(Done::Reopened)), (0, 3));
    }
}

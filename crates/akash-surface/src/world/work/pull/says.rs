//! What the list of a project's pull requests says, and each row in it. Every sentence is
//! AkashOS's own. A name from GitHub is a [`Part`] of its own and never inside one.

use akash_proto::{
    PullCheckState as Check, PullMerging, PullRequest, PullRequests, PullTurn, PullVerdict,
};

use super::{
    super::back,
    acts::{can_go_in, reader},
    rows::{Did, Done, Row},
    words,
};
use crate::{
    canvas::cards::format::{Clock, capital, each, first, sentences},
    world::icon::Icon,
};

/// A piece of a sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Own(String),
    /// Somebody else's words: what a person or a check is called.
    Name(String),
    Branch(String),
}

/// What speaks for a pull request, and what against it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speaks {
    For,
    Against,
    /// Nobody knows yet.
    Neither,
}

/// What somebody said about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spoken {
    pub by: String,
    pub at_ms: Option<i64>,
    pub words: String,
}

pub fn own(says: impl Into<String>) -> Part {
    Part::Own(says.into())
}

/// Small numbers are words.
pub fn number(count: usize) -> String {
    const WORDS: [&str; 11] = [
        "none", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    let word = WORDS.get(count).map(|word| (*word).to_owned());
    word.unwrap_or_else(|| count.to_string())
}

/// "All three places are taken." Where nobody said how many there are, it says how many are
/// open, and how many of those are ready.
pub fn title(list: &PullRequests) -> String {
    let taken = list.places.taken as usize;
    match list.places.most.map(|most| most as usize) {
        None | Some(0) => {}
        Some(1) if taken >= 1 => return "The only place is taken.".to_owned(),
        Some(1) => return "The only place is free.".to_owned(),
        Some(2) if taken >= 2 => return "Both places are taken.".to_owned(),
        Some(most) if taken >= most => return format!("All {} places are taken.", number(most)),
        Some(most) => {
            let free = capital(&number(most - taken));
            let are = if most - taken == 1 { "is" } else { "are" };
            return format!("{free} of {} places {are} free.", number(most));
        }
    }
    let open = list.mine.len() + list.to_review.len() + list.left_out as usize;
    let ready = |pull: &&PullRequest| can_go_in(pull, &list.merges);
    let ready = list.mine.iter().filter(ready).count();
    match (open, ready) {
        (1, 0) => "One is open.".to_owned(),
        (1, _) => "One is open. It can go in.".to_owned(),
        (_, 0) => format!("{} are open.", capital(&number(open))),
        _ => {
            let (open, ready) = (capital(&number(open)), capital(&number(ready)));
            format!("{open} are open. {ready} can go in.")
        }
    }
}

/// Where all of this comes from, and how old it is.
pub fn source(list: &PullRequests, clock: &Clock) -> String {
    match list.as_of_ms {
        Some(ms) => format!("Pull requests, as GitHub had them {}", at(ms, clock)),
        None => "Pull requests".to_owned(),
    }
}

/// "at 15:18", "yesterday" or "on Friday".
fn at(ms: i64, clock: &Clock) -> String {
    match clock.days_away(ms) {
        0 => format!("at {}", clock.exact(ms)),
        -1 => "yesterday".to_owned(),
        _ => format!("on {}", back::day(ms, clock)),
    }
}

/// How one stands, in a few words. What somebody did here comes before what GitHub knows.
pub fn line(row: &Row, did: Option<&Did>, ready: bool, clock: &Clock) -> String {
    let standing = &row.pull.standing;
    let since = standing.since_ms.map(|ms| words::when(ms, clock));
    let did = did.map(|did| (did.what, at(did.at_ms, clock)));
    match (did, since) {
        (Some((Done::Merged, at)), _) => format!("Merged {at}."),
        (Some((Done::Closed, at)), _) => format!("Closed {at}, without merging."),
        (Some((Done::SentBack, at)), _) => format!("You sent it back {at}."),
        (Some((Done::Answered, at)), _) => format!("You answered {at}."),
        (None, _) if row.is_gone => "It isn't open any more.".to_owned(),
        (None, Some(since)) if row.pull.merging == PullMerging::Conflicts => {
            format!("Conflict since {since}.")
        }
        (None, Some(since)) if ready => format!("Ready since {since}."),
        // The first sentence says what is wrong, the last one who is at it.
        _ if is_repaired(&row.pull) => each(&standing.line).last().unwrap_or_default().to_owned(),
        _ => first(&standing.line).0.to_owned(),
    }
}

/// A check failed, and that needs nobody here.
fn is_repaired(pull: &PullRequest) -> bool {
    let failed = pull.checks.iter().any(|check| check.state == Check::Failed);
    failed && pull.standing.turn != PullTurn::Yours
}

pub fn sign(pull: &PullRequest, did: Option<&Did>) -> Icon {
    match (did.map(|did| did.what), pull.standing.turn) {
        (Some(Done::Merged | Done::Closed), _) => Icon::Check,
        (Some(Done::SentBack), _) => Icon::Ring,
        (Some(Done::Answered), _) => Icon::Clock,
        (None, PullTurn::Yours) => Icon::Flag,
        (None, PullTurn::Checks) => Icon::Ring,
        (None, PullTurn::Others) if is_repaired(pull) => Icon::Ring,
        (None, PullTurn::Others) => Icon::Clock,
    }
}

/// What stands in the place of the buttons, once it was decided.
pub fn decided(pull: &PullRequest, did: &Did) -> Vec<Part> {
    match did.what {
        Done::Merged | Done::Closed => did.back.clone().map(own).into_iter().collect(),
        Done::SentBack => {
            let agent = Part::Name(maker(pull));
            vec![own("It comes back here when "), agent, own(" is done.")]
        }
        Done::Answered => match reader(pull) {
            Some(reader) => vec![Part::Name(reader.0.clone()), own(" is next.")],
            None => vec![own("Everybody there can read it now.")],
        },
    }
}

/// The agent that made it, or who opened it.
pub fn maker(pull: &PullRequest) -> String {
    let agent = pull.agent.as_ref().map(|agent| agent.name.clone());
    agent.unwrap_or_else(|| pull.by.name.0.clone())
}

/// What it changes, in a sentence or two.
pub fn what(pull: &PullRequest) -> String {
    match &pull.what {
        Some(what) => what.0.clone(),
        None => {
            let about = words::plain(&pull.about.0);
            let whole = sentences(&about, 200);
            let begun = if whole.is_empty() { words::beginning(&about) } else { whole };
            begun.to_owned()
        }
    }
}

/// The newest words about it: from whoever looked at it, or from its own agent.
pub fn spoken(pull: &PullRequest) -> Option<Spoken> {
    let counts = |verdict| verdict != PullVerdict::Dismissed;
    let reviews = pull.reviews.iter().filter(|review| counts(review.verdict));
    let mut reviews = reviews.map(|review| Spoken {
        by: review.by.name.0.clone(),
        at_ms: Some(review.at_ms),
        words: sentences(&words::plain(&review.words.0), 240).to_owned(),
    });
    reviews
        .find(|review| !review.words.is_empty())
        .or_else(|| {
            Some(Spoken {
                by: maker(pull),
                at_ms: None,
                words: pull.says.as_ref()?.0.clone(),
            })
        })
}

/// What a decision rests on, in a few words each. All of it stands one step closer.
pub fn facts(pull: &PullRequest) -> Vec<(Speaks, Vec<Part>)> {
    let has = |states: &[Check]| pull.checks.iter().any(|check| states.contains(&check.state));
    let is_split = pull.merging == PullMerging::Conflicts;
    let mut checks = vec![own(words::checks(&pull.checks))];
    let speaks = if has(&[Check::Failed, Check::NeedsApproval, Check::Cancelled]) {
        let mut failed = pull.checks.iter().filter(|one| one.state == Check::Failed);
        if let (Some(failed), None) = (failed.next(), failed.next()) {
            checks.extend([own(": "), Part::Name(failed.name.0.clone())]);
        }
        Speaks::Against
    } else if !has(&[Check::Passed]) || has(&[Check::Running, Check::Waiting, Check::Unknown]) {
        Speaks::Neither
    } else {
        checks.extend(is_split.then(|| own(", before the conflict")));
        Speaks::For
    };
    let into = || Part::Branch(pull.into.0.clone());
    let merging = match pull.merging {
        PullMerging::Clean => (Speaks::For, vec![own("No conflict")]),
        PullMerging::Conflicts => (Speaks::Against, vec![own("Conflict with "), into()]),
        PullMerging::Behind => (Speaks::Against, vec![own("It has to catch up with "), into()]),
        PullMerging::Blocked | PullMerging::Unknown => {
            let is_known = pull.merging == PullMerging::Blocked;
            let speaks = [Speaks::Neither, Speaks::Against][usize::from(is_known)];
            (speaks, vec![own(words::merging(pull.merging).0)])
        }
    };
    let verdict = pull.reviews.iter().find_map(|review| {
        let speaks = match review.verdict {
            PullVerdict::Approved => Speaks::For,
            PullVerdict::ChangesRequested => Speaks::Against,
            PullVerdict::Commented | PullVerdict::Dismissed => return None,
        };
        let says = own(format!(" {}", words::verdict(review)));
        Some((speaks, vec![Part::Name(review.by.name.0.clone()), says]))
    });
    let draft = pull.draft.then(|| (Speaks::Against, vec![own("Still a draft")]));
    [Some((speaks, checks)), Some(merging), verdict, draft]
        .into_iter()
        .flatten()
        .collect()
}

#[cfg(test)]
mod tests {
    use akash_proto::{PullTurn, Said};

    use super::super::samples::{checks, list, pull, review};
    use super::*;

    const HOUR: i64 = 60 * 60_000;
    const DAY: i64 = 24 * HOUR;
    /// Wednesday, 23 December 2026, 15:20.
    const NOW: i64 = 1_798_039_200_000;

    fn clock() -> Clock {
        Clock {
            now_ms: NOW,
            offset_min: 0,
        }
    }

    fn row(pull: PullRequest) -> Row {
        Row {
            pull,
            is_mine: true,
            is_gone: false,
        }
    }

    #[test]
    fn the_title_says_how_many_places_are_left() {
        let places = |taken, most| {
            let mut list = list(&[]);
            list.places = akash_proto::PullPlaces { taken, most };
            title(&list)
        };
        assert_eq!(places(3, Some(3)), "All three places are taken.");
        assert_eq!(places(4, Some(3)), "All three places are taken.");
        assert_eq!(places(2, Some(3)), "One of three places is free.");
        assert_eq!(places(1, Some(3)), "Two of three places are free.");
        assert_eq!(places(2, Some(2)), "Both places are taken.");
        assert_eq!(places(1, Some(1)), "The only place is taken.");
        assert_eq!(places(3, Some(12)), "Nine of 12 places are free.");
    }

    #[test]
    fn without_a_limit_it_says_what_can_go_in() {
        let mut two = list(&[31, 32]);
        two.mine[1].checks = checks(&[Check::Failed, Check::Passed]);
        assert_eq!(title(&two), "Two are open. One can go in.");
        two.merges.clear();
        assert_eq!(title(&two), "Two are open.");
        assert_eq!(title(&list(&[31])), "One is open. It can go in.");
    }

    #[test]
    fn a_row_says_how_it_stands_and_since_when() {
        let mut one = pull(32);
        one.standing.line = "1 of 4 checks failed. Rook is repairing it.".into();
        one.standing.since_ms = Some(NOW - HOUR);
        let said = |one: &PullRequest, ready| line(&row(one.clone()), None, ready, &clock());
        assert_eq!(said(&one, true), "Ready since 14:20.");
        assert_eq!(said(&one, false), "1 of 4 checks failed.");

        one.checks = checks(&[Check::Failed, Check::Passed]);
        one.standing.turn = PullTurn::Others;
        assert_eq!(said(&one, false), "Rook is repairing it.");
        assert_eq!(sign(&one, None), Icon::Ring);

        one.merging = PullMerging::Conflicts;
        one.standing.since_ms = Some(NOW - DAY);
        assert_eq!(said(&one, false), "Conflict since yesterday.");
    }

    #[test]
    fn what_somebody_did_comes_before_what_github_knows() {
        let mut one = row(pull(31));
        let did = |what| Did {
            number: 31,
            head: "a1".into(),
            what,
            at_ms: NOW,
            back: Some("It can be opened again.".into()),
        };
        let said = |row: &Row, what| line(row, Some(&did(what)), true, &clock());
        assert_eq!(said(&one, Done::SentBack), "You sent it back at 15:20.");
        let agent = Part::Name("Dunlin".into());
        let next = vec![own("It comes back here when "), agent, own(" is done.")];
        assert_eq!(decided(&one.pull, &did(Done::SentBack)), next);
        let back = [own("It can be opened again.")];
        assert_eq!(decided(&one.pull, &did(Done::Closed)), back);
        one.is_gone = true;
        assert_eq!(said(&one, Done::Merged), "Merged at 15:20.");
        let gone = line(&one, None, true, &clock());
        assert_eq!(gone, "It isn't open any more.");
    }

    #[test]
    fn a_name_from_github_never_stands_inside_a_sentence() {
        let mut one = pull(1183);
        one.merging = PullMerging::Conflicts;
        let conflict = vec![own("Conflict with "), Part::Branch("main".into())];
        let passed = vec![own("All 2 checks passed"), own(", before the conflict")];
        assert_eq!(
            facts(&one),
            [(Speaks::For, passed), (Speaks::Against, conflict)]
        );

        one.merging = PullMerging::Clean;
        one.checks = checks(&[Check::Failed, Check::Passed]);
        let failed = [own("1 of 2 checks failed"), own(": ")];
        let failed = [&failed[..], &[Part::Name("test 1".into())]].concat();
        assert_eq!(facts(&one)[0], (Speaks::Against, failed));
    }

    #[test]
    fn a_reviewer_speaks_before_the_agent_that_made_it() {
        let mut one = pull(1176);
        assert_eq!(spoken(&one), None);
        one.says = Some(Said("Mine keeps one for all.".into()));
        assert_eq!(spoken(&one).unwrap().by, "Dunlin");
        one.reviews = vec![
            review("Ilya", PullVerdict::Approved, ""),
            review("Odile", PullVerdict::Commented, "Tomorrow."),
        ];
        let said = spoken(&one).unwrap();
        assert_eq!((said.by.as_str(), said.words.as_str()), ("Odile", "Tomorrow."));
    }

    #[test]
    fn what_it_changes_is_whole_sentences() {
        let mut one = pull(31);
        assert!(what(&one).starts_with("The water closes behind the boat."));
        one.about.0 = "Short. ".to_owned() + &"long ".repeat(90);
        assert_eq!(what(&one), "Short.");
        one.about.0 = "long ".repeat(90);
        assert!(what(&one).starts_with("long long"));
        one.what = Some(Said("It wakes.".into()));
        assert_eq!(what(&one), "It wakes.");
    }
}

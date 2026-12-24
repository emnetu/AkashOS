use akash_proto::{PullAction, PullBack, PullCheckState as Check, PullPlaces};

use super::super::samples::{checks, list, next, pull, review};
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

fn did(what: Done) -> Did {
    Did {
        number: 31,
        head: "a1".into(),
        what,
        at_ms: NOW,
        back: Some(PullBack {
            seen: "again".into(),
            does: PullAction::Reopen,
            says: "It can be opened again.".into(),
            until_ms: None,
        }),
    }
}

#[test]
fn the_title_says_how_many_places_are_taken() {
    let places = |taken, most| {
        let mut list = list(&[]);
        list.places = PullPlaces { taken, most };
        title(&list)
    };
    assert_eq!(places(3, Some(3)), "All three places are taken.");
    assert_eq!(places(4, Some(3)), "All three places are taken.");
    assert_eq!(places(2, Some(3)), "Two of three places are taken.");
    assert_eq!(places(1, Some(3)), "One of three places is taken.");
    assert_eq!(places(0, Some(3)), "All three places are free.");
    assert_eq!(places(2, Some(2)), "Both places are taken.");
    assert_eq!(places(1, Some(2)), "One of two places is taken.");
    assert_eq!(places(1, Some(1)), "The only place is taken.");
    assert_eq!(places(3, Some(12)), "Three of 12 places are taken.");
}

#[test]
fn whoever_is_next_is_named_once_there_is_room() {
    let mut list = list(&[]);
    list.next = vec![next("woad")];
    list.places = PullPlaces {
        taken: 3,
        most: Some(3),
    };
    assert_eq!(title(&list), "All three places are taken.");
    list.places.taken = 2;
    assert_eq!(title(&list), "Two of three places are taken. Woad is next.");
    list.next[0].ready = false;
    assert_eq!(title(&list), "Two of three places are taken.");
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
    let ways = [MergeWay::Squash];
    let said = |one: &PullRequest| told(&row(one.clone()), None, &ways, &clock());
    let mut one = pull(32);
    one.standing.since_ms = Some(NOW - HOUR);
    let ready = said(&one);
    assert_eq!(ready.line, "Ready since 14:20.");
    assert!(ready.needs_them());

    one.standing.line = "1 of 4 checks failed. Rook is repairing it.".into();
    one.checks = checks(&[Check::Failed, Check::Passed]);
    assert_eq!(said(&one).line, "1 of 4 checks failed.");
    one.standing.turn = PullTurn::Agent;
    let repaired = said(&one);
    assert_eq!(
        (repaired.line.as_str(), repaired.sign),
        ("Rook is repairing it.", Icon::Ring)
    );

    one.merging = PullMerging::Conflicts;
    one.standing.turn = PullTurn::Yours;
    one.standing.since_ms = Some(NOW - DAY);
    assert_eq!(said(&one).line, "Conflict since yesterday.");
}

#[test]
fn what_somebody_did_comes_before_what_github_knows() {
    let mut one = row(pull(31));
    let said = |row: &Row, what| told(row, Some(&did(what)), &[], &clock());
    let sent = said(&one, Done::SentBack);
    assert_eq!(
        (sent.line.as_str(), sent.sign),
        ("You sent it back at 15:20.", Icon::Ring)
    );
    let open = said(&one, Done::Reopened);
    assert_eq!(
        (open.line.as_str(), open.sign),
        ("Open again since 15:20.", Icon::Clock)
    );
    one.is_gone = true;
    let merged = said(&one, Done::Merged);
    assert_eq!(
        (merged.line.as_str(), merged.sign),
        ("Merged at 15:20.", Icon::Check)
    );
    let gone = told(&one, None, &[], &clock());
    assert_eq!(
        (gone.line.as_str(), gone.sign),
        ("It isn't open any more.", Icon::Check)
    );
}

#[test]
fn what_comes_next_stands_where_the_buttons_were() {
    let mut one = pull(31);
    let said = |one: &PullRequest, what| decided(one, &did(what));
    let back = [own("It comes back here when Dunlin is done.")];
    assert_eq!(said(&one, Done::SentBack), back);
    assert_eq!(said(&one, Done::Closed), [own("It can be opened again.")]);
    let main = Part::Code("main".into());
    assert_eq!(said(&one, Done::Merged), [own("It's in "), main, own(".")]);

    one.reviews = vec![review(
        "Odile",
        akash_proto::PullVerdict::Commented,
        "Tomorrow.",
    )];
    let odile = [Part::Name("Odile".into()), own(" is next.")];
    assert_eq!(said(&one, Done::Answered), odile);
}

#[test]
fn what_waits_for_a_place_says_when_it_was_finished() {
    let mut woad = next("woad");
    woad.since_ms = Some(NOW - 2 * HOUR);
    let said = told_next(&woad, &clock());
    assert_eq!(
        (said.line.as_str(), said.sign),
        ("Finished at 13:20.", Icon::Clock)
    );
    assert_eq!((said.number, said.maker.as_str()), (None, "Woad"));

    woad.ready = false;
    woad.line = "38 of 61 checks passed so far. It isn't ready.".into();
    let said = told_next(&woad, &clock());
    assert_eq!(
        (said.line.as_str(), said.sign),
        ("38 of 61 checks passed so far.", Icon::Ring)
    );
}

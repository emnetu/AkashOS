use akash_proto::{CheckpointId, RestoreEntry};

use super::*;

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;
/// Wednesday 23 December 2026, 14:00, an hour ahead of Greenwich.
const CLOCK: Clock = Clock {
    now_ms: 20_810 * DAY + 13 * HOUR,
    offset_min: 60,
};

fn list(entries: &[(&str, u64)]) -> RestoreList {
    let entry = |(path, files): &(&str, u64)| RestoreEntry {
        path: (*path).into(),
        files: *files,
    };
    RestoreList {
        entries: entries.iter().map(entry).collect(),
        entries_count: entries.len() as u64,
        files: entries.iter().map(|(_, files)| files).sum(),
    }
}

fn preview() -> RestorePreview {
    RestorePreview {
        seen: CheckpointId("now".into()),
        comes_back: RestoreList::default(),
        changes_back: RestoreList::default(),
        goes_away: RestoreList::default(),
        blocked: Vec::new(),
        blocked_count: 0,
        not_covered: Vec::new(),
        not_covered_count: 0,
        history_changed: false,
        other_project: false,
    }
}

fn blocked(files: &[(&str, RestoreSkippedWhy)]) -> Vec<RestoreSkipped> {
    let file = |(path, why): &(&str, RestoreSkippedWhy)| RestoreSkipped {
        path: (*path).into(),
        why: *why,
    };
    files.iter().map(file).collect()
}

fn missing(files: &[(&str, NotSavedWhy)]) -> Vec<NotSaved> {
    let file = |(path, why): &(&str, NotSavedWhy)| NotSaved {
        path: (*path).into(),
        why: *why,
    };
    files.iter().map(file).collect()
}

#[test]
fn a_moment_has_its_day_unless_that_is_today() {
    for (ago, said, bare) in [
        (HOUR, "at 13:00", "13:00"),
        (DAY, "yesterday at 14:00", "yesterday at 14:00"),
        (2 * DAY, "on Monday at 14:00", "Monday at 14:00"),
        (9 * DAY, "on 14 December at 14:00", "14 December at 14:00"),
    ] {
        assert_eq!(moment(&CLOCK, CLOCK.now_ms - ago), said);
        assert_eq!(time(&CLOCK, CLOCK.now_ms - ago), bare);
    }
}

#[test]
fn a_few_files_are_named_and_of_many_the_number_is_said() {
    let said = |entries: &[(&str, u64)]| {
        let part = Part::of("Deletes", &list(entries)).unwrap();
        part.short()
    };
    assert_eq!(said(&[("a.rs", 1)]), ("a.rs".into(), 0));
    assert_eq!(
        said(&[("a.rs", 1), ("b.rs", 1)]),
        ("a.rs and b.rs".into(), 0)
    );
    let three = [("a.rs", 1), ("b.rs", 1), ("docs/", 1_200)];
    assert_eq!(
        said(&three),
        ("a.rs, b.rs and docs/ (1,200 files)".into(), 0)
    );
    assert_eq!(said(&[("docs/", 0)]), ("docs/ (empty)".into(), 0));
    let five = [("a", 1), ("b", 1), ("c", 1), ("d", 1), ("e", 1)];
    assert_eq!(said(&five), ("a, b".into(), 3));
    assert_eq!(Part::of("Deletes", &RestoreList::default()), None);

    // The service names a thousand of them and counts the rest.
    let many = RestoreList {
        entries_count: 1_500,
        ..list(&five)
    };
    assert_eq!(Part::of("Deletes", &many).unwrap().short().1, 1_498);
}

#[test]
fn enter_goes_back_only_where_something_changes_and_it_is_surely_the_same_project() {
    let changed = RestorePreview {
        changes_back: list(&[("a.rs", 1)]),
        ..preview()
    };
    let way = |preview: &RestorePreview| of(preview, &[]).way;
    assert_eq!(way(&preview()), Way::Closed);
    assert_eq!(way(&changed), Way::Whole);

    let files = blocked(&[("b.rs", RestoreSkippedWhy::Damaged)]);
    let partly = RestorePreview {
        blocked: files.clone(),
        blocked_count: 1,
        ..changed.clone()
    };
    assert_eq!(way(&partly), Way::Others);
    let stuck = RestorePreview {
        changes_back: RestoreList::default(),
        ..partly.clone()
    };
    assert_eq!(way(&stuck), Way::Closed);
    let other = RestorePreview {
        other_project: true,
        ..partly
    };
    assert_eq!(way(&other), Way::Doubtful);
}

#[test]
fn it_says_beforehand_what_stays_and_why() {
    use RestoreSkippedWhy::{Damaged, Failed, InTheWay};
    let preview = RestorePreview {
        changes_back: list(&[("a.rs", 1)]),
        blocked: blocked(&[
            ("b", Damaged),
            ("c", InTheWay),
            ("d", Failed),
            ("e", Failed),
        ]),
        blocked_count: 6,
        not_covered: missing(&[
            ("node_modules", NotSavedWhy::Packages),
            ("tides.bin", NotSavedWhy::TooLarge),
        ]),
        ..preview()
    };
    // The packages are missing in every version, which is said once for all of them.
    let known = missing(&[("node_modules", NotSavedWhy::Packages)]);
    assert_eq!(
        of(&preview, &known).stays,
        [
            "What's in the place of c now couldn't be kept, so it stays.",
            "AkashOS can't change d and e, so they stay.",
            "That version of b can't be read any more, so it stays.",
            "2 more files stay too.",
            "Not kept: tides.bin, because it's over 100 MB.",
        ]
    );
}

#[test]
fn what_no_version_holds_is_said_with_how_to_get_it_again() {
    use NotSavedWhy::{Busy, Cache, Changing, Packages, Special, TooLarge, Unreadable};
    for (files, said) in [
        (
            vec![("node_modules", Packages)],
            "Not kept: node_modules. Installing brings it back.",
        ),
        (
            vec![("web/node_modules", Packages), ("node_modules", Packages)],
            "Not kept: web/node_modules and node_modules. Installing brings them back.",
        ),
        (
            vec![("target", Cache)],
            "Not kept: target. Building makes it again.",
        ),
        (
            vec![("a", TooLarge), ("b", TooLarge)],
            "Not kept: a and b, because they're over 100 MB.",
        ),
        (
            vec![("a", Unreadable)],
            "Not kept: a, because AkashOS can't read it.",
        ),
        (
            vec![("a", Special)],
            "Not kept: a, because it isn't an ordinary file.",
        ),
        (vec![("a", Busy)], "Not kept: a, because Git was using it."),
        (
            vec![("a.log", Changing)],
            "a.log never stopped changing, so it may not come back whole.",
        ),
    ] {
        assert_eq!(not_kept(&missing(&files), files.len() as u64), [said]);
    }
    let files = missing(&[("a", Special)]);
    assert_eq!(not_kept(&files, 1_201)[1], "1,200 more files aren't kept.");
}

#[test]
fn afterwards_it_names_what_stayed_as_it_was() {
    use RestoreSkippedWhy::{Changed, Failed};
    let after = |files: u64, skipped: &[(&str, RestoreSkippedWhy)]| {
        let restored = Restored {
            undo: CheckpointId("undo".into()),
            files,
            skipped: blocked(skipped),
            skipped_count: skipped.len() as u64,
        };
        super::after(&restored, "harbour is as it was at 09:04")
    };
    let said = |text: &str, wrong| (text.to_owned(), wrong);
    assert_eq!(after(3, &[]), said("harbour is as it was at 09:04.", false));
    assert_eq!(
        after(3, &[("a.rs", Changed)]),
        said(
            "harbour is as it was at 09:04, except a.rs. It changed just now.",
            false
        )
    );
    assert_eq!(
        after(3, &[("a.rs", Changed), ("b.rs", Failed)]),
        said(
            "harbour is as it was at 09:04, except a.rs and b.rs.",
            false
        )
    );
    assert_eq!(
        after(0, &[("a.rs", Changed)]),
        said("a.rs changed just now, so nothing was put back.", true)
    );
}

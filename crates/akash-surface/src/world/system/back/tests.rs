use akash_proto::{Covers, RestoreSkipped, RestoreSkippedWhy};

use super::*;

const HOUR: i64 = 3_600_000;
const DAY: i64 = 24 * HOUR;
/// Wednesday 23 December 2026, 14:00, an hour ahead of Greenwich.
const CLOCK: Clock = Clock {
    now_ms: 20_810 * DAY + 13 * HOUR,
    offset_min: 60,
};
const MORNING: i64 = CLOCK.now_ms - 5 * HOUR;

fn id(name: &str) -> CheckpointId {
    CheckpointId(name.into())
}

fn wish(to: &str, seen: &str, scope: RestoreScope) -> RestoreProject {
    RestoreProject {
        project_id: ProjectId("harbour".into()),
        to: id(to),
        scope,
        seen: id(seen),
    }
}

fn deed(to: &str, seen: &str, scope: RestoreScope) -> Deed {
    let wish = wish(to, seen, scope);
    Deed::GoBack {
        project: wish.project_id,
        to: wish.to,
        scope: wish.scope,
        seen: wish.seen,
    }
}

fn restored(undo: &str, files: u64) -> Restored {
    Restored {
        undo: id(undo),
        files,
        skipped: Vec::new(),
        skipped_count: 0,
    }
}

/// Goes back, and gives what is said then.
fn go(went: &mut Vec<Went>, wish: RestoreProject, restored: Restored, had_commits: bool) -> Said {
    let did = Did {
        kind: kind(went, &wish),
        wish,
        restored,
        to_ms: MORNING,
        had_commits,
    };
    did.remember(went);
    did.told("harbour", &CLOCK)
}

#[test]
fn going_back_can_be_undone_and_brought_back() {
    let mut went = Vec::new();
    let files = RestoreScope::Files;
    let there = go(
        &mut went,
        wish("morning", "looked", files.clone()),
        restored("before", 3),
        false,
    );
    assert_eq!(there.text, "harbour is as it was at 09:00.");
    assert_eq!(there.undo, Some(deed("before", "morning", files.clone())));
    assert_eq!(there.more, []);

    let back = go(
        &mut went,
        wish("before", "morning", files.clone()),
        restored("morning-2", 3),
        false,
    );
    assert_eq!(back.text, "Going back to 09:00 is undone.");
    let again = deed("morning", "before", files.clone());
    assert_eq!(back.more, [("Bring it back".to_owned(), again)]);
    assert_eq!((back.undo, went.len()), (None, 0));

    let there = go(
        &mut went,
        wish("morning", "before", files.clone()),
        restored("before-2", 3),
        false,
    );
    assert_eq!(there.text, "harbour is as it was at 09:00.");
    assert_eq!(there.undo, Some(deed("before-2", "morning", files)));
}

#[test]
fn commits_stay_until_someone_takes_them_back_as_well() {
    let (files, all) = (RestoreScope::Files, RestoreScope::FilesAndHistory);
    let mut went = Vec::new();
    let there = go(
        &mut went,
        wish("morning", "looked", files),
        restored("before", 3),
        true,
    );
    // The commits are still like right before, so that is what may be changed.
    let commits = deed("morning", "before", all.clone());
    let offer = ("Take the commits back too".to_owned(), commits);
    assert_eq!(there.more, [offer]);

    let commits = go(
        &mut went,
        wish("morning", "before", all.clone()),
        restored("files", 2),
        true,
    );
    assert_eq!(
        commits.text,
        "harbour is as it was at 09:00, commits included."
    );
    assert_eq!((commits.more.len(), went.len()), (0, 2));
    assert_eq!(commits.undo, Some(deed("files", "morning", all.clone())));

    let undone = go(
        &mut went,
        wish("files", "morning", all),
        restored("morning-2", 2),
        false,
    );
    assert_eq!(undone.text, "The commits are back.");
    assert_eq!(went.len(), 1);
}

#[test]
fn what_stayed_is_named_and_its_commits_are_not_taken_back_silently() {
    let mut went = Vec::new();
    let changed = RestoreSkipped {
        path: "a.rs".into(),
        why: RestoreSkippedWhy::Changed,
    };
    let partly = Restored {
        skipped: vec![changed],
        skipped_count: 1,
        ..restored("before", 3)
    };
    let look = || wish("morning", "looked", RestoreScope::Files);
    let said = go(&mut went, look(), partly.clone(), true);
    assert_eq!((said.more.len(), said.undo.is_some()), (0, true));

    // Nothing happened, so there is nothing to undo. What was changed is saved by now.
    went.clear();
    let nothing = Restored { files: 0, ..partly };
    let said = go(&mut went, look(), nothing, true);
    assert_eq!(said.text, "a.rs changed just now, so nothing was put back.");
    let again = deed("morning", "before", RestoreScope::Files);
    assert_eq!(said.more, [("Try again".to_owned(), again)]);
    assert_eq!((said.wrong, said.undo, went.len()), (true, None, 0));
}

#[test]
fn keeping_says_when_there_was_nothing_new_to_keep() {
    let version = |name: &str| Checkpoint {
        id: id(name),
        at_ms: MORNING,
        note: "Saved by you".into(),
        covers: Covers::Project {
            files: 3,
            bytes: 9,
            not_saved: Vec::new(),
            not_saved_count: 0,
        },
        by_hand: false,
        by_look: false,
        older_gone: false,
        interrupted: None,
    };
    let kept = |saved: &str| kept("harbour", &version(saved), &[version("morning")], &CLOCK).text;
    assert_eq!(kept("noon"), "You kept harbour as it is.");
    assert_eq!(kept("morning"), "harbour hasn't changed since 09:00.");
}

#[test]
fn the_key_names_the_version_and_the_button_that_undo_it() {
    assert_eq!(
        way_back("harbour", &CLOCK, MORNING),
        "Open the earlier versions of harbour and press Put harbour back to 09:00."
    );
    assert_eq!(
        way_back("harbour", &CLOCK, 0),
        "Open the earlier versions of harbour to choose a version."
    );
    let how = |keep| by_hand("harbour", &CLOCK, MORNING - DAY, keep);
    assert_eq!(
        how(true),
        "Open the earlier versions of harbour and let the one from yesterday at 09:00 go."
    );
    assert_eq!(
        how(false),
        "Open the earlier versions of harbour and keep the one from yesterday at 09:00."
    );
}

#[test]
fn a_refused_going_back_can_be_tried_again_unless_the_version_is_gone() {
    let refused = |status| Refused {
        status: Some(status),
        message: "The terminal in harbour is still open.".into(),
        body: String::new(),
    };
    let look = || wish("morning", "looked", RestoreScope::Files);
    let again = deed("morning", "looked", RestoreScope::Files);
    let said = failed(refused(409), look());
    assert_eq!(said.more, [("Try again".to_owned(), again)]);
    assert_eq!(failed(refused(404), look()).more, []);
}

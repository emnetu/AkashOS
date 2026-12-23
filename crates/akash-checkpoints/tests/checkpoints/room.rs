//! What stays, and what goes when room is needed.

use std::{
    cell::Cell,
    fs, thread,
    time::{Duration, Instant},
};

use akash_checkpoints::{Checkpoints, Error, Limits};
use akash_proto::{CheckpointId, RestoreScope};

use crate::{
    Folder, data,
    machine::{Machine, NOW},
    noise,
    restore::damage,
};

const LOOKED: &str = "When you looked at earlier versions";

impl Folder {
    fn by_hand(&self, checkpoints: &Checkpoints) -> CheckpointId {
        let saved = checkpoints.save_by_hand(&*self.project, "Saved by you");
        saved.unwrap().id
    }

    fn save_as(&self, checkpoints: &Checkpoints, note: &str) -> CheckpointId {
        checkpoints.save(&*self.project, note).unwrap().id
    }

    fn look_at(&self, checkpoints: &Checkpoints, to: &CheckpointId) -> CheckpointId {
        let shown = checkpoints.preview(&*self.project, to, &RestoreScope::Files);
        shown.unwrap().seen
    }

    fn stay(&self, checkpoints: &Checkpoints, id: &CheckpointId, stays: bool) {
        checkpoints.stay(&*self.project, id, stays).unwrap();
    }

    /// The newest first, each with a mark when it is by hand or by a look.
    fn all(&self, checkpoints: &Checkpoints) -> Vec<(CheckpointId, String, &'static str)> {
        let all = checkpoints.list(&*self.project).unwrap().into_iter();
        all.map(|one| {
            let mark = match (one.by_hand, one.by_look) {
                (true, false) => "by hand",
                (false, true) => "by look",
                (false, false) => "",
                (true, true) => "both",
            };
            (one.id, one.note, mark)
        })
        .collect()
    }
}

#[test]
fn what_a_person_keeps_is_known_as_that() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    let line = |id: &CheckpointId, note: &str, mark| (id.clone(), note.to_owned(), mark);

    folder.write("file", "first");
    let opened = folder.save_as(&checkpoints, "Before a terminal opened");
    let first = folder.by_hand(&checkpoints);
    assert_eq!(folder.by_hand(&checkpoints), first);
    assert_eq!(folder.save_as(&checkpoints, "Later"), first);
    let mut lines = vec![
        line(&first, "Saved by you", "by hand"),
        line(&opened, "Before a terminal opened", ""),
    ];
    assert_eq!(folder.all(&checkpoints), lines);

    // A look that they want to keep under the name they know.
    folder.write("file", "second");
    let second = folder.look_at(&checkpoints, &opened);
    lines.insert(0, line(&second, LOOKED, "by look"));
    assert_eq!(folder.all(&checkpoints), lines);
    assert_eq!(folder.by_hand(&checkpoints), second);
    lines[0] = line(&second, "Saved by you", "by hand");
    assert_eq!(folder.all(&checkpoints), lines);

    // One they keep without a new name.
    folder.write("file", "third");
    let third = folder.look_at(&checkpoints, &opened);
    folder.stay(&checkpoints, &third, true);
    assert_eq!(folder.save_as(&checkpoints, "Later"), third);
    lines.insert(0, line(&third, LOOKED, "by hand"));
    assert_eq!(folder.all(&checkpoints), lines);

    // And one that they keep in the moment in which it would get another name.
    folder.write("a", "small");
    folder.write("b", noise(20 << 20));
    let fourth = folder.look_at(&checkpoints, &opened);
    let later = thread::scope(|scope| {
        let later = scope.spawn(|| folder.save_as(&checkpoints, "Later"));
        while !checkpoints.works().borrow().iter().any(|it| it.files > 0) {
            assert!(!later.is_finished());
            thread::yield_now();
        }
        folder.stay(&checkpoints, &fourth, true);
        assert!(!later.is_finished());
        later.join().unwrap()
    });
    lines.insert(0, line(&fourth, LOOKED, "by hand"));
    lines.insert(0, line(&later, "Later", ""));
    assert_eq!(folder.all(&checkpoints), lines);

    folder.stay(&checkpoints, &second, false);
    lines[3].2 = "";
    drop(checkpoints);
    let checkpoints = Checkpoints::new(machine);
    assert_eq!(folder.all(&checkpoints), lines);
}

/// How many the store has, needed or not.
fn pieces(machine: &Machine, folder: &Folder) -> usize {
    let count = Cell::new(0);
    let hit = |_| {
        count.set(count.get() + 1);
        false
    };
    damage(machine, folder, hit);
    count.get()
}

/// Files that take 128 KiB each, all of them different.
fn different(count: usize) -> Vec<Vec<u8>> {
    let noise = noise(count * 100_000);
    noise.chunks(100_000).map(Vec::from).collect()
}

/// Everything goes that may.
const NOTHING: Limits = Limits {
    bytes: 0,
    wholes: 0,
    files: 0,
};

#[test]
fn the_oldest_go_when_there_is_too_much() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    checkpoints.limit(Limits {
        bytes: 1 << 20,
        ..Limits::default()
    });
    let contents = different(40);
    let mut saved = Vec::new();
    for (n, contents) in contents.iter().enumerate() {
        folder.write("file", contents);
        saved.push(folder.save_as(&checkpoints, &n.to_string()));
        let list = checkpoints.list(&*folder.project).unwrap();
        // The eighth is too much, and then there is room for one more.
        let stay = if n < 7 { n + 1 } else { 7 };
        let ids: Vec<_> = list.iter().map(|one| one.id.clone()).collect();
        assert!(ids.iter().eq(saved.iter().rev().take(stay)));
        for (at, one) in list.iter().enumerate() {
            assert_eq!(one.older_gone, n >= 7 && at == 6, "{n}, {at}");
        }
    }
    for (n, id) in saved.iter().enumerate() {
        let version = checkpoints.version(id, "file");
        match n < 33 {
            true => assert!(matches!(version, Err(Error::Gone))),
            false => assert!(data(version.unwrap()).as_ref() == Some(&contents[n])),
        }
    }
    // All forty would need five.
    assert!(machine.disk().len() < 4 << 20);

    // Another limit counts from the next one on.
    checkpoints.limit(Limits {
        wholes: 2,
        ..Limits::default()
    });
    folder.write("file", "last");
    folder.save_as(&checkpoints, "Last");
    assert_eq!(folder.all(&checkpoints).len(), 3);
}

#[test]
fn what_someone_still_needs_stays() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    let contents = different(9);
    let save = |n: usize| {
        folder.write("file", &contents[n]);
        folder.save_as(&checkpoints, &n.to_string())
    };
    let ids = |checkpoints: &Checkpoints| {
        let all = folder.all(checkpoints).into_iter();
        all.map(|(id, ..)| id).collect::<Vec<_>>()
    };

    let mut saved: Vec<_> = (0..4).map(save).collect();
    folder.stay(&checkpoints, &saved[1], true);
    let single = folder.keep(&checkpoints, &["file"]).unwrap();
    // This one looks at the first and leaves the present state behind.
    folder.write("file", &contents[4]);
    let seen = folder.look_at(&checkpoints, &saved[0]);
    checkpoints.limit(NOTHING);
    saved.push(save(5));
    let mut left = vec![&saved[4], &seen, &saved[1], &saved[0]];
    assert!(ids(&checkpoints).iter().eq(left.clone()));

    // Going back needs both of them, and so does undoing it.
    let scope = RestoreScope::Files;
    let undo = checkpoints.restore(&*folder.project, &saved[0], &saved[4], &scope);
    let undo = undo.unwrap().undo;
    assert_eq!(undo, saved[4]);
    let next = save(6);
    left[1] = &undo;
    left[0] = &next;
    assert!(ids(&checkpoints).iter().eq(left));

    // Nobody goes back after the next start.
    drop(checkpoints);
    let checkpoints = Checkpoints::new(machine);
    checkpoints.limit(NOTHING);
    folder.stay(&checkpoints, &saved[1], false);
    let single_too = folder.keep(&checkpoints, &["file"]).unwrap();
    folder.write("file", &contents[7]);
    let last = folder.save_as(&checkpoints, "7");
    assert_eq!(ids(&checkpoints), std::slice::from_ref(&last));
    for gone in [&single, &single_too, &saved[1], &undo] {
        assert!(matches!(
            checkpoints.version(gone, "file"),
            Err(Error::Gone)
        ));
    }

    // The newest of all of it stays, also when a file was kept after that.
    let single = folder.keep(&checkpoints, &["file"]).unwrap();
    assert_eq!(folder.save_as(&checkpoints, "8"), last);
    assert_eq!(ids(&checkpoints), [single, last]);
}

#[test]
fn there_is_a_way_back_after_everything_changed() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    checkpoints.limit(Limits {
        bytes: 1 << 20,
        ..Limits::default()
    });
    let contents = different(24);
    for (n, contents) in contents.iter().enumerate() {
        folder.write(&format!("folder/{n}"), contents);
    }
    let all = folder.save_as(&checkpoints, "All of it");
    fs::remove_dir_all(folder.at("folder")).unwrap();
    for (n, contents) in contents.iter().enumerate().take(9) {
        folder.write(&format!("new/{n}"), &contents[..50_000]);
        folder.save_as(&checkpoints, "After that");
    }
    for (n, contents) in contents.iter().enumerate() {
        let version = checkpoints.version(&all, &format!("folder/{n}"));
        assert!(data(version.unwrap()).as_ref() == Some(contents));
    }

    machine.set_now_ms(NOW + 8 * 24 * 60 * 60 * 1_000);
    folder.write("new/later", &contents[9][..50_000]);
    folder.save_as(&checkpoints, "A week later");
    assert!(matches!(
        checkpoints.version(&all, "folder/0"),
        Err(Error::Gone)
    ));
    let list = checkpoints.list(&*folder.project).unwrap();
    assert_eq!(list.len(), 10);
    assert!(list[9].older_gone);
}

#[test]
fn a_power_cut_while_making_room_leaves_only_whole_versions() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    let mut contents = different(3);
    for (n, contents) in contents.iter().enumerate() {
        folder.write("file", contents);
        folder.write(&format!("folder/{n}"), &contents[..3_000]);
        folder.save_as(&checkpoints, &n.to_string());
    }
    folder.keep(&checkpoints, &["file"]).unwrap();
    drop(checkpoints);
    contents.push(b"the last".to_vec());

    let mut steps = 0;
    loop {
        // Every time from the same disk, with room for only one.
        let machine = machine.without_power().remove(0);
        let checkpoints = Checkpoints::new(machine.clone());
        checkpoints.list(&*folder.project).unwrap();
        checkpoints.limit(NOTHING);
        folder.write("file", &contents[3]);
        machine.cut_the_power_at(steps);
        folder.save_as(&checkpoints, "3");
        assert_eq!(folder.all(&checkpoints).len(), 1);
        let survivors = machine.survivors();
        if survivors.is_empty() {
            break;
        }
        steps += 1;
        // Each of them has something else on its disk. Three are enough at a time.
        for survivor in survivors.iter().skip(steps % 3).step_by(3) {
            let checkpoints = Checkpoints::new(survivor.clone());
            let all = folder.all(&checkpoints);
            assert!(all.iter().any(|(_, note, _)| note != "Before a test"));
            for (id, note, _) in all {
                let version = |path: &str| data(checkpoints.version(&id, path).unwrap());
                // The one of a single file has no number.
                let Ok(n) = note.parse::<usize>() else {
                    assert!(version("file").as_ref() == Some(&contents[2]));
                    continue;
                };
                assert!(version("file").as_ref() == Some(&contents[n]));
                for (n, contents) in contents.iter().enumerate().take(n.min(2) + 1) {
                    let small = version(&format!("folder/{n}"));
                    assert!(small.as_deref() == Some(&contents[..3_000]));
                }
            }
        }
        // What it left behind goes the next time.
        let survivor = &survivors[steps % survivors.len()];
        let checkpoints = Checkpoints::new(survivor.clone());
        checkpoints.limit(NOTHING);
        folder.write("file", format!("after step {steps}"));
        folder.save_as(&checkpoints, "After that");
        assert_eq!(folder.all(&checkpoints).len(), 1);
        drop(checkpoints);
        // Four files and two lists.
        assert_eq!(pieces(survivor, &folder), 6);
    }
    assert!(steps > 10, "{steps}");
}

#[test]
fn a_damaged_list_keeps_nothing_else_from_going() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    folder.write("folder/file", "first");
    let first = folder.by_hand(&checkpoints);
    for contents in different(3) {
        folder.write("folder/file", contents);
        folder.save_as(&checkpoints, "Later");
    }
    drop(checkpoints);
    // All of them, so also those of the one that stays.
    assert!(damage(&machine, &folder, |len| len < 1_000 && len != 5) > 4);
    let checkpoints = Checkpoints::new(machine);
    checkpoints.limit(NOTHING);
    folder.write("folder/file", "last");
    let last = folder.save_as(&checkpoints, "Last");
    let all = folder.all(&checkpoints).into_iter().map(|(id, ..)| id);
    assert!(all.eq([last.clone(), first]));
    let version = checkpoints.version(&last, "folder/file").unwrap();
    assert_eq!(data(version).unwrap(), b"last");
}

#[test]
fn a_file_saved_while_room_is_made_stays_whole() {
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    checkpoints.limit(Limits {
        bytes: 0,
        wholes: 0,
        files: 1_000_000,
    });
    let contents = different(4);
    let done = thread::scope(|scope| {
        // Whatever goes is just what the editor keeps again.
        let editor = scope.spawn(|| {
            let mut kept = Vec::new();
            for n in 0..150 {
                folder.write("edited", &contents[n % 4]);
                kept.push((n % 4, folder.keep(&checkpoints, &["edited"]).unwrap()));
            }
            kept
        });
        let mut n = 0;
        while !editor.is_finished() {
            n += 1;
            folder.write("file", &contents[n % 4]);
            folder.save_as(&checkpoints, "Meanwhile");
        }
        editor.join().unwrap()
    });
    let mut left = 0;
    for (n, id) in done {
        match checkpoints.version(&id, "edited") {
            Err(Error::Gone) => {}
            version => {
                left += 1;
                assert!(data(version.unwrap()).as_ref() == Some(&contents[n]));
            }
        }
    }
    assert!(left > 0);
}

#[test]
fn what_an_editor_keeps_is_limited_too() {
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    checkpoints.limit(Limits {
        files: 8,
        ..Limits::default()
    });
    for n in 0..40 {
        folder.save(&checkpoints, "file", &n.to_string());
    }
    // Nobody waited for it, so it can still go on.
    let start = Instant::now();
    while folder.all(&checkpoints).len() > 9 {
        assert!(start.elapsed() < Duration::from_secs(20));
        thread::sleep(Duration::from_millis(5));
        folder.save(&checkpoints, "file", &format!("{:?}", start.elapsed()));
    }
    assert!(folder.all(&checkpoints).len() >= 7);
    assert!(folder.before(&checkpoints, "file").is_some());
}

#[test]
fn a_look_that_goes_is_not_missed() {
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    let older_gone = |checkpoints: &Checkpoints| {
        let list = checkpoints.list(&*folder.project).unwrap().into_iter();
        list.map(|one| (one.note, one.older_gone))
            .collect::<Vec<_>>()
    };
    folder.write("file", "first");
    let first = folder.by_hand(&checkpoints);
    folder.write("file", "second");
    folder.look_at(&checkpoints, &first);
    folder.write("file", "third");
    folder.look_at(&checkpoints, &first);
    folder.write("file", "fourth");
    checkpoints.limit(NOTHING);
    folder.save_as(&checkpoints, "Fourth");
    folder.look_at(&checkpoints, &first);
    let line = |note: &str, gone| (note.to_owned(), gone);
    let mut lines = vec![
        line("Fourth", false),
        line(LOOKED, false),
        line("Saved by you", false),
    ];
    assert_eq!(older_gone(&checkpoints), lines);

    folder.write("file", "fifth");
    folder.save_as(&checkpoints, "Fifth");
    folder.write("file", "sixth");
    folder.save_as(&checkpoints, "Sixth");
    lines[0] = line("Sixth", true);
    lines[1] = line("Fourth", false);
    assert_eq!(older_gone(&checkpoints), lines);

    // An older one that goes later says nothing about those after it.
    folder.stay(&checkpoints, &first, false);
    let fourth = folder.all(&checkpoints).swap_remove(1).0;
    folder.look_at(&checkpoints, &fourth);
    folder.write("file", "seventh");
    folder.save_as(&checkpoints, "Seventh");
    lines.insert(0, line("Seventh", false));
    lines.pop();
    assert_eq!(older_gone(&checkpoints), lines);
}

#[test]
fn a_version_kept_just_before_it_goes_stays() {
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    checkpoints.limit(NOTHING);
    folder.write("file", "0");
    folder.save_as(&checkpoints, "0");
    let kept = thread::scope(|scope| {
        let saver = scope.spawn(|| {
            for n in 1..60 {
                folder.write("file", n.to_string());
                folder.save_as(&checkpoints, &n.to_string());
            }
        });
        let mut kept = Vec::new();
        while !saver.is_finished() {
            let newest = folder.all(&checkpoints).swap_remove(0);
            let stays = checkpoints.stay(&*folder.project, &newest.0, true);
            if stays.is_ok() && !kept.contains(&(newest.0.clone(), newest.1.clone())) {
                kept.push((newest.0, newest.1));
            }
        }
        kept
    });
    assert!(kept.len() > 10, "{}", kept.len());
    let all = folder.all(&checkpoints);
    for (id, note) in kept {
        assert!(
            all.contains(&(id.clone(), note.clone(), "by hand")),
            "{note}"
        );
        let version = checkpoints.version(&id, "file").unwrap();
        assert_eq!(data(version).unwrap(), note.as_bytes());
    }
}

#[test]
fn a_large_one_goes_before_small_ones_that_are_older() {
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    checkpoints.limit(Limits {
        bytes: 1 << 20,
        ..Limits::default()
    });
    let contents = different(30);
    let (small, rest) = contents.split_at(2);
    let (large, later) = rest.split_at(8);
    for contents in small {
        folder.write("file", &contents[..3_000]);
        folder.save_as(&checkpoints, "Small");
    }
    for (n, contents) in large.iter().enumerate() {
        folder.write(&format!("built/{n}"), contents);
    }
    folder.save_as(&checkpoints, "Large");
    fs::remove_dir_all(folder.at("built")).unwrap();
    for contents in later {
        folder.write("file", contents);
        folder.save_as(&checkpoints, "Later");
    }
    let list = checkpoints.list(&*folder.project).unwrap();
    let notes: Vec<_> = list.iter().map(|one| &*one.note).collect();
    assert!(!notes.contains(&"Large"));
    assert!(notes.ends_with(&["Later", "Small", "Small"]), "{notes:?}");
    let missed = list.iter().rposition(|one| one.older_gone);
    assert_eq!(missed, Some(list.len() - 3));
    assert_eq!(list.iter().filter(|one| one.older_gone).count(), 1);
}

#[test]
fn an_interrupted_going_back_keeps_both_ends() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    folder.write("file", "first");
    let first = folder.save_as(&checkpoints, "First");
    folder.write("file", "second");
    let seen = folder.look_at(&checkpoints, &first);
    let path = folder.at("file");
    machine.cut_the_power_when(move || fs::read(&path).unwrap() == b"first");
    let scope = RestoreScope::Files;
    let back = checkpoints.restore(&*folder.project, &first, &seen, &scope);
    back.unwrap();

    let checkpoints = Checkpoints::new(machine.survivors().remove(0));
    checkpoints.limit(NOTHING);
    let save = |contents: &str| {
        folder.write("file", contents);
        folder.save_as(&checkpoints, contents)
    };
    let ids = || {
        let all = folder.all(&checkpoints).into_iter();
        all.map(|(id, ..)| id).collect::<Vec<_>>()
    };
    save("third");
    let fourth = save("fourth");
    assert_eq!(ids(), [fourth, seen, first]);
    checkpoints.dismiss(&*folder.project).unwrap();
    assert_eq!(ids().len(), 3);
    let last = save("fifth");
    assert_eq!(ids(), [last]);
}

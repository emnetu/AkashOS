//! What stays, and what goes when room is needed.

use std::{fs, thread};

use akash_checkpoints::{Checkpoints, Error, Limits};
use akash_proto::{CheckpointId, RestoreScope};

use crate::{Folder, data, machine::NOW, noise};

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
    let mut most = 0;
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
        if n == 10 {
            most = machine.disk().len();
        }
    }
    for (n, id) in saved.iter().enumerate() {
        let version = checkpoints.version(id, "file");
        match n < 33 {
            true => assert!(matches!(version, Err(Error::Gone))),
            false => assert!(data(version.unwrap()).as_ref() == Some(&contents[n])),
        }
    }
    assert!(machine.disk().len() <= most);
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
    assert_eq!(ids(&checkpoints), [last]);
    for gone in [&single, &single_too, &saved[1], &undo] {
        assert!(matches!(
            checkpoints.version(gone, "file"),
            Err(Error::Gone)
        ));
    }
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

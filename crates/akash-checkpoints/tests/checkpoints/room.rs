//! What stays, and what goes when room is needed.

use std::thread;

use akash_checkpoints::Checkpoints;
use akash_proto::{CheckpointId, RestoreScope};

use crate::{Folder, noise};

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

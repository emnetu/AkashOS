//! How far the work on a whole project is.

use std::{
    fs,
    sync::mpsc::{channel, sync_channel},
    thread,
};

use akash_checkpoints::{Checkpoints, Error, Work};
use akash_proto::{
    CheckpointDoing::{self, GoingBack, Saving, Waiting},
    Covers,
    RestoreScope::Files,
};

use crate::{Folder, machine::Machine, noise, project::some_files};

impl Folder {
    /// What there is to see of the work before each change on the disk, and what comes of it.
    fn seen<T>(
        &self,
        (checkpoints, machine): (&Checkpoints, &Machine),
        work: impl FnOnce() -> T,
    ) -> (Vec<Work>, T) {
        let (tell, seen) = channel();
        let mut works = checkpoints.works();
        machine.cut_the_power_when(move || {
            tell.send(works.borrow_and_update().clone()).unwrap();
            false
        });
        let done = work();
        machine.cut_the_power_when(|| false);
        assert!(checkpoints.works().borrow().is_empty());
        let one = |works: Vec<Work>| {
            assert_eq!(works.len(), 1);
            assert_eq!(works[0].project, self.project.identity());
            works[0].clone()
        };
        (seen.iter().map(one).collect(), done)
    }
}

fn steps(seen: &[Work]) -> Vec<CheckpointDoing> {
    let mut steps: Vec<_> = seen.iter().map(|work| work.doing.clone()).collect();
    steps.dedup();
    steps
}

fn how_far(work: &Work) -> (Option<u64>, u64, u8) {
    (work.of, work.files, work.percent())
}

#[test]
fn saving_counts_first_and_then_says_how_far_it_is() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    folder.write_all(&some_files());
    for (name, data) in ["a", "b", "c"].iter().zip(noise(18 << 20).chunks(6 << 20)) {
        folder.write(name, data);
    }
    // None of this is saved, so none of it counts.
    let tag = "Signature: 8a477f597d28d172789f06886806bc55";
    for path in [".git/index.lock", "node_modules/x/y", "z/CACHEDIR.TAG"] {
        folder.write(path, tag);
    }
    let film = fs::File::create(folder.at("film.mp4")).unwrap();
    film.set_len((100 << 20) + 1).unwrap();

    let on = (&checkpoints, &*machine);
    let (seen, saved) = folder.seen(on, || folder.save_all(&checkpoints));
    let Covers::Project { files, .. } = saved.covers else {
        panic!("{saved:?}");
    };
    assert_eq!(steps(&seen), [Waiting, Saving]);
    let far: Vec<_> = seen.iter().map(how_far).collect();
    assert!(far.is_sorted(), "{far:?}");
    assert!(far.iter().all(|(of, ..)| of.is_none_or(|of| of == files)));
    assert!(far.iter().any(|(.., percent)| (1..95).contains(percent)));
    assert_eq!(far.last(), Some(&(Some(files), files, 99)));

    // The next time, it knows from the start how many there are about.
    folder.write("a", noise(1 << 20));
    folder.write("one more", "x");
    let (seen, _) = folder.seen(on, || folder.save_all(&checkpoints));
    assert_eq!(steps(&seen), [Saving]);
    let last = seen.last().map(how_far).unwrap();
    assert_eq!((last.0, last.1), (Some(files + 1), files + 1));
}

#[test]
fn going_back_says_how_far_it_is() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    folder.write_all(&some_files());
    let first = folder.save_all(&checkpoints);
    fs::remove_dir_all(folder.at("src")).unwrap();
    folder.write("out.log", "changed");
    folder.write("since/then", "new");
    let (on, to) = ((&checkpoints, &*machine), &first.id);
    let look = || checkpoints.preview(&*folder.project, to, &Files);
    let (seen, shown) = folder.seen(on, look);
    assert_eq!(steps(&seen), [Saving]);

    let shown = shown.unwrap().seen;
    let restore = || checkpoints.restore(&*folder.project, to, &shown, &Files);
    let (seen, done) = folder.seen(on, restore);
    let files = done.unwrap().files;
    assert_eq!(files, 5);
    assert_eq!(steps(&seen), [Saving, GoingBack { to: to.clone() }]);
    let back = seen.iter().filter(|work| work.doing != Saving);
    let far: Vec<_> = back.map(how_far).collect();
    assert_eq!(far[0], (Some(files), 0, 0));
    assert_eq!(far[far.len() - 1], (Some(files), files, 99));
}

#[test]
fn nothing_goes_on_after_an_error() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    folder.write_all(&some_files());
    machine.fail_from(Some(5));
    let save = || checkpoints.save(&*folder.project, "Before a test");
    let (seen, saved) = folder.seen((&checkpoints, &*machine), save);
    assert!(matches!(saved, Err(Error::Full)), "{saved:?}");
    assert!(!seen.is_empty());
}

#[test]
fn whoever_waits_is_there_too() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    folder.write("a", "one");
    let doing = || {
        let works = checkpoints.works();
        let doing: Vec<_> = works.borrow().iter().map(|it| it.doing.clone()).collect();
        doing
    };
    let waiting = checkpoints.waiting(&*folder.project);
    assert_eq!(doing(), [Waiting]);
    drop(waiting);
    assert_eq!(doing(), []);

    folder.save_all(&checkpoints);
    folder.write("a", "two");
    let (busy, is_busy) = sync_channel(0);
    let (go_on, may_go_on) = channel::<()>();
    let mut first = true;
    machine.cut_the_power_when(move || {
        if std::mem::take(&mut first) {
            busy.send(()).unwrap();
            may_go_on.recv().unwrap();
        }
        false
    });
    thread::scope(|threads| {
        threads.spawn(|| folder.save_all(&checkpoints));
        is_busy.recv().unwrap();
        threads.spawn(|| folder.save_all(&checkpoints));
        while doing().len() < 2 {
            thread::yield_now();
        }
        assert_eq!(doing(), [Saving, Waiting]);
        go_on.send(()).unwrap();
    });
    assert_eq!(doing(), []);
}

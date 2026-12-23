//! Going back to a whole project.

use std::{
    collections::BTreeMap,
    env, fs,
    path::Path,
    process::{Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use akash_checkpoints::{Checkpoints, Error};
use akash_kernel::{Kernel, OnVolume, SharedKernel};
use akash_proto::{
    CheckpointId, Interrupted, RestoreList, RestorePreview, RestoreScope, RestoreSkipped,
    RestoreSkippedWhy, Restored,
};
use redb::{Builder, ReadableTable, TableDefinition};

use crate::{Folder, machine::Machine, noise, open, project::some_files};

use RestoreScope::{Files, FilesAndHistory};
use RestoreSkippedWhy::{Changed, Damaged, InTheWay};

/// All that is in a folder, with its mode. The path of a folder ends with `/`.
type Everything = BTreeMap<String, (u32, Vec<u8>)>;

fn mode(meta: &fs::Metadata) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o7777
    }
    #[cfg(not(unix))]
    u32::from(meta.permissions().readonly())
}

fn everything_in(folder: &Path) -> Everything {
    let mut all = Everything::new();
    let mut left = vec![(folder.to_owned(), String::new())];
    while let Some((folder, path)) = left.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            let path = format!("{path}{}", entry.file_name().display());
            let meta = entry.path().symlink_metadata().unwrap();
            if meta.is_dir() {
                all.insert(format!("{path}/"), (mode(&meta), Vec::new()));
                left.push((entry.path(), format!("{path}/")));
            } else if meta.is_symlink() {
                let to = fs::read_link(entry.path()).unwrap().into_os_string();
                all.insert(path, (0, to.into_encoded_bytes()));
            } else {
                all.insert(path, (mode(&meta), fs::read(entry.path()).unwrap()));
            }
        }
    }
    all
}

/// Named like something of ours, but nobody wrote that down.
const NOT_OURS: &str = ".akash-0123456789abcdef-5";

fn is_half_done(path: &str) -> bool {
    path.contains(".akash-") && !path.ends_with(NOT_OURS)
}

impl Folder {
    fn everything(&self) -> Everything {
        everything_in(&self.at(""))
    }

    /// What a process that dies while it writes a file leaves in this folder.
    fn leave_half_done(&self, folder: &str) {
        let recovery = self.kernel.recovery(self.project.identity()).unwrap();
        let draft = format!("{folder}{}-7", recovery.drafts());
        self.write(&draft, "half of it");
    }

    /// Turns the folder into this, whatever was there.
    fn put_all(&self, all: &Everything) {
        for entry in fs::read_dir(self.at("")).unwrap() {
            let path = entry.unwrap().path();
            match path.is_dir() {
                true => fs::remove_dir_all(path).unwrap(),
                false => fs::remove_file(path).unwrap(),
            }
        }
        for (path, (_, data)) in all {
            match path.strip_suffix('/') {
                Some(path) => fs::create_dir_all(self.at(path)).unwrap(),
                None => self.write(path, data),
            }
        }
    }

    fn look(
        &self,
        checkpoints: &Checkpoints,
        to: &CheckpointId,
        scope: &RestoreScope,
    ) -> RestorePreview {
        checkpoints.preview(&*self.project, to, scope).unwrap()
    }

    /// Looks first and then does exactly that.
    fn go_back(
        &self,
        checkpoints: &Checkpoints,
        to: &CheckpointId,
        scope: &RestoreScope,
    ) -> Restored {
        let mut before = self.everything();
        let shown = self.look(checkpoints, to, scope);
        before.retain(|path, _| !is_half_done(path));
        assert_same(&self.everything(), &before);
        let done = checkpoints
            .restore(&*self.project, to, &shown.seen, scope)
            .unwrap();
        let files = lists(&shown).map(|list| list.files);
        assert_eq!(done.files, files.iter().sum::<u64>(), "{shown:#?}");
        assert_eq!(done.skipped, shown.blocked);
        assert_eq!(done.undo, shown.seen);

        let left = self.look(checkpoints, to, scope);
        assert!(lists(&left).iter().all(|it| it.entries_count == 0));
        assert_eq!(left.blocked, shown.blocked);
        let list = checkpoints.list(&*self.project).unwrap();
        assert!(list.iter().all(|it| it.interrupted.is_none()));
        done
    }
}

fn lists(shown: &RestorePreview) -> [&RestoreList; 3] {
    [&shown.comes_back, &shown.changes_back, &shown.goes_away]
}

fn entries(list: &RestoreList) -> Vec<(&str, u64)> {
    assert_eq!(list.entries.len() as u64, list.entries_count);
    let entries = list.entries.iter();
    entries.map(|it| (&*it.path, it.files)).collect()
}

fn skipped(skipped: &[RestoreSkipped]) -> Vec<(&str, RestoreSkippedWhy)> {
    skipped.iter().map(|it| (&*it.path, it.why)).collect()
}

#[track_caller]
fn assert_same(now: &Everything, then: &Everything) {
    let paths = now.keys().chain(then.keys());
    let differ: Vec<_> = paths.filter(|it| now.get(*it) != then.get(*it)).collect();
    assert!(differ.is_empty(), "{differ:?}");
}

/// The same, but Git can have more objects than back then.
#[track_caller]
fn assert_same_history(now: &Everything, then: &Everything) {
    let mut now = now.clone();
    now.retain(|path, _| !path.starts_with(".git/objects/") || then.contains_key(path));
    assert_same(&now, then);
}

/// Git's folder from the first, and the rest from the second.
fn mixed(git: &Everything, files: &Everything) -> Everything {
    let git = git.iter().filter(|(path, _)| path.starts_with(".git/"));
    let files = files.iter().filter(|(path, _)| !path.starts_with(".git/"));
    git.chain(files)
        .map(|(path, it)| (path.clone(), it.clone()))
        .collect()
}

fn git(folder: &Folder, args: &str) -> String {
    let out = Command::new("git")
        .current_dir(folder.at(""))
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
        ])
        .args(args.split(' '))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", folder.dir.path().join("none"))
        // Otherwise asking changes the index.
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "git {args}: {said}");
    said.into_owned()
}

#[test]
fn everything_comes_back_after_the_worst_that_git_can_do() {
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    git(&folder, "init -q -b main");
    folder.write(".gitignore", ".env\n*.log\n");
    folder.write("src/main.rs", "one\r\n");
    git(&folder, "add -A");
    git(&folder, "commit -qm one");
    folder.write("src/main.rs", "two\n");
    git(&folder, "commit -qam two");
    git(&folder, "switch -qc other");
    folder.write("other.rs", "only on this branch");
    git(&folder, "add -A");
    git(&folder, "commit -qm other");
    git(&folder, "switch -q main");
    folder.write("src/main.rs", "in the stash");
    git(&folder, "stash -q");
    folder.write("src/main.rs", "not committed");
    folder.write("staged.rs", "staged");
    git(&folder, "add staged.rs");
    folder.write("staged.rs", "staged, and changed again");
    folder.write("untracked", "never added");
    folder.write(".env", "ignored and private");
    folder.write("build/out.log", "ignored");
    fs::create_dir(folder.at("build/empty")).unwrap();

    let ask = || {
        let log = git(&folder, "log --all --format=%H%d");
        let changes = git(&folder, "status --porcelain") + &git(&folder, "diff --cached");
        log + &changes + &git(&folder, "stash list --format=%H") + &git(&folder, "stash show -p")
    };
    let (then, said) = (folder.everything(), ask());
    let first = folder.save_all(&checkpoints);

    let forget = || {
        git(&folder, "stash drop -q");
        git(&folder, "branch -qD other");
        git(&folder, "reflog expire --expire=now --all");
        git(&folder, "gc -q --prune=now");
    };
    let ruin: [&dyn Fn(); 5] = [
        &|| drop(git(&folder, "reset -q --hard HEAD~1")),
        &|| drop(git(&folder, "clean -fdxq")),
        &forget,
        &|| folder.write(".env", "overwritten"),
        &|| fs::remove_dir_all(folder.at(".git")).unwrap(),
    ];
    for (at, one) in ruin.iter().enumerate() {
        for together in [false, true] {
            if together {
                ruin[..at].iter().for_each(|one| one());
            }
            one();
            let now = folder.everything();
            assert!(now != then);
            let back = folder.go_back(&checkpoints, &first.id, &FilesAndHistory);
            assert_same_history(&folder.everything(), &then);
            git(&folder, "fsck --full --strict");
            assert_eq!(ask(), said);

            // And back once more.
            folder.go_back(&checkpoints, &back.undo, &FilesAndHistory);
            assert_same_history(&folder.everything(), &now);
            folder.go_back(&checkpoints, &first.id, &FilesAndHistory);
        }
    }
}

#[test]
fn the_history_only_goes_back_when_asked_for() {
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    folder.write_all(&some_files());
    fs::create_dir(folder.at("empty")).unwrap();
    let then = folder.everything();
    let first = folder.save_all(&checkpoints);

    folder.write(".git/HEAD", "ref: refs/heads/other\n");
    folder.write(".git/objects/12/3456", "new");
    folder.write(".git/refs/heads/other", "123456");
    folder.write("src/run.rs", "fn main() { other() }");
    folder.write("new/deep/file", "new");
    folder.write("new/file", "new");
    fs::remove_file(folder.at(".env")).unwrap();
    fs::remove_dir(folder.at("empty")).unwrap();
    let now = folder.everything();

    let shown = folder.look(&checkpoints, &first.id, &Files);
    assert_eq!(entries(&shown.comes_back), [(".env", 1), ("empty/", 0)]);
    assert_eq!(entries(&shown.changes_back), [("src/run.rs", 1)]);
    assert_eq!(entries(&shown.goes_away), [("new/", 2)]);
    assert!(shown.history_changed && !shown.other_project);
    let back = folder.go_back(&checkpoints, &first.id, &Files);

    assert_same(&folder.everything(), &mixed(&now, &then));
    folder.go_back(&checkpoints, &back.undo, &Files);
    assert_same(&folder.everything(), &now);

    let shown = folder.look(&checkpoints, &first.id, &FilesAndHistory);
    assert_eq!(entries(&shown.comes_back), [(".env", 1), ("empty/", 0)]);
    let changes = [(".git/", 1), ("src/run.rs", 1)];
    assert_eq!(entries(&shown.changes_back), changes);
    assert_eq!(entries(&shown.goes_away), [(".git/", 1), ("new/", 2)]);
    folder.go_back(&checkpoints, &first.id, &FilesAndHistory);
    assert_same_history(&folder.everything(), &then);

    // Without any, nothing can be lost by bringing it back.
    fs::remove_dir_all(folder.at(".git")).unwrap();
    let shown = folder.look(&checkpoints, &first.id, &Files);
    assert_eq!(entries(&shown.comes_back), [(".git/", 2)]);
    folder.go_back(&checkpoints, &first.id, &Files);
    assert_same(&folder.everything(), &then);
}

/// Some places from the first and the others from the second, as a crash could leave them.
fn half_way(now: &Everything, wanted: &Everything, seed: usize) -> Everything {
    let mut half = Everything::new();
    let mut places: Vec<_> = now.keys().chain(wanted.keys()).collect();
    places.sort();
    places.dedup();
    for (at, path) in places.into_iter().enumerate() {
        // A file and a folder with the same name can't both be there.
        let place = if path.starts_with("place") { 7 } else { at };
        let side = match (place * 5 + seed * 3 + place * seed) % 4 < 2 {
            true => now,
            false => wanted,
        };
        if let Some(it) = side.get(path) {
            half.insert(path.clone(), it.clone());
        }
    }
    half
}

/// A restore that has begun, as the next start would find it.
fn begun(kernel: SharedKernel, folder: &Folder) -> Option<(CheckpointId, Interrupted)> {
    let checkpoints = Checkpoints::new(kernel);
    let list = checkpoints.list(&*folder.project).unwrap();
    let mut begun = list
        .into_iter()
        .filter_map(|it| Some((it.id, it.interrupted?)));
    let first = begun.next();
    assert_eq!(begun.next(), None);
    first
}

#[test]
fn going_back_can_be_finished_and_undone_after_a_crash() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    for path in ["a", "b/c", "b/d/e", "place", ".git/HEAD", ".git/refs/x"] {
        folder.write(path, format!("{path} back then"));
    }
    fs::create_dir(folder.at("empty")).unwrap();
    let then = folder.everything();
    let first = folder.save_all(&checkpoints);
    fs::remove_dir_all(folder.at("b")).unwrap();
    fs::remove_dir(folder.at("empty")).unwrap();
    fs::remove_file(folder.at("place")).unwrap();
    for path in [
        "a",
        "new/x",
        "new/y/z",
        "place/x",
        ".git/HEAD",
        ".git/refs/y",
        ".git/objects/12/34",
    ] {
        folder.write(path, format!("{path} now"));
    }
    let now = folder.everything();
    let seen = folder.look(&checkpoints, &first.id, &Files).seen;
    drop(checkpoints);
    // What the power can leave after the folder was changed for the first time.
    let cut_when_changed = |machine: &Arc<Machine>| {
        let (path, before) = (folder.at(""), folder.everything());
        machine.cut_the_power_when(move || everything_in(&path) != before);
    };

    for scope in [Files, FilesAndHistory] {
        let wanted = match scope {
            Files => mixed(&now, &then),
            _ => then.clone(),
        };
        let marker = Some((
            seen.clone(),
            Interrupted {
                to: first.id.clone(),
                scope: scope.clone(),
            },
        ));
        let machine = machine.without_power().remove(0);
        folder.put_all(&now);
        cut_when_changed(&machine);
        folder.go_back(&Checkpoints::new(machine.clone()), &first.id, &scope);
        let survivors = machine.survivors();
        assert_eq!(survivors.len(), 8);
        for survivor in &survivors {
            assert_eq!(begun(survivor.clone(), &folder), marker);
        }

        for (seed, survivor) in survivors.iter().enumerate() {
            let half = half_way(&now, &wanted, seed);
            for (to, wanted) in [(&first.id, &wanted), (&seen, &now)] {
                let machine = survivor.without_power().remove(0);
                folder.put_all(&half);
                folder.leave_half_done("");
                folder.leave_half_done(".git/objects/12/");
                folder.write(NOT_OURS, "someone's own");
                cut_when_changed(&machine);
                folder.go_back(&Checkpoints::new(machine.clone()), to, &scope);
                assert_same_history(&folder.everything(), wanted);
                // And when that is interrupted too, both ways are still open.
                let survivors = machine.survivors();
                assert_eq!(begun(survivors[seed].clone(), &folder), marker);
            }
        }
    }
}

/// Someone who only wants the files after that still has a Git folder that is half done.
#[test]
fn a_half_done_history_is_not_forgotten() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    let paths = ["a", ".git/HEAD", ".git/refs/x"];
    let write = |paths: &[&str], text| paths.iter().for_each(|path| folder.write(path, text));
    write(&paths, "back then");
    let then = folder.everything();
    let first = folder.save_all(&checkpoints);
    write(&paths, "now");
    let now = folder.everything();
    let seen = folder.look(&checkpoints, &first.id, &Files).seen;
    let cut_when_changed = |machine: &Arc<Machine>| {
        let (path, before) = (folder.at(""), folder.everything());
        machine.cut_the_power_when(move || everything_in(&path) != before);
    };
    cut_when_changed(&machine);
    folder.go_back(&checkpoints, &first.id, &FilesAndHistory);
    let machine = machine.survivors().remove(0);
    let marker = begun(machine.clone(), &folder);
    assert_eq!(marker.as_ref().unwrap().0, seen);

    folder.put_all(&now);
    write(&[".git/HEAD"], "back then");
    cut_when_changed(&machine);
    let checkpoints = Checkpoints::new(machine.clone());
    let shown = folder.look(&checkpoints, &first.id, &Files).seen;
    let done = checkpoints.restore(&*folder.project, &first.id, &shown, &Files);
    assert_eq!(done.unwrap().files, 1);
    drop(checkpoints);
    assert_eq!(begun(machine.survivors().remove(0), &folder), marker);
    assert_eq!(begun(machine.clone(), &folder), marker);

    for machine in machine.without_power() {
        let checkpoints = Checkpoints::new(machine.clone());
        checkpoints.dismiss(&*folder.project).unwrap();
        drop(checkpoints);
        assert_eq!(begun(machine, &folder), None);
    }

    let checkpoints = Checkpoints::new(machine);
    folder.go_back(&checkpoints, &seen, &FilesAndHistory);
    assert_same(&folder.everything(), &now);
    folder.go_back(&checkpoints, &first.id, &FilesAndHistory);
    assert_same(&folder.everything(), &then);
}

#[test]
fn only_what_was_left_half_done_is_cleared() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    folder.write("a", "back then");
    let first = folder.save_all(&checkpoints);
    folder.write("a", "now");
    let path = folder.at("a");
    machine.cut_the_power_when(move || fs::read(&path).unwrap() == b"back then");
    folder.go_back(&checkpoints, &first.id, &Files);
    let checkpoints = Checkpoints::new(machine.survivors().remove(0));

    // A name that was about to get another spelling, while something else has that one.
    let recovery = folder.kernel.recovery(folder.project.identity()).unwrap();
    let respelled = format!("{}=a", recovery.drafts());
    folder.write(&respelled, "respelled");
    folder.write(NOT_OURS, "someone's own");
    for inside in ["", "b/", ".git/objects/12/"] {
        folder.leave_half_done(inside);
    }
    checkpoints.dismiss(&*folder.project).unwrap();
    let files = |folder: &Folder| {
        let mut all = folder.everything();
        all.retain(|path, _| !path.ends_with('/'));
        all.into_keys().collect::<Vec<_>>()
    };
    let mut left = vec![NOT_OURS.into(), respelled, "a".into()];
    left.sort();
    assert_eq!(files(&folder), left);

    fs::remove_file(folder.at("a")).unwrap();
    folder.save_all(&checkpoints);
    assert_eq!(files(&folder), [NOT_OURS, "a"]);
    assert_eq!(fs::read(folder.at("a")).unwrap(), b"respelled");
    // Now nothing is left to look for.
    folder.leave_half_done("");
    folder.save_all(&checkpoints);
    assert_eq!(files(&folder).len(), 3);
}

#[test]
fn it_is_not_interrupted_while_it_goes_on() {
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    checkpoints.dismiss(&*folder.project).unwrap();
    let write = |text| (0..40).for_each(|i| folder.write(&i.to_string(), text));
    write("back then");
    let first = folder.save_all(&checkpoints);
    write("now");
    let seen = folder.look(&checkpoints, &first.id, &Files).seen;
    let restore = || checkpoints.restore(&*folder.project, &first.id, &seen, &Files);
    std::thread::scope(|threads| {
        let restore = threads.spawn(restore);
        while !restore.is_finished() {
            let list = checkpoints.list(&*folder.project).unwrap();
            assert!(list.iter().all(|it| it.interrupted.is_none()));
        }
        assert_eq!(restore.join().unwrap().unwrap().files, 40);
    });
}

#[test]
fn what_somebody_changes_meanwhile_stays() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    folder.write("changes back", "back then");
    folder.write("comes back", "back then");
    folder.write("turns", "back then");
    let first = folder.save_all(&checkpoints);
    folder.write("changes back", "it is now");
    folder.write("goes away", "it is now");
    fs::remove_file(folder.at("comes back")).unwrap();
    fs::remove_file(folder.at("turns")).unwrap();
    folder.write("turns/into", "it is now");
    let shown = folder.look(&checkpoints, &first.id, &Files);

    let paths = ["changes back", "comes back", "goes away", "turns/into"];
    let places = paths.map(|path| folder.at(path));
    // It writes nothing before all is saved, and changes nothing before it has written.
    machine.cut_the_power_when(move || {
        for place in &places {
            fs::write(place, "meanwhile").unwrap();
        }
        true
    });
    let done = checkpoints
        .restore(&*folder.project, &first.id, &shown.seen, &Files)
        .unwrap();
    let mut stay = paths.to_vec();
    stay.insert(3, "turns");
    let left: Vec<_> = stay.iter().map(|path| (*path, Changed)).collect();
    assert_eq!(skipped(&done.skipped), left);
    assert_eq!(done.files, 0);
    for path in paths {
        assert_eq!(fs::read(folder.at(path)).unwrap(), b"meanwhile");
    }
}

/// Files get their names many at a time, so someone else can take one of them before.
#[test]
fn a_name_that_somebody_takes_meanwhile_stays_theirs() {
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    for at in 0..600 {
        folder.write(&format!("many/{at:03}"), format!("{at} back then"));
    }
    folder.write("many/001", noise(4 << 20));
    let mut then = folder.everything();
    let first = folder.save_all(&checkpoints);
    fs::remove_dir_all(folder.at("many")).unwrap();
    let seen = folder.look(&checkpoints, &first.id, &Files).seen;
    let restore = || checkpoints.restore(&*folder.project, &first.id, &seen, &Files);
    let done = thread::scope(|threads| {
        let restore = threads.spawn(restore);
        while fs::read_dir(folder.at("many")).map_or(0, Iterator::count) < 2 {
            assert!(!restore.is_finished());
        }
        folder.write("many/000", "meanwhile");
        restore.join().unwrap().unwrap()
    });
    assert_eq!(skipped(&done.skipped), [("many/000", Changed)]);
    assert_eq!(done.files, 599);
    then.get_mut("many/000").unwrap().1 = b"meanwhile".to_vec();
    assert_same(&folder.everything(), &then);
}

/// Replacing one name of a file is a change to the file under its other names.
#[test]
fn a_file_with_several_names_comes_back_under_each() {
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    folder.write("one", "back then");
    fs::hard_link(folder.at("one"), folder.at("two")).unwrap();
    fs::hard_link(folder.at("one"), folder.at("zero")).unwrap();
    let then = folder.everything();
    let first = folder.save_all(&checkpoints);
    folder.write("one", "now");
    let now = folder.everything();
    assert_eq!(now["zero"].1, b"now");
    let back = folder.go_back(&checkpoints, &first.id, &Files);
    assert_same(&folder.everything(), &then);
    folder.go_back(&checkpoints, &back.undo, &Files);
    assert_same(&folder.everything(), &now);
}

impl Folder {
    fn lines(&self, checkpoints: &Checkpoints) -> Vec<(String, i64)> {
        let all = checkpoints.list(&*self.project).unwrap().into_iter();
        all.map(|line| (line.note, line.at_ms)).collect()
    }
}

fn line(note: &str, at_ms: i64) -> (String, i64) {
    (note.into(), at_ms)
}

#[test]
fn a_look_is_called_so_until_something_follows_from_it() {
    const LOOKED: &str = "When you looked at earlier versions";
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    let look = |to| folder.look(&checkpoints, to, &Files).seen;
    folder.write("a", "one");
    machine.set_now_ms(1);
    let first = folder.save_all(&checkpoints).id;
    folder.write("a", "two");
    machine.set_now_ms(2);
    let seen = look(&first);
    machine.set_now_ms(3);
    assert_eq!(look(&first), seen);
    let begin = line("Before a test", 1);
    assert_eq!(folder.lines(&checkpoints), [line(LOOKED, 2), begin.clone()]);
    let back = checkpoints.restore(&*folder.project, &first, &seen, &Files);
    assert_eq!(back.unwrap().undo, seen);
    let went = line("Before going back", 3);
    assert_eq!(folder.lines(&checkpoints), [went.clone(), begin.clone()]);

    folder.write("a", "three");
    let seen = look(&first);
    machine.set_now_ms(4);
    assert_eq!(folder.save_all(&checkpoints).id, seen);
    let saved = line("Before a test", 4);
    assert_eq!(folder.lines(&checkpoints), [saved, went, begin]);

    // The lines stay in the order of their times.
    folder.write("a", "four");
    let seen = look(&first);
    machine.set_now_ms(5);
    folder.save(&checkpoints, "b", "x");
    fs::remove_file(folder.at("b")).unwrap();
    machine.set_now_ms(6);
    assert_ne!(folder.save_all(&checkpoints).id, seen);
    let newest = [("Before a test", 6), ("Before saving", 5), (LOOKED, 4)];
    let newest = newest.map(|(note, at_ms)| line(note, at_ms));
    assert_eq!(folder.lines(&checkpoints)[..3], newest);
}

#[test]
fn going_back_and_forth_adds_no_lines() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    folder.write("a", "one");
    machine.set_now_ms(1);
    let one = folder.save_all(&checkpoints).id;
    folder.write("a", "two");
    machine.set_now_ms(2);
    let two = folder.go_back(&checkpoints, &one, &Files).undo;
    for now in 3..6 {
        machine.set_now_ms(now);
        assert_eq!(folder.go_back(&checkpoints, &two, &Files).undo, one);
        assert_eq!(folder.go_back(&checkpoints, &one, &Files).undo, two);
    }
    let lines = [line("Before going back", 2), line("Before a test", 1)];
    assert_eq!(folder.lines(&checkpoints), lines);

    // Here it matters when that was.
    machine.set_now_ms(9);
    let saved = folder.save_all(&checkpoints);
    assert_eq!((saved.at_ms, saved.id == one), (9, false));
}

const UNTIL_KILLED: &str = "AKASH_TEST_GO_BACK_UNTIL_KILLED";

/// The same with a real process, real files and a real disk.
#[test]
fn going_back_can_be_finished_and_undone_after_an_abrupt_kill() {
    let folder = Folder::new();
    let path = |at: usize| format!("{}/{at:03}", at % 7);
    for at in 0..90 {
        folder.write(&path(at), format!("{at} back then"));
    }
    let then = folder.everything();
    let first = folder.save_all(&Checkpoints::new(folder.kernel.clone()));
    for at in 0..90 {
        match at % 3 {
            0 => fs::remove_file(folder.at(&path(at))).unwrap(),
            1 => folder.write(&path(at), format!("{at} now")),
            _ => folder.write(&path(at + 100), format!("{at} is new")),
        }
    }
    let now = folder.everything();

    let mut halves = 0;
    // Some are missing until they are back, and those above 100 are there until they go away.
    // Before any of that, the first one is written under a name of ours.
    for (finish, watched) in [
        (true, None),
        (false, None),
        (true, Some(0)),
        (false, Some(45)),
        (true, Some(87)),
        (false, Some(102)),
        (true, Some(147)),
        (false, Some(189)),
    ] {
        folder.put_all(&now);
        let there = || match watched {
            Some(at) => folder.at(&path(at)).exists() == (at < 100),
            None => fs::read_dir(folder.at("0"))
                .unwrap()
                .any(|it| is_half_done(&it.unwrap().file_name().to_string_lossy())),
        };
        assert!(!there());
        let mut child = Command::new(env::current_exe().unwrap())
            .args(["--exact", "restore::go_back_until_killed", "--ignored"])
            .env(UNTIL_KILLED, folder.dir.path())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let started = Instant::now();
        while !there() {
            assert!(started.elapsed() < Duration::from_secs(60));
            thread::sleep(Duration::from_millis(1));
        }
        child.kill().unwrap();
        child.wait().unwrap();

        let half = folder.everything();
        let lacks = |all: &Everything| all.keys().any(|it| !half.contains_key(it));
        assert!(!lacks(&then) || !lacks(&now), "gone before all was back");
        let begun = begun(folder.kernel.clone(), &folder);
        let half_done = half != now && half != then;
        halves += usize::from(half_done);
        assert!(begun.is_some() || !half_done);
        let (to, wanted) = match begun {
            Some((from, _)) if !finish => (from, &now),
            _ => (first.id.clone(), &then),
        };
        let checkpoints = Checkpoints::new(folder.kernel.clone());
        folder.go_back(&checkpoints, &to, &Files);
        assert_same(&folder.everything(), wanted);
    }
    assert!(halves > 2, "{halves}");
}

#[test]
#[ignore = "started, and killed, by going_back_can_be_finished_and_undone_after_an_abrupt_kill"]
fn go_back_until_killed() {
    let Some(dir) = env::var_os(UNTIL_KILLED) else {
        return;
    };
    let (kernel, project) = open(Path::new(&dir));
    let checkpoints = Checkpoints::new(kernel);
    let list = checkpoints.list(&*project).unwrap();
    let first = list.iter().min_by_key(|it| it.at_ms).unwrap();
    let shown = checkpoints.preview(&*project, &first.id, &Files).unwrap();
    checkpoints
        .restore(&*project, &first.id, &shown.seen, &Files)
        .unwrap();
}

#[test]
fn what_somebody_changed_after_the_question_stays() {
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    for name in ["back", "changed", "deleted", "missing", "right"] {
        folder.write(name, "then");
    }
    let first = folder.save_all(&checkpoints);
    for name in [
        "back", "changed", "deleted", "right", "new", "in/new", "in/one",
    ] {
        folder.write(name, "now");
    }
    fs::remove_file(folder.at("missing")).unwrap();
    let seen = folder.look(&checkpoints, &first.id, &Files).seen;

    for name in ["changed", "missing", "new", "in/two"] {
        folder.write(name, "meanwhile");
    }
    fs::remove_file(folder.at("deleted")).unwrap();
    folder.write("right", "then");
    let before = folder.everything();
    let done = checkpoints.restore(&*folder.project, &first.id, &seen, &Files);
    let done = done.unwrap();
    let left = ["changed", "deleted", "in/two", "missing", "new"];
    assert_eq!(skipped(&done.skipped), left.map(|path| (path, Changed)));
    assert_eq!((done.files, done.skipped_count), (3, 5));
    let mut now = before.clone();
    now.remove("in/new");
    now.remove("in/one");
    now.insert("back".into(), (0, b"then".to_vec()));
    let mode = before["back"].0;
    now.get_mut("back").unwrap().0 = mode;
    assert_same(&folder.everything(), &now);

    assert_ne!(done.undo, seen);
    folder.go_back(&checkpoints, &done.undo, &Files);
    assert_same(&folder.everything(), &before);
}

/// Someone commits while the question is on the screen.
#[test]
fn a_new_commit_after_the_question_keeps_all_of_the_history() {
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    folder.write(".git/refs/heads/main", "one");
    folder.write(".git/index", "one");
    folder.write("a", "one");
    let first = folder.save_all(&checkpoints);
    for (at, name) in ["index", "refs/heads/main"].into_iter().enumerate() {
        folder.write(".git/refs/heads/main", "two");
        folder.write(".git/index", "two");
        folder.write("a", "two");
        let seen = folder.look(&checkpoints, &first.id, &FilesAndHistory).seen;
        folder.write(&format!(".git/{name}"), "three");
        let done = checkpoints.restore(&*folder.project, &first.id, &seen, &FilesAndHistory);
        let done = done.unwrap();
        let read = |path| fs::read_to_string(folder.at(path)).unwrap();
        let (kept, branch, files) = [
            // Git notes things down there even when someone only looks.
            (vec![], "one", 3),
            (vec![(".git", Changed)], "three", 1),
        ][at]
            .clone();
        assert_eq!(skipped(&done.skipped), kept);
        assert_eq!(done.files, files);
        assert_eq!(
            (&*read("a"), &*read(".git/refs/heads/main")),
            ("one", branch)
        );
    }
}

#[test]
fn a_file_and_a_folder_change_places() {
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    folder.write("a", "a file");
    folder.write("b/x", "in a folder");
    folder.write("b/y/z", "deeper");
    let then = folder.everything();
    let first = folder.save_all(&checkpoints);
    fs::remove_file(folder.at("a")).unwrap();
    fs::remove_dir_all(folder.at("b")).unwrap();
    folder.write("a/x", "in a folder");
    folder.write("b", "a file");
    let now = folder.everything();
    let shown = folder.look(&checkpoints, &first.id, &Files);
    assert_eq!(entries(&shown.comes_back), [("a", 1), ("b/", 2)]);
    assert_eq!(entries(&shown.goes_away), [("a/", 1), ("b", 1)]);
    let back = folder.go_back(&checkpoints, &first.id, &Files);
    assert_same(&folder.everything(), &then);
    folder.go_back(&checkpoints, &back.undo, &Files);
    assert_same(&folder.everything(), &now);

    // Nobody could bring that back.
    folder.write("a/node_modules/left-pad/index.js", "x");
    let mut now = folder.everything();
    let done = folder.go_back(&checkpoints, &first.id, &Files);
    assert_eq!(skipped(&done.skipped), [("a", InTheWay)]);
    now.retain(|path, _| !path.starts_with('b'));
    now.extend(then.into_iter().filter(|(path, _)| path.starts_with('b')));
    assert_same(&folder.everything(), &now);
}

/// Damages what is stored with these lengths, and returns how much that was.
pub fn damage(machine: &Machine, folder: &Folder, hit: impl Fn(usize) -> bool) -> usize {
    const PIECES: TableDefinition<&[u8; 32], &[u8]> = TableDefinition::new("pieces");
    let name = format!("checkpoints-{}", folder.project.identity());
    let volume = OnVolume::new(Arc::from(machine.volume(&name).unwrap())).unwrap();
    let store = Builder::new().create_with_backend(volume).unwrap();
    let write = store.begin_write().unwrap();
    let damaged = {
        let mut pieces = write.open_table(PIECES).unwrap();
        let stored = pieces.iter().unwrap().map(|piece| {
            let (name, sealed) = piece.unwrap();
            (*name.value(), sealed.value().to_vec())
        });
        // Sealed, they are 16 bytes longer.
        let hit: Vec<_> = stored
            .filter(|(_, sealed)| hit(sealed.len() - 16))
            .collect();
        for (name, sealed) in &hit {
            let mut sealed = sealed.clone();
            sealed[7] ^= 1;
            pieces.insert(name, &*sealed).unwrap();
        }
        hit.len()
    };
    write.commit().unwrap();
    damaged
}

#[test]
fn a_damaged_store_costs_no_file_that_is_still_there() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    for (name, len) in [("a", 1_000), ("b", 2_000), ("in/c", 3_000)] {
        folder.write(name, noise(len));
    }
    let first = folder.save_all(&checkpoints);
    for (name, len) in [("a", 1_500), ("b", 2_500), ("in/c", 3_500)] {
        folder.write(name, noise(len));
    }
    folder.save_all(&checkpoints);
    let mut now = folder.everything();
    drop(checkpoints);
    // What `a` was, and what `b` is, so that nobody could bring that back.
    let hit = damage(&machine, &folder, |len| [1_000, 2_500].contains(&len));
    assert_eq!(hit, 2);

    let checkpoints = Checkpoints::new(machine);
    let seen = folder.look(&checkpoints, &first.id, &Files).seen;
    let done = checkpoints.restore(&*folder.project, &first.id, &seen, &Files);
    let done = done.unwrap();
    assert_eq!(skipped(&done.skipped), [("a", Damaged), ("b", InTheWay)]);
    assert_eq!(done.files, 1);
    now.get_mut("in/c").unwrap().1 = noise(3_000);
    assert_same(&folder.everything(), &now);
}

#[test]
fn what_is_in_no_checkpoint_stays() {
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    folder.write("app/node_modules/x/index.js", "then");
    folder.write("app/main.rs", "then");
    folder.write("film", "short");
    let first = folder.save_all(&checkpoints);
    folder.write("app/node_modules/x/index.js", "now");
    folder.write("app/main.rs", "now");
    folder.write("tool/node_modules/y/index.js", "now");
    folder.write("tool/src/main.rs", "now");
    folder.write("tool/readme", "now");
    let film = fs::File::create(folder.at("film")).unwrap();
    film.set_len((100 << 20) + 1).unwrap();
    drop(film);

    let shown = folder.look(&checkpoints, &first.id, &Files);
    let goes = [("tool/readme", 1), ("tool/src/", 1)];
    assert_eq!(entries(&shown.goes_away), goes);
    let left: Vec<_> = shown.not_covered.iter().map(|it| &*it.path).collect();
    assert_eq!(left, ["app/node_modules", "tool/node_modules"]);
    let done = folder.go_back(&checkpoints, &first.id, &Files);
    assert_eq!(skipped(&done.skipped), [("film", InTheWay)]);
    let left: Vec<_> = folder.everything().into_keys().collect();
    let there = [
        "app/",
        "app/main.rs",
        "app/node_modules/",
        "app/node_modules/x/",
        "app/node_modules/x/index.js",
        "film",
        "tool/",
        "tool/node_modules/",
        "tool/node_modules/y/",
        "tool/node_modules/y/index.js",
    ];
    assert_eq!(left, there);
    let read = |path| fs::read_to_string(folder.at(path)).unwrap();
    assert_eq!(read("app/node_modules/x/index.js"), "now");
    assert_eq!(read("app/main.rs"), "then");
}

/// The folder was exchanged for another one.
#[test]
fn another_project_in_the_same_place_is_noticed() {
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    for at in 0..30 {
        folder.write(&format!("one/{at}"), "one");
    }
    folder.write("README.md", "one");
    let first = folder.save_all(&checkpoints);
    assert!(!folder.look(&checkpoints, &first.id, &Files).other_project);
    fs::remove_dir_all(folder.at("one")).unwrap();
    assert!(!folder.look(&checkpoints, &first.id, &Files).other_project);
    for at in 0..30 {
        folder.write(&format!("two/{at}"), "two");
    }
    assert!(folder.look(&checkpoints, &first.id, &Files).other_project);
}

#[cfg(windows)]
#[test]
fn the_spelling_of_a_name_goes_back_too() {
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    folder.write("Read.me", "then");
    folder.write("Src/Main.rs", "then");
    folder.write("Src/same", "same");
    let then = folder.everything();
    let first = folder.save_all(&checkpoints);
    let rename = |from, to| fs::rename(folder.at(from), folder.at(to)).unwrap();
    rename("Read.me", "read.me");
    rename("Src/Main.rs", "Src/main.rs");
    rename("Src", "src");
    folder.write("src/main.rs", "now");
    folder.write("src/new", "now");
    let now = folder.everything();
    let shown = folder.look(&checkpoints, &first.id, &Files);
    assert_eq!(entries(&shown.comes_back), []);
    let changes = [("Read.me", 1), ("Src/Main.rs", 1)];
    assert_eq!(entries(&shown.changes_back), changes);
    assert_eq!(entries(&shown.goes_away), [("Src/new", 1)]);
    let back = folder.go_back(&checkpoints, &first.id, &Files);
    assert_same(&folder.everything(), &then);
    folder.go_back(&checkpoints, &back.undo, &Files);
    assert_same(&folder.everything(), &now);

    // Changed since, so the name stays too.
    let seen = folder.look(&checkpoints, &first.id, &Files).seen;
    folder.write("read.me", "meanwhile");
    let done = checkpoints.restore(&*folder.project, &first.id, &seen, &Files);
    assert_eq!(skipped(&done.unwrap().skipped), [("Read.me", Changed)]);
    let read = fs::read_to_string(folder.at("read.me")).unwrap();
    assert_eq!(read, "meanwhile");
    assert!(folder.everything().contains_key("read.me"));
}

#[test]
fn only_a_whole_checkpoint_of_this_project_will_do() {
    let (folder, other) = (Folder::new(), Folder::new());
    let (checkpoints, machine) = folder.whole();
    machine.open(other.kernel.clone());
    folder.write("a", "one");
    other.write("a", "one");
    let mine = folder.save_all(&checkpoints).id;
    let theirs = other.save_all(&checkpoints).id;
    let single = folder.keep(&checkpoints, &["a"]).unwrap();
    let unknown = CheckpointId(mine.0.replace("-1", "-99"));
    folder.write("a", "two");
    for bad in [&theirs, &single, &unknown] {
        let shown = checkpoints.preview(&*folder.project, bad, &Files);
        assert!(matches!(shown, Err(Error::Gone)));
        for (to, seen) in [(bad, &mine), (&mine, bad)] {
            let done = checkpoints.restore(&*folder.project, to, seen, &Files);
            assert!(matches!(done, Err(Error::Gone)));
        }
    }
    assert_eq!(fs::read(folder.at("a")).unwrap(), b"two");
}

#[cfg(unix)]
#[test]
fn links_and_modes_come_back() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    let set = |path, mode| {
        fs::set_permissions(folder.at(path), fs::Permissions::from_mode(mode)).unwrap();
    };
    folder.write("run", "#!/bin/sh");
    folder.write("private/key", "secret");
    folder.write("closed/in/x", "x");
    folder.write("target", "x");
    symlink("target", folder.at("link")).unwrap();
    symlink("/etc", folder.at("away")).unwrap();
    set("run", 0o755);
    set("private/key", 0o600);
    set("private", 0o700);
    set("closed/in", 0o500);
    set("closed", 0o555);
    folder.write("team/x", "x");
    folder.write("group/x", "x");
    set("team", 0o2775);
    set("group", 0o2750);
    folder.write("team/made/in/it", "x");
    let then = folder.everything();
    assert_eq!(then["team/made/in/"].0 & 0o7000, 0o2000);
    let first = folder.save_all(&checkpoints);

    fs::remove_dir_all(folder.at("team")).unwrap();
    set("group", 0o750);
    set("run", 0o644);
    set("private", 0o755);
    set("closed", 0o755);
    set("closed/in", 0o755);
    folder.write("closed/in/new", "x");
    fs::remove_file(folder.at("closed/in/x")).unwrap();
    set("closed/in", 0o500);
    set("closed", 0o500);
    fs::remove_file(folder.at("link")).unwrap();
    folder.write("link/now/a/folder", "x");
    fs::remove_file(folder.at("away")).unwrap();
    symlink("target", folder.at("away")).unwrap();
    let now = folder.everything();
    let back = folder.go_back(&checkpoints, &first.id, &Files);
    assert_same(&folder.everything(), &then);
    folder.go_back(&checkpoints, &back.undo, &Files);
    // What the group has is only ever added.
    set("group", 0o750);
    assert_same(&folder.everything(), &now);
    for path in ["closed", "closed/in"] {
        set(path, 0o755);
    }
}

#[cfg(unix)]
#[test]
fn a_folder_that_belongs_to_its_group_by_now_is_no_difference() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    folder.write("team/x", "one");
    let first = folder.save_all(&checkpoints);
    fs::set_permissions(folder.at("team"), fs::Permissions::from_mode(0o2755)).unwrap();
    folder.write("team/x", "two");
    let look = folder.look(&checkpoints, &first.id, &Files);
    assert_eq!(entries(&look.changes_back), [("team/x", 1)]);
    folder.go_back(&checkpoints, &first.id, &Files);
    assert_eq!(folder.everything()["team/"].0, 0o2755);
}

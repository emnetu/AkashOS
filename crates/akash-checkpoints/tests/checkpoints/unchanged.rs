//! What is read again, and what is known to be unchanged. Being wrong about that would mean
//! a way back that doesn't exist.

use std::{
    fs,
    path::{Path, PathBuf},
    thread::sleep,
    time::Duration,
};

use akash_checkpoints::{Checkpoints, Error};
use akash_proto::{Checkpoint, Covers, RestoreScope};

use crate::{Folder, noise, restore::damage};

/// So long after now that no file counts as one that changed a moment ago.
const LATER: i64 = 4_000_000_000_000;

/// The files in a folder and in those below it.
fn files_in(folder: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        match path.is_dir() {
            true => files.extend(files_in(&path)),
            false => files.push(path),
        }
    }
    files.sort();
    files
}

/// Compares a checkpoint with what is there now.
fn assert_is_now(folder: &Folder, checkpoints: &Checkpoints, saved: &Checkpoint, when: &str) {
    let files = files_in(&folder.at(""));
    let Covers::Project { files: count, .. } = saved.covers else {
        panic!("{saved:?}");
    };
    assert_eq!(count, files.len() as u64, "{when}");
    for file in files {
        let path = file.strip_prefix(folder.at("")).unwrap();
        let path = path.to_str().unwrap().replace('\\', "/");
        let version = checkpoints.version(&saved.id, &path).unwrap().unwrap();
        assert!(version.data == fs::read(&file).unwrap(), "{path} {when}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(version.executable, mode & 0o100 != 0, "{path} {when}");
        }
    }
}

/// Waits until the clock of the file system has moved on. Without that, a change can look
/// like the one before it.
fn a_moment(folder: &Folder) {
    let clock = folder.dir.path().join("clock");
    let look = || {
        fs::write(&clock, "tick").unwrap();
        fs::metadata(&clock).unwrap().modified().unwrap()
    };
    let now = look();
    while look() == now {
        sleep(Duration::from_millis(2));
    }
}

struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 33) as usize % end
    }

    fn one_of<'a, T>(&mut self, all: &'a [T]) -> &'a T {
        &all[self.below(all.len())]
    }

    /// Always as long, so that the size never tells anything.
    fn text(&mut self) -> String {
        format!("{:08}", self.below(1000))
    }
}

/// Everything somebody can do to files so that they look as before, except for what the
/// system itself notes.
fn change_something(random: &mut Random, folder: &Folder) -> String {
    let files = files_in(&folder.at(""));
    let (one, other) = (random.one_of(&files), random.one_of(&files));
    let time = fs::metadata(one).unwrap().modified().unwrap();
    let put_time_back = |path: &Path| {
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(time).unwrap();
    };
    let swap = |one: &Path, other: &Path| {
        let aside = folder.at("aside");
        fs::rename(one, &aside).unwrap();
        fs::rename(other, one).unwrap();
        fs::rename(aside, other).unwrap();
    };
    let new = folder.at(&format!("new {}", random.text()));
    let what = random.below(9);
    match what {
        0 => fs::write(one, random.text()).unwrap(),
        1 => {
            fs::write(one, random.text()).unwrap();
            put_time_back(one);
        }
        2 => {
            fs::write(&new, random.text()).unwrap();
            fs::rename(&new, one).unwrap();
            put_time_back(one);
        }
        3 if one != other => swap(one, other),
        4 => swap(&folder.at("one"), &folder.at("two")),
        5 => {
            fs::remove_file(one).unwrap();
            fs::write(one, random.text()).unwrap();
            put_time_back(one);
        }
        6 if files.len() < 40 => fs::hard_link(one, new).unwrap(),
        7 if files.len() > 20 && one.starts_with(folder.at("one")) => {
            fs::rename(one, new).unwrap();
        }
        #[cfg(unix)]
        8 => {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(one).unwrap().permissions().mode();
            fs::set_permissions(one, fs::Permissions::from_mode(mode ^ 0o111)).unwrap();
        }
        _ => {}
    }
    format!("{what} with {one:?}, {other:?}")
}

#[test]
fn every_checkpoint_has_what_was_there() {
    let folder = Folder::new();
    let (mut checkpoints, machine) = folder.whole();
    machine.set_now_ms(LATER);
    let mut random = Random(7);
    for n in 0..32 {
        let within = ["", "one/", "two/", "two/deep/"][n % 4];
        folder.write(&format!("{within}{:02}", n / 4), random.text());
    }
    let mut all: Vec<Checkpoint> = Vec::new();
    let mut done = String::new();
    for round in 0..80 {
        a_moment(&folder);
        done.push_str(&format!("\n{round}:"));
        for _ in 0..random.below(4) {
            done.push_str(&format!(" {},", change_something(&mut random, &folder)));
        }
        match random.below(10) {
            0 => {
                done.push_str(" started again");
                checkpoints = Checkpoints::new(machine.clone());
            }
            1 if all.len() > 1 => {
                done.push_str(" the newest one forgotten");
                checkpoints.forget(&all.pop().unwrap().id).unwrap();
            }
            2 if !all.is_empty() => {
                let to = random.one_of(&all);
                done.push_str(&format!(" back to {:?}", to.id));
                let (project, scope) = (&*folder.project, RestoreScope::Files);
                let seen = checkpoints.preview(project, &to.id, &scope).unwrap().seen;
                checkpoints.restore(project, &to.id, &seen, &scope).unwrap();
                assert_is_now(&folder, &checkpoints, to, &done);
            }
            _ => {}
        }
        let saved = folder.save_all(&checkpoints);
        assert_is_now(&folder, &checkpoints, &saved, &done);
        all.retain(|it| it.id != saved.id);
        all.push(saved);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn what_did_not_change_is_not_read() {
    use akash_kernel::Kernel;

    const ALL: u64 = 2 << 20;
    const LITTLE: u64 = 100_000;
    /// How much this thread reads meanwhile.
    fn read_by<T>(work: impl FnOnce() -> T) -> (u64, T) {
        let so_far = || -> u64 {
            let counted = fs::read_to_string("/proc/thread-self/io").unwrap();
            let read = counted.lines().find_map(|it| it.strip_prefix("rchar: "));
            read.unwrap().parse().unwrap()
        };
        let before = so_far();
        let done = work();
        (so_far() - before, done)
    }

    let folder = Folder::new();
    folder.write("small", "one");
    folder.write("in/large", noise(ALL as usize));
    let recovery = folder.kernel.recovery(folder.project.identity());
    let file = recovery.unwrap().root().unwrap().open("small".as_ref());
    if !file.unwrap().shows_changes(LATER) {
        return eprintln!("not a file system that is known");
    }
    let (mut checkpoints, machine) = folder.whole();

    // Just after they were written, nobody can know.
    machine.set_now_ms(folder.kernel.now_ms());
    for _ in 0..2 {
        assert!(read_by(|| folder.save_all(&checkpoints)).0 >= ALL);
    }
    machine.set_now_ms(LATER);
    assert!(read_by(|| folder.save_all(&checkpoints)).0 >= ALL);
    let (read, first) = read_by(|| folder.save_all(&checkpoints));
    assert!(read < LITTLE, "{read}");

    folder.write("small", "two");
    let (read, second) = read_by(|| folder.save_all(&checkpoints));
    assert!(read < LITTLE && first.id != second.id, "{read}");
    assert_is_now(&folder, &checkpoints, &second, "after a change");
    checkpoints.forget(&second.id).unwrap();
    let (read, second) = read_by(|| folder.save_all(&checkpoints));
    assert!(read < LITTLE && first.id != second.id, "{read}");
    assert_is_now(&folder, &checkpoints, &second, "after forgetting one");

    let (project, scope) = (&*folder.project, RestoreScope::Files);
    let (read, _) = read_by(|| {
        let seen = checkpoints.preview(project, &first.id, &scope);
        checkpoints.restore(project, &first.id, &seen.unwrap().seen, &scope)
    });
    assert!(read < LITTLE, "{read}");
    assert_is_now(&folder, &checkpoints, &first, "after going back");

    // Not stored: after a crash, the times of a file can be older than what is in it.
    checkpoints = Checkpoints::new(machine);
    assert!(read_by(|| folder.save_all(&checkpoints)).0 >= ALL);
    assert!(read_by(|| folder.save_all(&checkpoints)).0 < LITTLE);
}

#[test]
fn a_damaged_list_is_whole_again_after_the_next_save() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    machine.set_now_ms(LATER);
    folder.write("a", noise(1_000));
    folder.write("in/b", noise(2_000));
    let first = folder.save_all(&checkpoints);
    drop(checkpoints);
    let lists = damage(&machine, &folder, |len| ![1_000, 2_000].contains(&len));
    assert_eq!(lists, 2);

    let checkpoints = Checkpoints::new(machine);
    let found = checkpoints.version(&first.id, "a");
    assert!(matches!(found, Err(Error::Damaged)));
    assert_eq!(folder.save_all(&checkpoints), first);
    assert_is_now(&folder, &checkpoints, &first, "after the next save");
}

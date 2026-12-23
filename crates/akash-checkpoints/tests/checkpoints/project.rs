//! Whole projects.

use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    thread,
};

use akash_checkpoints::{Checkpoints, Error};
use akash_proto::{Checkpoint, Covers, NotSavedWhy};

use crate::{Folder, data, noise};

pub type Files = BTreeMap<&'static str, Vec<u8>>;

impl Folder {
    pub fn write_all(&self, files: &Files) {
        for (path, data) in files {
            self.write(path, data);
        }
    }

    pub fn save_all(&self, checkpoints: &Checkpoints) -> Checkpoint {
        checkpoints.save(&*self.project, "Before a test").unwrap()
    }
}

pub fn some_files() -> Files {
    BTreeMap::from([
        (".env", b"A private name".to_vec()),
        (".git/HEAD", b"ref: refs/heads/main\n".to_vec()),
        (".git/objects/ab/cdef", vec![0x78, 1, 0xff, 0]),
        (".gitignore", b"*.log\n.env\n".to_vec()),
        ("N\u{e4}me, with a space.txt", b"Hello\r\n".to_vec()),
        ("out.log", b"ignored by Git".to_vec()),
        ("src/deep/down/empty", Vec::new()),
        ("src/large", noise(3 << 20)),
        ("src/run.rs", b"fn main() {}".to_vec()),
    ])
}

fn assert_covers(checkpoints: &Checkpoints, saved: &Checkpoint, files: &Files) {
    for (path, before) in files {
        let version = checkpoints.version(&saved.id, path).unwrap();
        assert!(data(version).as_ref() == Some(before), "{path}");
    }
}

fn not_saved(checkpoint: &Checkpoint) -> Vec<(&str, NotSavedWhy)> {
    let Covers::Project {
        not_saved,
        not_saved_count,
        ..
    } = &checkpoint.covers
    else {
        panic!("{checkpoint:?}");
    };
    assert_eq!(not_saved.len() as u64, *not_saved_count);
    not_saved.iter().map(|it| (&*it.path, it.why)).collect()
}

#[test]
fn every_file_is_covered_also_hidden_and_ignored_ones() {
    let folder = Folder::new();
    let (mut checkpoints, machine) = folder.whole();
    let files = some_files();
    folder.write_all(&files);
    fs::hard_link(folder.at("src/run.rs"), folder.at("twin")).unwrap();
    let saved = folder.save_all(&checkpoints);
    let bytes: usize = files.values().map(Vec::len).sum();
    let covers = Covers::Project {
        files: files.len() as u64 + 1,
        bytes: (bytes + files["src/run.rs"].len()) as u64,
        not_saved: Vec::new(),
        not_saved_count: 0,
    };
    assert_eq!(saved.covers, covers);

    for path in files.keys() {
        folder.write(path, "something else");
    }
    folder.write("since.rs", "new");
    drop(checkpoints);
    checkpoints = Checkpoints::new(machine);
    assert_covers(&checkpoints, &saved, &files);
    let version = |path| checkpoints.version(&saved.id, path);
    for missing in ["since.rs", "src", "src/run.rs/x", "", "..", "/"] {
        match version(missing) {
            Ok(found) => assert!(found.is_none() && missing != "src", "{missing}"),
            Err(e) => assert!(matches!(e, Error::NotKept(path) if path == missing)),
        }
    }
    let list = checkpoints.list(&*folder.project).unwrap();
    assert_eq!(list, [saved]);
}

#[test]
fn what_is_left_out_is_named() {
    use NotSavedWhy::{Busy, Cache, Packages, TooLarge};
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    let tag = "Signature: 8a477f597d28d172789f06886806bc55\n# Made by cargo";
    let files = [
        (".git/index", "index"),
        (".git/index.lock", ""),
        // Branches can have any name.
        (".git/refs/heads/node_modules/x", "abc"),
        ("Cargo.lock", "[[package]]"),
        ("app/node_modules/left-pad/index.js", "x"),
        ("cache/CACHEDIR.TAG", tag),
        ("cache/x", "x"),
        ("fake/CACHEDIR.TAG", "I would like to be one"),
    ];
    for (path, text) in files {
        folder.write(path, text);
    }
    let film = fs::File::create(folder.at("film.mp4")).unwrap();
    film.set_len((100 << 20) + 1).unwrap();
    // One in the root says nothing about the project.
    folder.write("CACHEDIR.TAG", tag);
    let saved = folder.save_all(&checkpoints);
    let left = [
        (".git/index.lock", Busy),
        ("app/node_modules", Packages),
        ("cache", Cache),
        ("film.mp4", TooLarge),
    ];
    assert_eq!(not_saved(&saved), left);
    for path in ["cache", "cache/x", "film.mp4", "app/node_modules/any/thing"] {
        let unknown = checkpoints.version(&saved.id, path);
        assert!(matches!(unknown, Err(Error::NotKept(_))), "{path}");
    }
    let branch = checkpoints.version(&saved.id, ".git/refs/heads/node_modules/x");
    assert!(data(branch.unwrap()) == Some(b"abc".to_vec()));
}

/// Otherwise a program could hide a folder from every later checkpoint.
#[test]
fn a_folder_that_calls_itself_a_cache_later_stays_covered() {
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    folder.write("src/a", "one");
    folder.save_all(&checkpoints);
    folder.write(
        "src/CACHEDIR.TAG",
        "Signature: 8a477f597d28d172789f06886806bc55",
    );
    for text in ["two", "three"] {
        folder.write("src/a", text);
        let saved = folder.save_all(&checkpoints);
        assert_eq!(not_saved(&saved), []);
        let version = checkpoints.version(&saved.id, "src/a").unwrap();
        assert!(data(version) == Some(text.into()));
    }
}

#[test]
fn only_what_changed_takes_more_room() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    let files = some_files();
    folder.write_all(&files);
    let first = folder.save_all(&checkpoints);
    let once = machine.disk().len();
    for _ in 0..5 {
        assert_eq!(folder.save_all(&checkpoints), first);
    }
    assert_eq!(checkpoints.list(&*folder.project).unwrap().len(), 1);

    for text in ["a", "b", "c", "d"] {
        folder.write("src/run.rs", text);
        let saved = folder.save_all(&checkpoints);
        assert_ne!(saved.id, first.id);
        let version = checkpoints.version(&saved.id, "src/run.rs").unwrap();
        assert!(data(version) == Some(text.into()));
    }
    assert_covers(&checkpoints, &first, &files);
    // It grows by doubling, and nobody can say exactly when. The large file alone would need
    // more than that if it were stored again each time.
    assert!(machine.disk().len() < 3 * once);
    // As it was at first, but the newest is another one.
    folder.write_all(&files);
    assert_ne!(folder.save_all(&checkpoints).id, first.id);
    assert_eq!(checkpoints.list(&*folder.project).unwrap().len(), 6);
}

#[test]
fn a_project_can_be_saved_while_it_changes() {
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    for at in 0..40 {
        folder.write(&format!("src/{at}"), format!("text {at}"));
    }
    let done = AtomicBool::new(false);
    thread::scope(|scope| {
        scope.spawn(|| {
            let mut log = fs::File::create(folder.at("log")).unwrap();
            for round in 0.. {
                log.write_all(b"one more line\n").unwrap();
                let at = round % 40;
                let _ = fs::rename(folder.at(&format!("src/{at}")), folder.at("moving"));
                folder.write(&format!("new/{at}/x"), "short");
                let _ = fs::rename(folder.at("moving"), folder.at(&format!("src/{at}")));
                let _ = fs::remove_dir_all(folder.at(&format!("new/{at}")));
                if done.load(Relaxed) {
                    break;
                }
            }
        });
        for _ in 0..20 {
            let saved = folder.save_all(&checkpoints);
            for (path, why) in not_saved(&saved) {
                assert!(
                    why == NotSavedWhy::Changing || path.starts_with("new"),
                    "{path}: {why:?}"
                );
            }
            for at in 0..40 {
                let path = format!("src/{at}");
                if let Some(version) = checkpoints.version(&saved.id, &path).unwrap() {
                    assert_eq!(version.data, format!("text {at}").into_bytes());
                }
            }
        }
        done.store(true, Relaxed);
    });
}

#[test]
fn nothing_is_lost_when_one_is_forgotten_while_another_is_saved() {
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    let done = AtomicBool::new(false);
    thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Relaxed) {
                for old in checkpoints.list(&*folder.project).unwrap().iter().skip(2) {
                    checkpoints.forget(&old.id).unwrap();
                }
            }
        });
        for round in 0..60 {
            // Every second one brings back what only a forgotten one had.
            let files: Files = [("a", noise(100 + round % 2)), ("b", vec![round as u8])].into();
            folder.write_all(&files);
            let saved = folder.save_all(&checkpoints);
            assert_covers(&checkpoints, &saved, &files);
        }
        done.store(true, Relaxed);
    });
}

#[test]
fn very_deep_folders_are_named_instead_of_followed() {
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    let deep = ["d"; 200].join("/");
    fs::create_dir_all(folder.at(&deep)).unwrap();
    let saved = folder.save_all(&checkpoints);
    let named = not_saved(&saved);
    assert_eq!(named, [(&*["d"; 129].join("/"), NotSavedWhy::Unreadable)]);
}

/// Cuts the power before every step of saving a project, several times each.
#[test]
fn a_power_cut_leaves_a_whole_project_or_none() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    let mut older: Option<(Checkpoint, Files)> = None;
    let mut missing = 0;
    for step in 0.. {
        let text = |name: &str| format!("{name} {step} ").repeat(3_000).into_bytes();
        let files: Files = ["a", "b/c", "b/d", ".git/HEAD"]
            .map(|name| (name, text(name)))
            .into();
        folder.write_all(&files);
        machine.cut_the_power_at(step);
        let saved = folder.save_all(&checkpoints);
        for survivor in machine.without_power() {
            assert_covers(&Checkpoints::new(survivor), &saved, &files);
        }
        let survivors = machine.survivors();
        if survivors.is_empty() {
            break;
        }
        for survivor in survivors {
            let checkpoints = Checkpoints::new(survivor);
            if let Some((older, files)) = &older {
                assert_covers(&checkpoints, older, files);
            }
            let list = checkpoints.list(&*folder.project).unwrap();
            if list.contains(&saved) {
                assert_covers(&checkpoints, &saved, &files);
            } else {
                missing += 1;
            }
            assert_covers(&checkpoints, &folder.save_all(&checkpoints), &files);
        }
        older = Some((saved, files));
    }
    assert!(missing > 50, "{missing}");
}

/// Large enough that it is written in several parts.
#[test]
fn a_disk_error_leaves_no_half_project() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    folder.write("small", "one");
    let first = folder.save_all(&checkpoints);
    let mut large = vec![0; 18 << 20];
    for (at, part) in large.chunks_mut(1 << 16).enumerate() {
        part[0] = at as u8;
        part[1] = (at >> 8) as u8;
    }
    folder.write("large", &large);
    for tried in 0.. {
        let step = 3_usize.pow(tried) - 1;
        machine.fail_from(Some(step));
        let saved = checkpoints.save(&*folder.project, "Too much");
        machine.fail_from(None);
        let version = checkpoints.version(&first.id, "small").unwrap();
        assert!(data(version) == Some(b"one".to_vec()));
        let list = checkpoints.list(&*folder.project).unwrap();
        match saved {
            Err(Error::Full) => assert_eq!(list, std::slice::from_ref(&first)),
            Err(e) => panic!("{e}"),
            Ok(saved) => {
                assert!(step > 20, "{step}");
                assert_eq!(list, [saved.clone(), first]);
                assert!(data(checkpoints.version(&saved.id, "large").unwrap()) == Some(large));
                break;
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn links_pipes_and_odd_names_neither_mislead_nor_hold_up() {
    use std::{
        ffi::OsStr,
        os::unix::{
            ffi::OsStrExt,
            fs::{PermissionsExt, symlink},
        },
    };
    let folder = Folder::new();
    let (checkpoints, _) = folder.whole();
    folder.write("a", "one");
    fs::create_dir(folder.at("inner")).unwrap();
    for (to, at) in [("/", "root"), ("..", "inner/up"), ("a", "same"), ("x", "x")] {
        symlink(to, folder.at(at)).unwrap();
    }
    fs::write(folder.at("").join(OsStr::from_bytes(b"\xff\n")), "odd").unwrap();
    let pipe = folder.at("turned\u{202e}round");
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success());
    fs::write(folder.at("locked"), "secret").unwrap();
    fs::set_permissions(folder.at("locked"), fs::Permissions::from_mode(0o000)).unwrap();
    let may_read_all = fs::read(folder.at("locked")).is_ok();

    let saved = folder.save_all(&checkpoints);
    let mut left = vec![("turned\\u{202e}round", NotSavedWhy::Special)];
    if !may_read_all {
        left.insert(0, ("locked", NotSavedWhy::Unreadable));
    }
    assert_eq!(not_saved(&saved), left);
    let Covers::Project { files, .. } = saved.covers else {
        panic!();
    };
    assert_eq!(files, 2 + u64::from(may_read_all));
    for link in ["root", "same", "x"] {
        let version = checkpoints.version(&saved.id, link);
        assert!(matches!(version, Err(Error::NotKept(_))));
    }
    assert!(
        checkpoints
            .version(&saved.id, "root/etc/passwd")
            .unwrap()
            .is_none()
    );
}

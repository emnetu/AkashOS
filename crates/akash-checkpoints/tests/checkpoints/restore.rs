//! Going back to a whole project.

use std::{collections::BTreeMap, fs, process::Command};

use akash_checkpoints::{Checkpoints, Error};
use akash_proto::{
    CheckpointId, RestoreList, RestorePreview, RestoreScope, RestoreSkipped, RestoreSkippedWhy,
    Restored,
};

use crate::{Folder, project::some_files};

use RestoreScope::{Files, FilesAndHistory};
use RestoreSkippedWhy::{Changed, InTheWay};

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

impl Folder {
    fn everything(&self) -> Everything {
        let mut all = Everything::new();
        let mut left = vec![(self.at(""), String::new())];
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
        let before = self.everything();
        let shown = self.look(checkpoints, to, scope);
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
    let mixed = |git: &Everything, files: &Everything| {
        let git = git.iter().filter(|(path, _)| path.starts_with(".git/"));
        let files = files.iter().filter(|(path, _)| !path.starts_with(".git/"));
        git.chain(files)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    };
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
    let then = folder.everything();
    let first = folder.save_all(&checkpoints);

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
    assert_same(&folder.everything(), &now);
    for path in ["closed", "closed/in"] {
        set(path, 0o755);
    }
}

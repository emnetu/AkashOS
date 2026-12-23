mod machine;

use std::{collections::BTreeMap, fs, path::PathBuf, sync::Arc};

use akash_checkpoints::{Checkpoints, Error, Result, Version};
use akash_kernel::{Kernel, LinuxKernel, Project};
use akash_proto::CheckpointId;
use machine::{Machine, NOW};
use tempfile::TempDir;

/// A real folder as a project, gone at the end of the test.
struct Folder {
    dir: TempDir,
    project: Arc<dyn Project>,
}

impl Folder {
    fn new() -> Self {
        let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        fs::create_dir(dir.path().join("work")).unwrap();
        let kernel = LinuxKernel::new(
            dir.path().join("data"),
            dir.path().join("keys"),
            "127.0.0.1:0",
        );
        let kernel = kernel.unwrap().with_project(dir.path().join("work"));
        let project = kernel.unwrap().projects()[0].clone();
        Self { dir, project }
    }

    fn at(&self, path: &str) -> PathBuf {
        self.dir.path().join("work").join(path)
    }

    fn write(&self, path: &str, data: impl AsRef<[u8]>) {
        fs::create_dir_all(self.at(path).parent().unwrap()).unwrap();
        fs::write(self.at(path), data).unwrap();
    }

    fn keep(&self, checkpoints: &Checkpoints, paths: &[&str]) -> Result<CheckpointId> {
        let paths: Vec<_> = paths.iter().map(|path| (*path).into()).collect();
        checkpoints.keep(&*self.project, &paths, "Before a test")
    }

    /// Saves as the editor does.
    fn save(&self, checkpoints: &Checkpoints, path: &str, next: &str) {
        checkpoints
            .keep_before(&*self.project, path, next.as_bytes(), "Before saving")
            .unwrap();
        self.write(path, next);
    }

    /// What the file was before it became what it is now.
    fn before(&self, checkpoints: &Checkpoints, path: &str) -> Option<Option<String>> {
        let now = fs::read(self.at(path)).unwrap();
        let found = checkpoints.before(&*self.project, path, &now).unwrap()?;
        let version = checkpoints.version(&found, path).unwrap();
        Some(version.map(|version| String::from_utf8(version.data).unwrap()))
    }
}

fn data(version: Option<Version>) -> Option<Vec<u8>> {
    version.map(|version| version.data)
}

/// Different everywhere, so that no two pieces are the same.
fn noise(len: usize) -> Vec<u8> {
    let mut state = 1_u64;
    let mut next = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (state >> 56) as u8
    };
    (0..len).map(|_| next()).collect()
}

#[test]
fn every_kind_of_file_comes_back_as_it_was() {
    let folder = Folder::new();
    let files = BTreeMap::from([
        ("README.md", b"Hello\r\n".to_vec()),
        ("src/empty", Vec::new()),
        (".env", b"A private name".to_vec()),
        ("bin/raw", vec![0xff, 0, 0xfe, b'\n']),
        ("large", noise(3 << 20)),
    ]);
    for (path, data) in &files {
        folder.write(path, data);
    }
    let kernel = Machine::new();
    let checkpoints = Checkpoints::new(kernel.clone());
    let paths: Vec<_> = files.keys().copied().chain(["src/new.rs"]).collect();
    let kept = folder.keep(&checkpoints, &paths).unwrap();
    for path in files.keys() {
        folder.write(path, "something else");
    }
    folder.write("src/new.rs", "created since");
    drop(checkpoints);

    let checkpoints = Checkpoints::new(kernel);
    for (path, before) in files {
        let version = checkpoints.version(&kept, path).unwrap();
        assert!(data(version) == Some(before), "{path}");
    }
    assert!(checkpoints.version(&kept, "src/new.rs").unwrap().is_none());
    let other = checkpoints.version(&kept, "src/other.rs");
    assert!(matches!(other, Err(Error::NotKept(path)) if path == "src/other.rs"));
}

#[test]
fn a_path_below_a_file_is_not_there() {
    let folder = Folder::new();
    folder.write("notes", "once a folder");
    let checkpoints = Checkpoints::new(Machine::new());
    let kept = folder
        .keep(&checkpoints, &["notes/today.md", "gone/x"])
        .unwrap();
    for path in ["notes/today.md", "gone/x"] {
        assert!(checkpoints.version(&kept, path).unwrap().is_none());
    }
}

#[test]
fn nothing_is_kept_when_one_path_is_not_a_file() {
    let folder = Folder::new();
    folder.write("src/run.rs", "a");
    folder.write("twin", "b");
    fs::hard_link(folder.at("twin"), folder.at("alias")).unwrap();
    let kernel = Machine::new();
    let checkpoints = Checkpoints::new(kernel.clone());
    let first = folder.keep(&checkpoints, &["src/run.rs"]).unwrap();
    folder.write("src/run.rs", noise(4 << 20));
    let mut sizes = Vec::new();
    for bad in ["src", "alias", "../work/src/run.rs", ".git/config"] {
        let failed = folder.keep(&checkpoints, &["src/run.rs", bad]);
        assert!(matches!(failed, Err(Error::Unreadable(path)) if path == bad));
        sizes.push(kernel.disk().len());
    }
    assert!(sizes.iter().all(|size| *size == sizes[0]), "{sizes:?}");
    let version = checkpoints.version(&first, "src/run.rs").unwrap();
    assert!(data(version) == Some(b"a".to_vec()));
}

#[cfg(unix)]
#[test]
fn a_program_stays_one() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new();
    folder.write("run", "#!/bin/sh");
    folder.write("text", "#!/bin/sh");
    fs::set_permissions(folder.at("run"), fs::Permissions::from_mode(0o755)).unwrap();
    let checkpoints = Checkpoints::new(Machine::new());
    let kept = folder.keep(&checkpoints, &["run", "text"]).unwrap();
    let executable = |path| {
        let version = checkpoints.version(&kept, path).unwrap();
        version.unwrap().executable
    };
    assert!(executable("run") && !executable("text"));
}

#[test]
fn a_save_can_be_undone_and_done_again_even_after_a_restart() {
    let folder = Folder::new();
    let kernel = Machine::new();
    let mut checkpoints = Checkpoints::new(kernel.clone());
    let before = |checkpoints: &Checkpoints| folder.before(checkpoints, "plan.md");
    folder.write("plan.md", "one");
    assert_eq!(before(&checkpoints), None);

    folder.save(&checkpoints, "plan.md", "two");
    folder.save(&checkpoints, "plan.md", "two");
    drop(checkpoints);
    checkpoints = Checkpoints::new(kernel);
    assert_eq!(before(&checkpoints), Some(Some("one".into())));

    folder.save(&checkpoints, "plan.md", "one");
    assert_eq!(before(&checkpoints), Some(Some("two".into())));
    folder.save(&checkpoints, "plan.md", "two");
    assert_eq!(before(&checkpoints), Some(Some("one".into())));

    // Changed by something else, or another file with the same text.
    folder.write("plan.md", "three");
    assert_eq!(before(&checkpoints), None);
    folder.write("copy.md", "two");
    assert_eq!(folder.before(&checkpoints, "copy.md"), None);

    folder.save(&checkpoints, "new.md", "first");
    assert_eq!(folder.before(&checkpoints, "new.md"), Some(None));
}

#[test]
fn what_is_kept_cannot_be_read_from_the_disk() {
    let folder = Folder::new();
    let kernel = Machine::new();
    let checkpoints = Checkpoints::new(kernel.clone());
    folder.write("secret-plan.txt", "the harbour at midnight");
    folder
        .keep(&checkpoints, &["secret-plan.txt", "missing-file.txt"])
        .unwrap();
    let disk = kernel.disk();
    for text in [
        "secret-plan",
        "missing-file",
        "harbour",
        "Before a test",
        "pieces\":",
    ] {
        let text = text.as_bytes();
        assert!(!disk.windows(text.len()).any(|part| part == text));
    }
}

#[test]
fn another_key_opens_nothing_and_destroys_nothing() {
    let folder = Folder::new();
    folder.write("a", "one");
    let kernel = Machine::new();
    kernel.set_key([1; 32]);
    let checkpoints = Checkpoints::new(kernel.clone());
    let kept = folder.keep(&checkpoints, &["a"]).unwrap();
    drop(checkpoints);

    kernel.set_key([7; 32]);
    let locked = Checkpoints::new(kernel.clone());
    assert!(matches!(folder.keep(&locked, &["a"]), Err(Error::Locked)));
    assert!(matches!(locked.version(&kept, "a"), Err(Error::Locked)));
    drop(locked);

    kernel.set_key([1; 32]);
    let version = Checkpoints::new(kernel).version(&kept, "a").unwrap();
    assert!(data(version) == Some(b"one".to_vec()));
}

#[test]
fn what_is_there_already_takes_no_more_room() {
    let folder = Folder::new();
    let kernel = Machine::new();
    let checkpoints = Checkpoints::new(kernel.clone());
    folder.write("large", noise(6 << 20));
    folder.write("twin", noise(6 << 20));
    folder.keep(&checkpoints, &["large"]).unwrap();
    let once = kernel.disk().len();
    for _ in 0..20 {
        folder.keep(&checkpoints, &["large", "twin"]).unwrap();
    }
    assert_eq!(kernel.disk().len(), once);
}

#[test]
fn forgetting_one_leaves_the_others_whole() {
    let folder = Folder::new();
    let kernel = Machine::new();
    let checkpoints = Checkpoints::new(kernel.clone());
    let shared = noise(2 << 20);
    folder.write("shared", &shared);
    folder.write("own", "only in the first");
    let first = folder.keep(&checkpoints, &["shared", "own"]).unwrap();
    let second = folder.keep(&checkpoints, &["shared"]).unwrap();
    folder.save(&checkpoints, "own", "saved");

    checkpoints.forget(&first).unwrap();
    checkpoints.forget(&first).unwrap();
    assert!(matches!(
        checkpoints.version(&first, "own"),
        Err(Error::Gone)
    ));
    let version = checkpoints.version(&second, "shared").unwrap();
    assert!(data(version) == Some(shared));
    let own = folder.before(&checkpoints, "own");
    assert_eq!(own, Some(Some("only in the first".into())));

    // The room is used again.
    let before = kernel.disk().len();
    for at in 0..20 {
        folder.write("own", [&noise(3 << 20)[..], &[at]].concat());
        let kept = folder.keep(&checkpoints, &["own"]).unwrap();
        checkpoints.forget(&kept).unwrap();
    }
    assert!(kernel.disk().len() <= 4 * before.max(8 << 20));
}

#[test]
fn two_projects_never_meet() {
    let (one, two) = (Folder::new(), Folder::new());
    let kernel = Machine::new();
    let checkpoints = Checkpoints::new(kernel.clone());
    one.write("a", "of one");
    two.write("a", "of two");
    let first = one.keep(&checkpoints, &["a"]).unwrap();
    let second = two.keep(&checkpoints, &["a"]).unwrap();
    assert_ne!(first, second);
    let read = |id| data(checkpoints.version(id, "a").unwrap()).unwrap();
    assert_eq!(
        (read(&first), read(&second)),
        (b"of one".to_vec(), b"of two".to_vec())
    );
    checkpoints.forget(&second).unwrap();
    assert_eq!(read(&first), b"of one");
}

#[test]
fn an_unknown_checkpoint_is_gone() {
    let folder = Folder::new();
    let checkpoints = Checkpoints::new(Machine::new());
    folder.write("a", "one");
    let kept = folder.keep(&checkpoints, &["a"]).unwrap();
    let project = folder.project.identity();
    for id in [
        String::new(),
        "x".into(),
        project.into(),
        format!("{project}-1"),
        format!("{project}-x"),
        format!("{}-1", "0".repeat(64)),
        format!("../{project}-1"),
        kept.0.to_uppercase(),
    ] {
        let found = checkpoints.version(&CheckpointId(id.clone()), "a");
        assert!(matches!(found, Err(Error::Gone)), "{id}");
    }
}

#[test]
fn a_number_is_never_used_twice() {
    let folder = Folder::new();
    let kernel = Machine::new();
    let mut checkpoints = Checkpoints::new(kernel.clone());
    let mut seen = Vec::new();
    // The clock stands still, is set back and jumps ahead.
    for (at, now) in [NOW, NOW, NOW - 5_000, NOW + 9, 0].into_iter().enumerate() {
        kernel.set_now_ms(now);
        folder.write("a", at.to_string());
        let kept = folder.keep(&checkpoints, &["a"]).unwrap();
        checkpoints.forget(&kept).unwrap();
        assert!(!seen.contains(&kept));
        seen.push(kept);
        drop(checkpoints);
        checkpoints = Checkpoints::new(kernel.clone());
    }
}

/// Cuts the power before every step of keeping a file, several times each.
#[test]
fn a_power_cut_leaves_a_checkpoint_whole_or_missing() {
    let folder = Folder::new();
    let kernel = Machine::new();
    let checkpoints = Checkpoints::new(kernel.clone());
    let mut older: Option<(CheckpointId, String)> = None;
    let mut missing = 0;
    for step in 0.. {
        let text = format!("{step} ").repeat(30_000);
        folder.write("a", &text);
        kernel.cut_the_power_at(step);
        let kept = folder.keep(&checkpoints, &["a", "missing"]).unwrap();
        for survivor in kernel.without_power() {
            let version = Checkpoints::new(survivor).version(&kept, "a").unwrap();
            assert!(data(version).as_deref() == Some(text.as_bytes()));
        }
        let survivors = kernel.survivors();
        if survivors.is_empty() {
            break;
        }
        for survivor in survivors {
            let checkpoints = Checkpoints::new(survivor);
            if let Some((older, text)) = &older {
                let version = checkpoints.version(older, "a").unwrap();
                assert!(data(version).as_deref() == Some(text.as_bytes()));
            }
            match checkpoints.version(&kept, "a") {
                Ok(version) => {
                    assert!(data(version).as_deref() == Some(text.as_bytes()));
                    assert!(checkpoints.version(&kept, "missing").unwrap().is_none());
                }
                Err(Error::Gone) => missing += 1,
                Err(e) => panic!("{e}"),
            }
            let again = folder.keep(&checkpoints, &["a"]).unwrap();
            assert!(data(checkpoints.version(&again, "a").unwrap()) == Some(text.clone().into()));
        }
        older = Some((kept, text));
    }
    assert!(missing > 50, "{missing}");
}

#[test]
fn a_disk_error_keeps_nothing_new_and_loses_nothing_old() {
    let folder = Folder::new();
    let kernel = Machine::new();
    let checkpoints = Checkpoints::new(kernel.clone());
    folder.write("a", "one");
    let first = folder.keep(&checkpoints, &["a"]).unwrap();
    let large = noise(3 << 20);
    folder.write("a", &large);
    for step in 0.. {
        kernel.fail_from(Some(step));
        let kept = folder.keep(&checkpoints, &["a"]);
        kernel.fail_from(None);
        let version = checkpoints.version(&first, "a").unwrap();
        assert!(data(version) == Some(b"one".to_vec()));
        match kept {
            Err(Error::Full) => continue,
            Err(e) => panic!("{e}"),
            Ok(kept) => {
                assert!(step > 5);
                assert!(data(checkpoints.version(&kept, "a").unwrap()) == Some(large));
                break;
            }
        }
    }
}

#[test]
fn a_full_disk_still_shows_what_was_kept() {
    let folder = Folder::new();
    let kernel = Machine::new();
    let checkpoints = Checkpoints::new(kernel.clone());
    folder.write("a", "one");
    let first = folder.keep(&checkpoints, &["a"]).unwrap();
    folder.write("a", noise(20 << 20));
    kernel.no_room_beyond(Some(kernel.disk().len() as u64));
    let failed = folder.keep(&checkpoints, &["a"]);
    assert!(matches!(failed, Err(Error::Full)));
    for checkpoints in [checkpoints, Checkpoints::new(kernel.clone())] {
        let version = checkpoints.version(&first, "a").unwrap();
        assert!(data(version) == Some(b"one".to_vec()));
    }
}

use std::{
    ffi::OsStr,
    fs,
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

use akash_kernel::{
    Fingerprint, Kernel, LinuxKernel, ProjectRecovery, RecoveryFolder, RecoveryKind,
};
use tempfile::TempDir;

struct Folder {
    dir: TempDir,
    recovery: ProjectRecovery,
}

impl Folder {
    fn new() -> Self {
        let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        let root = dir.path();
        fs::create_dir(root.join("work")).unwrap();
        let kernel = LinuxKernel::new(root.join("data"), root.join("keys"), "127.0.0.1:0");
        let kernel = kernel.unwrap().with_project(root.join("work")).unwrap();
        let recovery = kernel.recovery(kernel.projects()[0].identity()).unwrap();
        assert!(kernel.recovery("another project").is_none());
        Self { dir, recovery }
    }

    fn at(&self, path: impl AsRef<Path>) -> PathBuf {
        self.dir.path().join("work").join(path)
    }

    fn root(&self) -> RecoveryFolder<'_> {
        self.recovery.root().unwrap()
    }

    #[cfg(windows)]
    fn names(&self) -> Vec<String> {
        let names = fs::read_dir(self.at("")).unwrap();
        let mut names: Vec<_> = names
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

fn name(name: &str) -> &OsStr {
    name.as_ref()
}

fn read(folder: &RecoveryFolder, file: &str) -> (String, Fingerprint) {
    let mut file = folder.open(name(file)).unwrap();
    let mut text = String::new();
    file.read_to_string(&mut text).unwrap();
    assert_eq!(file.size(), text.len() as u64);
    (text, file.settled().unwrap().unwrap())
}

fn put(
    folder: &RecoveryFolder,
    file: &str,
    expected: Option<&Fingerprint>,
    text: &str,
) -> io::Result<()> {
    let mut fill = |out: &mut dyn Write| out.write_all(text.as_bytes());
    folder.put(name(file), expected, 0o644, &mut fill)
}

#[cfg(unix)]
fn link(to: &Path, at: &Path) {
    std::os::unix::fs::symlink(to, at).unwrap();
}

#[cfg(windows)]
fn link(to: &Path, at: &Path) {
    junction::create(to, at).unwrap();
}

#[test]
fn hidden_private_and_linked_files_can_be_read() {
    let folder = Folder::new();
    fs::create_dir_all(folder.at(".git/refs")).unwrap();
    for (path, text) in [(".git/HEAD", "ref"), (".env", "private"), ("twin", "two")] {
        fs::write(folder.at(path), text).unwrap();
    }
    fs::hard_link(folder.at("twin"), folder.at("alias")).unwrap();
    let root = folder.root();
    let mut entries = root.entries(4).unwrap();
    entries.sort_by(|(a, _), (b, _)| a.cmp(b));
    let file = |file: &str| (file.into(), RecoveryKind::File);
    let git = (".git".into(), RecoveryKind::Folder);
    assert_eq!(entries, [file(".env"), git, file("alias"), file("twin")]);
    let more = root.entries(3).unwrap_err();
    assert_eq!(more.kind(), ErrorKind::FileTooLarge);

    let git = root.folder(name(".git")).unwrap();
    assert_eq!(read(&git, "HEAD").0, "ref");
    assert_eq!(read(&root, ".env").0, "private");
    assert_eq!(read(&root, "alias").0, "two");
}

#[test]
fn a_link_is_never_followed() {
    let folder = Folder::new();
    let outside = folder.dir.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("text"), "outside").unwrap();
    link(&outside, &folder.at("way"));
    let root = folder.root();
    assert_eq!(
        root.entries(9).unwrap(),
        [("way".into(), RecoveryKind::Link)]
    );
    assert!(root.folder(name("way")).is_err());
    assert!(root.open(name("way")).is_err());
    assert!(root.remove_folder(name("way")).is_err());
    assert_eq!(fs::read(outside.join("text")).unwrap(), b"outside");

    let (_, print) = root.link(name("way")).unwrap();
    root.remove(name("way"), &print).unwrap();
    assert!(!folder.at("way").exists());
    assert_eq!(fs::read(outside.join("text")).unwrap(), b"outside");
}

#[test]
fn only_what_was_seen_is_replaced_or_removed() {
    let folder = Folder::new();
    fs::write(folder.at("a"), "one").unwrap();
    let root = folder.root();
    let (_, one) = read(&root, "a");
    put(&root, "a", Some(&one), "second").unwrap();
    let (text, second) = read(&root, "a");
    assert_eq!(text, "second");

    fs::write(folder.at("a"), "by someone else").unwrap();
    for outdated in [&one, &second] {
        let kept = put(&root, "a", Some(outdated), "lost").unwrap_err();
        assert_eq!(kept.kind(), ErrorKind::AlreadyExists);
        let kept = root.remove(name("a"), outdated).unwrap_err();
        assert_eq!(kept.kind(), ErrorKind::AlreadyExists);
    }
    let taken = put(&root, "a", None, "lost").unwrap_err();
    assert_eq!(taken.kind(), ErrorKind::AlreadyExists);
    assert!(root.make_folder(name("a")).is_err());
    assert!(root.put_link(name("a"), None, name("b")).is_err());
    let (text, now) = read(&root, "a");
    assert_eq!(text, "by someone else");
    root.remove(name("a"), &now).unwrap();
    assert_eq!(fs::read_dir(folder.at("")).unwrap().count(), 0);
}

#[test]
fn what_changes_while_it_is_read_is_noticed() {
    let folder = Folder::new();
    fs::write(folder.at("log"), "one line").unwrap();
    let root = folder.root();
    let mut file = root.open(name("log")).unwrap();
    let mut start = [0; 3];
    file.read_exact(&mut start).unwrap();
    let mut log = fs::OpenOptions::new().append(true).open(folder.at("log"));
    log.as_mut().unwrap().write_all(b", another").unwrap();
    assert!(file.settled().unwrap().is_none());
    let (_, now) = read(&root, "log");
    assert!(root.open(name("log")).unwrap().is(&now));
}

#[test]
fn a_file_that_cannot_be_written_whole_changes_nothing() {
    let folder = Folder::new();
    fs::write(folder.at("a"), "old").unwrap();
    let root = folder.root();
    let (_, old) = read(&root, "a");
    let mut half = |out: &mut dyn Write| {
        out.write_all(b"half")?;
        Err(ErrorKind::StorageFull.into())
    };
    for (file, expected) in [("a", Some(&old)), ("new", None)] {
        let failed = root.put(name(file), expected, 0o644, &mut half);
        assert_eq!(failed.unwrap_err().kind(), ErrorKind::StorageFull);
    }
    // The draft of this one is write-protected already when its place turns out to be taken.
    let mut fill = |out: &mut dyn Write| out.write_all(b"new");
    let failed = root.put(name("a"), None, 0o444, &mut fill);
    assert_eq!(failed.unwrap_err().kind(), ErrorKind::AlreadyExists);
    assert_eq!(read(&root, "a"), ("old".into(), old));
    assert_eq!(fs::read_dir(folder.at("")).unwrap().count(), 1);
}

#[test]
fn only_the_spelling_of_a_name_can_change() {
    let folder = Folder::new();
    fs::create_dir(folder.at("Src")).unwrap();
    fs::write(folder.at("Src/a"), "one").unwrap();
    fs::write(folder.at("other"), "two").unwrap();
    let root = folder.root();
    let spelled = |asked: &str| root.spelled(name(asked)).unwrap();
    assert_eq!(spelled("Src"), Some("Src".into()));
    assert_eq!(spelled("src"), cfg!(windows).then(|| "Src".into()));
    assert_eq!(spelled("missing"), None);
    root.respell(name("Src"), name("src")).unwrap();
    assert_eq!(spelled("src"), Some("src".into()));
    let taken = root.respell(name("src"), name("other")).unwrap_err();
    assert_eq!(taken.kind(), ErrorKind::AlreadyExists);
    let mut entries = root.entries(9).unwrap();
    entries.sort_by(|(a, _), (b, _)| a.cmp(b));
    let kinds = [RecoveryKind::File, RecoveryKind::Folder];
    assert_eq!(
        entries,
        [("other".into(), kinds[0]), ("src".into(), kinds[1])]
    );
    assert_eq!(fs::read(folder.at("src/a")).unwrap(), b"one");
}

#[test]
fn only_what_was_left_half_done_is_cleared() {
    let folder = Folder::new();
    let drafts = folder.recovery.drafts();
    assert_ne!(drafts, Folder::new().recovery.drafts());
    let mut fill = |out: &mut dyn Write| {
        let mut names = fs::read_dir(folder.at("")).unwrap();
        let name = names.next().unwrap().unwrap().file_name();
        assert!(name.to_str().unwrap().starts_with(drafts));
        out.write_all(b"whole")
    };
    let put = folder.root().put(name("a"), None, 0o644, &mut fill);
    put.unwrap();

    let write = |path: &str| {
        let path = folder.at(path.replace('*', drafts));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "text").unwrap();
    };
    let outside = folder.dir.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("text"), "outside").unwrap();
    link(&outside, &folder.at(format!("{drafts}-9")));
    let left = ["*-0", ".git/objects/12/*-7", "deep/er/*-3", "*=Src/*-4"];
    // Neither a folder nor another name is one.
    let others = [
        "*",
        "*-",
        "*-7.txt",
        "*-8/a",
        ".akash-0123456789abcdef-0",
        "deep/er/b",
        "*=Src/c",
        "*=taken",
        "taken",
    ];
    left.iter().chain(&others).for_each(|path| write(path));
    let protected = folder.at(format!(".git/objects/12/{drafts}-7"));
    let mut mode = fs::metadata(&protected).unwrap().permissions();
    mode.set_readonly(true);
    fs::set_permissions(&protected, mode).unwrap();

    let clear = |drafts: &str, levels| folder.recovery.clear(&[drafts.into()], levels);
    for wrong in ["", "a", ".akash-", ".akash-0123456789abcde", "deep/er/b"] {
        clear(wrong, 9).unwrap();
        assert!(folder.at("a").exists() && folder.at("deep/er/b").exists());
    }
    assert!(clear(drafts, 1).is_err());
    assert!(folder.at(format!("deep/er/{drafts}-3")).exists());
    let taken = clear(drafts, 9).unwrap_err();
    assert_eq!(taken.kind(), ErrorKind::AlreadyExists);

    let there = |path: &str| {
        let path = path.replace('*', drafts);
        fs::symlink_metadata(folder.at(path)).is_ok()
    };
    for path in left.into_iter().chain(["*-9", "*=Src", "Src/*-4"]) {
        assert!(!there(path), "{path}");
    }
    let others = others.map(|path| path.replace("*=Src", "Src"));
    for path in others.iter().map(String::as_str).chain(["a"]) {
        assert!(there(path), "{path}");
    }
    assert_eq!(fs::read(outside.join("text")).unwrap(), b"outside");

    fs::remove_file(folder.at("taken")).unwrap();
    clear(drafts, 9).unwrap();
    assert!(there("taken") && !there("*=taken"));
}
/// Git protects everything it stores.
#[test]
fn a_write_protected_file_can_be_replaced_and_removed() {
    let folder = Folder::new();
    let root = folder.root();
    let mut fill = |out: &mut dyn Write| out.write_all(b"object");
    root.put(name("a"), None, 0o444, &mut fill).unwrap();
    assert!(
        fs::metadata(folder.at("a"))
            .unwrap()
            .permissions()
            .readonly()
    );
    assert_eq!(root.open(name("a")).unwrap().mode(), 0o444);
    let (_, print) = read(&root, "a");
    root.put(name("a"), Some(&print), 0o444, &mut fill).unwrap();
    let (_, print) = read(&root, "a");
    root.remove(name("a"), &print).unwrap();
    assert!(!folder.at("a").exists());
}

#[test]
fn only_an_empty_folder_is_removed() {
    let folder = Folder::new();
    let root = folder.root();
    let inner = root.make_folder(name("inner")).unwrap();
    put(&inner, "a", None, "text").unwrap();
    assert!(root.remove_folder(name("inner")).is_err());
    let (_, print) = read(&inner, "a");
    inner.remove(name("a"), &print).unwrap();
    drop(inner);
    root.remove_folder(name("inner")).unwrap();
    assert!(!folder.at("inner").exists());
}

/// A scanner, Git or AkashOS itself, while they read something.
#[cfg(windows)]
#[test]
fn what_another_program_has_open_for_a_moment_is_waited_for() {
    use std::{os::windows::fs::OpenOptionsExt, thread, time::Duration, time::Instant};

    let folder = Folder::new();
    let root = folder.root();
    // Others may read and write it meanwhile, but not remove it or give it another name.
    let hold = |path: &str| {
        let mut options = fs::OpenOptions::new();
        let folders_too = 0x0200_0000;
        options.read(true).share_mode(3).custom_flags(folders_too);
        options.open(folder.at(path)).unwrap()
    };
    let for_a_moment = |path: &str| {
        let held = hold(path);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(150));
            drop(held);
        });
    };
    fs::create_dir(folder.at("empty")).unwrap();
    for name in ["old", "changed", "spelled"] {
        fs::write(folder.at(name), "before").unwrap();
    }

    for_a_moment("empty");
    root.remove_folder(name("empty")).unwrap();
    for_a_moment("old");
    let print = read(&root, "old").1;
    root.remove(name("old"), &print).unwrap();
    for_a_moment("changed");
    let print = read(&root, "changed").1;
    put(&root, "changed", Some(&print), "after").unwrap();
    for_a_moment("spelled");
    root.respell(name("spelled"), name("Spelled")).unwrap();
    assert_eq!(folder.names(), ["Spelled", "changed"]);
    assert_eq!(read(&root, "changed").0, "after");

    // Whoever keeps it open holds up everything only once.
    let _held = hold("changed");
    let print = read(&root, "changed").1;
    let start = Instant::now();
    for _ in 0..20 {
        assert!(put(&root, "changed", Some(&print), "late").is_err());
        assert!(root.remove(name("changed"), &print).is_err());
    }
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(folder.names(), ["Spelled", "changed"]);
    assert_eq!(read(&root, "changed").0, "after");
}

#[test]
fn no_name_leads_out_of_its_folder() {
    let folder = Folder::new();
    let outside = folder.dir.path().join("secret");
    fs::write(&outside, "outside").unwrap();
    fs::create_dir(folder.at("inner")).unwrap();
    fs::write(folder.at("inner/a"), "inside").unwrap();
    let root = folder.root();
    let (_, print) = read(&root.folder(name("inner")).unwrap(), "a");
    let absolute = outside.to_str().unwrap();
    for bad in [
        "",
        ".",
        "..",
        "../secret",
        "inner/a",
        "inner/",
        "/",
        absolute,
    ] {
        assert!(root.open(name(bad)).is_err(), "{bad}");
        assert!(root.folder(name(bad)).is_err(), "{bad}");
        assert!(root.link(name(bad)).is_err(), "{bad}");
        assert!(root.make_folder(name(bad)).is_err(), "{bad}");
        assert!(root.put_link(name(bad), None, name("a")).is_err(), "{bad}");
        assert!(root.respell(name("inner"), name(bad)).is_err(), "{bad}");
        assert!(root.respell(name(bad), name("new")).is_err(), "{bad}");
        assert!(root.spelled(name(bad)).is_err(), "{bad}");
        assert!(put(&root, bad, None, "x").is_err(), "{bad}");
        assert!(put(&root, bad, Some(&print), "x").is_err(), "{bad}");
        assert!(root.remove(name(bad), &print).is_err(), "{bad}");
        assert!(root.remove_folder(name(bad)).is_err(), "{bad}");
    }
    assert_eq!(fs::read(&outside).unwrap(), b"outside");
    assert_eq!(fs::read(folder.at("inner/a")).unwrap(), b"inside");
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::os::unix::{ffi::OsStrExt, fs::PermissionsExt};

    #[test]
    fn permissions_come_back() {
        let folder = Folder::new();
        let root = folder.root();
        let mode =
            |path: &str| fs::metadata(folder.at(path)).unwrap().permissions().mode() & 0o7777;
        for (file, bits) in [("run", 0o755), ("own", 0o600), ("shared", 0o664)] {
            let mut fill = |out: &mut dyn Write| out.write_all(b"#!/bin/sh");
            root.put(name(file), None, bits, &mut fill).unwrap();
            assert_eq!(
                (mode(file), root.open(name(file)).unwrap().mode()),
                (bits, bits)
            );
        }
        let inner = root.make_folder(name("inner")).unwrap();
        inner.set_mode(0o700).unwrap();
        assert_eq!((mode("inner"), inner.mode().unwrap()), (0o700, 0o700));
    }

    #[test]
    fn a_folder_keeps_that_what_is_made_in_it_belongs_to_its_group() {
        let folder = Folder::new();
        let root = folder.root();
        let mode =
            |path: &str| fs::metadata(folder.at(path)).unwrap().permissions().mode() & 0o7777;
        let own = root.make_folder(name("own")).unwrap();
        own.set_mode(0o2770).unwrap();
        assert_eq!((mode("own"), own.mode().unwrap()), (0o2770, 0o2770));
        let inner = own.make_folder(name("inner")).unwrap();
        for bits in [0o700, 0o755] {
            inner.set_mode(bits).unwrap();
            assert_eq!(mode("own/inner"), 0o2000 | bits);
        }
        let mut fill = |out: &mut dyn Write| out.write_all(b"#!/bin/sh");
        own.put(name("run"), None, 0o6755, &mut fill).unwrap();
        assert_eq!(mode("own/run"), 0o755);
    }

    #[test]
    fn any_name_and_any_link_can_be_there() {
        let folder = Folder::new();
        let root = folder.root();
        let odd = OsStr::from_bytes(b"\xff\n:\\");
        let far = OsStr::from_bytes(b"/nowhere/\xfe");
        root.put(odd, None, 0o644, &mut |out| out.write_all(b"odd"))
            .unwrap();
        root.put_link(name("far"), None, far).unwrap();
        assert_eq!(fs::read(folder.at(odd)).unwrap(), b"odd");
        assert_eq!(fs::read_link(folder.at("far")).unwrap(), Path::new(far));
        let (to, print) = root.link(name("far")).unwrap();
        assert_eq!(to, far);
        root.put_link(name("far"), Some(&print), odd).unwrap();
        assert_eq!(fs::read_link(folder.at("far")).unwrap(), Path::new(odd));
        assert_eq!(root.entries(9).unwrap().len(), 2);
    }

    #[test]
    fn a_pipe_does_not_hold_anyone_up() {
        let folder = Folder::new();
        let made = std::process::Command::new("mkfifo")
            .arg(folder.at("pipe"))
            .status();
        assert!(made.unwrap().success());
        let root = folder.root();
        assert_eq!(
            root.entries(9).unwrap(),
            [("pipe".into(), RecoveryKind::Other)]
        );
        assert!(root.open(name("pipe")).is_err());
    }
}

//! A drive that others need too.

use akash_checkpoints::Error;

use crate::{Folder, data, noise};

const MB: u64 = 1 << 20;

#[test]
fn old_ones_go_when_others_need_the_drive() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    machine.set_disk(256 * MB, 0);
    let noise = noise(100_000);
    let mut n = 0;
    // Each one keeps a file that takes 128 KiB.
    let mut save = |times: usize| {
        for _ in 0..times {
            n += 1;
            folder.write("file", [&u32::to_le_bytes(n), &noise[..]].concat());
            folder.save_all(&checkpoints);
        }
        checkpoints.list(&*folder.project).unwrap().len() as u64
    };
    assert_eq!(save(40), 40);
    let (_, before) = machine.room();
    assert!(before > 5 * MB, "{before}");

    machine.set_disk(256 * MB, 248 * MB - before);
    let left: Vec<_> = (0..30).map(|_| save(1)).collect();
    // They stay between three quarters of what the file takes and an eighth less, and the drive
    // hardly notices them any more.
    let (_, ours) = machine.room();
    assert!(ours < before * 5 / 4, "{before} {ours}");
    let most = ours * 3 / 4 / (128 << 10);
    assert!(
        left.iter()
            .all(|left| (before / (232 << 10)..=most).contains(left)),
        "{most} {left:?}"
    );

    machine.set_disk(256 * MB, 0);
    let last = left[left.len() - 1];
    assert_eq!(save(20), last + 20);
}

/// Files of 1 MB, each with something else in it.
fn write_large(folder: &Folder, files: usize) {
    let mut contents = noise(1_000_000);
    for n in 0..files {
        contents[..8].copy_from_slice(&n.to_le_bytes());
        folder.write(&format!("large/{n}"), &contents);
    }
}

/// How much was missing, in pieces of 1 MB.
fn short<T>(saved: Result<T, Error>) -> u64 {
    match saved.map(drop) {
        Err(Error::Short { needs, .. }) => needs >> 20,
        other => panic!("{other:?}"),
    }
}

#[test]
fn what_does_not_fit_is_refused_and_the_last_room_is_left() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    folder.write("file", "one");
    let first = folder.save_all(&checkpoints);
    write_large(&folder, 12);
    folder.write("8 MB", noise(8_000_000));
    folder.write("1 MB", noise(1_000_000));
    // A twentieth of it stays free, so there is room for five of them.
    machine.set_disk(200 * MB, 185 * MB);
    let refused = checkpoints
        .save(&*folder.project, "Before a test")
        .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "Keeping this version takes about 22 MB. The disk has 16 MB left, and AkashOS always leaves 10 MB free."
    );
    assert_eq!(short(folder.keep(&checkpoints, &["8 MB"])), 8);
    assert_eq!(checkpoints.list(&*folder.project).unwrap().len(), 1);

    folder.keep(&checkpoints, &["1 MB"]).unwrap();
    assert!(machine.room().0 > 10 * MB);
    let first = checkpoints.version(&first.id, "file").unwrap();
    assert_eq!(data(first), Some(b"one".into()));
    machine.set_disk(200 * MB, 0);
    folder.save_all(&checkpoints);
}

#[test]
fn a_small_project_is_saved_where_others_took_the_last_room() {
    let folder = Folder::new();
    let (checkpoints, machine) = folder.whole();
    machine.set_disk(1_000 * MB, 990 * MB);
    folder.write("file", noise(500_000));
    folder.save_all(&checkpoints);
    folder.write("file", noise(500_001));
    folder.keep(&checkpoints, &["file"]).unwrap();
    assert_eq!(checkpoints.list(&*folder.project).unwrap().len(), 2);
}

#[test]
fn others_can_take_the_room_meanwhile() {
    // What is stored ahead comes in parts of 16 MB. The room goes with the first of them.
    for files in [20, 36] {
        let folder = Folder::new();
        let (checkpoints, machine) = folder.whole();
        write_large(&folder, files);
        machine.set_disk(1_000 * MB, 0);
        machine.set_disk_later(8 * MB, 1_000 * MB, 975 * MB);
        let saved = checkpoints.save(&*folder.project, "Before a test");
        assert_eq!(short(saved), files as u64);
        assert!(checkpoints.list(&*folder.project).unwrap().is_empty());
    }
}

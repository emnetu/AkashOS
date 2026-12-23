//! A drive that others need too.

use crate::{Folder, noise};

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

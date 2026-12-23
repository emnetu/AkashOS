//! What a person saved must still be there after a restart, however abrupt.

use std::{
    env, fs,
    io::{BufRead, BufReader},
    path::Path,
    process::{Command, Stdio},
    sync::Arc,
};

use akash_fs::AkashFs;
use akash_kernel::{Kernel, LinuxKernel, MemoryKernel};
use akash_proto::{Item, ItemBody, ItemId, Metric, Note, Point, Rollup, Unit};

const FOLDER: &str = "AKASH_KILL_TEST_FOLDER";

fn note(n: u32) -> Item {
    Item {
        id: ItemId(format!("note-{n}")),
        title: format!("Note {n}"),
        created_ms: 0,
        updated_ms: n.into(),
        tags: Vec::new(),
        links: Vec::new(),
        sample: false,
        body: ItemBody::Note(Note {
            text: "Lamps, hinges and paper. ".repeat(40),
        }),
    }
}

fn open(folder: &Path) -> AkashFs {
    let kernel = LinuxKernel::new(folder.join("volumes"), folder.join("keys"), "127.0.0.1:0");
    AkashFs::open(Arc::new(kernel.unwrap())).unwrap()
}

#[test]
fn saved_items_survive_an_abrupt_kill() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("abrupt-kill");
    let _ = fs::remove_dir_all(&folder);
    let mut writer = Command::new(env::current_exe().unwrap())
        .args(["--exact", "write_until_killed", "--ignored", "--nocapture"])
        .env(FOLDER, &folder)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut saved = 0;
    for line in BufReader::new(writer.stdout.take().unwrap()).lines() {
        let line = line.unwrap();
        if let Some(n) = line.strip_prefix("saved ") {
            saved = n.parse().unwrap();
            if saved == 40 {
                writer.kill().unwrap();
            }
        }
    }
    writer.wait().unwrap();
    assert!(
        (40..LIMIT).contains(&saved),
        "killed while writing: {saved}"
    );

    let fs = open(&folder);
    for n in 1..=saved {
        assert_eq!(fs.get(&note(n).id).unwrap(), Some(note(n)));
    }
    fs.put(note(0)).unwrap();
    drop(fs);
    assert_eq!(open(&folder).get(&note(0).id).unwrap(), Some(note(0)));
    fs::remove_dir_all(folder).unwrap();
}

const LIMIT: u32 = 5_000;

#[test]
#[ignore = "started, and killed, by saved_items_survive_an_abrupt_kill"]
fn write_until_killed() {
    let Some(folder) = env::var_os(FOLDER) else {
        return;
    };
    let fs = open(Path::new(&folder));
    for n in 1..=LIMIT {
        fs.put(note(n)).unwrap();
        println!("saved {n}");
    }
}

#[test]
fn records_are_kept_apart_by_space() {
    let kernel = Arc::new(MemoryKernel::new(0).unwrap());
    let fs = AkashFs::open(kernel.clone()).unwrap();
    fs.set_record("canvas", "b", b"second").unwrap();
    fs.set_record("canvas", "a", b"first").unwrap();
    fs.set_record("canvas-old", "a", b"other").unwrap();
    fs.set_record("can", "z", b"other").unwrap();
    drop(fs);

    let fs = AkashFs::open(kernel).unwrap();
    let canvas = [("a", "first"), ("b", "second")]
        .map(|(key, value)| (key.to_owned(), value.as_bytes().to_vec()));
    assert_eq!(fs.records("canvas").unwrap(), canvas);
    assert_eq!(fs.record("canvas", "b").unwrap().unwrap(), b"second");
    assert!(fs.remove_record("canvas", "b").unwrap());
    assert!(!fs.remove_record("canvas", "b").unwrap());
    assert_eq!(fs.records("canvas").unwrap().len(), 1);
    assert_eq!(fs.record("canvas-old", "a").unwrap().unwrap(), b"other");
}

#[test]
fn review_a_damaged_item_cannot_shadow_another() {
    let kernel = Arc::new(MemoryKernel::new(0).unwrap());
    let fs = AkashFs::open(kernel.clone()).unwrap();
    fs.put_all(vec![note(0), note(1)]).unwrap();
    drop(fs);

    // Flip one bit in the second item's JSON id, not its table key.
    let volume = kernel.volume("akash").unwrap();
    let mut bytes = vec![0; volume.len().unwrap() as usize];
    volume.read_at(0, &mut bytes).unwrap();
    let id = br#""id":"note-1"#;
    let start = bytes.windows(id.len()).position(|w| w == id).unwrap();
    volume
        .write_at((start + id.len() - 1) as u64, b"0")
        .unwrap();
    volume.sync().unwrap();
    drop(volume);

    let fs = AkashFs::open(kernel).unwrap();
    assert_eq!(fs.get(&note(0).id).unwrap().unwrap().title, "Note 0");
}

#[test]
fn review_a_batch_with_a_nonfinite_reading_survives_all_or_none() {
    let kernel = Arc::new(MemoryKernel::new(0).unwrap());
    let fs = AkashFs::open(kernel.clone()).unwrap();
    let metric = Item {
        body: ItemBody::Metric(Metric {
            unit: Unit::Count,
            points: vec![Point {
                at_ms: 0,
                value: f64::INFINITY,
            }],
            step_ms: 86_400_000,
            goal: None,
            higher_is_better: true,
            rollup: Rollup::Sum,
            story: None,
        }),
        ..note(0)
    };
    let saved = fs.put_all(vec![metric, note(1)]).is_ok();
    drop(fs);

    let fs = AkashFs::open(kernel).unwrap();
    let present = [0, 1].map(|n| fs.get(&note(n).id).unwrap().is_some());
    assert_eq!(present, [saved; 2]);
}

#[test]
fn review_replaying_a_batch_does_not_restore_an_older_version() {
    let fs = AkashFs::open(Arc::new(MemoryKernel::new(0).unwrap())).unwrap();
    let mut latest = note(1);
    latest.title = "Final".into();
    let batch = || vec![note(1), latest.clone()];
    fs.put_all(batch()).unwrap();
    fs.put_all(batch()).unwrap();
    assert_eq!(fs.get(&latest.id).unwrap().unwrap().title, latest.title);
}

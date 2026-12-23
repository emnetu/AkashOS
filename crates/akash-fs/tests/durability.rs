//! What a person saved must still be there after a restart, however abrupt.

use std::{
    env, fs,
    io::{BufRead, BufReader},
    path::Path,
    process::{Command, Stdio},
    sync::Arc,
};

use akash_fs::{AkashFs, FsError, Query};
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
fn a_damaged_id_costs_nobody_an_item() {
    let kernel = Arc::new(MemoryKernel::new(0).unwrap());
    let fs = AkashFs::open(kernel.clone()).unwrap();
    fs.put_all(vec![note(0), note(1)]).unwrap();
    drop(fs);

    // One flipped bit: inside the item it now says "note-0", its key still says "note-1".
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
    for n in [0, 1] {
        assert_eq!(fs.get(&note(n).id).unwrap(), Some(note(n)));
    }
}

fn reading(at_ms: i64, value: f64) -> Item {
    Item {
        body: ItemBody::Metric(Metric {
            unit: Unit::Count,
            points: vec![Point { at_ms, value }],
            step_ms: 86_400_000,
            goal: None,
            higher_is_better: true,
            rollup: Rollup::Sum,
            story: None,
        }),
        ..note(0)
    }
}

#[test]
fn what_could_not_be_read_back_is_refused_with_its_whole_batch() {
    let kernel = Arc::new(MemoryKernel::new(0).unwrap());
    let fs = AkashFs::open(kernel.clone()).unwrap();
    let saved = fs.put_all(vec![note(1), reading(0, f64::INFINITY)]);
    assert!(matches!(saved, Err(FsError::Damaged(_))));

    let nothing = |fs: &AkashFs| [0, 1].map(|n| fs.get(&note(n).id).unwrap()) == [None, None];
    assert!(nothing(&fs));
    drop(fs);
    assert!(nothing(&AkashFs::open(kernel).unwrap()));
}

#[test]
fn extreme_times_lock_nobody_out() {
    for at_ms in [i64::MIN, i64::MAX] {
        let kernel = Arc::new(MemoryKernel::new(0).unwrap());
        let fs = AkashFs::open(kernel.clone()).unwrap();
        fs.put(reading(at_ms, 1.0)).unwrap();
        drop(fs);
        let fs = AkashFs::open(kernel).unwrap();
        assert_eq!(fs.get(&note(0).id).unwrap(), Some(reading(at_ms, 1.0)));
        assert_eq!(fs.find(&Query::default()).unwrap().len(), 1);
    }
}

#[test]
fn saving_a_batch_again_brings_no_older_version_back() {
    let fs = AkashFs::open(Arc::new(MemoryKernel::new(0).unwrap())).unwrap();
    let mut latest = note(1);
    latest.title = "Final".into();
    for _ in 0..2 {
        fs.put_all(vec![note(1), latest.clone()]).unwrap();
        assert_eq!(fs.get(&latest.id).unwrap().as_ref(), Some(&latest));
    }
}

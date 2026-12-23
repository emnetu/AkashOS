//! What a person saved must still be there after a restart, however abrupt.

use std::{
    env, fs,
    io::{BufRead, BufReader},
    path::Path,
    process::{Command, Stdio},
    sync::Arc,
};

use akash_fs::AkashFs;
use akash_kernel::{LinuxKernel, MemoryKernel};
use akash_proto::{Item, ItemBody, ItemId, Note};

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

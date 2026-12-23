//! What a person saved must still be there after a restart, however abrupt.

use std::{
    env, fs,
    io::{BufRead, BufReader},
    path::Path,
    process::{Command, Stdio},
    sync::Arc,
};

use akash_fs::{AkashFs, FsError, LOGINS, MAX_ITEM_BYTES, Query};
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

/// Looks at the data folder as someone would who copied it.
#[test]
fn a_changed_or_removed_login_is_in_none_of_the_data_files() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("logins");
    let _ = fs::remove_dir_all(&folder);
    let on_disk = |login: &[u8]| {
        let mut files = fs::read_dir(folder.join("volumes")).unwrap();
        files.any(|file| {
            let bytes = fs::read(file.unwrap().path()).unwrap();
            bytes.windows(10).any(|part| part == &login[..10])
        })
    };
    let (first, second) = (b"first seal".repeat(900), b"other seal".repeat(90));

    let store = open(&folder);
    store.set_record(LOGINS, "claude", &first).unwrap();
    drop(store);
    assert!(on_disk(&first));

    let store = open(&folder);
    assert_eq!(store.record(LOGINS, "claude").unwrap().unwrap(), first);
    store.set_record(LOGINS, "claude", &second).unwrap();
    drop(store);
    assert!(on_disk(&second) && !on_disk(&first));

    let store = open(&folder);
    let kept = [("claude".to_owned(), second.clone())];
    assert_eq!(store.records(LOGINS).unwrap(), kept);
    assert!(store.remove_record(LOGINS, "claude").unwrap());
    assert!(!store.remove_record(LOGINS, "claude").unwrap());
    drop(store);
    assert!(!on_disk(&second));
    fs::remove_dir_all(folder).unwrap();
}

/// Changes what is on the disk while no store is open.
fn overwrite(kernel: &dyn Kernel, old: &str, new: &str) {
    let volume = kernel.volume("akash").unwrap();
    let mut bytes = vec![0; volume.len().unwrap() as usize];
    volume.read_at(0, &mut bytes).unwrap();
    let is_old = |bytes: &[u8]| bytes == old.as_bytes();
    let start = bytes.windows(old.len()).position(is_old).unwrap();
    volume.write_at(start as u64, new.as_bytes()).unwrap();
    volume.sync().unwrap();
}

#[test]
fn a_damaged_id_costs_nobody_an_item() {
    let kernel = Arc::new(MemoryKernel::new(0).unwrap());
    let fs = AkashFs::open(kernel.clone()).unwrap();
    fs.put_all(vec![note(0), note(1)]).unwrap();
    drop(fs);

    // One flipped bit. The key still says "note-1".
    overwrite(&*kernel, r#""id":"note-1""#, r#""id":"note-0""#);
    let fs = AkashFs::open(kernel).unwrap();
    for n in [0, 1] {
        assert_eq!(fs.get(&note(n).id).unwrap(), Some(note(n)));
    }
}

#[test]
fn an_unreadable_item_costs_only_itself_and_the_log_does_not_quote_it() {
    let kernel = Arc::new(MemoryKernel::new(0).unwrap());
    let fs = AkashFs::open(kernel.clone()).unwrap();
    let mut diary = note(1);
    diary.title = "Dear diary".into();
    fs.put_all(vec![note(0), diary]).unwrap();
    drop(fs);

    // As after an update that expects something else in a field.
    overwrite(&*kernel, r#""title":"Dear"#, r#""links""#);
    let log = Path::new(env!("CARGO_TARGET_TMPDIR")).join("unreadable-item.log");
    let subscriber = tracing_subscriber::fmt()
        .with_writer(fs::File::create(&log).unwrap())
        .finish();
    let fs = tracing::subscriber::with_default(subscriber, || AkashFs::open(kernel)).unwrap();
    assert_eq!(fs.get(&note(0).id).unwrap(), Some(note(0)));
    assert_eq!(fs.get(&note(1).id).unwrap(), None);
    let said = fs::read_to_string(&log).unwrap();
    assert!(said.contains("note-1") && !said.contains("diary"), "{said}");
    fs::remove_file(log).unwrap();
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
fn a_metric_that_could_not_be_read_back_is_refused_with_its_whole_batch() {
    let with_goal = |goal| {
        let mut item = reading(0, 1.0);
        if let ItemBody::Metric(metric) = &mut item.body {
            metric.goal = Some(goal);
        }
        item
    };
    // Comes first by id, so it is written before the metric is refused.
    let other = Item {
        id: "a-note".into(),
        ..note(1)
    };
    for metric in [
        reading(0, f64::INFINITY),
        reading(0, f64::NAN),
        with_goal(f64::NEG_INFINITY),
        with_goal(f64::NAN),
    ] {
        let kernel = Arc::new(MemoryKernel::new(0).unwrap());
        let fs = AkashFs::open(kernel.clone()).unwrap();
        fs.put(with_goal(8.0)).unwrap();
        let saved = fs.put_all(vec![other.clone(), metric.clone()]);
        assert!(
            matches!(&saved, Err(FsError::NotFinite(id)) if *id == metric.id),
            "{saved:?} for {metric:?}"
        );

        let as_before = |fs: &AkashFs| {
            assert_eq!(fs.get(&metric.id).unwrap(), Some(with_goal(8.0)));
            assert_eq!(fs.get(&other.id).unwrap(), None);
        };
        as_before(&fs);
        drop(fs);
        as_before(&AkashFs::open(kernel).unwrap());
    }
}

#[test]
fn an_item_over_the_limit_is_refused_with_its_whole_batch() {
    let of_size = |n, bytes| {
        let mut item = note(n);
        let around = serde_json::to_vec(&item).unwrap().len();
        if let ItemBody::Note(note) = &mut item.body {
            let more = bytes - around;
            note.text.push_str(&"x".repeat(more));
        }
        item
    };
    let kernel = Arc::new(MemoryKernel::new(0).unwrap());
    let fs = AkashFs::open(kernel.clone()).unwrap();
    let largest = of_size(1, MAX_ITEM_BYTES);
    fs.put(largest.clone()).unwrap();
    // Before the larger one by id, so it is written before that is refused.
    let larger = of_size(2, MAX_ITEM_BYTES + 1);
    let saved = fs.put_all(vec![note(0), larger.clone()]);
    assert!(
        matches!(&saved, Err(FsError::TooLarge { id, bytes })
            if *id == larger.id && *bytes == MAX_ITEM_BYTES + 1),
        "{saved:?}"
    );

    let as_before = |fs: &AkashFs| {
        assert!(fs.get(&largest.id).unwrap() == Some(largest.clone()));
        assert_eq!(fs.find(&Query::default()).unwrap().len(), 1);
    };
    as_before(&fs);
    drop(fs);
    as_before(&AkashFs::open(kernel).unwrap());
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

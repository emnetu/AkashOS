//! The sample world follows the calendar without touching what the person did.

use std::sync::Arc;

use akash_fs::AkashFs;
use akash_kernel::MemoryKernel;
use akash_proto::{Item, ItemBody, ItemId, Note};

const DAY: i64 = 24 * 60 * 60 * 1000;
/// Thursday 12 March 2026, 11:30 for someone eight hours behind UTC.
const NOW: i64 = 20_524 * DAY + (19 * 60 + 30) * 60 * 1000;
const OFFSET_MIN: i32 = -480;

fn own_note() -> Item {
    Item {
        id: "note-mine".into(),
        title: "Mine".into(),
        created_ms: NOW,
        updated_ms: NOW,
        tags: Vec::new(),
        links: Vec::new(),
        sample: false,
        body: ItemBody::Note(Note {
            text: "Call the plumber.".into(),
        }),
    }
}

fn start_of(fs: &AkashFs, event: &str) -> i64 {
    match fs.get(&event.into()).unwrap().unwrap().body {
        ItemBody::Event(event) => event.start_ms,
        _ => panic!("{event} is an event"),
    }
}

#[test]
fn a_new_day_moves_only_what_the_person_left_alone() {
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let fs = AkashFs::open(kernel.clone()).unwrap();
    assert!(fs.prepare_sample_world(OFFSET_MIN).unwrap());
    assert!(!fs.prepare_sample_world(OFFSET_MIN).unwrap());

    let headcount = ItemId::from("todo-headcount");
    let mut done = fs.get(&headcount).unwrap().unwrap();
    if let ItemBody::Todo(todo) = &mut done.body {
        todo.done = true;
    }
    fs.put(done.clone()).unwrap();
    let letter = ItemId::from("email-library-loans");
    assert!(fs.remove(&letter).unwrap());
    fs.put(own_note()).unwrap();
    // Saving something exactly as it was is not a change.
    let dentist = fs.get(&"event-dentist".into()).unwrap().unwrap();
    fs.put(dentist).unwrap();
    let (dentist, launch) = (
        start_of(&fs, "event-dentist"),
        start_of(&fs, "event-moth-launch"),
    );

    let mut fs = fs;
    for days in [1, 5] {
        drop(fs);
        kernel.set_now_ms(NOW + days * DAY);
        fs = AkashFs::open(kernel.clone()).unwrap();
        assert!(fs.prepare_sample_world(OFFSET_MIN).unwrap());
        assert_eq!(start_of(&fs, "event-dentist"), dentist + days * DAY);
        assert_eq!(start_of(&fs, "event-moth-launch"), launch + days * DAY);
        assert_eq!(fs.get(&headcount).unwrap().as_ref(), Some(&done));
        assert_eq!(fs.get(&letter).unwrap(), None);
        assert_eq!(fs.get(&own_note().id).unwrap(), Some(own_note()));
        assert!(!fs.prepare_sample_world(OFFSET_MIN).unwrap());
    }
}

#[test]
fn the_revision_tells_when_an_item_changed() {
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let fs = AkashFs::open(kernel.clone()).unwrap();
    let mut last = fs.revision();
    let mut went_up = || {
        let before = std::mem::replace(&mut last, fs.revision());
        before < last
    };
    fs.prepare_sample_world(OFFSET_MIN).unwrap();
    assert!(went_up());
    fs.put(own_note()).unwrap();
    assert!(went_up());

    fs.prepare_sample_world(OFFSET_MIN).unwrap();
    fs.put(own_note()).unwrap();
    fs.remove(&"note-missing".into()).unwrap();
    fs.set_record("canvas", "a", b"pinned").unwrap();
    assert!(!went_up());

    fs.remove(&own_note().id).unwrap();
    assert!(went_up());
    kernel.set_now_ms(NOW + DAY);
    fs.prepare_sample_world(OFFSET_MIN).unwrap();
    assert!(went_up());
}

#[test]
fn a_store_in_use_is_left_without_a_sample_world() {
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let fs = AkashFs::open(kernel).unwrap();
    fs.put(own_note()).unwrap();
    assert!(!fs.prepare_sample_world(OFFSET_MIN).unwrap());
    assert_eq!(fs.get(&"event-dentist".into()).unwrap(), None);
}

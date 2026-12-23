//! What can't be seen from outside: power cuts, the room in use, damaged entries, and what
//! is on the disk.

use std::{
    collections::BTreeSet,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use akash_kernel::{Kernel, MemoryKernel};
use akash_proto::{
    Appearance, ItemBody, Layout, Note, PlacementContent, Provenance, ProviderId, VIEW_VERSION,
    ViewSpec,
};

use super::*;
use crate::{
    LOGINS,
    testing::{Watched, login, on_the_disk},
};

const DAY: i64 = 24 * 60 * 60 * 1_000;

fn new() -> (Arc<MemoryKernel>, AkashFs) {
    let kernel = Arc::new(MemoryKernel::new(0).unwrap());
    let fs = AkashFs::open(kernel.clone()).unwrap();
    (kernel, fs)
}

fn note(id: &str, text: &str) -> Item {
    Item {
        id: id.into(),
        title: format!("Note {id}"),
        created_ms: 0,
        updated_ms: 0,
        tags: Vec::new(),
        links: Vec::new(),
        sample: false,
        body: ItemBody::Note(Note { text: text.into() }),
    }
}

fn pin(id: &str, x: f64, text: &str) -> Placement {
    let view = ViewSpec {
        version: VIEW_VERSION,
        id: "view".into(),
        request: String::new(),
        title: "This week".into(),
        summary: Some(text.into()),
        layout: Layout::Focus,
        cards: Vec::new(),
        evidence: None,
        followups: Vec::new(),
        words: None,
        provenance: Provenance::Local,
        created_ms: 0,
    };
    Placement {
        id: id.into(),
        x,
        y: 0.0,
        width: 400.0,
        z: 1,
        content: PlacementContent::View { view },
    }
}

/// Long enough that a change around it doesn't keep all of it again.
fn long(word: &str) -> String {
    word.repeat(2_000 / word.len())
}

fn undo_last(by: &By) {
    undo(by, by.fs.newest_undoable().unwrap().unwrap().seq);
}

/// For an undo that has only just happened.
fn undo_that_undo(by: &By) {
    undo(by, changes(by.fs)[0].seq);
}

fn undo(by: &By, seq: u64) {
    let outcome = by.undo(seq).unwrap();
    assert!(matches!(outcome, Some(UndoOutcome::Done { .. })));
}

fn changes(fs: &AkashFs) -> Vec<PastChange> {
    let query = HistoryQuery {
        limit: 200,
        ..HistoryQuery::default()
    };
    let entries = fs.history(&query).unwrap().entries.into_iter();
    entries.map(|HistoryEntry::Change(change)| change).collect()
}

fn numbers(fs: &AkashFs) -> Vec<u64> {
    changes(fs).iter().map(|change| change.seq).collect()
}

fn all<K: Key + 'static, V: Value + 'static>(
    store: &Store,
    table: TableDefinition<K, V>,
) -> Vec<String> {
    let store = store.read().unwrap();
    let entries = store.table(table).unwrap();
    let entries = entries.iter().unwrap().map(|entry| {
        let (key, value) = entry.unwrap();
        format!("{table} {:?}: {:?}", key.value(), value.value())
    });
    entries.collect()
}

/// The room in use, which has to be the sum of what the entries take.
fn in_use(fs: &AkashFs) -> u64 {
    let store = fs.store.read().unwrap();
    let rows = store.table(ROWS).unwrap();
    let sizes = rows.iter().unwrap().map(|row| row.unwrap().1.value().1);
    assert_eq!(store.totals().unwrap().1, sizes.sum::<u64>());
    store.totals().unwrap().1
}

fn everything(store: &Store) -> Vec<String> {
    [
        all(store, ITEMS),
        all(store, SAMPLES),
        all(store, RECORDS),
        all(store, ROWS),
        all(store, REPLACED),
        all(store, STATES),
        all(store, TOTALS),
    ]
    .concat()
}

/// Cuts the power before every single step the store takes on its volume, and checks that
/// what comes back is all of a change with its entries, or none of it.
#[test]
fn a_change_and_its_entry_survive_a_power_cut_together() {
    let theirs = |by: &By| Settings {
        name: Some("Mika".into()),
        appearance: Appearance::Dark,
        ..by.fs.settings().unwrap()
    };
    let go_on = |by: &By, to: Setting| {
        let seq = changes(by.fs)[0].seq;
        by.set(to, Some(seq)).unwrap().map(|change| change.seq) == Some(seq)
    };
    let steps: [&dyn Fn(&By); 18] = [
        &|by| by.put(note("a", "First")).unwrap(),
        &|by| {
            let both = vec![note("a", "Second"), note("b", "First")];
            by.put_all(both).unwrap();
        },
        &|by| assert!(by.remove(&"a".into()).unwrap().is_some()),
        &undo_last,
        &undo_that_undo,
        &|by| by.put(note("sample", "Theirs")).unwrap(),
        &undo_last,
        &|by| by.pin(&pin("p", 0.0, &long("lamp"))).unwrap(),
        &|by| by.pin(&pin("p", 9.0, &long("lamp"))).unwrap(),
        &undo_last,
        &|by| by.unpin("p").unwrap(),
        &undo_last,
        &|by| by.save_settings(&theirs(by)).unwrap(),
        &undo_last,
        &|by| assert!(by.set(Setting::TextSize(18), None).unwrap().is_some()),
        &|by| assert!(go_on(by, Setting::TextSize(19))),
        &|by| assert!(!go_on(by, Setting::TextSize(15))),
        // The last one makes all the others leave.
        &|by| {
            let save = |recording: &mut Recording| recording.put_item(&note("c", "First"));
            record(&by.fs.store, &by.actor, 0, 0, save).unwrap();
        },
    ];
    let plant = |store: &Store| {
        let sample = note("sample", "Ours");
        store.write(|change| change.plant_sample(&sample)).unwrap();
    };

    let (_, fs) = new();
    plant(&fs.store);
    let mut expected = vec![everything(&fs.store)];
    for step in steps {
        step(&fs.by(Actor::Person));
        expected.push(everything(&fs.store));
    }
    assert_eq!(all(&fs.store, ROWS).len(), 1);

    let kernel = Arc::new(MemoryKernel::new(0).unwrap());
    plant(&Store::open(kernel.volume("akash").unwrap()).unwrap());
    let finished = Arc::new(AtomicUsize::new(0));
    let cuts = Arc::new(AtomicUsize::new(0));
    let volume = Watched {
        volume: kernel.volume("akash").unwrap(),
        before: Arc::new({
            let (kernel, finished, cuts) = (kernel.clone(), finished.clone(), cuts.clone());
            let expected = expected.clone();
            move |_| {
                let after = kernel.after_power_cut(cuts.fetch_add(1, Ordering::Relaxed) as u64);
                let store = Store::open(after.volume("akash").unwrap())
                    .expect("the store opens after a power cut");
                let finished = finished.load(Ordering::Relaxed);
                let holds = everything(&store);
                assert!(
                    expected[finished..].iter().take(2).any(|all| *all == holds),
                    "{finished} changes were finished but the store holds {holds:#?}"
                );
                Ok(())
            }
        }),
    };
    let (_, mut fs) = new();
    fs.store = Store::open(Box::new(volume)).unwrap();
    for step in steps {
        step(&fs.by(Actor::Person));
        finished.fetch_add(1, Ordering::Relaxed);
    }
    assert_eq!(everything(&fs.store), expected[steps.len()]);
    drop(fs);
    assert!(cuts.load(Ordering::Relaxed) > 100);
}

/// A thing is what the changes still in effect made of it. Only the last of those can be
/// undone, however changes and undos are mixed.
#[test]
fn an_undo_takes_back_exactly_one_change_or_nothing() {
    #[derive(Debug, Clone, Default, PartialEq)]
    struct Moment {
        in_effect: Vec<u64>,
        pin: Option<Placement>,
    }
    let shown = |moment: &Moment| {
        let pin = moment.pin.clone();
        pin.map(|placement| HistoryVersion::Pin { placement })
    };
    let mut luck = 7_u64;
    let mut random = move |below: usize| {
        luck = luck
            .wrapping_mul(0x5851_f42d_4c95_7f2d)
            .wrapping_add(0x1405_7b7e_f767_814f);
        (luck >> 33) as usize % below
    };

    let (kernel, fs) = new();
    let by = fs.by(Actor::Person);
    let ids = ["a", "b"];
    let texts = ["short".into(), long("lamp"), long("hinge")];
    let mut now = [Moment::default(), Moment::default()];
    // Which thing it was, and what it was before and after.
    let mut past: Vec<(usize, Moment, Moment)> = Vec::new();
    let (mut done, mut refused) = (0, 0);
    for _ in 0..600 {
        let number = past.len() as u64 + 1;
        kernel.set_now_ms(number as i64);
        if random(3) == 0 && !past.is_empty() {
            let undone = past.len() - 1 - random(past.len().min(6));
            let (thing, before, after) = past[undone].clone();
            let outcome = by.undo(undone as u64 + 1).unwrap().unwrap();
            if now[thing] == after {
                let UndoOutcome::Done {
                    change,
                    undone: past_one,
                    now: shows,
                } = outcome
                else {
                    panic!("change {} can be undone", undone + 1);
                };
                // What came back and is undone again goes by the change that did it first.
                let leads_back = before.in_effect.len() > after.in_effect.len();
                let undone = match after.in_effect.last() {
                    Some(first) if !leads_back => *first,
                    _ => undone as u64 + 1,
                };
                assert_eq!(past_one.seq, undone);
                let since = Since::Undone {
                    at_ms: number as i64,
                    by: Some(number),
                };
                assert_eq!(past_one.since, Some(since));
                assert_eq!((change.seq, change.undoes), (number, Some(undone)));
                assert_eq!(shows, shown(&before));
                past.push((thing, after, before.clone()));
                now[thing] = before;
                done += 1;
            } else {
                let expected = UndoOutcome::ChangedSince {
                    now: shown(&now[thing]),
                    before: shown(&before),
                };
                assert_eq!(outcome, expected);
                refused += 1;
            }
        } else {
            let thing = random(2);
            let pin = (random(4) > 0).then(|| pin(ids[thing], random(3) as f64, &texts[random(3)]));
            match &pin {
                Some(pin) => by.pin(pin).unwrap(),
                None => by.unpin(ids[thing]).unwrap(),
            }
            if pin != now[thing].pin {
                let before = now[thing].clone();
                now[thing].in_effect.push(number);
                now[thing].pin = pin;
                past.push((thing, before, now[thing].clone()));
            }
        }
        let pins = now.iter().filter_map(|moment| moment.pin.clone());
        assert_eq!(fs.pins().unwrap(), pins.collect::<Vec<_>>());
    }
    assert!(done > 50 && refused > 50, "{done} done, {refused} refused");

    for change in changes(&fs) {
        let (thing, before, after) = &past[change.seq as usize - 1];
        assert_eq!(change.can_undo, now[*thing] == *after, "{change:?}");
        assert_eq!(change.removed, after.pin.is_none(), "{change:?}");
        // If it can't be undone, it says what led away from it, for the last time.
        let newer: Vec<_> = (past.iter().zip(1..).skip(change.seq as usize))
            .filter(|((t, ..), _)| t == thing)
            .collect();
        let back = newer.iter().rposition(|((.., then), _)| then == after);
        let led_away = newer.get(back.map_or(0, |back| back + 1));
        let since = led_away.map(|&((.., then), at_ms)| {
            if then == before {
                let by = (now[*thing] == *then).then_some(at_ms as u64);
                Since::Undone { at_ms, by }
            } else {
                Since::Changed {
                    at_ms: Some(at_ms),
                    removed: then.pin.is_none(),
                }
            }
        });
        assert_eq!(change.since, since, "{change:?}");
        // The bin shows what is gone once, by the change that did it last.
        let is_last = past[change.seq as usize..].iter().all(|(t, ..)| t != thing);
        let is_in_bin = is_last && after.pin.is_none();
        assert_eq!(change.bin_until_ms.is_some(), is_in_bin, "{change:?}");
    }
    assert!(all(&fs.store, REPLACED).len() > 100);
}

#[test]
fn the_oldest_changes_leave_when_there_is_no_more_room() {
    const ROOM: u64 = 10_000;
    let (kernel, fs) = new();
    let save = |at_ms: i64, text: &str| {
        kernel.set_now_ms(at_ms);
        let save = |recording: &mut Recording| recording.put_item(&note("a", text));
        record(&fs.store, &Actor::Person, at_ms, ROOM, save).unwrap();
    };

    let texts = ["lamp", "hinge", "paper"].map(long);
    for n in 1..=20 {
        save(n, &texts[n as usize % 3]);
    }
    assert!((ROOM / 2..=ROOM).contains(&in_use(&fs)));
    let left = numbers(&fs);
    let oldest = *left.last().unwrap();
    assert!(oldest > 10);
    assert_eq!(left, (oldest..=20).rev().collect::<Vec<_>>());
    assert_eq!(all(&fs.store, STATES).len(), left.len());
    assert_eq!(all(&fs.store, REPLACED).len(), left.len());
    let query = HistoryQuery::default();
    let gone = Some(oldest as i64 - 1);
    assert_eq!(fs.history(&query).unwrap().complete_after_ms, gone);
    assert_eq!(fs.by(Actor::Person).undo(oldest - 1).unwrap(), None);
    undo_last(&fs.by(Actor::Person));

    // One that is too large for the history can be undone all the same.
    save(30, &"paper".repeat(5_000));
    save(31, "Short");
    assert_eq!(numbers(&fs), [23]);
    assert!(in_use(&fs) > ROOM);
    undo_last(&fs.by(Actor::Person));

    // After 30 days nothing would be left of them anyway.
    kernel.set_now_ms(30 + 30 * DAY);
    assert_eq!(fs.history(&query).unwrap().complete_after_ms, None);
}

#[test]
fn what_is_in_the_bin_leaves_last() {
    const ROOM: u64 = 11_000;
    let (_, fs) = new();
    let by = fs.by(Actor::Person);
    for id in ["first", "second", "back"] {
        by.put(note(id, &long(id))).unwrap();
    }
    let delete = |id: &str| by.remove(&id.into()).unwrap().unwrap().seq;
    let (first, second) = (delete("first"), delete("second"));
    undo(&by, delete("back"));

    let save = |text: &str| {
        let save = |recording: &mut Recording| recording.put_item(&note("a", text));
        let saved = record(&fs.store, &Actor::Person, 0, ROOM, save);
        saved.unwrap().unwrap()
    };
    let texts = ["lamp", "hinge", "paper"].map(long);
    let mut newest = 0;
    for n in 0..20 {
        newest = save(&texts[n % 3]);
    }
    assert_eq!(numbers(&fs), [newest, newest - 1, second, first]);

    // Only when nothing else is left to go does the oldest leave the bin.
    save(&long("paper").repeat(3));
    let newest = save("Short");
    assert_eq!(numbers(&fs), [newest, second]);
    in_use(&fs);
    undo(&by, second);
    assert!(fs.get(&"second".into()).unwrap().is_some());
}

#[test]
fn a_change_that_goes_on_takes_the_room_of_one() {
    let (_, fs) = new();
    let by = fs.by(Actor::Person);
    let theme = |name: &str| Setting::Theme(name.into());
    by.put(note("a", "First")).unwrap();
    let before = (in_use(&fs), all(&fs.store, STATES));
    let tried = by.set(theme(&long("moss")), None).unwrap().unwrap();
    let once = in_use(&fs);
    assert!(once > before.0);
    for name in ["fern", "lake"] {
        by.set(theme(&long(name)), Some(tried.seq)).unwrap();
        assert_eq!(in_use(&fs), once);
        assert_eq!(numbers(&fs), [2, 1]);
    }
    let start = theme(&Settings::default().theme);
    assert_eq!(by.set(start, Some(tried.seq)).unwrap(), None);
    assert_eq!((in_use(&fs), all(&fs.store, STATES)), before);
    assert_eq!(fs.settings().unwrap(), Settings::default());

    // The oldest changes leave for it as for any other.
    let set = |recording: &mut Recording| recording.set(theme(&long("moss")), None);
    assert_eq!(record(&fs.store, &by.actor, 0, once, set).unwrap(), Some(3));
    let set = |recording: &mut Recording| recording.set(theme(&long("fern")), Some(3));
    assert_eq!(record(&fs.store, &by.actor, 0, 0, set).unwrap(), Some(3));
    assert_eq!(numbers(&fs), [3]);
    in_use(&fs);
}

#[test]
fn after_30_days_nothing_is_left_of_a_deleted_item() {
    let (kernel, fs) = new();
    let by = fs.by(Actor::Person);
    let bin = HistoryQuery {
        bin: true,
        ..HistoryQuery::default()
    };
    // The clock was wrong for a while.
    kernel.set_now_ms(400 * DAY);
    by.put(note("later", "First")).unwrap();
    kernel.set_now_ms(0);
    by.put(note("a", "First")).unwrap();
    let deleted = by.remove(&"a".into()).unwrap().unwrap();
    assert_eq!(deleted.bin_until_ms, Some(30 * DAY));

    kernel.set_now_ms(30 * DAY - 1);
    let in_bin = fs.history(&bin).unwrap();
    assert_eq!(in_bin.entries, [HistoryEntry::Change(deleted)]);
    kernel.set_now_ms(30 * DAY);
    assert_eq!(fs.history(&bin).unwrap(), History::default());
    assert_eq!(by.undo(3).unwrap(), None);

    by.put(note("b", "First")).unwrap();
    assert_eq!(numbers(&fs), [4, 1]);
    assert_eq!(all(&fs.store, REPLACED), [""; 0]);
    let is_about_it = |entry: &String| entry.contains("item/a");
    assert!(!everything(&fs.store).iter().any(is_about_it));
}

#[test]
fn an_entry_that_cannot_be_read_is_left_out() {
    let (kernel, fs) = new();
    let by = fs.by(Actor::Person);
    by.put(note("a", "First")).unwrap();
    by.put(note("b", "First")).unwrap();
    for x in [0.0, 1.0, 2.0] {
        by.pin(&pin("p", x, &long("lamp"))).unwrap();
    }
    let replace = |seq: u64, address: &str, row: &[u8]| {
        let write = |change: &Change| {
            let mut rows = change.0.open_table(ROWS).map_err(broken)?;
            let row = (0, 0, address, row);
            rows.insert(seq, row).map(drop).map_err(broken)
        };
        fs.store.write(write).unwrap();
    };
    replace(
        2,
        "item/b",
        br#"{"by":{"who":"a newer kind"},"sentence":"Added Note b"}"#,
    );
    replace(5, "pin/p", b"\0");
    drop(fs);

    let fs = AkashFs::open(kernel).unwrap();
    let by = fs.by(Actor::Person);
    assert_eq!(numbers(&fs), [4, 3, 1]);
    assert_eq!(by.undo(2).unwrap(), None);
    // Without the newest move, nobody can tell where the pin was before the one in between.
    assert_eq!(by.undo(4).unwrap(), None);
    assert_eq!(fs.pins().unwrap(), [pin("p", 2.0, &long("lamp"))]);
    undo_last(&by);
    assert_eq!(fs.get(&"a".into()).unwrap(), None);
    by.put(note("b", "Second")).unwrap();
    assert_eq!(numbers(&fs), [7, 6, 4, 3, 1]);
}

#[test]
fn nothing_damaged_or_made_up_comes_back() {
    let (_, fs) = new();
    let by = fs.by(Actor::Person);
    let lamp = |x| pin("p", x, &long("lamp"));

    // What nobody could read wasn't there for anyone.
    fs.set_record(CANVAS, "p", b"\0").unwrap();
    by.pin(&lamp(1.0)).unwrap();
    undo_last(&by);
    assert_eq!(fs.records(CANVAS).unwrap(), []);

    by.pin(&pin("p", 2.0, "Short")).unwrap();
    by.pin(&lamp(3.0)).unwrap();
    let damage = |change: &Change| {
        let mut replaced = change.0.open_table(REPLACED).map_err(broken)?;
        replaced.insert(4, &b"\0"[..]).map(drop).map_err(broken)
    };
    fs.store.write(damage).unwrap();
    assert_eq!(by.undo(4).unwrap(), None);
    assert_eq!(fs.pins().unwrap(), [lamp(3.0)]);

    // Only where it stood before was kept, and that says nothing about another view.
    by.pin(&lamp(4.0)).unwrap();
    let other = pin("p", 4.0, &long("hinge"));
    let bytes = serde_json::to_vec(&other).unwrap();
    fs.set_record(CANVAS, "p", &bytes).unwrap();
    assert_eq!(by.undo(5).unwrap(), None);
    assert_eq!(fs.pins().unwrap(), [other]);
}

#[test]
fn undoing_everything_brings_no_login_and_no_provider_back() {
    let (kernel, fs) = new();
    let by = fs.by(Actor::Person);
    let with = |name: &str, provider| Settings {
        name: Some(name.into()),
        provider,
        ..Settings::default()
    };
    fs.set_record(LOGINS, "claude", &login(1)).unwrap();
    by.save_settings(&with("Mika", Some(ProviderId::Claude)))
        .unwrap();
    by.put(note("a", "First")).unwrap();
    fs.set_record(LOGINS, "claude", &login(2)).unwrap();
    assert!(fs.remove_record(LOGINS, "claude").unwrap());
    by.save_settings(&with("Mika", None)).unwrap();
    by.save_settings(&with("Mika B.", None)).unwrap();

    assert_eq!(numbers(&fs), [3, 2, 1]);
    for seq in [3, 2, 1] {
        let outcome = by.undo(seq).unwrap();
        assert!(matches!(outcome, Some(UndoOutcome::Done { .. })));
    }
    assert_eq!(fs.settings().unwrap(), Settings::default());
    assert_eq!(fs.records(LOGINS).unwrap(), []);
    drop(fs);
    assert_eq!(on_the_disk(&kernel, "akash"), BTreeSet::new());
}

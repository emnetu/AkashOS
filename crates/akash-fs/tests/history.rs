//! What the person can take back, what they are told, and what stays as it is.

use std::sync::Arc;

use akash_fs::{AkashFs, By, FsError, Query};
use akash_kernel::MemoryKernel;
use akash_proto::{
    Actor, Appearance, Email, HistoryEntry, HistoryQuery, HistoryTarget, HistoryVersion,
    Importance, Item, ItemBody, ItemKind, Layout, Live, Media, MemoryId, Metric, MotionPreference,
    Note, PastChange, Person, Placement, PlacementContent, Point, Provenance, ProviderId, Rollup,
    RunId, SessionId, Setting, Settings, Since, Todo, UndoOutcome, Unit, VIEW_VERSION, ViewSpec,
    Who,
};

const DAY: i64 = 24 * 60 * 60 * 1000;
const NOW: i64 = 20_524 * DAY + 11 * 60 * 60 * 1000;

fn new() -> (Arc<MemoryKernel>, AkashFs) {
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let fs = AkashFs::open(kernel.clone()).unwrap();
    (kernel, fs)
}

fn item(id: &str, title: &str, body: ItemBody) -> Item {
    Item {
        id: id.into(),
        title: title.into(),
        created_ms: NOW,
        updated_ms: NOW,
        tags: Vec::new(),
        links: Vec::new(),
        sample: false,
        body,
    }
}

fn note(title: &str, text: &str) -> Item {
    item(
        "note-lease",
        title,
        ItemBody::Note(Note { text: text.into() }),
    )
}

fn lease() -> Item {
    note("Lease draft", "Two months of notice.")
}

fn pin(content: PlacementContent) -> Placement {
    Placement {
        id: "pin-1".into(),
        x: 0.0,
        y: 0.0,
        width: 400.0,
        z: 1,
        content,
    }
}

fn view(title: &str) -> PlacementContent {
    PlacementContent::View {
        view: ViewSpec {
            version: VIEW_VERSION,
            id: "view-1".into(),
            request: String::new(),
            title: title.into(),
            summary: None,
            layout: Layout::Focus,
            cards: Vec::new(),
            evidence: None,
            followups: Vec::new(),
            words: None,
            provenance: Provenance::Local,
            created_ms: NOW,
        },
    }
}

fn changes(fs: &AkashFs, query: HistoryQuery) -> Vec<PastChange> {
    let entries = fs.history(&query).unwrap().entries.into_iter();
    entries.map(|HistoryEntry::Change(change)| change).collect()
}

fn last(fs: &AkashFs) -> PastChange {
    changes(fs, HistoryQuery::default()).swap_remove(0)
}

fn bin(fs: &AkashFs) -> Vec<PastChange> {
    let bin = HistoryQuery {
        bin: true,
        ..HistoryQuery::default()
    };
    changes(fs, bin)
}

fn is(item: &Item) -> Option<HistoryVersion> {
    Some(HistoryVersion::Item { item: item.clone() })
}

/// Returns the entry of the undo.
fn undone(by: &By, seq: u64) -> PastChange {
    match by.undo(seq).unwrap() {
        Some(UndoOutcome::Done { change, .. }) => change,
        refused => panic!("change {seq} could not be undone: {refused:?}"),
    }
}

#[test]
fn forgetting_purges_even_undone_revisions_but_not_other_history() {
    let (_, fs) = new();
    let me = fs.by(Actor::Person);
    let id = MemoryId("first".into());
    let write = |v| {
        fs.save_memories(Actor::Person, &[(id.clone(), vec![v; 120])])
            .unwrap()[0]
    };
    assert!(
        fs.save_memories(Actor::Terminal, &[(id.clone(), vec![0])])
            .is_err()
    );
    let saved = write(1);
    me.put(lease()).unwrap();
    let kept = last(&fs);
    let corrected = write(2);
    assert_eq!(last(&fs).sentence, "Corrected a memory");
    assert!(fs.by(Actor::AkashOs).undo(corrected).unwrap().is_none());
    undone(&me, corrected);
    assert_eq!(fs.sealed_memories().unwrap(), [(id.clone(), vec![1; 120])]);
    let removed = undone(&me, saved);
    assert_eq!(last(&fs), removed);
    assert!(bin(&fs).is_empty());
    fs.forget_memories(&[id]).unwrap();
    assert!(fs.sealed_memories().unwrap().is_empty());
    assert!(bin(&fs).is_empty());
    assert_eq!(changes(&fs, HistoryQuery::default()), [kept]);
    assert!(me.undo(removed.seq).unwrap().is_none());
    assert!(me.undo(corrected).unwrap().is_none());
}

#[test]
fn an_undo_never_overwrites_anything_newer() {
    let (_, fs) = new();
    let (me, agent) = (
        fs.by(Actor::Person),
        fs.by(Actor::Agent {
            run: RunId("run-1".into()),
        }),
    );
    let (longer, shorter) = (
        note("Lease draft", "Three months of notice."),
        note("Lease draft", "One month of notice."),
    );
    me.put(lease()).unwrap();
    agent.put(longer.clone()).unwrap();
    me.put(shorter.clone()).unwrap();

    let refused = UndoOutcome::ChangedSince {
        now: is(&shorter),
        before: is(&lease()),
    };
    let revision = fs.revision();
    assert_eq!(me.undo(2).unwrap(), Some(refused));
    assert_eq!(fs.get(&lease().id).unwrap(), Some(shorter));
    assert_eq!(fs.revision(), revision);
    let by: Vec<_> = changes(&fs, HistoryQuery::default())
        .into_iter()
        .map(|change| (change.seq, change.by.who(), change.can_undo))
        .collect();
    let expected = [
        (3, Who::Person, true),
        (2, Who::Agent, false),
        (1, Who::Person, false),
    ];
    assert_eq!(by, expected);

    // Once the newer change is gone, the older one can go too.
    undone(&me, 3);
    assert_eq!(fs.get(&lease().id).unwrap(), Some(longer.clone()));
    undone(&me, 2);
    assert_eq!(fs.get(&lease().id).unwrap(), Some(lease()));
    let again = UndoOutcome::ChangedSince {
        now: is(&lease()),
        before: is(&lease()),
    };
    assert_eq!(me.undo(2).unwrap(), Some(again));
    assert_eq!(me.undo(99).unwrap(), None);
}

#[test]
fn a_deleted_item_is_found_again_as_soon_as_it_is_back() {
    let (kernel, fs) = new();
    let me = fs.by(Actor::Person);
    let found = |fs: &AkashFs| {
        let query = Query {
            text: "two months of notice".into(),
            ..Query::default()
        };
        let hits = fs.find(&query).unwrap();
        hits.into_iter().map(|hit| hit.item).collect::<Vec<_>>()
    };
    me.put(lease()).unwrap();
    let deleted = me.remove(&lease().id).unwrap().unwrap();
    assert_eq!(deleted.name.as_deref(), Some("Lease draft"));
    assert_eq!(deleted.bin_until_ms, Some(NOW + 30 * DAY));
    assert_eq!(bin(&fs), std::slice::from_ref(&deleted));
    assert_eq!(found(&fs), []);
    assert_eq!(me.remove(&lease().id).unwrap(), None);

    let revision = fs.revision();
    let outcome = me.undo(deleted.seq).unwrap();
    let Some(UndoOutcome::Done { change, now, .. }) = outcome else {
        panic!("nothing stands in the way");
    };
    assert_eq!((change.undoes, now), (Some(deleted.seq), is(&lease())));
    assert_eq!(found(&fs), [lease()]);
    assert!(fs.revision() > revision);
    assert_eq!(bin(&fs), []);
    // By now two changes led to an empty place, and the bin still shows it once.
    let removed = undone(&me, change.seq);
    assert_eq!(bin(&fs), std::slice::from_ref(&removed));
    undone(&me, removed.seq);
    drop(fs);
    assert_eq!(found(&AkashFs::open(kernel).unwrap()), [lease()]);
}

#[test]
fn a_deleted_item_does_not_come_back_over_a_new_one_with_its_id() {
    let (_, fs) = new();
    let me = fs.by(Actor::Person);
    let other = item(
        lease().id.as_str(),
        "Boiler",
        ItemBody::Todo(Todo {
            done: false,
            due_ms: None,
            priority: Importance::Normal,
            project: None,
            detail: None,
        }),
    );
    me.put(lease()).unwrap();
    let first = me.remove(&lease().id).unwrap().unwrap();
    me.put(other.clone()).unwrap();
    assert_eq!(bin(&fs), []);
    let refused = UndoOutcome::ChangedSince {
        now: is(&other),
        before: is(&lease()),
    };
    assert_eq!(me.undo(first.seq).unwrap(), Some(refused));
    assert_eq!(fs.get(&other.id).unwrap(), Some(other.clone()));

    let second = me.remove(&other.id).unwrap().unwrap();
    let target = HistoryTarget::Item {
        id: other.id.clone(),
        kind: ItemKind::Todo,
    };
    assert_eq!(second.target, target);
    // It is in the bin once, as what it was last.
    assert_eq!(bin(&fs), std::slice::from_ref(&second));
    assert_eq!(me.undo(first.seq).unwrap(), {
        let (now, before) = (None, is(&lease()));
        Some(UndoOutcome::ChangedSince { now, before })
    });
    undone(&me, second.seq);
    assert_eq!(fs.get(&other.id).unwrap(), Some(other));
}

#[test]
fn undoing_an_undo_brings_the_change_back() {
    let (_, fs) = new();
    let me = fs.by(Actor::Person);
    let edited = note("Lease draft", "Three months of notice.");
    me.put(lease()).unwrap();
    me.put(edited.clone()).unwrap();
    let mut seq = 2;
    for _ in 0..3 {
        // However often it goes back and forth, it is the change itself that is undone.
        let undo = undone(&me, seq);
        assert_eq!(fs.get(&lease().id).unwrap(), Some(lease()));
        assert_eq!(undo.sentence, "Changed Lease draft back");
        assert_eq!(undo.undoes, Some(2));
        let last = fs.newest_undone().unwrap().unwrap();
        let (at_ms, by) = (NOW, Some(undo.seq));
        assert_eq!(last.seq, 2);
        assert_eq!(last.since, Some(Since::Undone { at_ms, by }));

        let again = undone(&me, undo.seq);
        assert_eq!(fs.get(&lease().id).unwrap(), Some(edited.clone()));
        assert_eq!(again.sentence, "Changed Lease draft");
        assert_eq!(fs.newest_undone().unwrap(), None);
        seq = again.seq;
    }
    // The change itself is in effect again, so it can be undone as well.
    undone(&me, 2);
    assert_eq!(fs.get(&lease().id).unwrap(), Some(lease()));
}

#[test]
fn undoing_one_setting_leaves_the_others_alone() {
    let (_, fs) = new();
    let me = fs.by(Actor::Person);
    let first = Settings {
        appearance: Appearance::Dark,
        ..Settings::default()
    };
    me.save_settings(&first).unwrap();
    let all = Settings {
        onboarded: true,
        name: Some("Mika".into()),
        theme: "moss".into(),
        motion: MotionPreference::Calm,
        text_size: 18,
        code_size: 16,
        wrap_lines: false,
        provider: Some(ProviderId::Claude),
        chatgpt_plan_seen: true,
        ..first
    };
    me.save_settings(&all).unwrap();

    let but = |change: fn(&mut Settings, Settings)| {
        let mut settings = all.clone();
        change(&mut settings, Settings::default());
        settings
    };
    let undone_alone = [
        (
            "AkashOS is now dark",
            "As before: AkashOS is light or dark like your computer",
            but(|now, usual| now.appearance = usual.appearance),
        ),
        (
            "Changed your name",
            "Changed your name back",
            but(|now, usual| now.name = usual.name),
        ),
        (
            "The colours are now Moss",
            "As before: the colours are Akasha",
            but(|now, usual| now.theme = usual.theme),
        ),
        (
            "Movement is now calm",
            "As before: movement is full or calm like your computer",
            but(|now, usual| now.motion = usual.motion),
        ),
        (
            "Text size is now 18. It was 15",
            "As before: text size is 15",
            but(|now, usual| now.text_size = usual.text_size),
        ),
        (
            "Code size is now 16. It was 15",
            "As before: code size is 15",
            but(|now, usual| now.code_size = usual.code_size),
        ),
        (
            "Long lines now run on",
            "As before: long lines wrap",
            but(|now, usual| now.wrap_lines = usual.wrap_lines),
        ),
    ];
    let mut entries = changes(&fs, HistoryQuery::default());
    entries.reverse();
    assert_eq!(entries.len(), undone_alone.len());
    for (entry, (says, says_back, settings)) in entries.iter().zip(undone_alone) {
        assert_eq!(entry.sentence, says);
        let Some(UndoOutcome::Done { change, now, .. }) = me.undo(entry.seq).unwrap() else {
            panic!("{says} can be undone");
        };
        assert_eq!(change.sentence, says_back);
        assert_eq!(fs.settings().unwrap(), settings);
        assert_eq!(now, Some(HistoryVersion::Settings { settings }));
        assert_eq!(undone(&me, change.seq).sentence, says);
        assert_eq!(fs.settings().unwrap(), all);
    }
}

#[test]
fn trying_one_value_after_the_other_is_one_change() {
    let (kernel, fs) = new();
    let me = fs.by(Actor::Person);
    me.set(Setting::Appearance(Appearance::Dark), None).unwrap();
    let mut tried = None;
    for size in [16, 17, 14, 18] {
        kernel.set_now_ms(NOW + i64::from(size));
        tried = me
            .set(Setting::TextSize(size), tried)
            .unwrap()
            .map(|change| change.seq);
        assert_eq!(tried, Some(2));
        assert_eq!(fs.settings().unwrap().text_size, size);
    }
    let change = last(&fs);
    assert_eq!(change.sentence, "Text size is now 18. It was 15");
    assert_eq!(change.at_ms, NOW + 18);
    undone(&me, 2);
    let dark = Settings {
        appearance: Appearance::Dark,
        ..Settings::default()
    };
    assert_eq!(fs.settings().unwrap(), dark);

    // Back where it started, nothing happened. Its number isn't given to anything else.
    let tried = me.set(Setting::WrapLines(false), None).unwrap().unwrap();
    assert_eq!(tried.seq, 4);
    let back = me.set(Setting::WrapLines(true), Some(tried.seq)).unwrap();
    assert_eq!(back, None);
    assert_eq!(fs.settings().unwrap(), dark);
    assert_eq!(last(&fs).seq, 3);
    assert_eq!(me.undo(4).unwrap(), None);
    let next = me.set(Setting::CodeSize(18), Some(tried.seq)).unwrap();
    assert_eq!(next.unwrap().seq, 5);
}

#[test]
fn a_value_only_goes_on_with_the_newest_change_to_the_same_setting() {
    let (_, fs) = new();
    let (me, terminal) = (fs.by(Actor::Person), fs.by(Actor::Terminal));
    let size = |by: &By, size, continues| {
        let change = by.set(Setting::TextSize(size), Some(continues)).unwrap();
        let change = change.unwrap();
        (change.seq, change.sentence)
    };
    let said = |seq, now, was| (seq, format!("Text size is now {now}. It was {was}"));
    // There is nothing yet to go on with.
    assert_eq!(size(&me, 16, u64::MAX), said(1, 16, 15));
    assert_eq!(size(&me, 17, 0), said(2, 17, 16));
    me.put(lease()).unwrap();
    assert_eq!(size(&me, 18, 2), said(4, 18, 17));
    assert_eq!(size(&terminal, 19, 4), said(5, 19, 18));
    let code = me.set(Setting::CodeSize(16), Some(5)).unwrap().unwrap();
    assert_eq!((code.seq, last(&fs).seq), (6, 6));
    let undo = undone(&me, 6);
    assert_eq!(undo.sentence, "As before: code size is 15");
    let code = me.set(Setting::CodeSize(17), Some(undo.seq)).unwrap();
    assert_eq!(code.unwrap().sentence, "Code size is now 17. It was 15");
    // This one didn't get an entry, and nobody may think that it never was.
    let settings = Settings {
        code_size: 20,
        ..fs.settings().unwrap()
    };
    let bytes = serde_json::to_vec(&settings).unwrap();
    fs.set_record("settings", "person", &bytes).unwrap();
    let code = me.set(Setting::CodeSize(21), Some(8)).unwrap();
    assert_eq!(code.unwrap().sentence, "Code size is now 21. It was 20");
    // Two settings can hold the same number and are still two.
    assert_eq!(size(&me, 21, 0), said(10, 21, 19));
    let code = me.set(Setting::CodeSize(22), Some(10)).unwrap();
    assert_eq!(code.unwrap().sentence, "Code size is now 22. It was 21");
    assert_eq!(changes(&fs, HistoryQuery::default()).len(), 11);
}

#[test]
fn who_answers_is_saved_without_an_entry() {
    let (_, fs) = new();
    let me = fs.by(Actor::Person);
    me.set(Setting::TextSize(16), None).unwrap();
    let claude = Setting::Provider(Some(ProviderId::Claude));
    assert_eq!(me.set(claude, Some(1)).unwrap(), None);
    undone(&me, 1);
    let settings = Settings {
        provider: Some(ProviderId::Claude),
        ..Settings::default()
    };
    assert_eq!(fs.settings().unwrap(), settings);
}

#[test]
fn a_sample_item_is_a_sample_again_once_its_change_is_undone() {
    let start_of = |fs: &AkashFs| match fs.get(&"event-dentist".into()).unwrap().unwrap().body {
        ItemBody::Event(event) => event.start_ms,
        _ => panic!("the dentist is an event"),
    };
    let (kernel, fs) = new();
    fs.prepare_sample_world(0).unwrap();
    assert_eq!(changes(&fs, HistoryQuery::default()), []);
    let first = start_of(&fs);
    let me = fs.by(Actor::Person);
    let mut dentist = fs.get(&"event-dentist".into()).unwrap().unwrap();
    dentist.title = "Dentist, with Mika".into();
    me.put(dentist.clone()).unwrap();
    undone(&me, 1);
    let deleted = me.remove(&dentist.id).unwrap().unwrap();
    undone(&me, deleted.seq);
    drop(fs);

    // On the next day it moves along with all the others.
    kernel.set_now_ms(NOW + DAY);
    let fs = AkashFs::open(kernel.clone()).unwrap();
    fs.prepare_sample_world(0).unwrap();
    assert_eq!(start_of(&fs), first + DAY);
    // By then it is another one than the change was about.
    let me = fs.by(Actor::Person);
    let outcome = me.undo(2).unwrap();
    assert!(matches!(outcome, Some(UndoOutcome::ChangedSince { .. })));
    assert_eq!(start_of(&fs), first + DAY);
    // Moving along has no entry, so nobody can say when that was.
    let since = Some(Since::Changed {
        at_ms: None,
        removed: false,
    });
    assert_eq!(last(&fs).since, since);

    // One that is changed and stays changed is the person's.
    me.put(dentist).unwrap();
    kernel.set_now_ms(NOW + 2 * DAY);
    assert!(fs.prepare_sample_world(0).unwrap());
    assert_eq!(start_of(&fs), first);
}

#[test]
fn undoing_again_and_again_goes_further_and_further_back() {
    let (_, fs) = new();
    let me = fs.by(Actor::Person);
    me.pin(&pin(view("This week"))).unwrap();
    me.put(lease()).unwrap();
    me.put(note("Lease draft", "Three months of notice."))
        .unwrap();
    me.set(Setting::TextSize(18), None).unwrap();
    let made = [
        "Text size is now 18. It was 15",
        "Changed Lease draft",
        "Added Lease draft",
        "Pinned This week",
    ];
    assert_eq!(fs.newest_undone().unwrap(), None);
    for expected in made {
        let next = fs.newest_undoable().unwrap().unwrap();
        assert_eq!(next.sentence, expected);
        undone(&me, next.seq);
    }
    assert_eq!(fs.newest_undoable().unwrap(), None);
    // They come back in the opposite order, and what came back is the next to undo.
    for expected in made.into_iter().rev() {
        let last = fs.newest_undone().unwrap().unwrap();
        assert_eq!(last.sentence, expected);
        let Some(Since::Undone { by: Some(undo), .. }) = last.since else {
            panic!("it says which undo to undo: {last:?}")
        };
        assert_eq!(undone(&me, undo).sentence, expected);
        let next = fs.newest_undoable().unwrap().unwrap();
        assert_eq!(next.sentence, expected);
    }
    assert_eq!(fs.newest_undone().unwrap(), None);
}

#[test]
fn after_something_new_nothing_older_comes_back_by_itself() {
    let (_, fs) = new();
    let me = fs.by(Actor::Person);
    let agent = fs.by(Actor::Agent {
        run: RunId("run-1".into()),
    });
    let last = || Some(fs.newest_undone().unwrap()?.sentence);
    me.put(lease()).unwrap();
    let deleted = me.remove(&lease().id).unwrap().unwrap();
    let undo = undone(&me, deleted.seq);
    // The person can't know what an agent does in the meantime.
    agent.pin(&pin(view("This week"))).unwrap();
    assert_eq!(last().as_deref(), Some("Deleted Lease draft"));

    let changed = me.set(Setting::TextSize(18), None).unwrap().unwrap();
    assert_eq!(last(), None);
    // When that is undone it can come back, and then nothing else does.
    let newer = undone(&me, changed.seq);
    assert_eq!(last(), Some(changed.sentence));
    undone(&me, newer.seq);
    assert_eq!(last(), None);

    // Whoever picks the older one from the list still gets it.
    undone(&me, undo.seq);
    assert_eq!(fs.get(&lease().id).unwrap(), None);
}

#[test]
fn an_undo_can_be_undone_even_when_the_change_itself_is_forgotten() {
    let (kernel, fs) = new();
    let me = fs.by(Actor::Person);
    me.put(lease()).unwrap();
    let deleted = me.remove(&lease().id).unwrap().unwrap();
    kernel.set_now_ms(NOW + 20 * DAY);
    undone(&me, deleted.seq);
    kernel.set_now_ms(NOW + 31 * DAY);
    let undo = fs.newest_undone().unwrap().unwrap();
    assert_eq!((undo.undoes, undo.since), (Some(deleted.seq), None));
    let again = undone(&me, undo.seq);
    assert_eq!(again.sentence, "Deleted Lease draft");
    assert_eq!(fs.get(&lease().id).unwrap(), None);
    assert_eq!(undone(&me, again.seq).sentence, "Brought back Lease draft");
}

#[test]
fn what_cant_be_undone_says_why() {
    let (kernel, fs) = new();
    let me = fs.by(Actor::Person);
    let since = |seq: u64| {
        let all = changes(&fs, HistoryQuery::default());
        all.into_iter()
            .find(|change| change.seq == seq)
            .unwrap()
            .since
    };
    let changed = |at_ms, removed| Some(Since::Changed { at_ms, removed });
    me.put(lease()).unwrap();
    me.put(note("Lease draft", "Three months of notice."))
        .unwrap();
    assert_eq!((since(1), since(2)), (changed(Some(NOW), false), None));

    kernel.set_now_ms(NOW + DAY);
    me.remove(&lease().id).unwrap();
    assert_eq!(since(2), changed(Some(NOW + DAY), true));

    kernel.set_now_ms(NOW + 2 * DAY);
    let at_ms = NOW + 2 * DAY;
    let by = Some(undone(&me, 3).seq);
    assert_eq!(since(3), Some(Since::Undone { at_ms, by }));
    // Once there is something newer, the undo can't be taken back either.
    me.put(lease()).unwrap();
    assert_eq!(since(3), Some(Since::Undone { at_ms, by: None }));
    assert_eq!(since(2), changed(Some(at_ms), false));
}

#[test]
fn the_history_is_narrowed_down_by_words_and_without_undos() {
    let (_, fs) = new();
    let me = fs.by(Actor::Person);
    me.put(lease()).unwrap();
    me.put(item("note-copy", "Lease: your copy", lease().body))
        .unwrap();
    me.remove(&lease().id).unwrap();
    let back = undone(&me, 3);
    undone(&me, back.seq);
    let found = |words: &str, bin| {
        let query = HistoryQuery {
            bin,
            without_undos: true,
            words: words.into(),
            ..HistoryQuery::default()
        };
        let all = changes(&fs, query).into_iter();
        all.map(|change| change.seq).collect::<Vec<_>>()
    };
    assert_eq!(found("", false), [3, 2, 1]);
    assert_eq!(found(" LEASE  dra", false), [3, 1]);
    assert_eq!(found("copy lease added", false), [2]);
    assert_eq!(found("lease elsewhere", false), Vec::<u64>::new());
    // It was deleted, brought back and deleted again, so an undo is what put it here.
    assert_eq!(found("draft", true), [5]);
}

#[test]
fn undo_that_means_the_newest_change_of_the_person_that_can_be_undone() {
    let (_, fs) = new();
    let (me, terminal) = (fs.by(Actor::Person), fs.by(Actor::Terminal));
    let newest = || fs.newest_undoable().unwrap().map(|change| change.sentence);
    assert_eq!(newest(), None);
    // Nobody means what AkashOS or a program did by itself.
    fs.put(note("Welcome", "Hello.")).unwrap();
    terminal.put(note("Welcome", "Hello again.")).unwrap();
    assert_eq!(newest(), None);
    me.pin(&pin(view("This week"))).unwrap();
    me.put(lease()).unwrap();
    assert_eq!(newest().unwrap(), "Changed Lease draft");
    // Nobody can undo what is no longer there.
    fs.put(note("Lease", "One month of notice.")).unwrap();
    assert_eq!(newest().unwrap(), "Pinned This week");
}

#[test]
fn the_history_comes_in_pages_and_by_who_it_was() {
    let (_, fs) = new();
    let (me, terminal) = (fs.by(Actor::Person), fs.by(Actor::Terminal));
    for n in 1..=7 {
        let by = if n % 2 == 0 { &terminal } else { &me };
        by.put(note("Lease draft", &format!("{n} months"))).unwrap();
    }
    let page = |by, before| {
        let query = HistoryQuery {
            by,
            before,
            limit: 3,
            ..HistoryQuery::default()
        };
        let history = fs.history(&query).unwrap();
        let entries = history.entries.into_iter();
        let numbers: Vec<_> = entries.map(|HistoryEntry::Change(c)| c.seq).collect();
        (numbers, history.next)
    };
    let (first, next) = page(None, None);
    assert_eq!(first, [7, 6, 5]);
    // What happens meanwhile doesn't move the next page.
    me.put(lease()).unwrap();
    let (second, next) = page(None, next);
    assert_eq!(second, [4, 3, 2]);
    assert_eq!(page(None, next), (vec![1], None));
    let (theirs, next) = page(Some(Who::Terminal), None);
    assert_eq!((theirs, next), (vec![6, 4, 2], None));

    // Whoever asks for more than fits on a page gets the rest on the next one.
    let many = (0..201).map(|n| item(&format!("note-{n}"), "Note", lease().body));
    me.put_all(many.collect()).unwrap();
    let query = HistoryQuery {
        limit: 1_000,
        ..HistoryQuery::default()
    };
    let history = fs.history(&query).unwrap();
    assert_eq!((history.entries.len(), history.next), (200, Some(10)));
}

#[test]
fn a_change_that_fails_leaves_no_entry() {
    let (_, fs) = new();
    let broken = Metric {
        unit: Unit::Count,
        points: vec![Point {
            at_ms: NOW,
            value: f64::NAN,
        }],
        step_ms: DAY,
        goal: None,
        higher_is_better: true,
        rollup: Rollup::Sum,
        story: None,
    };
    let both = vec![lease(), item("visits", "Visits", ItemBody::Metric(broken))];
    let refused = fs.by(Actor::Person).put_all(both);
    assert!(matches!(refused, Err(FsError::NotFinite(_))));
    assert_eq!(fs.get(&lease().id).unwrap(), None);
    assert_eq!(changes(&fs, HistoryQuery::default()), []);
}

#[test]
fn every_entry_says_in_one_sentence_what_happened() {
    let (_, fs) = new();
    let me = fs.by(Actor::Person);
    // What the change says, and then its undo.
    let says = |work: &dyn Fn(&By)| {
        work(&me);
        let change = last(&fs);
        if let Some(name) = &change.name {
            assert!(change.sentence.contains(name.as_str()));
        }
        let undo = undone(&me, change.seq);
        // Undoing the undo does the same thing once more.
        assert_eq!(undone(&me, undo.seq).sentence, change.sentence);
        (change.sentence, undo.sentence)
    };
    let expect = |work: &dyn Fn(&By), change: &str, undo: &str| {
        assert_eq!(says(work), (change.into(), undo.into()));
    };

    expect(
        &|by| by.put(lease()).unwrap(),
        "Added Lease draft",
        "Deleted Lease draft",
    );
    let edited = note("Lease, final", "Two months of notice.");
    expect(
        &|by| by.put(edited.clone()).unwrap(),
        "Changed Lease, final",
        "Changed Lease draft back",
    );
    expect(
        &|by| drop(by.remove(&lease().id).unwrap()),
        "Deleted Lease, final",
        "Brought back Lease, final",
    );

    let todo = |done| {
        let todo = Todo {
            done,
            due_ms: None,
            priority: Importance::High,
            project: None,
            detail: None,
        };
        let mut item = item("todo-boiler", "Call about the boiler", ItemBody::Todo(todo));
        item.updated_ms += i64::from(done);
        item
    };
    me.put(todo(false)).unwrap();
    expect(
        &|by| by.put(todo(true)).unwrap(),
        "Marked Call about the boiler as done",
        "Marked Call about the boiler as not done",
    );
    let mut renamed = todo(false);
    renamed.title = "Boiler".into();
    expect(
        &|by| by.put(renamed.clone()).unwrap(),
        "Changed Boiler",
        "Changed Call about the boiler back",
    );
    let email = |unread| {
        let from = Person {
            name: "Mika".into(),
            address: None,
            role: None,
        };
        let email = Email {
            from,
            to: Vec::new(),
            gist: "Mika asks for a table.".into(),
            text: "Is there a table for four?".into(),
            sent_ms: NOW,
            unread,
            needs_reply: true,
            importance: Importance::Normal,
            thread: None,
        };
        item("email-table", "Table for Friday", ItemBody::Email(email))
    };
    me.put(email(true)).unwrap();
    expect(
        &|by| by.put(email(false)).unwrap(),
        "Marked Table for Friday as read",
        "Marked Table for Friday as unread",
    );

    let week = pin(view("This week"));
    expect(
        &|by| by.pin(&week).unwrap(),
        "Pinned This week",
        "Unpinned This week",
    );
    let moved = Placement { x: 80.0, ..week };
    expect(
        &|by| by.pin(&moved).unwrap(),
        "Moved This week",
        "Moved This week back",
    );
    let wider = Placement {
        width: 640.0,
        ..moved
    };
    expect(
        &|by| by.pin(&wider).unwrap(),
        "Resized This week",
        "Resized This week back",
    );
    expect(
        &|by| by.unpin("pin-1").unwrap(),
        "Unpinned This week",
        "Pinned This week again",
    );
    let terminal = pin(PlacementContent::Live {
        height: 300.0,
        live: Live::Terminal {
            session_id: SessionId("session-1".into()),
        },
    });
    expect(
        &|by| by.pin(&terminal).unwrap(),
        "Pinned a terminal",
        "Unpinned a terminal",
    );

    let calm = Settings {
        motion: MotionPreference::Calm,
        ..Settings::default()
    };
    expect(
        &|by| by.save_settings(&calm).unwrap(),
        "Movement is now calm",
        "As before: movement is full or calm like your computer",
    );

    // A name can't add lines, hide anything or turn the sentence around.
    let odd = note(
        " Lease\n\u{202e}draft\t\u{200b} (2) ",
        "Two months of notice.",
    );
    let (change, _) = says(&|by| by.put(odd.clone()).unwrap());
    assert_eq!(change, "Added Lease draft (2)");
    let endless = note(&"Lease ".repeat(100), "Two months of notice.");
    let (change, _) = says(&|by| by.put(endless.clone()).unwrap());
    assert_eq!(change, format!("Changed {}…", &endless.title[..80]));
    let nameless = note("\u{200b} ", "Two months of notice.");
    let (change, _) = says(&|by| by.put(nameless.clone()).unwrap());
    assert_eq!((change.as_str(), last(&fs).name), ("Changed a note", None));
    let photo = Media {
        blob: "boiler.jpg".into(),
        mime: "image/jpeg".into(),
        width: 4,
        height: 3,
        caption: "The boiler".into(),
        palette: Vec::new(),
        album: None,
        place: None,
        duration_ms: None,
    };
    let photo = item("media-boiler", "", ItemBody::Media(photo));
    expect(
        &|by| by.put(photo.clone()).unwrap(),
        "Added a photo",
        "Deleted a photo",
    );
}

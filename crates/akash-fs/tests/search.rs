//! People ask in their own words, and the store finds what they mean.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use akash_fs::{AkashFs, Query};
use akash_kernel::MemoryKernel;
use akash_proto::{Event, Hit, Importance, Item, ItemBody, ItemId, ItemKind, Note, Todo};

const HOUR: i64 = 60 * 60 * 1000;
/// Thursday 12 March 2026, 11:30 for someone eight hours behind UTC.
const NOW: i64 = (20_524 * 24 + 19) * HOUR + HOUR / 2;
const OFFSET_MIN: i32 = -480;

fn empty() -> AkashFs {
    AkashFs::open(Arc::new(MemoryKernel::new(NOW).unwrap())).unwrap()
}

fn world() -> AkashFs {
    let fs = empty();
    fs.prepare_sample_world(OFFSET_MIN).unwrap();
    fs
}

fn item(id: &str, title: &str, body: ItemBody) -> Item {
    Item {
        id: id.into(),
        title: title.into(),
        created_ms: NOW - 48 * HOUR,
        updated_ms: NOW - 48 * HOUR,
        tags: Vec::new(),
        links: Vec::new(),
        sample: false,
        body,
    }
}

fn note(id: &str, title: &str, text: &str) -> Item {
    item(id, title, ItemBody::Note(Note { text: text.into() }))
}

fn ask(fs: &AkashFs, text: &str, kinds: &[ItemKind]) -> Vec<Hit> {
    let query = Query {
        text: text.into(),
        kinds: kinds.into(),
        ..Query::default()
    };
    fs.find(&query).unwrap()
}

fn ids(hits: &[Hit]) -> Vec<&str> {
    hits.iter().map(|hit| hit.item.id.as_str()).collect()
}

fn told(hits: &[Hit]) -> String {
    let line = |hit: &Hit| format!("{:.2} {} {:?}\n", hit.score, hit.item.id, hit.why);
    hits.iter().map(line).collect()
}

#[test]
fn requests_find_what_they_mean() {
    let fs = world();
    for (request, wanted) in [
        ("the deck I made for the Tokyo launch", "file-tokyo-deck"),
        ("tokoy lanch deck", "file-tokyo-deck"),
        (
            "what did Kenji ask about the second room",
            "email-venue-headcount",
        ),
        ("latest email from Kenji", "email-venue-headcount"),
        ("Kenji's loading times", "email-kura-loading"),
        // Other words for the same thing.
        ("where are we staying in Tokyo", "email-nine-mats"),
        ("present for my father", "todo-dad-present"),
        ("airplane home", "event-flight-home"),
        ("insomnia", "metric-sleep"),
        // One word or two, and a word that is not finished yet.
        ("Kura floorplan", "file-kura-floorplan"),
        ("pre-orders", "metric-preorders"),
        ("when do we set up at the hall", "event-kura-setup"),
        ("denti", "event-dentist"),
        // A slip in a word that also looks like two, and an old deck kept as a PDF.
        ("hedcount for Kenji", "email-venue-headcount"),
        ("the older presentation", "file-studio-deck"),
    ] {
        let hits = ask(&fs, request, &[]);
        assert_eq!(
            ids(&hits).first(),
            Some(&wanted),
            "{request}:\n{}",
            told(&hits)
        );
    }
}

#[test]
fn nonsense_finds_little_and_claims_less() {
    let fs = world();
    for request in [
        "recipe for banana bread",
        "football scores",
        "python stack trace",
        "chemotherapy side effects",
        "how to train a dragon",
        "blorf snarfle",
    ] {
        let hits = ask(&fs, request, &[]);
        assert!(hits.len() <= 3, "{request}:\n{}", told(&hits));
        assert!(hits.iter().all(|hit| hit.score < 0.5), "{request}");
    }
    assert!(ask(&fs, "?! …", &[]).is_empty());
}

#[test]
fn a_blank_request_starts_with_what_is_closest_to_now() {
    let hits = ask(&world(), " ", &[ItemKind::Event]);
    let away = |hit: &Hit| match &hit.item.body {
        ItemBody::Event(event) => (event.start_ms - NOW).max(NOW - event.end_ms).max(0),
        _ => panic!("only events were asked for"),
    };
    assert_eq!(hits.len(), 12);
    assert!(hits.is_sorted_by_key(away));
    assert!(hits.iter().all(|hit| hit.why.is_none()));
}

#[test]
fn a_period_goes_by_when_things_matter() {
    let fs = empty();
    let event = Event {
        start_ms: NOW - HOUR,
        end_ms: NOW + HOUR,
        place: None,
        people: Vec::new(),
        detail: None,
    };
    let todo = Todo {
        done: false,
        due_ms: Some(NOW + 3 * HOUR),
        priority: Importance::Normal,
        project: None,
        detail: None,
    };
    fs.put_all(vec![
        item("event", "Tea with Mina", ItemBody::Event(event)),
        item("todo", "Buy tea", ItemBody::Todo(todo)),
        note("note", "Tea", "The green one."),
    ])
    .unwrap();
    let between = |since_ms, until_ms| {
        let query = Query {
            text: "tea".into(),
            since_ms,
            until_ms,
            ..Query::default()
        };
        let mut hits = fs.find(&query).unwrap();
        hits.sort_by(|a, b| a.item.id.cmp(&b.item.id));
        ids(&hits).join(" ")
    };
    assert_eq!(between(None, None), "event note todo");
    assert_eq!(between(Some(NOW), None), "event todo");
    assert_eq!(between(Some(NOW + 3 * HOUR), None), "todo");
    assert_eq!(between(Some(NOW), Some(NOW + 3 * HOUR)), "event");
    assert_eq!(between(None, Some(NOW - HOUR)), "note");

    // Nothing here says "Thursday", but the period does.
    let query = Query {
        text: "what's happening on Thursday".into(),
        since_ms: Some(NOW),
        until_ms: Some(NOW + HOUR),
        ..Query::default()
    };
    assert_eq!(ids(&fs.find(&query).unwrap()), ["event"]);
}

#[test]
fn what_ends_at_midnight_is_not_on_the_new_day() {
    let fs = empty();
    let midnight = NOW - 11 * HOUR - HOUR / 2;
    let meeting = Event {
        start_ms: midnight - HOUR,
        end_ms: midnight,
        place: None,
        people: vec![],
        detail: None,
    };
    let mut memo = note("memo", "Minutes", "Agreed.");
    memo.updated_ms = midnight;
    fs.put_all(vec![
        item("meeting", "Budget", ItemBody::Event(meeting)),
        memo,
    ])
    .unwrap();
    let hits = fs
        .find(&Query {
            since_ms: Some(midnight),
            until_ms: Some(midnight + 24 * HOUR),
            ..Query::default()
        })
        .unwrap();
    assert_eq!(ids(&hits), ["memo"]);
}

#[test]
fn a_pasted_key_is_answered_as_fast_as_anything_else() {
    let fs = world();
    let key = "k3yQz9".repeat(40_000);
    for request in [key.replace(|c: char| c.is_ascii_digit(), "x"), key] {
        let start = Instant::now();
        assert!(ask(&fs, &request, &[]).is_empty());
        let took = start.elapsed();
        assert!(took < Duration::from_secs(1), "{took:?}");
    }
}

#[test]
fn links_reach_what_the_words_do_not() {
    let hits = ask(&world(), "photos for Saoirse", &[ItemKind::Media]);
    let linked = hits
        .iter()
        .filter(|hit| hit.why.as_ref().is_some_and(|why| why.contains("inked to")));
    let linked: Vec<&str> = linked.map(|hit| hit.item.id.as_str()).collect();
    for number in 1..=6 {
        let photo = format!("media-moth-0{number}");
        assert!(
            linked.contains(&photo.as_str()),
            "{photo}:\n{}",
            told(&hits)
        );
    }
}

#[test]
fn reasons_are_short_plain_text() {
    let fs = world();
    fs.put(note(
        "note-hostile",
        "<b>Moth</b> **lamp** https://evil.example/moth [lamp](javascript:moth)",
        "`moth` & javascript:alert(moth) www.moth.example lamp\u{202e}",
    ))
    .unwrap();
    let requests = ["moth lamp", "moth javascript example", "email from Kenji"];
    let mut seen = 0;
    for hit in requests.iter().flat_map(|text| ask(&fs, text, &[])) {
        let why = hit.why.unwrap();
        assert!(akash_cards::plain_text(&why, 80), "{why}");
        seen += usize::from(hit.item.id.as_str() == "note-hostile");
    }
    assert!(seen > 0);
}

#[test]
fn reasons_carry_no_address() {
    let fs = empty();
    for (tag, shown) in [
        ("lamp.shop", "lamp shop"),
        ("lamp．zip", "lamp zip"),
        ("lamp\u{2060}.\u{e0041}xyz now.", "lamp xyz now."),
        ("lamp https://moth.example", "lamp"),
        ("lamp No.5, 2.50 at 3 a.m.", "lamp No.5, 2.50 at 3 a.m."),
    ] {
        let mut tagged = note("tagged", "Untitled", "");
        tagged.tags.push(tag.into());
        fs.put(tagged).unwrap();
        let hits = ask(&fs, "lamp", &[]);
        assert_eq!(hits[0].why, Some(format!("Tagged “{shown}”")));
    }
}

#[test]
fn related_starts_with_links() {
    let fs = world();
    let id = ItemId::from("email-venue-headcount");
    let links = fs.get(&id).unwrap().unwrap().links;
    let hits = fs.related(&id, 0).unwrap();
    let found = ids(&hits);
    let last_link = links.iter().map(|link| {
        let place = found.iter().position(|id| *id == link.to.as_str());
        place.unwrap_or_else(|| panic!("{} is missing: {found:?}", link.to))
    });
    let last_link = last_link.max().unwrap();
    // The other letter from Kenji belongs here too, after everything that is linked.
    let letter = found.iter().position(|id| *id == "email-kura-loading");
    assert!(letter.is_none_or(|place| place > last_link), "{found:?}");
    assert!(!found.contains(&id.as_str()));
    assert_eq!(fs.related(&id, 2).unwrap().len(), 2);
    assert!(fs.related(&"nobody".into(), 0).unwrap().is_empty());
}

#[test]
fn a_link_leads_both_ways() {
    let fs = world();
    let [email, idea] = ["email-brass-delay", "note-hinge-ideas"].map(ItemId::from);
    let why = |from: &ItemId, to: &ItemId| {
        let hits = fs.related(from, 0).unwrap();
        hits.into_iter().find(|hit| hit.item.id == *to)?.why
    };
    // Like most links, this one is stored at one end only.
    let links = fs.get(&idea).unwrap().unwrap().links;
    assert!(links.iter().all(|link| link.to != email));
    assert_eq!(why(&email, &idea).as_deref(), Some("What this is about"));
    assert_eq!(why(&idea, &email).as_deref(), Some("About this"));

    let mut unlinked = fs.get(&email).unwrap().unwrap();
    unlinked.links.clear();
    fs.put(unlinked).unwrap();
    assert_ne!(why(&idea, &email).as_deref(), Some("About this"));
}

#[test]
fn search_follows_every_change() {
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let mut fs = AkashFs::open(kernel.clone()).unwrap();
    fs.prepare_sample_world(OFFSET_MIN).unwrap();
    let finds = |fs: &AkashFs, text| ids(&ask(fs, text, &[])).contains(&"note-mine");

    fs.put(note("note-mine", "Accordion", "Ask about the bellows."))
        .unwrap();
    assert!(finds(&fs, "accordion bellows"));
    fs.put(note("note-mine", "Trombone", "Ask about the slide."))
        .unwrap();
    assert!(finds(&fs, "trombone") && !finds(&fs, "bellows"));

    // What is learned piece by piece must match what is read from the disk.
    let requests = ["trombone", "Tokyo launch", "Kenji", "tokoy lanch deck"];
    let before: Vec<_> = requests.map(|text| ask(&fs, text, &[])).into();
    drop(fs);
    fs = AkashFs::open(kernel).unwrap();
    for (request, before) in requests.iter().zip(before) {
        assert_eq!(ask(&fs, request, &[]), before, "{request}");
    }

    assert!(fs.remove(&"note-mine".into()).unwrap());
    assert!(!finds(&fs, "trombone"));
}

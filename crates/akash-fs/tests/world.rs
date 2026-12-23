//! Holds the sample world to `docs/SAMPLE_WORLD.md`: the facts other tests rely on, the
//! links between things, and every number that somebody quotes in prose.

#[path = "../seed/world/daily.rs"]
mod daily;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
};

use akash_proto::*;
use serde_json::{Value, from_value, json, to_value};

const DAY: i64 = 86_400_000;
/// Any day will do. The files only know days relative to this one.
const TODAY: i64 = 20_000;

const FILES: [(&str, ItemKind, &str, usize); 7] = [
    ("emails.json", ItemKind::Email, "email-", 26),
    ("metrics.json", ItemKind::Metric, "metric-", 8),
    ("media.json", ItemKind::Media, "media-", 18),
    ("todos.json", ItemKind::Todo, "todo-", 16),
    ("files.json", ItemKind::File, "file-", 10),
    ("notes.json", ItemKind::Note, "note-", 10),
    ("events.json", ItemKind::Event, "event-", 12),
];

fn path(file: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("seed/world")
        .join(file)
}

fn read(file: &str) -> Vec<Value> {
    let text = fs::read_to_string(path(file)).unwrap();
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{file}: {error}"))
}

fn at(day: i64, time: &str) -> i64 {
    let (hours, minutes) = time.split_once(':').expect(time);
    let (hours, minutes): (i64, i64) = (hours.parse().unwrap(), minutes.parse().unwrap());
    assert!(
        time.len() == 5 && hours < 24 && minutes < 60,
        "{time} is not a time"
    );
    (TODAY + day) * DAY + (hours * 60 + minutes) * 60_000
}

/// `"sent": { "day": -1, "time": "09:12" }` becomes `"sent_ms"`, at any depth.
fn resolve_times(value: Value) -> Value {
    match value {
        Value::Array(list) => list.into_iter().map(resolve_times).collect(),
        Value::Object(fields) => fields
            .into_iter()
            .map(|(name, field)| match (&field["day"], &field["time"]) {
                (Value::Number(day), Value::String(time)) => {
                    (name + "_ms", at(day.as_i64().unwrap(), time).into())
                }
                _ => (name, resolve_times(field)),
            })
            .collect(),
        other => other,
    }
}

/// Turns one entry into an [`Item`] by the three rules in `AGENTS.md`, and nothing else.
fn plant(entry: Value) -> Item {
    let mut entry = resolve_times(entry);
    let body = entry["body"].as_object_mut().unwrap();
    if let Some(daily) = body.remove("daily") {
        let daily = daily.as_array().unwrap();
        let points: Vec<Value> = (1 - daily.len() as i64..)
            .zip(daily)
            .map(|(day, value)| json!({ "at_ms": at(day, "00:00"), "value": value }))
            .collect();
        body.insert("points".into(), points.into());
        body.insert("step_ms".into(), DAY.into());
    }
    if body["kind"] == "media" {
        for field in ["width", "height", "palette"] {
            assert!(!body.contains_key(field), "{field} is read from the image");
        }
        body.insert("width".into(), 1.into());
        body.insert("height".into(), 1.into());
    }
    let item: Item = from_value(entry.clone()).unwrap_or_else(|e| panic!("{}: {e}", entry["id"]));
    assert_kept(&to_value(&item).unwrap(), &entry, item.id.as_str());
    item
}

/// Serde ignores fields it does not know, so a misspelt one would vanish quietly.
fn assert_kept(item: &Value, entry: &Value, at: &str) {
    match (item, entry) {
        (Value::Object(item), Value::Object(entry)) => {
            for (name, field) in entry {
                let kept = item
                    .get(name)
                    .unwrap_or_else(|| panic!("{at} has no {name}"));
                assert_kept(kept, field, &format!("{at}.{name}"));
            }
        }
        (Value::Array(item), Value::Array(entry)) => {
            assert_eq!(item.len(), entry.len(), "{at}");
            for (item, entry) in item.iter().zip(entry) {
                assert_kept(item, entry, at);
            }
        }
        (Value::Number(item), Value::Number(entry)) => {
            assert_eq!(item.as_f64(), entry.as_f64(), "{at}");
        }
        _ => assert_eq!(item, entry, "{at}"),
    }
}

struct World(BTreeMap<String, Item>);

impl World {
    fn load() -> Self {
        let mut items = BTreeMap::new();
        for (file, kind, prefix, count) in FILES {
            let entries = read(file);
            assert_eq!(entries.len(), count, "{file}");
            for item in entries.into_iter().map(plant) {
                assert_eq!(item.kind(), kind, "{} is in {file}", item.id);
                assert!(item.id.as_str().starts_with(prefix), "{}", item.id);
                let id = item.id.to_string();
                assert!(items.insert(id, item).is_none(), "a second item in {file}");
            }
        }
        Self(items)
    }

    fn item(&self, id: &str) -> &Item {
        self.0.get(id).unwrap_or_else(|| panic!("no {id}"))
    }

    fn emails(&self) -> impl Iterator<Item = (&str, &Email)> {
        self.0.values().filter_map(|item| match &item.body {
            ItemBody::Email(email) => Some((item.id.as_str(), email)),
            _ => None,
        })
    }

    fn email(&self, id: &str) -> &Email {
        self.emails().find(|(other, _)| *other == id).expect(id).1
    }

    fn todos(&self) -> impl Iterator<Item = (&str, &Todo)> {
        self.0.values().filter_map(|item| match &item.body {
            ItemBody::Todo(todo) => Some((item.id.as_str(), todo)),
            _ => None,
        })
    }

    fn file(&self, id: &str) -> &FileRef {
        match &self.item(id).body {
            ItemBody::File(file) => file,
            _ => panic!("{id} is not a file"),
        }
    }

    fn event(&self, id: &str) -> &Event {
        match &self.item(id).body {
            ItemBody::Event(event) => event,
            _ => panic!("{id} is not an event"),
        }
    }

    fn metric(&self, id: &str) -> &Metric {
        match &self.item(id).body {
            ItemBody::Metric(metric) => metric,
            _ => panic!("{id} is not a metric"),
        }
    }

    fn series(&self, id: &str) -> Series {
        Series(self.metric(id).points.iter().map(|p| p.value).collect())
    }

    /// Everything on this item that a person can read.
    fn prose(&self, id: &str) -> String {
        let item = self.item(id);
        let mut parts = vec![item.title.as_str()];
        match &item.body {
            ItemBody::Email(email) => parts.extend([email.gist.as_str(), &email.text]),
            ItemBody::Note(note) => parts.push(&note.text),
            ItemBody::File(file) => parts.push(&file.summary),
            ItemBody::Media(media) => parts.push(&media.caption),
            ItemBody::Metric(metric) => parts.extend(metric.story.as_deref()),
            ItemBody::Todo(todo) => parts.extend(todo.detail.as_deref()),
            ItemBody::Event(event) => parts.extend(event.detail.as_deref()),
        }
        parts.join("\n")
    }

    fn assert_says(&self, id: &str, words: &str) {
        let prose = self.prose(id);
        assert!(prose.contains(words), "{id} should say {words:?}: {prose}");
    }

    fn links(&self) -> impl Iterator<Item = (&Item, &Link)> {
        self.0
            .values()
            .flat_map(|item| item.links.iter().map(move |link| (item, link)))
    }
}

struct Series(Vec<f64>);

impl Series {
    /// Day 0 is today and days before it are negative.
    fn on(&self, day: i64) -> f64 {
        self.0[(self.0.len() as i64 - 1 + day) as usize]
    }

    fn days(&self) -> std::ops::RangeInclusive<i64> {
        1 - self.0.len() as i64..=0
    }

    fn total_to(&self, day: i64) -> f64 {
        (*self.days().start()..=day).map(|d| self.on(d)).sum()
    }

    fn mean(&self, days: std::ops::RangeInclusive<i64>) -> f64 {
        let values: Vec<f64> = days.map(|d| self.on(d)).collect();
        values.iter().sum::<f64>() / values.len() as f64
    }

    fn first_day_with_total(&self, total: f64) -> i64 {
        self.days()
            .find(|&day| self.total_to(day) >= total)
            .unwrap()
    }
}

fn day_of(ms: i64) -> i64 {
    ms.div_euclid(DAY) - TODAY
}

fn commas(value: f64) -> String {
    let digits = format!("{value:.0}");
    match digits.len() {
        4.. => format!(
            "{},{}",
            &digits[..digits.len() - 3],
            &digits[digits.len() - 3..]
        ),
        _ => digits,
    }
}

#[test]
fn every_item_loads_and_nothing_comes_from_the_future() {
    let world = World::load();
    for item in world.0.values() {
        assert!(item.created_ms <= item.updated_ms, "{}", item.id);
        assert!(day_of(item.updated_ms) <= 0, "{}", item.id);
        assert!(item.title.chars().count() <= 60, "{}", item.id);
    }
    for (id, email) in world.emails() {
        assert_eq!(email.sent_ms, world.item(id).created_ms, "{id}");
    }
}

#[test]
fn people_are_the_same_everywhere() {
    let world = World::load();
    let mut people = BTreeMap::new();
    let mut meet = |person: &Person| {
        if let Some(address) = &person.address {
            assert!(address.ends_with(".example"), "{address}");
        }
        let known = people
            .entry(person.name.clone())
            .or_insert_with(|| person.clone());
        assert_eq!(known, person);
    };
    for item in world.0.values() {
        match &item.body {
            ItemBody::Email(email) => {
                meet(&email.from);
                email.to.iter().for_each(&mut meet);
            }
            ItemBody::Event(event) => event.people.iter().for_each(&mut meet),
            ItemBody::File(file) => file.author.iter().for_each(&mut meet),
            _ => {}
        }
    }
    for (name, address) in [
        ("Noor Haddad", "noor@smallhours.example"),
        ("Kenji Mori", "kenji@kurahall.example"),
        ("Theo Lindqvist", "theo@lindqvist.example"),
        ("Ines Duarte", "ines@duarte.example"),
        ("Saoirse Quinn", "saoirse@slowobjects.example"),
        ("Priya Raman", "priya@raman.example"),
        ("Dad", "dad@family.example"),
    ] {
        assert_eq!(people[name].address.as_deref(), Some(address));
    }
}

#[test]
fn four_emails_matter_and_three_need_a_reply() {
    let world = World::load();
    let brief = [
        ("email-brass-delay", "Theo Lindqvist", 0, true, true),
        ("email-investor-note", "Priya Raman", -1, false, false),
        ("email-press-embargo", "Saoirse Quinn", -1, false, true),
        ("email-venue-headcount", "Kenji Mori", 0, true, true),
    ];
    let matter: Vec<_> = world
        .emails()
        .filter(|(_, email)| email.importance == Importance::High)
        .map(|(id, email)| {
            let from = email.from.name.as_str();
            (
                id,
                from,
                day_of(email.sent_ms),
                email.unread,
                email.needs_reply,
            )
        })
        .collect();
    assert_eq!(matter, brief);
    assert_eq!(world.emails().filter(|(_, e)| e.needs_reply).count(), 3);

    let newest = world.emails().max_by_key(|(_, email)| email.sent_ms);
    assert_eq!(newest.unwrap().0, "email-venue-headcount");
    world.assert_says("email-venue-headcount", "by tomorrow evening");
    world.assert_says("email-brass-delay", "four days late");
    world.assert_says("email-press-embargo", "Three images");
    world.assert_says("email-press-embargo", "within three days");
}

#[test]
fn three_todos_are_due_today_and_two_are_overdue() {
    let world = World::load();
    let open = |wanted: fn(i64) -> bool| -> Vec<&str> {
        let due = |todo: &Todo| !todo.done && todo.due_ms.is_some_and(|ms| wanted(day_of(ms)));
        world
            .todos()
            .filter(|(_, todo)| due(todo))
            .map(|(id, _)| id)
            .collect()
    };
    assert_eq!(
        open(|day| day == 0),
        ["todo-call-dad", "todo-headcount", "todo-press-images"]
    );
    assert_eq!(
        open(|day| day < 0),
        ["todo-invoice-ines", "todo-passport-photo"]
    );
    let projects: BTreeSet<_> = world
        .todos()
        .filter_map(|(_, t)| t.project.clone())
        .collect();
    assert_eq!(Vec::from_iter(projects), ["Home", "Studio", "Tokyo launch"]);
    assert!(world.todos().filter(|(_, todo)| todo.done).count() >= 2);
}

#[test]
fn events_files_and_notes_match_the_brief() {
    let world = World::load();
    for (id, start) in [
        ("event-noor-checkin", at(0, "10:00")),
        ("event-theo-call", at(0, "14:30")),
        ("event-moth-launch", at(9, "18:30")),
    ] {
        assert_eq!(world.event(id).start_ms, start, "{id}");
    }
    for (id, day) in [
        ("event-dentist", 2),
        ("event-flight-tokyo", 6),
        ("event-kura-setup", 8),
    ] {
        assert_eq!(day_of(world.event(id).start_ms), day, "{id}");
    }
    let launch = world.event("event-moth-launch");
    assert_eq!(launch.end_ms, at(9, "21:00"));
    assert!(launch.place.as_ref().unwrap().contains("Kura Hall"));

    let deck = world.item("file-tokyo-deck");
    assert_eq!(deck.title, "Moth, Tokyo launch");
    assert_eq!(day_of(deck.updated_ms), -2);
    assert_eq!(world.file("file-tokyo-deck").pages, Some(24));
    world.assert_says("file-tokyo-deck", "24 slides");
    assert_eq!(day_of(world.item("file-studio-deck").updated_ms), -70);
    for id in ["file-tokyo-deck", "file-studio-deck"] {
        assert!(world.file(id).format.contains("deck"), "{id}");
    }
    assert_eq!(world.file("file-launch-budget").format, "Spreadsheet");
    assert_eq!(world.file("file-kura-contract").format, "PDF");
    assert_eq!(world.file("file-kura-floorplan").format, "PDF");
    for id in [
        "file-press-kit",
        "file-hinge-drawing",
        "file-care-card",
        "file-preorder-list",
        "file-brand-notes",
        "note-launch-talk",
        "note-hinge-ideas",
        "note-kura-visit",
        "note-pricing",
        "note-dad-birthday",
        "note-reading",
    ] {
        world.item(id);
    }
}

#[test]
fn the_albums_are_complete() {
    let world = World::load();
    let mut blobs = BTreeSet::new();
    for (album, prefix, count) in [
        ("Moth, final shots", "media-moth", 6),
        ("Kura Hall visit", "media-kura", 4),
        ("Paper and light", "media-study", 5),
        ("Kamakura weekend", "media-kamakura", 3),
    ] {
        for number in 1..=count {
            let id = format!("{prefix}-{number:02}");
            let ItemBody::Media(media) = &world.item(&id).body else {
                panic!("{id} is not media");
            };
            assert_eq!(media.album.as_deref(), Some(album), "{id}");
            assert!(blobs.insert(media.blob.clone()), "{} twice", media.blob);
        }
    }
    for item in world.0.values() {
        if let ItemBody::File(FileRef {
            cover: Some(cover), ..
        }) = &item.body
        {
            assert!(blobs.contains(cover), "{} has no such cover", item.id);
        }
    }
}

#[test]
fn things_are_connected_the_way_the_brief_says() {
    let world = World::load();
    for (from, connected) in [
        (
            "email-venue-headcount",
            &[
                "event-moth-launch",
                "file-kura-contract",
                "file-kura-floorplan",
                "todo-headcount",
            ][..],
        ),
        (
            "email-press-embargo",
            &[
                "media-moth-01",
                "media-moth-02",
                "media-moth-03",
                "media-moth-04",
                "media-moth-05",
                "media-moth-06",
                "file-press-kit",
                "todo-press-images",
            ],
        ),
        (
            "email-brass-delay",
            &["file-hinge-drawing", "note-hinge-ideas", "event-theo-call"],
        ),
        (
            "file-tokyo-deck",
            &["event-moth-launch", "note-launch-talk"],
        ),
    ] {
        for to in connected {
            let links = &world.item(from).links;
            assert!(links.iter().any(|l| l.to.as_str() == *to), "{from} to {to}");
        }
    }
}

#[test]
fn links_resolve_and_could_have_happened() {
    let world = World::load();
    let mut neighbours: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for (from, link) in world.links() {
        let (id, to) = (from.id.as_str(), link.to.as_str());
        let target = world.item(to);
        assert_ne!(id, to);
        assert!(seen.insert((id, to)), "{id} links to {to} twice");
        neighbours.entry(id).or_default().insert(to);
        neighbours.entry(to).or_default().insert(id);

        let kind = target.kind();
        match link.relation {
            Relation::Attachment => assert_eq!(kind, ItemKind::File, "{id} attaches {to}"),
            Relation::PartOf => assert!(
                matches!(kind, ItemKind::Event | ItemKind::File),
                "{id} is part of {to}"
            ),
            Relation::About | Relation::Mentions | Relation::FollowsUp => {}
        }
        // Nothing can mention, attach or follow up something that did not exist yet.
        if matches!(
            link.relation,
            Relation::Attachment | Relation::Mentions | Relation::FollowsUp
        ) {
            assert!(target.created_ms <= from.updated_ms, "{id} predates {to}");
        }
    }

    let alone = world.0.len() - neighbours.len();
    assert!(alone <= world.0.len() / 10, "{alone} items have no links");
    let links: usize = neighbours.values().map(BTreeSet::len).sum();
    let average = links as f64 / world.0.len() as f64;
    assert!((2.0..4.0).contains(&average), "{average} links per item");
    let (hub, most) = neighbours.iter().max_by_key(|(_, to)| to.len()).unwrap();
    assert_eq!(*hub, "event-moth-launch", "the launch holds most together");
    assert!(most.len() <= 14, "{hub} has {} links", most.len());
}

#[test]
fn metrics_have_ninety_days_and_agree_with_each_other() {
    let world = World::load();
    let usd = Unit::Currency { code: "USD".into() };
    let stars = Unit::Rating { out_of: 5 };
    for (id, title, unit, rollup, goal) in [
        (
            "preorders",
            "Moth preorders",
            Unit::Count,
            Rollup::Sum,
            None,
        ),
        ("revenue", "Preorder revenue", usd, Rollup::Sum, None),
        ("visits", "Site visits", Unit::Count, Rollup::Sum, None),
        (
            "conversion",
            "Visit to preorder",
            Unit::Percent,
            Rollup::Mean,
            None,
        ),
        (
            "subscribers",
            "Newsletter readers",
            Unit::Count,
            Rollup::Last,
            None,
        ),
        ("sleep", "Sleep", Unit::Hours, Rollup::Mean, Some(7.5)),
        ("focus", "Focus time", Unit::Hours, Rollup::Mean, Some(4.0)),
        ("rating", "Owner rating", stars, Rollup::Mean, None),
    ] {
        let id = format!("metric-{id}");
        let metric = world.metric(&id);
        assert_eq!(world.item(&id).title, title);
        assert_eq!(metric.points.len(), 90, "{id}");
        assert_eq!((&metric.unit, metric.rollup), (&unit, rollup), "{id}");
        assert_eq!(metric.goal, goal, "{id}");
        assert!(metric.higher_is_better && metric.story.is_some(), "{id}");
    }
    let orders = world.series("metric-preorders");
    let visits = world.series("metric-visits");
    let revenue = world.series("metric-revenue");
    let conversion = world.series("metric-conversion");
    for day in orders.days() {
        assert_eq!(orders.on(day).fract(), 0.0, "part of an order on {day}");
        assert_eq!(revenue.on(day), orders.on(day) * 240.0, "day {day}");
        let rate = 100.0 * orders.on(day) / visits.on(day);
        assert!((conversion.on(day) - rate).abs() <= 0.005, "day {day}");
    }
}

#[test]
fn the_story_is_visible_in_the_daily_values() {
    let world = World::load();
    let orders = world.series("metric-preorders");
    let visits = world.series("metric-visits");
    for series in [&orders, &visits] {
        let best = series
            .days()
            .max_by(|a, b| series.on(*a).total_cmp(&series.on(*b)));
        assert_eq!(best, Some(-12));
    }
    for month in [-89..=-60, -59..=-30] {
        let next = month.start() + 30..=month.end() + 30;
        assert!(orders.mean(next) > 1.3 * orders.mean(month), "climbing");
    }
    // Asked how this week is going, nobody should hear that a growing business shrank.
    assert!(orders.mean(-6..=0) > orders.mean(-13..=-7));
    let busiest_before = (-89..=-13).map(|d| visits.on(d)).fold(0.0, f64::max);
    assert!((-11..=0).all(|day| visits.on(day) > 1.3 * busiest_before));

    let conversion = world.series("metric-conversion");
    let broken = conversion.on(-6).max(conversion.on(-5));
    for day in conversion.days().filter(|day| !matches!(day, -6 | -5)) {
        assert!(conversion.on(day) > 1.3 * broken, "day {day} dips too");
    }
    assert!(conversion.mean(-4..=0) > conversion.mean(-40..=-13));

    let readers = world.series("metric-subscribers");
    let gained = |day| readers.on(day) - readers.on(day - 1);
    assert!((-88..=0).all(|day| gained(day) > 0.0));
    let usual = (readers.on(-13) - readers.on(-89)) / 76.0;
    assert!((readers.on(0) - readers.on(-9)) / 9.0 > usual);

    let sleep = world.series("metric-sleep");
    assert!((sleep.mean(-89..=-10) - 7.5).abs() < 0.15);
    assert!(sleep.mean(-9..=-7) > sleep.mean(-6..=-4) && sleep.mean(-6..=-4) > sleep.mean(-3..=0));
    assert_eq!(
        (-89..=0).map(|d| sleep.on(d)).fold(9.0, f64::min),
        sleep.on(0)
    );

    // The rhythm repeats every seven days. Which weekday that is depends on the start day.
    let focus = world.series("metric-focus");
    for week in 0..12 {
        let days = (0..7).map(|day| focus.on(-week * 7 - day));
        assert_eq!(days.clone().filter(|&hours| hours >= 4.0).count(), 3);
        assert_eq!(days.clone().fold(9.0, f64::min), focus.on(-week * 7));
        assert!(focus.on(-week * 7) < 2.0);
    }

    let rating = world.series("metric-rating");
    assert!(
        rating
            .days()
            .all(|day| (4.7..=4.9).contains(&rating.on(day)))
    );
    assert!((rating.mean(-89..=0) - 4.8).abs() < 0.02);
}

#[test]
fn quoted_numbers_match_the_series() {
    let world = World::load();
    let orders = world.series("metric-preorders");
    let visits = world.series("metric-visits");

    // At breakfast on day -1, the last finished day is -2.
    let so_far = format!("{} preorders", commas(orders.total_to(-2)));
    assert_eq!(world.item("email-investor-note").title, so_far);
    world.assert_says(
        "email-investor-note",
        &format!("{so_far} as of this morning"),
    );
    let rows = format!("{} rows as of midnight", commas(orders.total_to(-1)));
    world.assert_says("file-preorder-list", &rows);

    world.assert_says("email-noor-thousand", "order 1000 just came in");
    let sent = day_of(world.email("email-noor-thousand").sent_ms);
    assert_eq!(orders.first_day_with_total(1000.0), sent);
    world.assert_says("metric-revenue", "a quarter of a million dollars yesterday");
    let revenue = world.series("metric-revenue");
    assert_eq!(revenue.first_day_with_total(250_000.0), -1);

    let sent = day_of(world.email("email-checkout-broken").sent_ms);
    assert_eq!(sent, -6);
    world.assert_says(
        "email-checkout-broken",
        &format!("{} orders today, there should be about 25", orders.on(sent)),
    );
    assert!((orders.mean(-9..=-7) - 25.0).abs() < 1.0);
    let missing = 2.0 * orders.on(-7) - orders.on(-6) - orders.on(-5);
    world.assert_says("todo-white-page", "the 34 people");
    assert!(34.0 <= missing);

    world.assert_says("metric-preorders", &format!("{} orders", orders.on(-12)));
    world.assert_says(
        "metric-visits",
        &format!("{} visits", commas(visits.on(-12))),
    );
    world.assert_says("email-slow-objects-letter", "more than 2,000 people");
    assert!((2_000.0..2_500.0).contains(&(visits.on(-12) - visits.on(-13))));
    world.assert_says("metric-conversion", "About 3 in 100");
    assert!((world.series("metric-conversion").mean(-4..=0) - 3.0).abs() < 0.3);
    let sleep = world.series("metric-sleep");
    world.assert_says("metric-sleep", &format!("{} hours", sleep.on(0)));
}

#[test]
fn guests_money_and_times_add_up() {
    let world = World::load();
    for id in ["email-noor-checkin", "todo-headcount"] {
        for number in ["96 yes", "14 maybe", "110"] {
            world.assert_says(id, number);
        }
    }
    // 110 guests are too many for the main hall and fit in the two rooms together.
    world.assert_says(
        "email-venue-headcount",
        "up to 80 people the main hall is enough",
    );
    world.assert_says(
        "file-kura-floorplan",
        "80 people standing in the main hall, 45 more",
    );
    world.assert_says(
        "email-kura-loading",
        "80 people standing, the second room 45",
    );

    for id in ["email-brass-delay", "email-freight-quote"] {
        world.assert_says(id, "$1,870");
    }
    world.assert_says("email-noor-checkin", "2,000 in the reserve");
    world.assert_says("file-launch-budget", "$2,000 reserve");
    world.assert_says(
        "note-pricing",
        "- To make one: 97\n- To post one: 22\n- Card fees: 7\n- Left over: 114",
    );
    assert_eq!(97 + 22 + 7 + 114, 240);
    for id in ["email-ines-invoice", "todo-invoice-ines"] {
        world.assert_says(id, "$1,800");
    }
    // The old hinges could cover the 20 lamps that are waiting for new ones.
    world.assert_says("email-brass-delay", "The other 20");
    world.assert_says("note-hinge-ideas", "22 old rev E hinges");

    let clock = |ms: i64| {
        let minutes = ms.rem_euclid(DAY) / 60_000;
        format!("{:02}:{:02}", minutes / 60, minutes % 60)
    };
    for (email, event) in [
        ("email-brass-delay", "event-theo-call"),
        ("email-flight-confirmation", "event-flight-tokyo"),
        ("email-flight-confirmation", "event-flight-home"),
        ("email-dentist-reminder", "event-dentist"),
        ("email-kura-loading", "event-kura-setup"),
    ] {
        world.assert_says(email, &clock(world.event(event).start_ms));
    }
    let day_sent = |id| day_of(world.email(id).sent_ms);
    world.assert_says("email-dentist-reminder", "in 3 days");
    assert_eq!(
        day_sent("email-dentist-reminder") + 3,
        day_of(world.event("event-dentist").start_ms)
    );
    let books = world.todos().find(|(id, _)| *id == "todo-library-books");
    world.assert_says("email-library-loans", "due in 4 days");
    assert_eq!(
        day_sent("email-library-loans") + 4,
        day_of(books.unwrap().1.due_ms.unwrap())
    );
}

#[test]
fn the_writing_stays_true_and_short_enough_to_show() {
    let world = World::load();
    const DATED: [&str; 18] = [
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
        "january",
        "february",
        "march",
        "april",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    for item in world.0.values() {
        let prose = world.prose(item.id.as_str());
        let lower = prose.to_lowercase();
        for word in lower.split(|c: char| !c.is_alphabetic()) {
            assert!(!DATED.contains(&word), "{} says {word}", item.id);
        }
        for slip in ["http", "www.", "@", ".com", "  ", " \n", "\n ", "\n\n\n"] {
            assert!(!lower.contains(slip), "{} has {slip:?}", item.id);
        }
        // `Note::text` promises paragraphs and "- " lists. Other line breaks may be lost.
        if let ItemBody::Note(note) = &item.body {
            for block in note.text.split("\n\n").filter(|block| block.contains('\n')) {
                assert!(block.lines().all(|l| l.starts_with("- ")), "{block}");
            }
        }
        let line = match &item.body {
            ItemBody::Email(email) => &email.gist,
            ItemBody::File(file) => &file.summary,
            ItemBody::Metric(metric) => metric.story.as_ref().unwrap(),
            ItemBody::Media(media) => &media.caption,
            _ => continue,
        };
        assert!(
            line.chars().count() <= 100 && !line.contains('\n'),
            "{}: {line}",
            item.id
        );
    }
}

#[test]
fn metrics_json_holds_what_the_script_makes() {
    let world = World::load();
    for (id, values) in daily::daily() {
        assert_eq!(world.series(id).0, values, "{id}");
    }
}

#[test]
#[ignore = "rewrites metrics.json from daily.rs"]
fn write_daily_numbers() {
    let mut text = fs::read_to_string(path("metrics.json")).unwrap();
    for (id, values) in daily::daily() {
        let item = text.find(&format!("\"id\": \"{id}\"")).expect(id);
        let start = item + text[item..].find("\"daily\": [").expect(id) + "\"daily\": [".len();
        let end = start + text[start..].find(']').expect(id);
        let rows: Vec<String> = values
            .chunks(15)
            .map(|row| {
                let numbers: Vec<String> = row.iter().map(f64::to_string).collect();
                format!("\n        {}", numbers.join(", "))
            })
            .collect();
        text.replace_range(start..end, &format!("{}\n      ", rows.join(",")));
    }
    fs::write(path("metrics.json"), text).unwrap();
}

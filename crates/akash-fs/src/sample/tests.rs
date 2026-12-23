//! The facts in `docs/SAMPLE_WORLD.md`, checked for every weekday, just after midnight
//! and in the afternoon.

use std::collections::{BTreeSet, HashMap};

use akash_proto::{Importance, Item, ItemBody, ItemId, Relation, Rollup, Unit};

use super::{
    today::{DAY, HOUR, MINUTE, Today},
    world,
};
use crate::media::picture;

const OFFSET_MIN: i32 = -480;
/// The start of Monday 9 March 2026 for someone eight hours behind UTC.
const MONDAY: i64 = 20_521 * DAY + 8 * HOUR;

struct World {
    now: i64,
    midnight: i64,
    items: HashMap<String, Item>,
}

impl World {
    fn on(weekday: i64, time: i64) -> Self {
        let midnight = MONDAY + weekday * DAY;
        let now = midnight + time;
        let items = world(&Today::new(now, OFFSET_MIN));
        let count = items.len();
        let items: HashMap<_, _> = items
            .into_iter()
            .map(|item| (item.id.0.clone(), item))
            .collect();
        assert_eq!(items.len(), count, "ids are unique");
        Self {
            now,
            midnight,
            items,
        }
    }

    fn week() -> impl Iterator<Item = Self> {
        (0..7).flat_map(|day| [5 * MINUTE, 15 * HOUR].map(|time| Self::on(day, time)))
    }

    /// Which day something falls on, counted from today.
    fn day(&self, at_ms: i64) -> i64 {
        (at_ms - self.midnight).div_euclid(DAY)
    }

    fn ids(&self, wanted: impl Fn(&ItemBody) -> bool) -> BTreeSet<&str> {
        let wanted = self.items.values().filter(|item| wanted(&item.body));
        wanted.map(|item| item.id.as_str()).collect()
    }

    fn values(&self, metric: &str) -> Vec<f64> {
        let ItemBody::Metric(metric) = &self.items[metric].body else {
            panic!("{metric} is a metric");
        };
        metric.points.iter().map(|point| point.value).collect()
    }

    fn text(&self, email: &str) -> &str {
        match &self.items[email].body {
            ItemBody::Email(email) => &email.text,
            _ => panic!("{email} is an email"),
        }
    }
}

#[test]
fn what_needs_you_is_the_same_every_day() {
    for world in World::week() {
        let mail = world.ids(|body| matches!(body, ItemBody::Email(_)));
        assert_eq!(mail.len(), 24);
        let high = world
            .ids(|body| matches!(body, ItemBody::Email(e) if e.importance == Importance::High));
        let expected = [
            "email-brass-delay",
            "email-investor-note",
            "email-press-embargo",
            "email-venue-headcount",
        ];
        assert_eq!(high, BTreeSet::from(expected));
        let reply = world.ids(|body| matches!(body, ItemBody::Email(e) if e.needs_reply));
        let expected = [
            "email-brass-delay",
            "email-press-embargo",
            "email-venue-headcount",
        ];
        assert_eq!(reply, BTreeSet::from(expected));

        let open = |due: &dyn Fn(i64) -> bool| {
            world.ids(|body| {
                matches!(body, ItemBody::Todo(todo)
                    if !todo.done && todo.due_ms.is_some_and(|at| due(world.day(at))))
            })
        };
        let today = ["todo-call-dad", "todo-headcount", "todo-press-images"];
        assert_eq!(open(&|day| day == 0), BTreeSet::from(today));
        let overdue = ["todo-invoice-ines", "todo-passport-photo"];
        assert_eq!(open(&|day| day < 0), BTreeSet::from(overdue));
    }
}

#[test]
fn things_happen_when_the_story_says() {
    let at = |day: i64, hour: i64, minute: i64| day * DAY + hour * HOUR + minute * MINUTE;
    let events = [
        ("event-noor-checkin", at(0, 10, 0)),
        ("event-theo-call", at(0, 14, 30)),
        ("event-dentist", at(2, 9, 20)),
        ("event-flight-tokyo", at(6, 11, 40)),
        ("event-kura-setup", at(8, 10, 0)),
        ("event-moth-launch", at(9, 18, 30)),
    ];
    for world in World::week() {
        for (id, start) in events {
            let ItemBody::Event(event) = &world.items[id].body else {
                panic!("{id} is an event");
            };
            assert_eq!(event.start_ms - world.midnight, start, "{id}");
            assert!(event.end_ms > event.start_ms, "{id}");
        }
        for (id, days_ago) in [
            ("email-venue-headcount", 0),
            ("email-brass-delay", 0),
            ("email-press-embargo", 1),
            ("email-investor-note", 1),
            ("file-tokyo-deck", 2),
            ("file-studio-deck", 70),
        ] {
            assert_eq!(world.day(world.items[id].updated_ms), -days_ago, "{id}");
        }
        for item in world.items.values() {
            assert!(item.sample, "{}", item.id);
            assert!(item.created_ms <= item.updated_ms, "{}", item.id);
            assert!(item.updated_ms <= world.now, "{} is in the past", item.id);
        }
    }
}

#[test]
fn numbers_tell_the_story_and_the_mail_agrees() {
    for world in World::week() {
        let metrics = world.items.values().filter_map(|item| match &item.body {
            ItemBody::Metric(metric) => Some(metric),
            _ => None,
        });
        let mut count = 0;
        for metric in metrics {
            count += 1;
            assert_eq!((metric.points.len(), metric.step_ms), (90, DAY));
            for (n, point) in metric.points.iter().enumerate() {
                assert_eq!(point.at_ms, world.midnight + (n as i64 - 89) * DAY);
            }
        }
        assert_eq!(count, 8);

        // The last value is today, so twelve days ago is 13th from the end.
        let (link, broken) = (89 - 12, [89 - 6, 89 - 5]);
        let preorders = world.values("metric-preorders");
        let visits = world.values("metric-visits");
        let highest = |values: &[f64]| (0..90).max_by(|a, b| values[*a].total_cmp(&values[*b]));
        assert_eq!(highest(&preorders), Some(link));
        assert_eq!(highest(&visits), Some(link));
        let week = |values: &[f64], ago: usize| -> f64 {
            values[90 - 7 * (ago + 1)..90 - 7 * ago].iter().sum()
        };
        assert!(week(&preorders, 0) > week(&preorders, 1));
        assert!(
            week(&visits, 0) > 2.0 * week(&visits, 3),
            "a higher plateau"
        );

        let revenue = world.values("metric-revenue");
        let conversion = world.values("metric-conversion");
        for day in 0..90 {
            assert_eq!(revenue[day], preorders[day] * 240.0);
            assert!((conversion[day] - preorders[day] / visits[day] * 100.0).abs() < 0.01);
            let dip = broken.contains(&day);
            assert_eq!(conversion[day] < 1.5, dip, "conversion on day {day}");
        }
        assert!(world.values("metric-subscribers").is_sorted());
        let sleep = world.values("metric-sleep");
        assert!(week(&sleep, 0) < week(&sleep, 1) - 3.0, "sleep is slipping");
        let rating = world.values("metric-rating");
        assert!(rating.iter().all(|stars| (4.7..=4.9).contains(stars)));

        let best = preorders[link];
        assert!(
            world
                .text("email-noor-slow-objects")
                .contains(&format!("{best} today"))
        );
        let before_yesterday: f64 = preorders[..=87].iter().sum();
        assert!(
            world
                .text("email-investor-note")
                .contains(&format!("{before_yesterday} preorders"))
        );
    }
    let world = World::on(0, 0);
    let described = |id: &str| match &world.items[id].body {
        ItemBody::Metric(m) => (m.unit.clone(), m.rollup, m.goal),
        _ => panic!("{id} is a metric"),
    };
    assert_eq!(
        described("metric-sleep"),
        (Unit::Hours, Rollup::Mean, Some(7.5))
    );
    assert_eq!(
        described("metric-focus"),
        (Unit::Hours, Rollup::Mean, Some(4.0))
    );
    assert_eq!(
        described("metric-subscribers"),
        (Unit::Count, Rollup::Last, None)
    );
}

#[test]
fn things_are_connected_the_way_they_are_in_life() {
    let world = World::on(3, 9 * HOUR);
    for item in world.items.values() {
        let mut seen = BTreeSet::new();
        for link in &item.links {
            let to = link.to.as_str();
            assert!(world.items.contains_key(to), "{} links to {to}", item.id);
            assert!(
                to != item.id.as_str() && seen.insert(to),
                "{} to {to}",
                item.id
            );
        }
    }
    for (from, to) in [
        ("email-venue-headcount", "event-moth-launch"),
        ("email-venue-headcount", "file-kura-contract"),
        ("email-venue-headcount", "file-kura-floorplan"),
        ("email-venue-headcount", "todo-headcount"),
        ("email-press-embargo", "media-moth-01"),
        ("email-press-embargo", "media-moth-06"),
        ("email-press-embargo", "file-press-kit"),
        ("email-press-embargo", "todo-press-images"),
        ("email-brass-delay", "file-hinge-drawing"),
        ("email-brass-delay", "note-hinge-ideas"),
        ("email-brass-delay", "event-theo-call"),
        ("file-tokyo-deck", "event-moth-launch"),
        ("file-tokyo-deck", "note-launch-talk"),
    ] {
        let to = ItemId::from(to);
        assert!(
            world.items[from].links.iter().any(|link| link.to == to),
            "{from}"
        );
    }
    let thread = &world.items["email-ines-picks-3"].links;
    assert!(
        thread
            .iter()
            .any(|link| link.relation == Relation::FollowsUp)
    );
}

#[test]
fn everything_is_fit_to_show() {
    for world in World::week() {
        let mut albums: HashMap<&str, usize> = HashMap::new();
        for item in world.items.values() {
            let id = &item.id;
            assert!(!item.title.is_empty() && item.title.len() <= 80, "{id}");
            let text = match &item.body {
                ItemBody::Email(email) => format!("{}\n{}", email.gist, email.text),
                ItemBody::Note(note) => note.text.clone(),
                _ => String::new(),
            };
            for slip in ["  ", " \n", "\n ", "{", "}", "—"] {
                assert!(!text.contains(slip), "{id} contains {slip:?}");
            }
            let written = serde_json::to_string(&item.body).unwrap();
            for address in written.split("\"address\":\"").skip(1) {
                let address = address.split('"').next().unwrap();
                assert!(address.ends_with(".example"), "{id}: {address}");
            }
            let shown = match &item.body {
                ItemBody::Media(media) => {
                    *albums.entry(media.album.as_deref().unwrap()).or_default() += 1;
                    let file = picture(&media.blob).unwrap();
                    assert_eq!((media.width, media.height), (file.width, file.height));
                    assert!(!media.palette.is_empty());
                    Some(&media.blob)
                }
                ItemBody::File(file) => file.cover.as_ref(),
                _ => None,
            };
            assert!(shown.is_none_or(|name| picture(name).is_some()), "{id}");
        }
        let expected = [
            ("Moth, final shots", 6),
            ("Kura Hall visit", 4),
            ("Paper and light", 5),
            ("Kamakura weekend", 3),
        ];
        assert_eq!(albums, HashMap::from(expected));
    }
}

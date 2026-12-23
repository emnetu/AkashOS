//! What has to hold for every answer, and a few answers in full.

use akash_proto::*;

use super::{
    requests::cases,
    view,
    world::{TODAY, planted, world},
};
use crate::{
    gather::{Answer, world::World},
    intent::Day,
};

fn ask(world: &std::sync::Arc<World>, request: &str) -> Answer {
    Answer::read(world, request, TODAY, None)
}

fn all() -> impl Iterator<Item = String> {
    let cases = cases(include_str!("requests.txt"), TODAY);
    cases.into_iter().filter_map(|case| {
        let [request] = case.turns.as_slice() else {
            return None;
        };
        Some(request.clone())
    })
}

#[test]
fn every_view_has_one_lead_a_true_length_and_next_steps_that_lead_somewhere() {
    let world = world(TODAY);
    for request in all().step_by(3) {
        let answer = ask(&world, &request);
        let Some(view) = view(&answer) else {
            continue;
        };
        let heroes: Vec<bool> = (view.cards.iter())
            .map(|card| card.emphasis == Emphasis::Hero)
            .collect();
        assert!(heroes[0], "{request}: the first card leads");
        assert!(
            !heroes[1..].contains(&true),
            "{request}: only one card leads"
        );
        let fits = match view.layout {
            Layout::Focus | Layout::Column | Layout::Gallery => view.cards.len() == 1,
            Layout::Split => view.cards.len() == 2,
            Layout::Board => view.cards.len() > 2,
        };
        assert!(
            fits,
            "{request}: {:?} for {}",
            view.layout,
            view.cards.len()
        );
        let summary = view.summary.unwrap_or_default();
        assert!(summary.chars().count() < 260, "{request}: {summary}");
        for next in &view.followups {
            assert_ne!(next.to_lowercase(), request.to_lowercase());
            let led = ask(&world, next);
            assert!(!led.hits.is_empty(), "{request}: \"{next}\" leads nowhere");
        }
    }
}

#[test]
fn what_was_just_asked_is_not_offered_next() {
    let world = world(TODAY);
    let next = view(&ask(&world, "What needs a reply?")).unwrap().followups;
    assert!(!next.is_empty());
    let waiting = "Which emails need a reply?".to_owned();
    assert!(!next.contains(&waiting), "{next:?}");
}

/// Numbers are read from the items, so they follow them.
#[test]
fn counts_follow_the_items() {
    let world = world(TODAY);
    let before = view(&ask(&world, "how many emails need a reply?")).unwrap();
    assert!(before.summary.unwrap().starts_with("Three emails"));
    let mut items = world.items.clone();
    for item in &mut items {
        if let ItemBody::Email(email) = &mut item.body
            && email.from.name.starts_with("Theo")
        {
            email.needs_reply = false;
        }
    }
    let changed = std::sync::Arc::new(World::new(items));
    let after = view(&ask(&changed, "how many emails need a reply?")).unwrap();
    let summary = after.summary.unwrap();
    assert!(summary.starts_with("Two emails"), "{summary}");
}

#[test]
fn what_goes_with_a_letter_starts_with_what_was_written_about_it() {
    let fs = planted(TODAY);
    let world = World::load(&fs, None).unwrap();
    let id = ItemId::from("email-brass-delay");
    let more = fs.related(&id, 16).unwrap();
    let target = DrillTarget::Related { id };
    let view = view(&Answer::open(&world, &target, TODAY, more).unwrap()).unwrap();
    let shown: Vec<&str> = (view.cards.iter())
        .flat_map(|card| card.items.iter().map(|item| item.id.as_str()))
        .collect();
    assert_eq!(
        shown[..3],
        ["note-hinge-ideas", "file-hinge-drawing", "event-theo-call"]
    );
    assert!(shown.len() <= 4, "{shown:?}");
    assert_eq!(
        view.title,
        "What goes with Hinges are late, need a yes or no"
    );
    let summary = view.summary.unwrap();
    assert!(
        summary.starts_with("“Hinge ideas”, “Hinge drawing, rev F”"),
        "{summary}"
    );
    assert!(!summary.contains("tin"), "{summary}");
}

#[test]
fn what_cannot_be_done_is_said_and_what_exists_is_offered() {
    let world = world(TODAY);
    let flight = view(&ask(&world, "Book me a flight to Paris")).unwrap();
    let summary = flight.summary.unwrap();
    assert!(summary.starts_with("AkashOS can't book things yet. Flight to Tokyo is on Monday"));
    assert_eq!(flight.cards[0].items[0].id.as_str(), "event-flight-tokyo");
    let music = ask(&world, "Play some music");
    assert!(music.plan().is_none());
    assert_eq!(music.notice().title, "AkashOS can't play anything yet");
}

#[test]
fn how_a_launch_is_going_includes_what_it_sells() {
    let world = world(TODAY);
    let view = view(&ask(&world, "How is the launch going?")).unwrap();
    let ids: Vec<&str> = (view.cards.iter())
        .flat_map(|card| card.items.iter().map(|item| item.id.as_str()))
        .collect();
    assert!(ids.contains(&"metric-preorders") && ids.contains(&"event-moth-launch"));
    let summary = view.summary.unwrap();
    assert!(summary.starts_with("Moth launch at Kura Hall is in 9 days. Six tasks to go"));
}

/// The same people, on another day of the week, in another time zone, late at night.
#[test]
fn answers_do_not_depend_on_the_day_they_were_written_on() {
    const HOUR: i64 = 3_600_000;
    for (days, hours, offset) in [(1, 2, 60), (3, 9, 330), (5, -8, 0), (11, 13, -600)] {
        let day = Day {
            now: TODAY.now + (days * 24 + hours) * HOUR,
            offset,
        };
        let world = world(day);
        for (request, id) in [
            ("which emails need a reply?", "email-venue-headcount"),
            ("what's overdue?", "todo-invoice-ines"),
            ("when is the dentist", "event-dentist"),
            ("what did I write about pricing", "note-pricing"),
            ("preorders this week", "metric-preorders"),
            ("when do we fly to tokyo", "event-flight-tokyo"),
        ] {
            let found = Answer::read(&world, request, day, None);
            let first = found.hits.first().map(|hit| hit.item.id.as_str());
            assert_eq!(first, Some(id), "{request} on {day:?}");
        }
    }
}

//! What the day shows whoever opens it.

use std::{collections::HashSet, sync::Arc};

use akash_kernel::{Kernel, MemoryKernel};
use akash_proto::{
    Deed, MadeList, MadeWhat, NeedFrom, ProjectId, RunEventKind, RunSay, RunSince, RunState,
};
use serde_json::{Value, json};

use super::{
    day,
    reacts::{Open, id},
};
use crate::day::{Day, when::DAY};

fn made(day: &Day, asked: Value) -> MadeList {
    day.made(&serde_json::from_value(asked).unwrap()).unwrap()
}

fn texts(list: &Value) -> Vec<String> {
    let list = list.as_array().unwrap().iter();
    list.map(|it| it.as_str().unwrap().to_owned()).collect()
}

#[tokio::test]
async fn whoever_comes_back_sees_what_was_made_meanwhile_the_newest_first() {
    let mut looked = 0;
    for moment in day()["moments"].as_array().unwrap() {
        if moment.get("away_since").is_none() {
            continue;
        }
        let at = moment["at"]["time"].as_str().unwrap();
        let open = Open::at(at);
        let left_ms = open.day.world().sample.unwrap().away.unwrap().left_ms;
        let list = made(&open.day, json!({"since_ms": left_ms}));
        assert!(list.made.is_sorted_by(|a, b| a.at_ms >= b.at_ms), "{at}");
        for (what, page) in [("new_pictures", false), ("new_pages", true)] {
            let mut there: Vec<String> = list
                .made
                .iter()
                .filter(|made| matches!(made.what, MadeWhat::Page { .. }) == page)
                .map(|made| made.made_id.0.clone())
                .collect();
            let mut expected = texts(&moment[what]);
            there.sort();
            expected.sort();
            assert_eq!(there, expected, "{what} at {at}");
        }
        // One page after another shows the same as all at once.
        let first = made(&open.day, json!({"since_ms": left_ms, "limit": 1}));
        assert_eq!((first.made.len(), first.more), (1, true));
        let before = &first.made[0].made_id;
        let rest = made(&open.day, json!({"since_ms": left_ms, "before": before}));
        assert_eq!([first.made, rest.made].concat(), list.made);
        looked += 1;
    }
    assert_eq!(looked, 2);
}

#[tokio::test]
async fn the_first_window_decides_when_the_day_is() {
    let kernel = Arc::new(MemoryKernel::new(20_000 * DAY).unwrap());
    let day = Day::new(kernel.clone(), "14:45 x1".parse().unwrap());
    kernel.set_now_ms(kernel.now_ms() + DAY / 2);
    // Nobody has seen it yet, so nothing happens.
    assert_eq!(day.0.play(), None);
    assert_eq!(
        day.get(&id("teasel")).unwrap().run.state,
        RunState::Reported
    );

    day.opens(0);
    let came = |day: &Day| day.world().sample.unwrap().away.unwrap().came_ms;
    assert_eq!(came(&day), kernel.now_ms());
    kernel.set_now_ms(kernel.now_ms() + 120_000);
    assert!(day.0.play().is_some());
    // It took issue 1204 at 14:46.
    assert_eq!(day.get(&id("teasel")).unwrap().run.state, RunState::Working);
    day.opens(0);
    assert_eq!(came(&day), kernel.now_ms() - 120_000);
}

#[tokio::test]
async fn what_happened_names_whoever_is_above() {
    let open = Open::at("15:20");
    let since_ms = open.kernel.now_ms() - 60_000;
    let news = open.day.news(RunSince { since_ms });
    let foldmouth = &news.projects[0];
    assert_eq!((news.now_ms, foldmouth.at_work), (since_ms + 60_000, 4));
    // Both are older than a minute, and both still need the person.
    let told = foldmouth.events.iter().map(|event| {
        let who: Vec<&str> = event.who.iter().map(|it| it.name.as_str()).collect();
        (event.what, who.join(" "))
    });
    let expected = [
        (RunEventKind::Asked, "Alder Larch".to_owned()),
        (RunEventKind::Stuck, "Alder Madder".to_owned()),
    ];
    assert_eq!(told.collect::<Vec<_>>(), expected);
}

#[tokio::test]
async fn what_helps_a_stuck_agent_is_offered_and_does_help() {
    let open = Open::at("15:20");
    let needs = || {
        let standing = open.day.standing(&ProjectId("foldmouth".into()));
        standing.unwrap().needs
    };
    let about = |who: &str| {
        let from = NeedFrom::Run { run: id(who) };
        needs().into_iter().find(|need| need.from == from)
    };
    let holds_up = |who| about(who).unwrap().holds_up;
    assert_eq!(holds_up("larch"), ["Larch", "Alder", "Rook"]);
    assert_eq!(holds_up("madder"), ["Madder"]);

    let mut offers = about("madder").unwrap().offers.into_iter();
    let Some(Deed::SayToRuns { to, text }) = offers.next().map(|offer| offer.deed) else {
        panic!("nothing to say to it");
    };
    let pull = None;
    open.day.say(RunSay { to, text, pull }).unwrap();
    open.waits(40);
    assert!(about("madder").is_none());
    assert_eq!(open.run("madder").state, RunState::Reported);
}

/// Somebody corrects the story, and a name that doesn't fit any more would go unnoticed.
#[test]
fn what_the_agents_do_afterwards_only_names_what_there_is() {
    fn named(value: &Value, key: &str, found: &mut HashSet<String>) {
        match value {
            Value::Object(fields) => {
                found.extend(fields.get(key).and_then(Value::as_str).map(str::to_owned));
                fields.values().for_each(|value| named(value, key, found));
            }
            Value::Array(list) => list.iter().for_each(|value| named(value, key, found)),
            _ => {}
        }
    }
    let ids = |list: &Value| -> HashSet<String> {
        let list = list.as_array().unwrap().iter();
        list.map(|it| it["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let after = include_str!("../../../day/after.json");
    let after: Value = serde_json::from_str(after).unwrap();
    let (day, mut to, mut keys) = (day(), HashSet::new(), HashSet::new());
    named(&after, "to", &mut to);
    named(&after, "key", &mut keys);
    keys.extend(ids(&day["messages"]));
    keys.extend(["choice-0".to_owned(), "choice-1".to_owned()]);
    keys.extend(after["topics"].as_object().unwrap().keys().cloned());
    for list in ["arrives", "reads"] {
        for (who, about) in after[list].as_object().unwrap() {
            to.insert(who.clone());
            for key in about.as_object().unwrap().keys() {
                assert!(keys.contains(key), "{who}: {key}");
            }
        }
    }
    assert!(to.is_subset(&ids(&day["agents"])), "{to:?}");
    let mut pictures = HashSet::new();
    named(&after["reads"], "picture", &mut pictures);
    assert!(pictures.is_subset(&ids(&day["pictures"])), "{pictures:?}");
}

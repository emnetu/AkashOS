mod reacts;
mod shows;

use std::{collections::HashMap, sync::Arc};

use akash_proto::{MessageState, Run, RunId, RunState, RunStepKind};
use serde_json::Value;

use super::{
    clock::Clock,
    events,
    scene::Scene,
    story::Story,
    told,
    when::{DAY, MINUTE, Time},
};

/// Everything that happens up to the end of the day's files.
fn plays(clock: Clock) -> Scene {
    let story = Arc::new(Story::open(clock));
    let mut scene = Scene::new(story.clone(), 0);
    for event in events::events(&story) {
        scene.apply(&event);
    }
    scene
}

fn played(moment: &str) -> Scene {
    plays(Clock::unmoved(moment))
}

fn day() -> Value {
    serde_json::from_str(include_str!("../../day/day.json")).unwrap()
}

/// As the day's files count them.
fn stands(run: &Run) -> &'static str {
    match run.state {
        RunState::NeedsYou => "asks",
        RunState::Reported => "done",
        RunState::Working if run.stuck.is_some() => "stuck",
        RunState::Working => "working",
        _ => "something else",
    }
}

#[test]
fn the_days_files_can_be_read() {
    let clock = Clock::unmoved("15:20");
    let (told, added) = (told::told(&clock), told::added(&clock));
    let known = |who: &RunId| told.agents.iter().any(|agent| agent.id == *who);
    assert_eq!(told.agents.len(), 12);
    assert!(added.steps.keys().all(known) && added.summaries.keys().all(known));
    assert_eq!(added.ends.len(), 12);
}

#[test]
fn at_each_moment_it_stands_as_it_is_written() {
    for moment in day()["moments"].as_array().unwrap() {
        let at = match &moment["at"] {
            Value::String(at) => at.clone(),
            at => at["time"].as_str().unwrap().to_owned(),
        };
        let scene = played(&at);
        let mut counts = HashMap::from([("not_started", 12)]);
        for run in scene.runs() {
            *counts.get_mut("not_started").unwrap() -= 1;
            *counts.entry(stands(&run)).or_insert(0) += 1;
        }
        for (what, count) in moment["counts"].as_object().unwrap() {
            let found = counts.get(what.as_str()).copied().unwrap_or(0);
            assert_eq!(Some(found), count.as_i64(), "{what} at {at}");
        }
    }
}

#[test]
fn at_the_end_each_agent_stands_as_it_is_written() {
    let scene = played("15:20");
    for agent in day()["agents"].as_array().unwrap() {
        let run = scene
            .run(&RunId(agent["id"].as_str().unwrap().into()))
            .unwrap();
        let who = &run.name;
        assert_eq!(stands(&run), agent["state"].as_str().unwrap(), "{who}");
        assert_eq!(
            run.summary.unwrap().0,
            agent["summary"].as_str().unwrap(),
            "{who}"
        );
        let waiting = run
            .messages
            .iter()
            .filter(|it| it.state == MessageState::Queued);
        let expected = agent["messages_waiting"].as_u64().unwrap();
        assert_eq!(waiting.count() as u64, expected, "{who}");
        let mut steps = agent["steps"].as_array().unwrap().iter();
        if let Some(running) = steps.find(|step| step["running"] == true) {
            assert_eq!(run.last.text, running["line"].as_str().unwrap(), "{who}");
        }
    }
}

/// "It has read nothing since 13:51.", and the step that began then.
#[test]
fn a_sentence_names_the_minute_of_the_step_it_is_about() {
    let morning = 9 * 60 * MINUTE + 12 * MINUTE + 59_999;
    let after_midnight = 20 * DAY + 11 * MINUTE + 1;
    for (moment, now_ms, zone) in [
        ("14:45", morning, 60),
        ("15:20", after_midnight, 0),
        ("15:20", after_midnight, -480),
        ("15:20", morning, 345),
        ("13:00 x10", after_midnight, 0),
        ("21:40 x1", after_midnight - 5 * 60 * MINUTE, 0),
    ] {
        let scene = plays(Clock::new(moment.parse().unwrap(), now_ms, zone));
        let shown = |at_ms: i64| {
            let local = (at_ms + i64::from(zone) * MINUTE).rem_euclid(DAY) / MINUTE;
            format!("{:02}:{:02}", local / 60, local % 60)
        };
        let run = |who: &str| scene.run(&RunId(who.into())).unwrap();
        let alder = run("alder");
        let since = format!("since {}.", shown(alder.last.at_ms));
        assert!(
            alder.summary.unwrap().0.ends_with(&since),
            "{moment} {since}"
        );

        let (Some(madder), true) = (run("madder").summary, moment != "14:45") else {
            continue;
        };
        let mut asked = alder.messages.iter().filter(|it| it.message_id.0 == "m15");
        let at = format!("help at {},", shown(asked.next().unwrap().at_ms));
        assert!(madder.0.contains(&at), "{moment} {at}");
    }
}

#[test]
fn steps_and_events_go_forward_in_time() {
    for moment in ["15:20", "21:40 x60", "14:45 x1"] {
        let events = events::events(&Story::open(Clock::unmoved(moment)));
        let times: Vec<Time> = events.iter().map(|event| event.at).collect();
        assert!(times.is_sorted_by(|a, b| a < b), "{moment}");
    }
    for run in played("15:20").runs() {
        let detail = played("15:20").detail(&run.run_id).unwrap();
        assert!(detail.steps.is_sorted_by_key(|step| step.at_ms));
        assert!(detail.steps.iter().zip(1..).all(|(step, n)| step.seq == n));
        assert_eq!(detail.steps[0].kind, RunStepKind::Started);
    }
}

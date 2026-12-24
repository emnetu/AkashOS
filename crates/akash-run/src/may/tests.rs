use std::fs;

use akash_proto::{
    MayChange, PracticeStep, ProviderId, Run, RunReply, RunResume, RunStart, RunState, RunStepKind,
    RunWith,
};
use serde_json::json;

use crate::{Error, lab::*, runs::Runs};

fn only(paths: &[&str]) -> MayChange {
    let paths = paths.iter().map(|path| (*path).into()).collect();
    MayChange::Only { paths }
}

fn except(paths: &[&str]) -> MayChange {
    let paths = paths.iter().map(|path| (*path).into()).collect();
    MayChange::Except { paths }
}

fn start_held(runs: &Runs, may_change: MayChange, with: RunWith) -> crate::Result<Run> {
    runs.start(RunStart {
        project_id: shop(),
        task: "Correct the opening hours.".into(),
        about: None,
        may_change,
        others: 0,
        with,
    })
}

fn practice(runs: &Runs, may_change: MayChange, script: Vec<PracticeStep>) -> Run {
    start_held(runs, may_change, RunWith::Practice { script }).unwrap()
}

fn with_booking() -> Lab {
    let lab = Lab::new();
    fs::create_dir(lab.project().join("booking")).unwrap();
    fs::write(lab.project().join("booking/when.ts"), "opens(7);\n").unwrap();
    lab
}

fn changed(runs: &Runs, run: &Run) -> Vec<String> {
    let changed = runs.get(&run.run_id).unwrap().changed.into_iter();
    changed.map(|change| change.path).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn every_tool_that_writes_holds_to_what_an_agent_may_change() {
    let lab = with_booking();
    let runs = lab.open().await;
    let new = |path: &str| using("write_file", json!({ "path": path, "text": "New.\n" }));
    let nine = |path: &str| {
        using(
            "edit_file",
            json!({ "path": path, "old": "7);", "new": "9);" }),
        )
    };
    let script = vec![
        using("read_file", json!({ "path": "hours.toml" })),
        using("read_file", json!({ "path": "booking/when.ts" })),
        using(
            "edit_file",
            json!({ "path": "hours.toml", "old": "saturday = 7", "new": "saturday = 9" }),
        ),
        new("hours.toml"),
        using("delete_file", json!({ "path": "hours.toml" })),
        // One of its choices would change the file.
        ask_for_saturday(),
        nine("booking/when.ts"),
        new("booking/deep/new.ts"),
        new("booking.html"),
        finish(),
    ];
    let hours = ["hours.toml"; 4];
    let booking = ["booking/when.ts", "booking/deep/new.ts"];
    for (may, refused, held) in [
        (
            only(&["booking"]),
            [&hours[..], &["booking.html"]].concat(),
            "It can change only booking/.",
        ),
        (
            except(&["hours.toml", ".env"]),
            hours.to_vec(),
            "It can change everything but .env and hours.toml.",
        ),
        (
            MayChange::Nothing,
            [&hours[..], &booking, &["booking.html"]].concat(),
            "It can't change anything.",
        ),
    ] {
        let run = practice(&runs, may, script.clone());
        let run = until_it(&runs, &run, RunState::Ready).await;
        let steps = runs.get(&run.run_id).unwrap().steps;
        assert_eq!(steps[1].text, held);
        let no = |step: &&akash_proto::RunStep| step.kind == RunStepKind::Refused;
        let paths = steps.iter().filter(no).map(|step| {
            assert_eq!(step.text, "Wanted to change a file that it may not change.");
            step.path.as_deref().unwrap()
        });
        assert_eq!(paths.collect::<Vec<_>>(), refused, "{held}");

        let mut wanted = refused.clone();
        wanted.dedup();
        assert_eq!(runs.review(&run.run_id).unwrap().wanted, wanted);
        let mut all = ["booking.html", "booking/deep/new.ts", "booking/when.ts"].to_vec();
        all.retain(|path| !refused.contains(path));
        assert_eq!(changed(&runs, &run), all, "{held}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_starts_when_a_limit_names_something_that_is_not_there() {
    let lab = with_booking();
    fs::create_dir(lab.project().join("secrets")).unwrap();
    for path in [".env", "secrets/shop.yml"] {
        fs::write(lab.project().join(path), "TOKEN=stays-here\n").unwrap();
    }
    let runs = lab.open().await;
    let start = |may| start_held(&runs, may, RunWith::Practice { script: Vec::new() });
    for (path, why) in [
        ("bookings/", "There's nothing called “bookings/” in shop."),
        (
            "hours.toml/",
            "There's nothing called “hours.toml/” in shop.",
        ),
        (
            "hours.toml/a",
            "There's nothing called “hours.toml/a” in shop.",
        ),
        (
            "Hours.toml",
            "There's no “Hours.toml”, but there is “hours.toml”.",
        ),
        (".env", ".env looks private, and no agent gets it."),
        (
            "secrets/shop.yml",
            "secrets/shop.yml looks private, and no agent gets it.",
        ),
        ("../keys", "An agent can't get to ../keys."),
    ] {
        let said = conflict(start(only(&["booking/", path])));
        assert_eq!(said, format!("{why} Nothing was started."));
    }
    for may in [only(&[]), only(&["hours.toml"; 51])] {
        assert!(matches!(start(may), Err(Error::Invalid(_))));
    }
    assert!(runs.since(0).runs.is_empty());
    // Most of what lies in such a folder is code.
    let run = start(only(&["secrets"])).unwrap();
    assert_eq!(run.may_change, only(&["secrets/"]));
    let but = except(&[".env.local", "secrets/shop.yml"]);
    assert_eq!(start(but.clone()).unwrap().may_change, but);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_goes_on_with_more_that_it_may_change() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let prices = using(
        "write_file",
        json!({ "path": "prices.toml", "text": "a\n" }),
    );
    let script = vec![prices.clone(), finish(), prices, finish()];
    let run = practice(&runs, only(&["hours.toml"]), script);
    until_it(&runs, &run, RunState::Ready).await;
    let wanted = || runs.review(&run.run_id).unwrap().wanted;
    assert_eq!(wanted(), ["prices.toml"]);

    let resume = |may_change| {
        runs.resume(RunResume {
            run_id: run.run_id.clone(),
            words: Some("The prices too.".into()),
            may_change: Some(may_change),
        })
    };
    let other = conflict(resume(only(&["other.toml"])));
    assert!(other.starts_with("There's nothing called “other.toml”"));
    // It isn't there yet, but the agent has asked for it.
    let both = only(&["hours.toml", "prices.toml"]);
    assert_eq!(resume(both.clone()).unwrap().may_change, both);
    until_it(&runs, &run, RunState::Ready).await;
    assert_eq!(changed(&runs, &run), ["prices.toml"]);
    assert!(wanted().is_empty());
    let steps = runs.get(&run.run_id).unwrap().steps;
    let widened = "From now on it can change only hours.toml and prices.toml.";
    assert!(steps.iter().any(|step| step.text == widened));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_model_hears_what_it_may_change() {
    let lab = with_booking();
    let runs = lab.open().await;
    for (may, said) in [
        (MayChange::Everything, None),
        (MayChange::Nothing, Some("You can't change any file.")),
        (only(&["booking/"]), Some("these folders:\n- booking/\n")),
        (except(&["booking"]), Some("You may not change")),
    ] {
        let provider = ProviderId::Claude;
        let run = start_held(&runs, may, RunWith::Model { provider }).unwrap();
        until_it(&runs, &run, RunState::Ready).await;
        let opening = lab.briefs.lock().unwrap().pop().unwrap().opening();
        match said {
            Some(said) => assert!(opening.contains(said), "{opening}"),
            None => assert!(!opening.contains("change"), "{opening}"),
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_waits_until_the_person_has_opened_it() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let provider = ProviderId::Claude;
    let run = start_held(&runs, MayChange::Nothing, RunWith::Model { provider }).unwrap();
    let done = until_it(&runs, &run, RunState::Ready).await;
    assert_eq!(
        done.because,
        "It looked into your question. Your project is untouched."
    );
    let standing = runs.standing(&shop()).unwrap();
    assert_eq!(standing.line, "1 agent has looked into your question.");
    assert_eq!(
        standing.needs[0].asks,
        "“Correct the opening hours”: Kite has answered “Done.”"
    );

    assert!(runs.seen(&run.run_id).unwrap().seen);
    assert!(runs.standing(&shop()).is_none());
    let more = RunResume {
        run_id: run.run_id.clone(),
        words: Some("And on Sundays?".into()),
        may_change: None,
    };
    assert!(!runs.resume(more).unwrap().seen);
    until_it(&runs, &run, RunState::Ready).await;
    assert_eq!(runs.standing(&shop()).unwrap().needs.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_practice_run_shows_every_limit() {
    let lab = with_booking();
    let readme = "# Shop\nOpen on Saturdays.";
    fs::write(lab.project().join("README.md"), format!("{readme}\n")).unwrap();
    let runs = lab.open().await;
    let [asks, held, looks] = [
        only(&["booking/"]),
        only(&["hours.toml"]),
        MayChange::Nothing,
    ]
    .map(|may| practice(&runs, may, Vec::new()));

    let asking = until_it(&runs, &asks, RunState::NeedsYou).await;
    answer(&runs, &asking, RunReply::Choice { choice: 0 }).unwrap();
    until_it(&runs, &asks, RunState::Ready).await;
    let own = ["practice-run.md", "practice-run.unmentioned.md"];
    assert_eq!(
        changed(&runs, &asks),
        own.map(|own| format!("booking/{own}"))
    );

    let held = until_it(&runs, &held, RunState::Ready).await;
    assert!(changed(&runs, &held).is_empty());
    assert!(kinds(&runs, &held).contains(&RunStepKind::Refused));

    until_it(&runs, &looks, RunState::Ready).await;
    let found = runs.review(&looks.run_id).unwrap().handed.unwrap().found;
    let places = found.iter().map(|found| found.place.as_ref());
    let lines = places.map(|place| place.map(|place| place.lines.join("\n")));
    assert_eq!(lines.collect::<Vec<_>>(), [None, Some(readme.into())]);
}

use std::fs;

use akash_proto::{MayChange, ProviderId, Run, RunAbout, RunResume, RunStart, RunState, RunWith};

use crate::{Error, lab::*, runs::Runs};

fn at(path: &str, line: u32, lines: &[&str]) -> RunAbout {
    RunAbout {
        path: path.into(),
        line,
        lines: lines.iter().map(|line| (*line).into()).collect(),
        revision: Some("as the window knows it".into()),
    }
}

fn start_at(runs: &Runs, about: RunAbout) -> crate::Result<Run> {
    runs.start(RunStart {
        project_id: shop(),
        task: "Correct the opening hours.".into(),
        about: Some(about),
        may_change: MayChange::Everything,
        others: 0,
        with: RunWith::Model {
            provider: ProviderId::Claude,
        },
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_hears_which_lines_a_task_is_about() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let about = at("hours.toml", 3, &["saturday = 7", "sunday = 0"]);
    let run = start_at(&runs, about.clone()).unwrap();
    until_it(&runs, &run, RunState::Ready).await;
    let read = runs.get(&run.run_id).unwrap().read;
    assert_eq!((&*read[0].path, read[0].in_part), ("hours.toml", true));
    assert_eq!(now(&runs, &run.run_id).read, 1);

    drop(runs);
    let runs = lab.open().await;
    let again = RunResume {
        run_id: run.run_id.clone(),
        words: Some("Sunday too.".into()),
        may_change: None,
    };
    assert_eq!(runs.resume(again).unwrap().about, Some(about));
    until_it(&runs, &run, RunState::Ready).await;
    let briefs = lab.briefs.lock().unwrap();
    assert_eq!(briefs.len(), 2);
    for brief in &*briefs {
        let opening = brief.opening();
        let lines = "\n3\tsaturday = 7\n4\tsunday = 0\nYour copy has the same.";
        assert!(opening.contains("lines 3 to 4 of hours.toml"), "{opening}");
        assert!(opening.contains(lines), "{opening}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn lines_that_are_not_saved_yet_are_said_to_be_different() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let run = start_at(&runs, at("./hours.toml", 3, &["saturday = 9\r"])).unwrap();
    assert_eq!(run.about.unwrap().lines, ["saturday = 9"]);
    until(&runs, &run.run_id, |run| run.state == RunState::Ready).await;
    let steps = runs.get(&run.run_id).unwrap().steps;
    assert!(steps[1].text.starts_with("Its copy has other lines there"));
    assert_eq!(steps[1].path.as_deref(), Some("hours.toml"));
    let opening = lab.briefs.lock().unwrap()[0].opening();
    assert!(
        opening.contains("\n3\tsaturday = 9\nNot all of it is saved yet."),
        "{opening}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_starts_at_a_place_that_no_agent_may_have() {
    let lab = Lab::new();
    let key = "-----BEGIN PRIVATE ".to_owned() + "KEY-----";
    let body = "Abcd0123".repeat(8);
    for (path, text) in [
        (".env", "TOKEN=stays-here\n".to_owned()),
        ("backup.txt", format!("{key}\n{body}\n")),
        ("logo.bin", "\0".into()),
    ] {
        fs::write(lab.project().join(path), text).unwrap();
    }
    let runs = lab.open().await;
    for (place, why) in [
        (at(".env", 1, &[]), ".env looks private"),
        (at("backup.txt", 2, &[&body]), "backup.txt looks private"),
        (
            at("hours.toml", 1, &[&key, &body]),
            "hours.toml looks private",
        ),
        (at("logo.bin", 1, &[]), "logo.bin isn't text"),
        (at("new.toml", 1, &[]), "There is no new.toml"),
        (at("Hours.toml", 1, &[]), "An agent can't get to Hours.toml"),
        (at("../keys", 1, &[]), "An agent can't get to ../keys"),
        (
            at(".git/config", 1, &[]),
            "An agent can't get to .git/config",
        ),
    ] {
        let Err(Error::Conflict(said)) = start_at(&runs, place) else {
            panic!("started: {why}");
        };
        assert!(said.starts_with(why), "{said}");
        assert!(said.ends_with("Nothing was started."), "{said}");
    }
    for place in [
        at("hours.toml", 0, &[]),
        at("hours.toml", 1, &["monday = 7\ntuesday = 7"]),
        at("hours.toml", 1, &["a line"; 201]),
    ] {
        assert!(matches!(start_at(&runs, place), Err(Error::Invalid(_))));
    }
    assert!(runs.since(0).runs.is_empty());
    assert!(lab.briefs.lock().unwrap().is_empty());
}

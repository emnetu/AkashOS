use std::fs;

use akash_kernel::Kernel;
use akash_proto::{Run, RunResume, RunStep, RunStepKind, RunsLaterKind};
use serde_json::{Value, json};

use super::*;
use crate::lab::*;

/// Looks like a key and is none.
fn key() -> String {
    let nothing = "A".repeat(64);
    format!("-----BEGIN PRIVATE KEY-----\n{nothing}\n-----END PRIVATE KEY-----\n")
}

fn look(runs: &Runs, run: &Run) -> RunReview {
    runs.review(&run.run_id).ok().unwrap()
}

fn json_of(value: impl serde::Serialize) -> Value {
    serde_json::to_value(value).unwrap()
}

fn texts(lines: &Value) -> Vec<&str> {
    let lines = lines.as_array().unwrap();
    lines
        .iter()
        .map(|line| line["text"].as_str().unwrap())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_result_is_compared_with_the_project_as_it_is_now() {
    let lab = Lab::new();
    let project = lab.project();
    let files = [
        ("build.rs", "fn main() {}\n"),
        ("old.md", "Old.\n"),
        ("prices.toml", "tea = 2\n"),
        ("read.md", "Read.\n"),
        ("same.md", "Read too.\n"),
        ("sign.md", "Open.\n"),
        ("stand.md", "One.\n"),
        ("verify.sh", "cargo test\n"),
    ];
    for (path, text) in files {
        fs::write(project.join(path), text).unwrap();
    }
    let runs = lab.open().await;
    let read = files.map(|(path, _)| using("read_file", json!({ "path": path })));
    let write = |path, text| using("write_file", json!({ "path": path, "text": text }));
    let script = read.into_iter().chain([
        using("read_file", json!({ "path": "hours.toml" })),
        write("build.rs", "fn main() { sell(); }\n"),
        write("hours.toml", &HOURS.replace("saturday = 7", "saturday = 9")),
        write("new.md", "New.\nAnd more.\n"),
        using("delete_file", json!({ "path": "old.md" })),
        write("prices.toml", "tea = 3\n"),
        write("sign.md", "Closed.\n"),
        write("stand.md", "Two.\n"),
        using("delete_file", json!({ "path": "verify.sh" })),
        using(
            "finish",
            json!({
                "report": "Done.",
                "sentences": [{ "says": "It opens at nine.", "files": ["hours.toml"] }],
            }),
        ),
    ]);
    let run = start(&runs, script.collect());
    let run = until_it(&runs, &run, RunState::Ready).await;

    fs::write(
        project.join("hours.toml"),
        HOURS.replace("monday = 7", "monday = 8"),
    )
    .unwrap();
    fs::write(project.join("prices.toml"), "tea = 4\n").unwrap();
    fs::write(project.join("sign.md"), "Closed.\n").unwrap();
    fs::remove_file(project.join("stand.md")).unwrap();
    fs::create_dir(project.join("stand.md")).unwrap();
    fs::write(project.join("read.md"), "Read again.\n").unwrap();

    let review = look(&runs, &run);
    assert_eq!(review.why_not, None);
    let shown = review.blocks.iter().map(|block| {
        let is = json_of(&block.standing)["is"].as_str().unwrap().to_owned();
        (&*block.path, is, block.added, block.removed)
    });
    let expected = [
        ("build.rs", "fits", 1, 1),
        ("hours.toml", "fits", 1, 1),
        ("new.md", "fits", 2, 0),
        ("old.md", "fits", 0, 1),
        ("prices.toml", "changed_meanwhile", 1, 1),
        ("sign.md", "already_there", 1, 1),
        ("stand.md", "blocked", 1, 1),
        ("verify.sh", "fits", 0, 1),
    ];
    assert!(shown.eq(expected.map(|(path, is, added, removed)| (path, is.into(), added, removed))));

    let prices = json_of(&review.blocks[4]);
    assert_eq!(texts(&prices["lines"]), ["tea = 2", "tea = 3"]);
    assert_eq!(texts(&prices["standing"]["yours"]), ["tea = 2", "tea = 4"]);
    let stand = json_of(&review.blocks[6]);
    assert_eq!(texts(&stand["lines"]), ["One.", "Two."]);
    let folder = "There is a folder with this name now.";
    assert_eq!(stand["standing"]["why"], folder);

    let files = |wanted: fn(&ReviewFile) -> bool| {
        let files = review.files.iter().filter(|file| wanted(file));
        files.map(|file| &*file.path).collect::<Vec<_>>()
    };
    assert_eq!(
        files(|file| file.changed_meanwhile),
        ["hours.toml", "prices.toml"]
    );
    assert_eq!(
        files(|file| file.runs_later.is_some()),
        ["build.rs", "verify.sh"]
    );
    let later = review.files[0].runs_later.as_ref().unwrap();
    assert_eq!(later.kind, RunsLaterKind::Build);
    assert_eq!(review.outdated, ["read.md"]);

    let handed = review.handed.unwrap();
    assert_eq!(handed.sentences[0].blocks, [1]);
    assert_eq!(handed.unsaid, [0, 2, 3, 4, 5, 6, 7]);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_nobody_can_see_stays_out_and_what_a_text_needs_is_marked() {
    let lab = Lab::new();
    fs::write(lab.project().join("old.js"), "one\u{200b}\ntwo\n").unwrap();
    let runs = lab.open().await;
    let write = |path, text| using("write_file", json!({ "path": path, "text": text }));
    let edit = |old, new| json!({ "path": "old.js", "old": old, "new": new });
    let choice = json!({
        "answer": "Yes", "effect": "It is done.", "edits": [edit("two", "two\u{e0041}")],
    });
    let ask = json!({
        "doing": "Naming it.", "sentence": "Is it ___?", "path": "old.js", "line": 2,
        "choices": [choice], "waiting": "Nothing.",
    });
    let script = vec![
        using("read_file", json!({ "path": "old.js" })),
        write("new.js", "let fine;\nconst { \u{3164} } = globalThis;\n"),
        using("edit_file", edit("two", "two\u{200b}")),
        using("ask_person", ask),
        using("edit_file", edit("one", "1")),
        write("hello.md", "می\u{200c}خواهم ✔\u{fe0f}\n"),
        finish(),
    ];
    let run = start(&runs, script);
    let run = until_it(&runs, &run, RunState::Ready).await;

    let refused = |step: &&RunStep| step.kind == RunStepKind::Refused;
    let steps = runs.get(&run.run_id).unwrap().steps;
    let refused: Vec<_> = steps.iter().filter(refused).collect();
    let why = "Wanted to write a character that nobody can see.";
    assert!(refused.len() == 3 && refused.iter().all(|step| step.text == why));

    let review = look(&runs, &run);
    let marks = review.files.iter().map(|file| {
        assert_eq!(file.unseen.len() as u32, file.unseen_count);
        let marks = file.unseen.iter();
        let marks: Vec<_> = marks.map(|mark| (mark.line, mark.at, mark.char)).collect();
        (&*file.path, marks)
    });
    let expected = [
        ("hello.md", vec![(1, 2, '\u{200c}'), (1, 10, '\u{fe0f}')]),
        ("old.js", vec![(1, 1, '\u{200b}')]),
    ];
    assert!(marks.eq(expected));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revision_tells_what_the_agent_did_from_what_the_person_did() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let write = using("write_file", json!({ "path": "new.md", "text": "New.\n" }));
    let read = using("read_file", json!({ "path": "hours.toml" }));
    let sentence = json!({ "says": "It is new.", "files": ["new.md"] });
    let end = json!({ "report": "Done.", "sentences": [sentence] });
    let run = start(&runs, vec![read, write, using("finish", end)]);
    until_it(&runs, &run, RunState::Ready).await;

    let parts = |review: &RunReview| {
        let (agent, project) = review.revision.split_once('.').unwrap();
        (agent.to_owned(), project.to_owned())
    };
    let first = parts(&look(&runs, &run));
    drop(runs);
    let runs = lab.open().await;
    assert_eq!(parts(&look(&runs, &run)), first);

    // Another file it changed, and one it only read.
    fs::write(lab.project().join("new.md"), "Mine.\n").unwrap();
    let second = parts(&look(&runs, &run));
    assert!(second.0 == first.0 && second.1 != first.1);
    fs::write(lab.project().join("hours.toml"), "").unwrap();
    let third = parts(&look(&runs, &run));
    assert!(third.0 == first.0 && third.1 != second.1);

    // What it says about its changes counts as well.
    let words = Some("Say what it is for.".into());
    let run_id = run.run_id.clone();
    let may_change = None;
    runs.resume(RunResume {
        run_id,
        words,
        may_change,
    })
    .unwrap();
    until_it(&runs, &run, RunState::Ready).await;
    let fourth = parts(&look(&runs, &run));
    assert!(fourth.0 != first.0 && fourth.1 == third.1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_review_says_why_nothing_can_be_applied() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let write = || using("write_file", json!({ "path": "new.md", "text": "New.\n" }));
    let why_not = |run: &Run| look(&runs, run).why_not.unwrap_or_default();

    let working = start(&runs, vec![write(), say("Now I think."), wait(60_000)]);
    until(&runs, &working.run_id, |run| run.saying.is_some()).await;
    assert!(why_not(&working).starts_with("It is still at work."));
    runs.stop(&working.run_id).unwrap();
    assert_eq!(why_not(&working), "");

    let read = using("read_file", json!({ "path": "hours.toml" }));
    let asking = start(&runs, vec![write(), read, ask_for_saturday()]);
    until_it(&runs, &asking, RunState::NeedsYou).await;
    assert!(why_not(&asking).starts_with("It waits for an answer from you."));

    let idle = start(&runs, vec![finish()]);
    until_it(&runs, &idle, RunState::Ready).await;
    assert_eq!(why_not(&idle), "It changed nothing.");
    assert!(look(&runs, &idle).blocks.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_way_back_a_review_says_so_beforehand() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let write = using("write_file", json!({ "path": "new.md", "text": "New.\n" }));
    let run = start(&runs, vec![write, finish()]);
    until_it(&runs, &run, RunState::Ready).await;

    let identity = lab.kernel.projects()[0].identity().to_owned();
    let held = lab
        .kernel
        .volume(&format!("checkpoints-{identity}"))
        .unwrap();
    let review = look(&runs, &run);
    let why = review.why_not.clone().unwrap();
    let no_way_back = "Nothing can be applied, because there would be no way back. ";
    assert!(
        why.len() > no_way_back.len() && why.starts_with(no_way_back),
        "{why}"
    );
    assert_eq!(review.blocks.len(), 1);
    drop(held);
    let later = look(&runs, &run);
    assert_eq!(later.why_not, None);
    assert_eq!(later.revision, review.revision);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_changed_file_is_shown_in_all_its_versions() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let edit = json!({ "path": "hours.toml", "old": "saturday = 7", "new": "saturday = 9" });
    let script = vec![
        using("read_file", json!({ "path": "hours.toml" })),
        using("edit_file", edit),
        using("write_file", json!({ "path": "new.md", "text": "New.\n" })),
        finish(),
    ];
    let run = start(&runs, script);
    until_it(&runs, &run, RunState::Ready).await;
    let file = |path: &str| {
        let run_id = run.run_id.clone();
        let path = path.into();
        runs.file(&RunPath { run_id, path }).map(json_of)
    };
    let text = |text: &str| json!({ "is": "text", "text": text });

    let theirs = HOURS.replace("monday = 7", "monday = 8");
    fs::write(lab.project().join("hours.toml"), &theirs).unwrap();
    let hours = file("hours.toml").unwrap();
    assert_eq!(hours["start"], text(HOURS));
    assert_eq!(
        hours["agent"],
        text(&HOURS.replace("saturday = 7", "saturday = 9"))
    );
    assert_eq!(hours["now"], text(&theirs));
    let changed = |hunks: &Value| {
        let lines = hunks[0]["lines"].as_array().unwrap().clone();
        let changed = lines.into_iter().filter(|line| line["kind"] != "context");
        changed
            .map(|line| line["text"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        changed(&hours["by_agent"]),
        ["saturday = 7", "saturday = 9"]
    );
    assert_eq!(changed(&hours["meanwhile"]), ["monday = 7", "monday = 8"]);

    let new = file("new.md").unwrap();
    assert_eq!(
        (&new["start"]["is"], &new["now"]["is"]),
        (&json!("missing"), &json!("missing"))
    );
    assert_eq!(
        (changed(&new["by_agent"]), &new["meanwhile"]),
        (vec!["New.".into()], &json!([]))
    );

    // A key that is there now stays with the person, here and in the review.
    fs::write(lab.project().join("hours.toml"), key()).unwrap();
    let hours = file("hours.toml").unwrap();
    assert_eq!(hours["now"], json!({ "is": "other", "bytes": key().len() }));
    assert_eq!(hours["meanwhile"], Value::Null);
    let review = json_of(look(&runs, &run));
    assert_eq!(review["blocks"][0]["standing"]["is"], "blocked");
    assert_eq!(review["files"][0]["changed_meanwhile"], false);
    assert!(!review.to_string().contains("AAAA"));

    assert!(matches!(file("read.md"), Err(Error::Missing(_))));
}

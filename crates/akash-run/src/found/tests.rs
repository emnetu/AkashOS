use std::fs;

use akash_proto::{PracticeStep, QuestionState, Run, RunState, RunStepKind};
use serde_json::json;

use crate::{lab::*, runs::Runs};

mod decided;

fn found(answer: &str, path: &str, line: usize) -> PracticeStep {
    let input = json!({ "answer": answer, "path": path, "line": line });
    using("found_answer", input)
}

/// Waits for this question, writes another time into the project and has AkashOS notice.
async fn someone_writes(lab: &Lab, runs: &Runs, run: &Run, question: &str, opens: u32) {
    let asked = |run: &Run| {
        let question_id = run.question.as_ref().map(|q| q.question_id.0.as_str());
        run.state == RunState::NeedsYou && question_id == Some(question)
    };
    until(runs, &run.run_id, asked).await;
    let hours = HOURS.replace("saturday = 7", &format!("saturday = {opens}"));
    fs::write(lab.project().join("hours.toml"), hours).unwrap();
    runs.0.check_questions(true);
    runs.0.check_questions(true);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_that_the_project_answers_is_kept_with_the_line_that_says_so() {
    let lab = Lab::new();
    fs::write(lab.project().join(".env"), "SATURDAY=11\n").unwrap();
    let runs = lab.open().await;
    let own = json!({ "path": "own.md", "text": "Saturday from 10.\n" });
    let script = vec![
        found("7", "hours.toml", 3),
        using("write_file", own),
        ask_for_saturday(),
        found("10", "hours.toml", 40),
        found("10", "own.md", 1),
        found("11", ".env", 1),
        found(" ", "hours.toml", 3),
        found("10", "", 0),
        found("10", "hours.toml", 3),
        wait(60_000),
    ];
    let run = start(&runs, script);
    someone_writes(&lab, &runs, &run, "1", 10).await;
    let answered = |run: &Run| {
        let state = run.question.as_ref().map(|q| &q.state);
        matches!(state, Some(QuestionState::Found { .. }))
    };
    let run = until(&runs, &run.run_id, answered).await;

    let question = run.question.clone().unwrap();
    let QuestionState::Found { answer, place, .. } = question.state else {
        unreachable!();
    };
    assert_eq!((answer.0.as_str(), place.line), ("10", 3));
    assert_eq!(place.path, "hours.toml");
    assert!(place.lines.contains(&"saturday = 10".to_owned()));
    assert!(question.choices.iter().all(|c| c.writes.is_empty()));
    assert_eq!(run.state, RunState::Working);
    assert!(runs.standing(&shop()).unwrap().needs.is_empty());

    let steps = runs.get(&run.run_id).unwrap().steps;
    let refused = steps.iter().filter(|s| s.kind == RunStepKind::Refused);
    let refused: Vec<_> = refused
        .map(|step| (step.path.as_deref().unwrap_or(""), step.text.as_str()))
        .collect();
    let unfounded = "Wanted to answer its own question, but couldn't show how it knows.";
    let private = refused[3].1;
    assert!(private.contains("private"), "{private}");
    assert_eq!(
        refused,
        [
            ("", unfounded),
            (
                "hours.toml",
                "Pointed at a line that this file doesn't have."
            ),
            (
                "own.md",
                "Took its own change for the answer to its question."
            ),
            (".env", private),
            ("", unfounded),
            ("", unfounded),
        ]
    );
    let step = steps.last().unwrap();
    assert_eq!(step.text, "Found the answer to its question in this file.");
    assert_eq!(step.said.as_ref().unwrap().0, "10");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_can_go_on_first_and_say_afterwards_where_the_answer_was() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let sign = json!({ "path": "sign.md", "text": "Open from 10.\n" });
    let script = vec![
        ask_for_saturday(),
        using("write_file", sign),
        found("10", "hours.toml", 3),
        finish(),
        finish(),
    ];
    let run = start(&runs, script);
    someone_writes(&lab, &runs, &run, "1", 10).await;
    let run = until_it(&runs, &run, RunState::Ready).await;
    let state = run.question.unwrap().state;
    assert!(matches!(state, QuestionState::Found { .. }), "{state:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_latest_questions_that_found_their_answer_stay_with_the_run() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let mut script = Vec::new();
    for opens in 11..=17 {
        script.push(ask_for_saturday_again());
        script.push(found(&opens.to_string(), "hours.toml", 3));
    }
    script.push(finish());
    let run = start(&runs, script);
    for (question, opens) in (1..=7).zip(11..) {
        someone_writes(&lab, &runs, &run, &question.to_string(), opens).await;
    }
    let run = until_it(&runs, &run, RunState::Ready).await;
    let earlier = run.earlier.iter().map(|question| {
        let QuestionState::Found { answer, .. } = &question.state else {
            panic!("{question:?}");
        };
        (question.question_id.0.as_str(), answer.0.as_str())
    });
    let earlier: Vec<_> = earlier.collect();
    let expected = [
        ("2", "12"),
        ("3", "13"),
        ("4", "14"),
        ("5", "15"),
        ("6", "16"),
    ];
    assert_eq!(earlier, expected);
    assert_eq!(run.question.unwrap().question_id.0, "7");
}

/// Without lines that come with an answer, so that it fits whatever the file says.
fn ask_for_saturday_again() -> PracticeStep {
    using(
        "ask_person",
        json!({
            "doing": "Correcting the opening hours.",
            "sentence": "On Saturdays the shop opens at ___.",
            "path": "hours.toml",
            "line": 3,
            "waiting": "The sign for the door.",
        }),
    )
}

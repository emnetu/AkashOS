mod day;

use std::{collections::BTreeMap, fs, path::Path, time::Duration};

use akash_proto::{
    BlockStanding, Deed, FileOutcome, Need, NeedFrom, ProjectId, Run, RunAgent, RunDetail,
    RunPreview, RunResult, RunReview, RunRules, RunState, RunStepKind, RunUpdates, Standing,
    StreamEvent, World,
};
use axum::body::BodyDataStream;
use futures_util::StreamExt;
use tokio::time::timeout;

use super::{
    live::{boot, granted, post, projects, request},
    *,
};

/// A window: all it knows about agents came over its one stream.
struct Window {
    stream: BodyDataStream,
    runs: BTreeMap<String, Run>,
}

impl Window {
    async fn open(app: &Router) -> Self {
        let request = request(
            "/api/stream",
            json!({"terminals": [], "runs": {"after": 0}}),
        );
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let stream = response.into_body().into_data_stream();
        let runs = BTreeMap::new();
        let mut window = Self { stream, runs };
        window.next().await;
        window
    }

    async fn next(&mut self) -> RunUpdates {
        let line = timeout(Duration::from_secs(10), self.stream.next()).await;
        let line = line.expect("nothing new").unwrap().unwrap();
        let StreamEvent::Runs(updates) = serde_json::from_slice(&line).unwrap() else {
            panic!("only runs were asked for")
        };
        for run in &updates.runs {
            self.runs.insert(run.run_id.0.clone(), run.clone());
        }
        if let Some(present) = &updates.present {
            self.runs
                .retain(|id, _| present.iter().any(|run| run.0 == *id));
        }
        updates
    }

    async fn until(&mut self, run: &Run, wanted: impl Fn(&Run) -> bool) -> Run {
        loop {
            if let Some(run) = self.runs.get(&run.run_id.0).filter(|run| wanted(run)) {
                return run.clone();
            }
            self.next().await;
        }
    }
}

async fn practise(app: &Router, project: &ProjectId, task: &str, script: Value) -> Run {
    let body = json!({
        "project_id": project,
        "task": task,
        "with": {"agent": "practice", "script": script},
    });
    let answer = post(app, "/api/run/start", body).await;
    assert_eq!(answer.status, StatusCode::OK);
    answer.json()
}

async fn detail(app: &Router, run: &Run) -> RunDetail {
    let answer = post(app, "/api/run/get", json!({"run_id": run.run_id})).await;
    assert_eq!(answer.status, StatusCode::OK);
    answer.json()
}

async fn standing(app: &Router, project: &ProjectId) -> Standing {
    let world: World = call(app, Method::GET, "/api/world", "").await.json();
    let mut places = world.places.into_iter();
    let here = places.find(|place| place.project.as_ref() == Some(project));
    here.unwrap().standing
}

/// Accepts a result over a file that has changed since, and takes it back.
async fn accept_and_undo(app: &Router, folder: &Path, run: &Run) {
    let parking = folder.join("parking.txt");
    let mine = "Behind the house\nOne hour\nFree on Sundays\nMind the dog\n";
    fs::write(&parking, mine).unwrap();
    let run = json!({"run_id": run.run_id});
    let review = post(app, "/api/run/review", run.clone()).await;
    let review: RunReview = review.json();
    assert_eq!(review.why_not, None);
    let handed = review.handed.unwrap();
    assert_eq!(handed.sentences[0].blocks, [1]);
    assert_eq!(handed.unsaid, [0]);
    let [notes, hours] = review.blocks.as_slice() else {
        panic!("{} places", review.blocks.len())
    };
    assert!(matches!(notes.standing, BlockStanding::Fits));
    let BlockStanding::ChangedMeanwhile { yours, .. } = &hours.standing else {
        panic!("both changed the same line")
    };
    assert!(yours.iter().any(|line| line.text == "One hour"));

    let both = json!({"run_id": run["run_id"], "path": "parking.txt"});
    let both: Value = post(app, "/api/run/file", both).await.json();
    assert_eq!(both["now"]["text"], mine);
    let mut accept = run.clone();
    accept["revision"] = json!(review.revision);
    accept["blocks"] = json!([0, 1]);
    let refused = post(app, "/api/run/apply", accept.clone()).await;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert_eq!(fs::read_to_string(&parking).unwrap(), mine);
    assert!(!folder.join("notes").exists());

    accept["replace"] = json!([1]);
    let applied: RunResult = post(app, "/api/run/apply", accept).await.json();
    assert_eq!(applied.run.state, RunState::Applied);
    assert!(applied.run.can_undo);
    assert!(
        applied
            .files
            .iter()
            .all(|file| file.result == FileOutcome::Applied)
    );
    assert_eq!(
        fs::read_to_string(&parking).unwrap(),
        "Behind the house\nThree hours\nFree on Sundays\nMind the dog\n"
    );
    assert!(folder.join("notes").join("parking.txt").exists());

    let undone: RunResult = post(app, "/api/run/undo", run).await.json();
    assert_eq!(undone.run.state, RunState::Ready);
    assert_eq!(fs::read_to_string(&parking).unwrap(), mine);
    assert!(!folder.join("notes").exists());
}

#[tokio::test]
async fn three_agents_work_on_one_project_and_the_window_follows_them_all() {
    let (tmp, kernel) = projects();
    let river = tmp.path().join("river");
    let hours = river.join("hours.txt");
    fs::write(&hours, "Weekdays 9 to 17\nSaturday closed\n").unwrap();
    let parking = "Behind the house\nTwo hours\nFree on Sundays\n";
    fs::write(river.join("parking.txt"), parking).unwrap();
    let app = granted(kernel, tmp.path()).await;
    let project = boot(&app).await.live.projects[0].project_id.clone();
    let mut window = Window::open(&app).await;
    assert!(window.runs.is_empty());

    let asks = json!([
        {"do": "use", "tool": "read_file", "input": {"path": "hours.txt"}},
        {"do": "use", "tool": "ask_person", "input": {
            "sentence": "On Saturdays the shop is open until ___.",
            "doing": "I'm adding Saturday to the opening hours.",
            "path": "hours.txt", "line": 2,
            "waiting": "The new opening hours.",
            "choices": [
                {"answer": "12", "effect": "The page says 9 to 12."},
                {"answer": "17", "effect": "The same as on weekdays."}
            ]
        }},
        {"do": "use", "tool": "edit_file", "input": {
            "path": "hours.txt", "old": "Saturday closed", "new": "Saturday 9 to 12"
        }},
        {"do": "use", "tool": "finish", "input": {"report": "Saturday is in."}}
    ]);
    let sentence = "This sentence never ends. ".repeat(200);
    let writes = json!([
        {"do": "use", "tool": "write_file",
            "input": {"path": "notes/parking.txt", "text": "Ask the neighbours\n"}},
        {"do": "use", "tool": "edit_file",
            "input": {"path": "parking.txt", "old": "Two hours", "new": "Three hours"}},
        {"do": "use", "tool": "finish", "input": {
            "report": "Parking is longer now.",
            "sentences": [{"says": "You can park for three hours.", "files": ["parking.txt"]}]
        }}
    ]);
    let asks = practise(&app, &project, "Open on Saturdays", asks).await;
    let talks = json!([{"do": "say", "text": sentence}]);
    let talks = practise(&app, &project, "Tell me about the river", talks).await;
    let writes = practise(&app, &project, "Say where to park", writes).await;

    let heard = window
        .until(&talks, |run| {
            run.saying.as_ref().is_some_and(|said| said.0.len() > 20)
        })
        .await;
    assert_eq!(
        (heard.state, heard.by),
        (RunState::Working, RunAgent::Practice)
    );
    let stopped = post(&app, "/api/run/stop", json!({"run_id": talks.run_id})).await;
    assert_eq!(stopped.json::<Run>().state, RunState::Stopped);
    let stopped = window
        .until(&talks, |run| run.state == RunState::Stopped)
        .await;
    assert!(stopped.saying.is_none());
    let steps = detail(&app, &talks).await.steps;
    let begun = steps.iter().find(|step| step.kind == RunStepKind::Said);
    let begun = &begun.unwrap().said.as_ref().unwrap().0;
    assert!(begun.len() > 20 && begun.len() < sentence.len() / 2);

    let asking = window
        .until(&asks, |run| run.state == RunState::NeedsYou)
        .await;
    let place = asking.question.unwrap().place.unwrap();
    assert_eq!((place.path.as_str(), place.line), ("hours.txt", 2));
    let done = window
        .until(&writes, |run| run.state == RunState::Ready)
        .await;
    assert_eq!(
        (done.changed, detail(&app, &done).await.changed.len()),
        (2, 2)
    );

    let here = standing(&app, &project).await;
    assert_eq!(
        here.line,
        "2 practice runs: 1 asks you something, 1 is finished and waits for your review."
    );
    let [question, review] = here.needs.as_slice() else {
        panic!("{here:?}")
    };
    assert!(
        question
            .asks
            .contains("On Saturdays the shop is open until")
    );
    let from = |need: &Need, wanted: &Run| matches!(&need.from, NeedFrom::Run { run } if *run == wanted.run_id);
    assert!(from(question, &asks) && from(review, &writes));
    let Deed::AnswerRun {
        run,
        question,
        choice,
        ..
    } = &question.offers[0].deed
    else {
        panic!("{:?}", question.offers)
    };
    let body = json!({
        "run_id": run, "question_id": question, "answer": {"with": "choice", "choice": choice},
    });
    let answered = post(&app, "/api/run/answer", body.clone()).await;
    assert_eq!(answered.status, StatusCode::OK);
    let twice = post(&app, "/api/run/answer", body).await;
    assert_eq!(twice.status, StatusCode::CONFLICT);
    let done = window
        .until(&asks, |run| run.state == RunState::Ready)
        .await;
    assert_eq!(done.report.unwrap().0, "Saturday is in.");
    assert_eq!(
        fs::read_to_string(&hours).unwrap(),
        "Weekdays 9 to 17\nSaturday closed\n"
    );
    assert!(!river.join("notes").exists());
    accept_and_undo(&app, &river, &writes).await;
    let undone = |run: &Run| run.because.starts_with("You undid it");
    window.until(&writes, undone).await;

    let reloaded = Window::open(&app).await;
    assert_eq!(reloaded.runs, window.runs);
    let removed = post(&app, "/api/run/remove", json!({"run_id": talks.run_id})).await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT);
    window.next().await;
    assert_eq!(window.runs.len(), 2);
}

#[tokio::test]
async fn a_window_hears_when_agents_change_how_a_place_stands() {
    let (tmp, kernel) = projects();
    let app = granted(kernel, tmp.path()).await;
    let project = boot(&app).await.live.projects[0].project_id.clone();
    let request = request("/api/stream", json!({"world": true}));
    let response = app.clone().oneshot(request).await.unwrap();
    let mut stream = response.into_body().into_data_stream();
    let mut next = async || {
        let line = timeout(Duration::from_secs(10), stream.next()).await;
        let line = line.expect("nothing new").unwrap().unwrap();
        assert!(matches!(
            serde_json::from_slice(&line),
            Ok(StreamEvent::World)
        ));
    };
    next().await;

    let asks = json!([{"do": "use", "tool": "ask_person", "input": {
        "doing": "I'm naming the boat.",
        "sentence": "The boat is called ___.",
        "waiting": "Painting the name.",
        "choices": []
    }}]);
    practise(&app, &project, "Name the boat", asks).await;
    while standing(&app, &project).await.needs.is_empty() {
        next().await;
    }
}

#[tokio::test]
async fn a_question_starts_from_a_plan_and_its_answer_waits_until_it_is_read() {
    let (tmp, kernel) = projects();
    let app = granted(kernel, tmp.path()).await;
    let project = &boot(&app).await.live.projects[0].project_id;
    let nothing = json!({"is": "nothing"});
    let rules = json!({"project_id": project, "was": [], "rules": ["Say you."]});
    let changed = post(&app, "/api/run/rules/change", rules).await;
    let rules = post(&app, "/api/run/rules", json!({"project_id": project})).await;
    assert_eq!(rules.json::<RunRules>(), changed.json());
    let plan = json!({"project_id": project, "may_change": nothing});
    let preview: RunPreview = post(&app, "/api/run/preview", plan).await.json();
    assert_eq!(preview.hurdles, []);
    assert_eq!(preview.rules, ["Say you."]);
    assert!(Window::open(&app).await.runs.is_empty());

    let question = json!({
        "project_id": project, "task": "When can I park here?", "may_change": nothing,
        "with": {"agent": "practice"},
    });
    let run: Run = post(&app, "/api/run/start", question).await.json();
    let mut window = Window::open(&app).await;
    let run = window.until(&run, |run| run.state == RunState::Ready).await;
    assert_eq!(standing(&app, project).await.needs.len(), 1);
    let run = json!({"run_id": run.run_id});
    let run: Run = post(&app, "/api/run/seen", run).await.json();
    assert!(run.seen);
    assert_eq!(standing(&app, project).await.needs, []);
}

#[tokio::test]
async fn only_the_window_itself_can_direct_an_agent() {
    let (tmp, kernel) = projects();
    let app = granted(kernel, tmp.path()).await;
    let project = &boot(&app).await.live.projects[0].project_id;
    let body = json!({
        "project_id": project, "task": "Say hello", "with": {"agent": "practice"},
    });
    let elsewhere = call(&app, Method::POST, "/api/run/start", &body.to_string()).await;
    assert_eq!(elsewhere.status, StatusCode::FORBIDDEN);
    let mut framed = request("/api/run/start", body.clone());
    framed
        .headers_mut()
        .insert("sec-fetch-dest", "iframe".parse().unwrap());
    assert_eq!(send(&app, framed).await.status, StatusCode::FORBIDDEN);
    for (provider, why) in [
        ("copilot", "Copilot isn't connected. Connect it first."),
        ("claude", "Claude can't work on a project yet."),
    ] {
        let mut model = body.clone();
        model["with"] = json!({"agent": "model", "provider": provider});
        let answer = post(&app, "/api/run/start", model).await;
        assert_eq!(answer.status, StatusCode::CONFLICT);
        let told = String::from_utf8_lossy(&answer.body);
        assert!(told.contains(why), "{told}");
    }
    assert!(Window::open(&app).await.runs.is_empty());
}

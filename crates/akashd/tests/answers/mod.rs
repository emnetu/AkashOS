//! Questions about the work and the computer, asked and kept as a window does it.

use std::fs;

use akash_agent::about;
use akash_answers::Question;
use akash_proto::{
    Deed, Field, FieldName, ItemId, PastChange, PlacementContent, ProjectId, RecordId, Run,
    RunDetail, RunState, UndoOutcome, Value as Known, ViewSpec,
};

use super::{
    live::{boot, granted, post, projects},
    *,
};

/// What someone sees who asks this, and how AkashOS took it.
async fn asked(app: &Router, question: &str) -> ViewSpec {
    let ask = json!({ "ask": { "type": "request", "request": question } });
    let answer = call(app, Method::POST, "/api/ask", &ask.to_string()).await;
    let lines = answer.body.split_inclusive(|byte| *byte == b'\n');
    let mut events = lines.map(|line| serde_json::from_slice(line).unwrap());
    let view = events.find_map(|event| match event {
        AgentEvent::View { view, .. } => Some(view),
        AgentEvent::Notice { notice } => panic!("{question}: {}", notice.title),
        _ => None,
    });
    assert!(matches!(events.next(), Some(AgentEvent::Done { .. })));
    let view = view.unwrap();
    for next in &view.followups {
        let meant = about(next, None);
        let known = !matches!(meant, None | Some(Question::Unseen(_)));
        assert!(known, "{question} leads on to {next}, which nobody answers");
    }
    view
}

async fn save(app: &Router, project: &str, path: &str, text: &str) {
    let mut file = json!({ "project_id": project, "path": path });
    let now: Value = post(app, "/api/live/read", file.clone()).await.json();
    file["revision"] = now["revision"].clone();
    file["text"] = json!(text);
    let saved = post(app, "/api/live/save", file).await;
    assert_eq!(saved.status, StatusCode::OK);
}

/// The run, once it has stopped working.
async fn worked(app: &Router, mut run: Run) -> Run {
    for _ in 0..500 {
        if run.state != RunState::Working {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        let known = post(app, "/api/run/get", json!({ "run_id": run.run_id })).await;
        run = known.json::<RunDetail>().run;
    }
    run
}

async fn keep(app: &Router, view: &ViewSpec) {
    let kept = json!({
        "id": "kept", "x": 40.0, "y": 64.0, "width": 460.0, "z": 0, "view": view,
    });
    let answer = call(app, Method::PUT, "/api/canvas/kept", &kept.to_string()).await;
    assert!(answer.status.is_success(), "{:?}", answer.body);
}

async fn delete(app: &Router, id: &ItemId) -> PastChange {
    let path = format!("/api/item/{id}");
    call(app, Method::DELETE, &path, "").await.json()
}

async fn undo(app: &Router, deleted: PastChange) {
    let path = format!("/api/history/{}/undo", deleted.seq);
    let undone = call(app, Method::POST, &path, "").await;
    assert!(matches!(undone.json(), UndoOutcome::Done { .. }));
}

/// The one answer that was kept, as it stands on the Desk now.
async fn again(app: &Router) -> ViewSpec {
    let canvas = call(app, Method::GET, "/api/canvas", "").await;
    let [kept] = canvas.json::<Vec<Placement>>().try_into().unwrap();
    match kept.content {
        PlacementContent::View { view } => view,
        PlacementContent::Live { .. } => panic!("an answer was kept"),
    }
}

fn leads(view: &ViewSpec) -> Option<&Deed> {
    let evidence = view.evidence.as_ref().unwrap();
    let words = &evidence.mentions[0].record;
    let record = evidence.records.iter().find(|record| record.id == *words);
    record.unwrap().opens.as_ref()
}

pub(super) fn check_unavailable_reading(title: &str) {
    #[cfg(windows)]
    assert_eq!(title, live::WINDOWS_UNAVAILABLE);
    #[cfg(not(windows))]
    assert!(title.contains("readings are not available"), "{title}");
}

#[tokio::test]
async fn the_mail_never_answers_a_question_about_the_work_or_the_computer() {
    let app = service_on(Arc::new(MemoryKernel::new(NOW).unwrap())).await;
    let computer = asked(&app, "Why is my computer slow?").await;
    check_unavailable_reading(&computer.title);
    assert!(computer.evidence.is_some() && computer.cards.is_empty());
    for (question, says) in [
        (
            "Where did I stop yesterday?",
            "I can't know that. No project",
        ),
        ("What did the agents do last night?", "No agent has worked"),
        ("Which test failed?", "I can't know that. Builds and tests"),
        (
            "How full is the disk?",
            "I can't know that. Of this computer",
        ),
        (
            "What did the agents cost?",
            "I can't know that. Of the agents",
        ),
        ("What does board.rs do?", "I can't know that. Of a project"),
    ] {
        let view = asked(&app, question).await;
        assert!(view.title.contains(says), "{question} {}", view.title);
        assert!(view.evidence.is_some() && view.cards.is_empty());
    }
}

#[tokio::test]
async fn where_someone_stopped_is_the_line_they_saved_last() {
    let (tmp, kernel) = projects();
    let board = "fn berths() {\n    sort();\n    draw();\n}\n";
    for name in ["river", "lake"] {
        fs::write(tmp.path().join(name).join("board.rs"), board).unwrap();
    }
    let app = granted(kernel, tmp.path()).await;
    let nothing = asked(&app, "Where did I stop?").await;
    assert_eq!(
        nothing.title,
        "I can't know that. No edit was recorded yet."
    );

    let [river, _] = boot(&app).await.live.projects.try_into().unwrap();
    let id = &river.project_id;
    save(&app, &id.0, "board.rs", &board.replace("draw", "draw_all")).await;
    let view = asked(&app, "Where did I stop?").await;
    let begins = "In river, on line 3 of board.rs, today at ";
    assert!(view.title.starts_with(begins), "{}", view.title);
    let there = Deed::OpenFile {
        project: id.clone(),
        path: "board.rs".into(),
        line: Some(3),
    };
    assert_eq!(leads(&view), Some(&there));
    let code = Known::Code("draw_all();".into());
    let mut records = view.evidence.iter().flat_map(|all| &all.records);
    assert!(records.any(|record| record.known(FieldName::Code) == Some(&code)));
}

#[tokio::test]
async fn what_agents_did_is_told_from_what_was_written_down_about_them() {
    let (tmp, kernel) = projects();
    let app = granted(kernel, tmp.path()).await;
    let river = boot(&app).await.live.projects[0].project_id.clone();
    let start = json!({
        "project_id": river,
        "task": "Open on Saturdays too.",
        "with": { "agent": "practice", "script": [{ "do": "say", "text": "I had a look." }] },
    });
    let run = post(&app, "/api/run/start", start).await.json();
    let run = worked(&app, run).await;

    let view = asked(&app, "What did the agents do today?").await;
    assert_eq!(
        view.title,
        "There was only a practice run. It changed nothing."
    );
    let evidence = view.evidence.unwrap();
    let [row] = &evidence.records[..] else {
        panic!("one agent, {} rows", evidence.records.len());
    };
    assert_eq!(row.name, format!("Practice run {}", run.name));
    let task = Known::Said {
        text: "Open on Saturdays too.".into(),
        by: None,
    };
    assert_eq!(row.known(FieldName::Task), Some(&task));
    let there = Deed::ReviewRun { run: run.run_id };
    assert_eq!(row.opens.as_ref(), Some(&there));

    let now = asked(&app, "What are the agents doing?").await;
    assert_eq!(now.title, "One practice run changed nothing.");
}

#[tokio::test]
async fn without_a_project_the_examples_are_named_before_the_first_claim() {
    let app = service_on(Arc::new(MemoryKernel::new(NOW).unwrap())).await;
    assert!(boot(&app).await.live.projects.is_empty());
    let view = asked(&app, "What needs me?").await;
    assert!(view.title.starts_with("Sample data · "), "{}", view.title);
    assert!(!view.title.contains("your tasks"));
    let evidence = view.evidence.unwrap();
    assert_eq!(evidence.from[0].says, "sample mail, tasks and plans");
    let rows = &evidence.records;
    assert!(rows.iter().any(|row| row.name == "Sample task"));
    assert!(!rows.iter().any(|row| row.name == "Your task"));
    let reply = Known::Words("Waits for your reply".into());
    assert!(
        rows.iter()
            .any(|row| row.known(FieldName::Did) == Some(&reply))
    );
    let who = asked(&app, "Who is waiting for me?").await;
    assert!(who.title.starts_with("Sample data · "), "{}", who.title);
}

#[tokio::test]
async fn the_sample_days_answer_tracks_the_same_decisions_as_the_flag() {
    use akash_proto::{Need, NeedFrom, PullAction, PullDone, PullPlan, PullRequests, World};

    async fn waiting(app: &Router) -> Vec<String> {
        let view = asked(app, "What needs me?").await;
        let evidence = view.evidence.unwrap();
        let opened: Vec<_> = evidence
            .records
            .into_iter()
            .map(|row| match row.opens {
                Some(Deed::ReviewRun { run }) => run.0,
                Some(Deed::ShowPulls {
                    project: Some(project),
                    number: Some(number),
                }) => {
                    format!("{}:{number}", project.0)
                }
                _ => panic!("unexpected need: {}", row.name),
            })
            .collect();
        let world: World = call(app, Method::GET, "/api/world", "").await.json();
        let mut needs: Vec<_> = world
            .places
            .into_iter()
            .flat_map(|place| place.standing.needs)
            .collect();
        needs.sort_by_key(Need::urgency);
        let flag: Vec<_> = needs
            .into_iter()
            .map(|need| match need.from {
                NeedFrom::Run { run } => run.0,
                NeedFrom::PullRequest {
                    project, number, ..
                } => format!("{}:{number}", project.0),
                other => panic!("unexpected need: {other:?}"),
            })
            .collect();
        assert_eq!(opened, flag);
        opened
    }

    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let moment = "15:20".parse().unwrap();
    let app = akashd::sample_app(kernel.clone(), Surface::Bundled(SURFACE), moment).unwrap();
    let app = window::opened(app, &kernel.window_ticket().unwrap()).await;
    assert!(boot(&app).await.live.projects.is_empty());
    let before = waiting(&app).await;
    assert_eq!(
        before,
        [
            "larch",
            "madder",
            "tinwave:1169",
            "foldmouth:31",
            "tinwave:1183"
        ]
    );

    let project = json!({"project_id": "tinwave"});
    let list: PullRequests = post(&app, "/api/live/pulls", project).await.json();
    let closing = list.mine.iter().find(|pull| pull.number == 1169).unwrap();
    let close = json!({
        "project_id": "tinwave", "number": closing.number,
        "head": closing.head, "action": {"do": "close"},
    });
    let plan: PullPlan = post(&app, "/api/live/pulls/plan", close).await.json();
    assert_eq!(plan.stops, None);
    let yes = json!({"project_id": "tinwave", "seen": plan.seen});
    let done: PullDone = post(&app, "/api/live/pulls/do", yes).await.json();
    assert_eq!(done.number, 1169);
    assert_eq!(
        waiting(&app).await,
        ["larch", "madder", "foldmouth:31", "tinwave:1183"]
    );
    let back = done.back.unwrap();
    assert_eq!(back.does, PullAction::Reopen);
    let again = json!({"project_id": "tinwave", "seen": back.seen});
    let reopened: PullDone = post(&app, "/api/live/pulls/do", again).await.json();
    assert_eq!((reopened.number, reopened.did), (1169, PullAction::Reopen));
    assert_eq!(waiting(&app).await, before);
}

#[tokio::test]
async fn a_new_project_has_no_sample_obligations_and_a_practice_question_counts_once() {
    let (tmp, kernel) = projects();
    let app = granted(kernel, tmp.path()).await;
    let river = boot(&app).await.live.projects[0].project_id.clone();
    for (question, title) in [
        (
            "What needs me?",
            "Nothing in your projects needs you right now.",
        ),
        (
            "Who is waiting for me?",
            "Nobody in your projects is waiting for you right now.",
        ),
    ] {
        let empty = asked(&app, question).await;
        assert_eq!(empty.title, title);
        let evidence = empty.evidence.unwrap();
        assert_eq!(evidence.from[0].says, "your projects");
        assert!(evidence.records.is_empty() && evidence.parts.is_empty());
    }
    let asks = json!({ "do": "use", "tool": "ask_person", "input": {
        "doing": "I'm naming the boat.",
        "sentence": "The boat is called ___.",
        "waiting": "Painting the name.",
        "choices": [],
    }});
    let start = json!({
        "project_id": river,
        "task": "Name the boat.",
        "with": { "agent": "practice", "script": [asks] },
    });
    let run = post(&app, "/api/run/start", start).await.json();
    let run = worked(&app, run).await;
    assert_eq!(run.state, RunState::NeedsYou);

    let view = asked(&app, "What needs me?").await;
    let called = format!("Practice run {}", run.name);
    assert_eq!(view.title, format!("{called} waits for your answer."));
    let there = Deed::ReviewRun { run: run.run_id };
    assert_eq!(leads(&view), Some(&there));
    let evidence = view.evidence.unwrap();
    let [agent] = &evidence.records[..] else {
        panic!(
            "expected one waiting question, got {} rows",
            evidence.records.len()
        );
    };
    assert_eq!(agent.name, called);
    assert_eq!(
        evidence.parts[0].rows.as_slice(),
        std::slice::from_ref(&agent.id)
    );
    let words = Known::Said {
        text: "The boat is called \u{2026}.".into(),
        by: None,
    };
    assert_eq!(agent.known(FieldName::Task), Some(&words));
    assert_eq!(agent.opens.as_ref(), Some(&there));
    assert!(!evidence.from[0].says.contains("sample"));

    let who = asked(&app, "Who is waiting for me?").await;
    assert_eq!(who.title, view.title);
    assert_eq!(leads(&who), Some(&there));
    assert_eq!(who.evidence.unwrap().records.len(), 1);
}

#[tokio::test]
async fn deleting_something_cited_but_not_shown_takes_only_the_words_from_a_kept_answer() {
    let app = service().await;
    boot(&app).await;
    let item = async |id: &str| {
        let path = format!("/api/item/{id}");
        call(&app, Method::GET, &path, "")
            .await
            .json::<ItemDetail>()
            .item
    };
    let shown = item("todo-press-images").await;
    let cited = item("email-press-embargo").await;
    let mut view = pin("kept", 0, &json!(shown))["view"].take();
    view["words"] = json!({
        "provider": "claude", "model": "Test stand-in", "room": "short",
        "sentences": [{ "text": "The message asks for three images.", "about": [{
            "id": cited.id, "title": cited.title, "updated_ms": cited.updated_ms,
        }] }],
    });
    let view: ViewSpec = serde_json::from_value(view).unwrap();
    keep(&app, &view).await;
    assert_eq!(again(&app).await, view);

    let deleted = delete(&app, &cited.id).await;
    let mut local = view.clone();
    assert!(local.words.take().is_some());
    assert_eq!(again(&app).await, local);
    undo(&app, deleted).await;
    assert_eq!(again(&app).await, view);
}

#[tokio::test]
async fn a_kept_list_of_who_needs_me_hides_a_deleted_message_until_undo() {
    let app = service().await;
    boot(&app).await;
    let who = asked(&app, "Who is waiting for me?").await;
    let all = asked(&app, "What needs me?").await;
    let message = leads(&who).unwrap();
    let Deed::ShowItem { id } = message else {
        panic!("expected a message");
    };

    // The same message leads the first answer, but only counts towards the second.
    for (view, named) in [(&who, true), (&all, false)] {
        keep(&app, view).await;
        assert_eq!(&again(&app).await, view);
        let before = view.evidence.as_ref().unwrap();
        let index = before
            .records
            .iter()
            .position(|row| row.opens.as_ref() == Some(message))
            .unwrap();
        let original = &before.records[index];
        let deleted = delete(&app, id).await;
        let now = again(&app).await;
        let evidence = now.evidence.as_ref().unwrap();
        assert_eq!(evidence.parts, before.parts);
        let row = &evidence.records[index];
        assert_eq!(row.id, original.id);
        assert!(!row.name.contains(&original.name));
        assert_eq!(row.opens, None);
        for field in [FieldName::Task, FieldName::Did] {
            assert!(
                matches!(&row.fields[&field], Field::Missing { why } if why.contains("deleted"))
            );
        }
        if named {
            assert_eq!(now.title, view.request);
            assert!(evidence.mentions.is_empty());
        } else {
            assert_eq!(now.title, view.title);
            assert_eq!(evidence.mentions, before.mentions);
        }

        undo(&app, deleted).await;
        assert_eq!(&again(&app).await, view);
    }
}

#[tokio::test]
async fn a_kept_answer_stays_as_it_was_read_and_its_link_finds_the_project_again() {
    let (tmp, kernel) = projects();
    let root = tmp.path();
    fs::write(root.join("river").join("board.rs"), "one\ntwo\n").unwrap();
    let app = granted(kernel.clone(), root).await;
    let river = async |app: &Router| boot(app).await.live.projects[0].project_id.clone();
    let before = river(&app).await;
    save(&app, &before.0, "board.rs", "one\nthree\n").await;
    let view = asked(&app, "Where did I stop?").await;
    keep(&app, &view).await;
    let there = |project: &ProjectId| Deed::OpenFile {
        project: project.clone(),
        path: "board.rs".into(),
        line: Some(2),
    };
    assert_eq!(leads(&again(&app).await), Some(&there(&before)));

    drop(app);
    let app = granted(kernel.clone(), root).await;
    let after = river(&app).await;
    assert_ne!(before, after);
    let restarted = again(&app).await;
    assert_eq!(leads(&restarted), Some(&there(&after)));
    assert_eq!(restarted.title, view.title);

    // This time its folder isn't open, so there is nothing the answer could lead to.
    drop((app, kernel));
    let kernel = LinuxKernel::new(root.join("data"), root.join("keys"), "127.0.0.1:0").unwrap();
    let app = granted(Arc::new(kernel), root).await;
    let closed = again(&app).await;
    assert_eq!((leads(&closed), &closed.title), (None, &view.title));
}

#[tokio::test]
async fn what_an_agent_answers_about_a_project_stands_with_the_lines_that_show_it() {
    let (tmp, kernel) = projects();
    let river = tmp.path().join("river");
    fs::write(river.join("board.rs"), "fn next() {\n    sort();\n}\n").unwrap();
    let app = granted(kernel, tmp.path()).await;
    let project = boot(&app).await.live.projects[0].clone();
    let finish = |report: &str, found: Value, not_done: Value| {
        json!({ "do": "use", "tool": "finish", "input": {
            "report": report, "found": found, "not_done": not_done,
        } })
    };
    let read = json!({ "do": "use", "tool": "read_file", "input": { "path": "board.rs" } });
    let start = |may_change: &str| {
        json!({
            "project_id": project.project_id,
            "task": "How is the board sorted?",
            "may_change": { "is": may_change },
            "with": { "agent": "practice", "script": [
                { "do": "wait", "ms": 300 },
                read,
                finish(
                    "By the time a ferry leaves.\nNothing else counts.",
                    json!([
                        { "says": "Delays may count too.", "path": "", "line": 0 },
                        { "says": "Sorting happens here.", "path": "board.rs", "line": 2 },
                    ]),
                    json!([{ "says": "Who calls it.", "why": "I only read one file." }]),
                ),
                finish("Every minute.", json!([]), json!([])),
            ] },
        })
    };
    let reply = async |run: &Run| {
        let about = json!({ "run_id": run.run_id });
        post(&app, "/api/run/reply", about).await
    };

    let run: Run = post(&app, "/api/run/start", start("nothing")).await.json();
    let early = reply(&run).await;
    assert_eq!(early.status, StatusCode::CONFLICT);
    assert_eq!(early.json::<Value>()["message"], "There is no answer yet.");

    let run = worked(&app, run).await;
    assert_eq!(run.state, RunState::Ready);
    let view: ViewSpec = reply(&run).await.json();
    assert_eq!(view.title, "How is the board sorted?");
    let evidence = view.evidence.as_ref().unwrap();
    let says = |id: &RecordId| {
        let record = evidence.records.iter().find(|record| record.id == *id);
        match record.unwrap().known(FieldName::Says).unwrap() {
            Known::Said { text, .. } => text.as_str(),
            other => panic!("{other:?}"),
        }
    };
    let answer: Vec<&str> = evidence.reply.iter().map(says).collect();
    assert_eq!(
        answer,
        ["By the time a ferry leaves.", "Nothing else counts."]
    );
    let [found, open] = &evidence.parts[..] else {
        panic!("{} parts", evidence.parts.len());
    };
    assert_eq!(says(&found.rows[0]), "Sorting happens here.");
    assert_eq!(says(&found.rows[1]), "Delays may count too.");
    assert_eq!(says(&open.rows[0]), "Who calls it.");
    let shown = evidence
        .records
        .iter()
        .find(|one| one.id == found.rows[0])
        .unwrap();
    let line = Deed::OpenFile {
        project: project.project_id.clone(),
        path: "board.rs".into(),
        line: Some(2),
    };
    assert_eq!(shown.opens, Some(line));
    assert_eq!(
        shown.known(FieldName::Code),
        Some(&Known::Lines {
            from: 1,
            lines: vec!["fn next() {".into(), "    sort();".into(), "}".into()],
        })
    );
    let place = Deed::Go {
        place: project.place.clone(),
    };
    assert!(
        evidence
            .records
            .iter()
            .any(|one| one.opens.as_ref() == Some(&place))
    );

    let again = json!({ "run_id": run.run_id, "words": "How often is it drawn?" });
    let run = worked(&app, post(&app, "/api/run/resume", again).await.json()).await;
    let next: ViewSpec = reply(&run).await.json();
    assert_eq!(next.title, "How often is it drawn?");
    assert_ne!(next.id, view.id);

    let task: Run = post(&app, "/api/run/start", start("everything"))
        .await
        .json();
    let task = worked(&app, task).await;
    assert_eq!(reply(&task).await.status, StatusCode::CONFLICT);
    let unknown = json!({ "run_id": "nobody" });
    let unknown = post(&app, "/api/run/reply", unknown).await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
}

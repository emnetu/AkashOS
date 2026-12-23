//! Questions about the work and the computer, asked and kept as a window does it.

use std::fs;

use akash_proto::{Deed, FieldName, PlacementContent, ProjectId, Value as Known, ViewSpec};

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
        AgentEvent::View { view } => Some(view),
        AgentEvent::Notice { notice } => panic!("{question}: {}", notice.title),
        _ => None,
    });
    assert!(matches!(events.next(), Some(AgentEvent::Done { .. })));
    view.unwrap()
}

async fn save(app: &Router, project: &str, path: &str, text: &str) {
    let mut file = json!({ "project_id": project, "path": path });
    let now: Value = post(app, "/api/live/read", file.clone()).await.json();
    file["revision"] = now["revision"].clone();
    file["text"] = json!(text);
    let saved = post(app, "/api/live/save", file).await;
    assert_eq!(saved.status, StatusCode::OK);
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

#[tokio::test]
async fn the_mail_never_answers_a_question_about_the_work_or_the_computer() {
    let app = service_on(Arc::new(MemoryKernel::new(NOW).unwrap())).await;
    for (question, says) in [
        ("Why is my computer slow?", "readings are not available"),
        (
            "Where did I stop yesterday?",
            "I can't know that. No project",
        ),
        ("What did the agents do last night?", "I can't know that."),
        ("Which test failed?", "I can't know that. Builds and tests"),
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
async fn a_kept_answer_stays_as_it_was_read_and_its_link_finds_the_project_again() {
    let (tmp, kernel) = projects();
    let root = tmp.path();
    fs::write(root.join("river").join("board.rs"), "one\ntwo\n").unwrap();
    let app = granted(kernel.clone(), root).await;
    let river = async |app: &Router| boot(app).await.live.projects[0].project_id.clone();
    let before = river(&app).await;
    save(&app, &before.0, "board.rs", "one\nthree\n").await;
    let view = asked(&app, "Where did I stop?").await;
    let kept = json!({
        "id": "kept", "x": 40.0, "y": 64.0, "width": 460.0, "z": 0, "view": view,
    });
    let answer = call(&app, Method::PUT, "/api/canvas/kept", &kept.to_string()).await;
    assert!(answer.status.is_success(), "{:?}", answer.body);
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

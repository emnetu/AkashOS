use akash_proto::{QuestionState, RunAnswer, RunAnswerUndo, RunReply};

use super::*;

const UNDO: &str = "/api/run/answer/undo";

async fn needs(app: &Router) -> usize {
    let world: World = call(app, Method::GET, "/api/world", "").await.json();
    world.places.iter().map(|p| p.standing.needs.len()).sum()
}

async fn answer(app: &Router, choice: u32) -> RunAnswerUndo {
    let detail = post(app, "/api/run/get", json!({"run_id": "larch"})).await;
    let run = detail.json::<RunDetail>().run;
    let question = run.question.unwrap();
    assert_eq!(question.state, QuestionState::Open);
    let request = RunAnswer {
        run_id: run.run_id,
        question_id: question.question_id,
        answer: RunReply::Choice { choice },
    };
    let answered = post(app, "/api/run/answer", json!(request)).await;
    assert_eq!(answered.status, StatusCode::OK);
    let question = answered.json::<Run>().question.unwrap();
    let QuestionState::Answered {
        seen: Some(seen),
        answer,
        ..
    } = question.state
    else {
        panic!("no receipt for the sample answer")
    };
    assert_eq!(answer, request.answer);
    assert_eq!(question.question_id, request.question_id);
    assert!(!seen.is_empty());
    RunAnswerUndo {
        run_id: request.run_id,
        question_id: question.question_id,
        seen,
    }
}

async fn undo(app: &Router, receipt: &RunAnswerUndo) -> RunUpdates {
    let response = post(app, UNDO, json!(receipt)).await;
    assert_eq!(response.status, StatusCode::OK);
    response.json()
}

#[tokio::test]
async fn either_answer_can_be_taken_back_once_with_its_own_receipt() {
    let app = day("15:20").await;
    for choice in [0, 1] {
        assert_eq!(needs(&app).await, 5);
        let receipt = answer(&app, choice).await;
        assert_eq!(needs(&app).await, 4);
        for field in ["run_id", "question_id", "seen"] {
            let mut stale = json!(receipt);
            stale[field] = json!("another");
            assert_eq!(post(&app, UNDO, stale).await.status, StatusCode::CONFLICT);
        }
        assert_eq!(needs(&app).await, 4);

        let restored = undo(&app, &receipt).await;
        assert_eq!(needs(&app).await, 5);
        let run = restored
            .runs
            .iter()
            .find(|r| r.run_id == receipt.run_id)
            .unwrap();
        let question = run.question.as_ref().unwrap();
        assert_eq!(question.state, QuestionState::Open);
        assert_ne!(question.question_id, receipt.question_id);
        let repeat = post(&app, UNDO, json!(receipt)).await;
        assert_eq!(repeat.status, StatusCode::CONFLICT);
    }
}

#[tokio::test]
async fn a_later_decision_keeps_the_answer_in_place() {
    let app = day("15:20").await;
    let receipt = answer(&app, 0).await;
    let words = json!({"to": {"are": "tree", "run": "alder"}, "text": "I'm back at four."});
    assert_eq!(
        post(&app, "/api/run/say", words).await.status,
        StatusCode::OK
    );
    let before = Window::open(&app).await.runs;
    assert!(matches!(
        before["larch"].question.as_ref().unwrap().state,
        QuestionState::Answered { seen: None, .. }
    ));
    let stale = post(&app, UNDO, json!(receipt)).await;
    assert_eq!(stale.status, StatusCode::CONFLICT);
    assert_eq!(Window::open(&app).await.runs, before);
}

#[tokio::test]
async fn the_same_stream_restores_everyone_who_acted_on_the_answer() {
    for choice in [0, 1] {
        let (app, clock) = day_with_clock("15:20").await;
        let mut window = Window::open(&app).await;
        let before = window.runs.clone();
        let receipt = answer(&app, choice).await;
        let answered = window.next().await;
        assert_eq!(window.runs["larch"].state, RunState::Working);

        // Reading Alder while still at work advances the day without a new decision.
        clock.set_now_ms(NOW + 150_000);
        let seen = post(&app, "/api/run/seen", json!({"run_id": "alder"})).await;
        assert_eq!(seen.status, StatusCode::OK);
        let later = window.next().await;
        assert!(later.cursor > answered.cursor);
        assert_eq!(needs(&app).await, 3);
        for who in ["larch", "alder", "bracken", "rook", "madder"] {
            assert_ne!(window.runs[who], before[who], "{who}");
        }
        if choice == 1 {
            assert_ne!(window.runs["clove"], before["clove"]);
        }
        let steps = window.runs["larch"].steps;

        let restored = undo(&app, &receipt).await;
        assert!(restored.cursor > later.cursor);
        assert_eq!(window.next().await, restored);
        assert_eq!(restored.runs.len(), 12);
        let present = restored.present.unwrap();
        assert_eq!(present.len(), before.len());
        for (who, run) in &before {
            assert!(present.contains(&run.run_id));
            assert!(restored.runs.iter().any(|r| r.run_id == run.run_id));
            if who != "larch" {
                assert_eq!(&window.runs[who], run, "{who}");
            }
        }
        assert!(window.runs["larch"].steps < steps);
        let original = before["larch"].question.as_ref().unwrap();
        let again = window.runs["larch"].question.as_ref().unwrap();
        assert_eq!(again.state, QuestionState::Open);
        assert_ne!(again.question_id, original.question_id);
        assert_eq!(again.first, original.first);
        assert_eq!(again.choices, original.choices);
        assert!(again.choices.iter().all(|choice| choice.picture.is_some()));
        assert_eq!(needs(&app).await, 5);
    }
}

#[tokio::test]
async fn only_the_direct_sample_window_can_take_back_an_answer() {
    let app = day("15:20").await;
    let receipt = answer(&app, 1).await;
    let body = json!(receipt);
    let real = service().await;
    let refused = post(&real, UNDO, body.clone()).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(refused.json::<ApiError>().message.contains("sample day"));
    assert!(Window::open(&real).await.runs.is_empty());

    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let unopened = sample_app(kernel, Surface::Bundled(SURFACE), "15:20".parse().unwrap()).unwrap();
    assert_eq!(
        post(&unopened, UNDO, body.clone()).await.status,
        StatusCode::UNAUTHORIZED
    );
    let indirect = call(&app, Method::POST, UNDO, &body.to_string()).await;
    assert_eq!(indirect.status, StatusCode::FORBIDDEN);
    for (name, value) in [
        ("origin", "http://127.0.0.1:7778"),
        ("x-forwarded-host", "127.0.0.1:7777"),
        ("sec-fetch-dest", "iframe"),
    ] {
        let mut req = request(UNDO, body.clone());
        req.headers_mut().insert(name, value.parse().unwrap());
        assert_eq!(send(&app, req).await.status, StatusCode::FORBIDDEN);
    }
    let mut extra = body.clone();
    extra["answer"] = json!({"with": "choice", "choice": 0});
    let mut huge = body.clone();
    huge["seen"] = json!("x".repeat(64 << 10));
    for (path, invalid, status) in [
        (UNDO, extra, StatusCode::UNPROCESSABLE_ENTITY),
        (
            UNDO,
            json!({"run_id": "larch"}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (UNDO, huge, StatusCode::PAYLOAD_TOO_LARGE),
        ("/api/run/undo", body, StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        assert_eq!(post(&app, path, invalid).await.status, status);
    }
    undo(&app, &receipt).await;
}

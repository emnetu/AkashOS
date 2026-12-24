//! The sample day behind the same doors as real agents.

mod answer_undo;

use akash_proto::{MadeList, MessageState, PullDone, PullPlan, PullRequests, RunNews, RunSaid};
use akashd::sample_app;

use super::*;

/// The moment is now, and the clock stands still.
async fn day(moment: &str) -> Router {
    day_with_clock(moment).await.0
}

async fn day_with_clock(moment: &str) -> (Router, Arc<MemoryKernel>) {
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let moment = moment.parse().unwrap();
    let app = sample_app(kernel.clone(), Surface::Bundled(SURFACE), moment).unwrap();
    let app = window::opened(app, &kernel.window_ticket().unwrap()).await;
    assert!(boot(&app).await.live.projects.is_empty());
    (app, kernel)
}

#[tokio::test]
async fn the_sample_day_answers_where_real_agents_do_and_says_what_it_is() {
    let app = day("14:45").await;
    let world: World = call(&app, Method::GET, "/api/world", "").await.json();
    assert_eq!(world.places.len(), 3);
    let away = world.sample.unwrap().away.unwrap();
    assert_eq!(away.came_ms / 60_000, NOW / 60_000);

    let window = Window::open(&app).await;
    assert_eq!(window.runs.len(), 12);
    let sample = |run: &Run| run.by == RunAgent::Sample;
    assert!(window.runs.values().all(sample));
    let alder = detail(&app, &window.runs["alder"]).await;
    assert_eq!(alder.steps.len(), alder.run.steps as usize);

    let since = json!({"since_ms": away.left_ms});
    let news: RunNews = post(&app, "/api/run/since", since.clone()).await.json();
    assert_eq!(news.projects[0].project, "Foldmouth");
    let made: MadeList = post(&app, "/api/run/made", since).await.json();
    assert_eq!(made.made.len(), 6);
    for made in made.made {
        let mut sizes = Vec::new();
        for size in ["small", "whole"] {
            let asked = json!({"made_id": made.made_id, "size": size});
            let picture = post(&app, "/api/run/picture", asked).await;
            assert_eq!(picture.header("content-type"), "image/webp");
            assert!(picture.body.starts_with(b"RIFF"));
            sizes.push(picture.body.len());
        }
        assert!(sizes[0] < sizes[1], "{sizes:?}");
    }

    let start = json!({
        "project_id": "foldmouth",
        "task": "Count the houses.",
        "with": {"agent": "practice", "script": []},
    });
    let run = json!({"run_id": "yarrow"});
    let project = json!({"project_id": "foldmouth"});
    for (path, body) in [
        ("run/start", start),
        ("run/review", run.clone()),
        ("run/undo", run),
        ("live/repository", project),
    ] {
        let refused = post(&app, &format!("/api/{path}"), body).await;
        assert!(refused.status.is_client_error(), "{path}");
        let why: ApiError = refused.json();
        assert!(why.message.starts_with("This is the sample day."), "{path}");
    }
}

#[tokio::test]
async fn what_the_person_says_in_the_sample_day_waits_where_everybody_sees_it() {
    let app = day("15:20").await;
    let mut window = Window::open(&app).await;
    let words = json!({"to": {"are": "tree", "run": "alder"}, "text": "I'm back at four."});
    let said: RunSaid = post(&app, "/api/run/say", words).await.json();
    assert_eq!((said.runs.len(), said.missed.len()), (8, 0));
    let queued = |run: &Run| {
        let mut messages = run.messages.iter();
        let it = messages.find(|it| it.message_id == said.message_id);
        it.is_some_and(|it| it.state == MessageState::Queued)
    };
    window.until(&said.runs[7], queued).await;

    let nothing = json!({"to": {"are": "everyone"}, "text": "  "});
    let refused = post(&app, "/api/run/say", nothing).await;
    assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY);
}

/// Which project's pull requests read differently now, and their version.
async fn moved_on(stream: &mut BodyDataStream) -> (String, u64) {
    let line = timeout(Duration::from_secs(10), stream.next()).await;
    let line = line.expect("nothing new").unwrap().unwrap();
    let StreamEvent::Pulls {
        project_id,
        version,
        ..
    } = serde_json::from_slice(&line).unwrap()
    else {
        panic!("only pull requests were asked for")
    };
    (project_id.0, version)
}

#[tokio::test]
async fn a_decision_about_a_pull_request_reaches_whoever_follows_them() {
    let app = day("15:20").await;
    let follow = request("/api/stream", json!({"terminals": [], "pulls": true}));
    let response = app.clone().oneshot(follow).await.unwrap();
    let mut stream = response.into_body().into_data_stream();
    let mut versions = BTreeMap::new();
    for _ in 0..3 {
        let (project, version) = moved_on(&mut stream).await;
        versions.insert(project, version);
    }

    let project = json!({"project_id": "foldmouth"});
    let list = post(&app, "/api/live/pulls", project.clone()).await;
    let list: PullRequests = list.json();
    assert_eq!(list.version, versions["foldmouth"]);
    let ready = &list.mine[0];
    let merge = json!({
        "project_id": "foldmouth",
        "number": ready.number,
        "head": ready.head,
        "action": {"do": "merge", "how": "squash"},
    });
    let plan: PullPlan = post(&app, "/api/live/pulls/plan", merge).await.json();
    assert_eq!(plan.stops, None);
    let yes = json!({"project_id": "foldmouth", "seen": plan.seen});
    let done = post(&app, "/api/live/pulls/do", yes.clone()).await;
    assert_eq!(done.json::<PullDone>().number, ready.number);
    let twice = post(&app, "/api/live/pulls/do", yes).await;
    assert_eq!(twice.status, StatusCode::CONFLICT);

    let (moved, version) = moved_on(&mut stream).await;
    assert_eq!(moved, "foldmouth");
    assert!(version > list.version);
    let again = post(&app, "/api/live/pulls/again", project).await;
    let again: PullRequests = again.json();
    assert_eq!((again.version, again.mine.len()), (version, 1));

    let head = &again.mine[0].head;
    let files = json!({"project_id": "foldmouth", "number": 32, "head": head});
    let files = post(&app, "/api/live/pulls/files", files).await;
    assert_eq!(files.status, StatusCode::NOT_FOUND);
    let why: ApiError = files.json();
    assert!(why.message.starts_with("This is the sample day."));
}

#[tokio::test]
async fn a_real_project_never_shows_invented_pull_requests() {
    let (folder, kernel) = projects();
    let app = granted(kernel, folder.path()).await;
    let project = boot(&app).await.live.projects[0].project_id.clone();
    let asked = post(&app, "/api/live/pulls", json!({"project_id": project})).await;
    assert_eq!(asked.status, StatusCode::NOT_IMPLEMENTED);
}

#[tokio::test]
async fn the_sample_day_never_stands_beside_a_real_project() {
    let (_folder, kernel) = projects();
    let moment = "14:45".parse().unwrap();
    let refused = sample_app(kernel, Surface::Bundled(SURFACE), moment);
    let why = refused.err().unwrap().to_string();
    assert!(why.contains("never stands beside real projects"), "{why}");
}

use std::{fs, path::Path};

use serde_json::Value;

use super::{super::*, boot, granted, post, projects};

const LIST: &str = "/api/live/checkpoints";
const SAVE: &str = "/api/live/checkpoints/save";
const KEEP: &str = "/api/live/checkpoints/keep";
const PREVIEW: &str = "/api/live/checkpoints/preview";
const RESTORE: &str = "/api/live/checkpoints/restore";
const DISMISS: &str = "/api/live/checkpoints/dismiss";

async fn answer(app: &Router, path: &str, body: Value) -> Value {
    let answer = post(app, path, body).await;
    assert_eq!(answer.status, StatusCode::OK, "{path}");
    answer.json()
}

fn paths(list: &Value) -> Vec<&str> {
    let entries = list["entries"].as_array().unwrap().iter();
    entries.map(|e| e["path"].as_str().unwrap()).collect()
}

fn read(root: &Path, names: [&str; 4]) -> [Option<String>; 4] {
    names.map(|name| fs::read_to_string(root.join(name)).ok())
}

#[tokio::test]
async fn a_project_goes_back_and_the_way_there_can_be_undone() {
    let (tmp, kernel) = projects();
    let root = tmp.path().join("river");
    let write = |name: &str, text: &str| fs::write(root.join(name), text).unwrap();
    write(".env", "secret");
    write("main.rs", "first");
    write("notes.md", "first");
    let app = granted(kernel, tmp.path()).await;
    let id = &boot(&app).await.live.projects[0].project_id;
    let project = json!({"project_id":id});
    assert_eq!(answer(&app, LIST, project.clone()).await, json!([]));

    let saved = answer(&app, SAVE, project.clone()).await;
    assert_eq!(saved["covers"]["what"], "project");
    assert_eq!(saved["covers"]["files"], 3);
    assert_eq!(answer(&app, SAVE, project.clone()).await, saved);
    fs::remove_file(root.join(".env")).unwrap();
    write("main.rs", "second");
    write("notes.md", "second");
    write("new.rs", "second");

    let mut request = json!({"project_id":id, "to":saved["id"], "scope":"files"});
    let shown = post(&app, PREVIEW, request.clone()).await;
    assert_eq!(shown.status, StatusCode::OK);
    let shown = shown.json::<Value>();
    assert_eq!(paths(&shown["comes_back"]), [".env"]);
    assert_eq!(paths(&shown["changes_back"]), ["main.rs", "notes.md"]);
    assert_eq!(paths(&shown["goes_away"]), ["new.rs"]);
    assert!(!shown.to_string().contains("secret"));

    write("notes.md", "third");
    request["seen"] = shown["seen"].clone();
    let restored = answer(&app, RESTORE, request.clone()).await;
    assert_eq!(restored["files"], 3);
    let kept = json!([{"path":"notes.md", "why":"changed"}]);
    assert_eq!(restored["skipped"], kept);
    let names = [".env", "main.rs", "notes.md", "new.rs"];
    let text = |text: &str| Some(text.to_owned());
    let now = [text("secret"), text("first"), text("third"), None];
    assert_eq!(read(&root, names), now);

    request.as_object_mut().unwrap().remove("seen");
    request["to"] = restored["undo"].clone();
    let shown = answer(&app, PREVIEW, request.clone()).await;
    request["seen"] = shown["seen"].clone();
    let undone = answer(&app, RESTORE, request).await;
    assert_eq!(undone["skipped"], json!([]));
    let before = [None, text("second"), text("third"), text("second")];
    assert_eq!(read(&root, names), before);

    let all = answer(&app, LIST, project.clone()).await;
    let all = all.as_array().unwrap();
    let at = |id: &Value| all.iter().position(|one| one["id"] == *id).unwrap();
    assert!(at(&undone["undo"]) < at(&restored["undo"]));
    assert_eq!(at(&saved["id"]), all.len() - 1);
    assert!(all.iter().all(|one| one.get("interrupted").is_none()));
    let left = post(&app, DISMISS, project).await;
    assert_eq!(left.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn what_the_person_saves_stays_until_they_let_it_go() {
    let (tmp, kernel) = projects();
    let write = |text: &str| fs::write(tmp.path().join("river/file"), text).unwrap();
    write("first");
    let app = granted(kernel, tmp.path()).await;
    let project = json!({"project_id":boot(&app).await.live.projects[0].project_id});
    let saved = answer(&app, SAVE, project.clone()).await;
    assert_eq!(saved["by_hand"], json!(true));
    let lines = async || {
        let all = answer(&app, LIST, project.clone()).await;
        let about = |one: &Value| ["note", "by_hand", "by_look"].map(|what| one[what].clone());
        all.as_array()
            .unwrap()
            .iter()
            .map(about)
            .collect::<Vec<_>>()
    };
    let by_hand = |yes: bool| {
        [
            json!("Saved by you"),
            yes.then_some(true).into(),
            json!(null),
        ]
    };
    assert_eq!(lines().await, [by_hand(true)]);

    let mut request = project.clone();
    request["checkpoint"] = saved["id"].clone();
    request["keep"] = json!(false);
    let done = post(&app, KEEP, request).await;
    assert_eq!(done.status, StatusCode::NO_CONTENT);
    assert_eq!(lines().await, [by_hand(false)]);
    // Nothing changed, but they want one that stays.
    let again = answer(&app, SAVE, project.clone()).await;
    assert_ne!(again["id"], saved["id"]);
    assert_eq!(lines().await, [by_hand(true), by_hand(false)]);

    write("second");
    let mut request = project.clone();
    request["to"] = saved["id"].clone();
    request["scope"] = json!("files");
    answer(&app, PREVIEW, request).await;
    let look = json!(["When you looked at earlier versions", null, true]);
    assert_eq!(json!(lines().await[0]), look);
}

#[tokio::test]
async fn only_a_checkpoint_of_the_same_project_leads_back() {
    let (tmp, kernel) = projects();
    for name in ["river", "lake"] {
        fs::write(tmp.path().join(name).join("file"), name).unwrap();
    }
    let app = granted(kernel, tmp.path()).await;
    let live = boot(&app).await.live;
    let [river, lake] = [0, 1].map(|n| json!({"project_id":live.projects[n].project_id}));
    let own = answer(&app, SAVE, river.clone()).await["id"].clone();
    let other = answer(&app, SAVE, lake.clone()).await["id"].clone();
    let before = answer(&app, LIST, river.clone()).await;

    let ask = |to: &Value, seen: Option<&Value>| {
        let mut body = river.clone();
        body["to"] = to.clone();
        body["scope"] = json!("files");
        if let Some(seen) = seen {
            body["seen"] = seen.clone();
        }
        body
    };
    let keep = |id: &Value| {
        let mut body = river.clone();
        body["checkpoint"] = id.clone();
        body["keep"] = json!(true);
        body
    };
    let unknown = json!(own.as_str().unwrap().replace('-', "-9"));
    for wrong in [&other, &unknown, &json!("no such thing"), &json!("")] {
        for (path, body) in [
            (PREVIEW, ask(wrong, None)),
            (RESTORE, ask(wrong, Some(&own))),
            (RESTORE, ask(&own, Some(wrong))),
            (KEEP, keep(wrong)),
        ] {
            let refused = post(&app, path, body).await;
            assert_eq!(refused.status, StatusCode::NOT_FOUND, "{path} {wrong}");
        }
    }
    for (path, mut body) in [
        (LIST, river.clone()),
        (SAVE, river.clone()),
        (KEEP, keep(&own)),
        (PREVIEW, ask(&own, None)),
        (RESTORE, ask(&own, Some(&own))),
        (DISMISS, river.clone()),
    ] {
        body["more"] = json!(1);
        let refused = post(&app, path, body.clone()).await;
        assert_eq!(refused.status, StatusCode::UNPROCESSABLE_ENTITY, "{path}");
        body.as_object_mut().unwrap().remove("more");
        body["project_id"] = json!("unknown");
        let refused = post(&app, path, body).await;
        assert_eq!(refused.status, StatusCode::GONE, "{path}");
    }
    assert_eq!(answer(&app, LIST, river).await, before);
    let theirs = answer(&app, LIST, lake).await;
    assert_eq!(theirs.as_array().unwrap().len(), 1);
}

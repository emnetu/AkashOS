use std::{fs, path::Path};

use akash_kernel::{LinuxKernel, SharedKernel};
use akash_proto::{Deed, Glance, Spot, World};
use serde_json::Value;

use super::*;

mod checkpoints;
#[cfg(target_os = "linux")]
mod isolated;

const ORIGIN: &str = "http://127.0.0.1:7777";
const OPEN: &str = "/api/live/terminal/open";
#[cfg(windows)]
pub(super) const WINDOWS_UNAVAILABLE: &str =
    "AkashOS can only tell with Docker. Task Manager shows it: Ctrl Shift Esc.";

pub(super) fn request(path: &str, body: Value) -> Request<Body> {
    Request::post(path)
        .header("host", "127.0.0.1:7777")
        .header("origin", ORIGIN)
        .header("sec-fetch-site", "same-origin")
        .header("sec-fetch-dest", "empty")
        .header("content-type", "application/json")
        .body(body.to_string().into())
        .unwrap()
}

pub(super) async fn post(app: &Router, path: &str, body: Value) -> Answer {
    send(app, request(path, body)).await
}

async fn next_file_change(app: &Router, watch: Value) -> Value {
    use futures_util::StreamExt;
    use tokio::time::{Duration, timeout};

    let req = request("/api/stream", json!({"files":[watch]}));
    let response = app.clone().oneshot(req).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let mut events = response.into_body().into_data_stream();
    let first = timeout(Duration::from_secs(20), events.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let event: Value = serde_json::from_slice(&first).unwrap();
    assert_eq!(event["source"], "file");
    assert_eq!(event["kind"], "changed");
    assert!(event.get("text").is_none());
    event
}

pub(super) async fn boot(app: &Router) -> Boot {
    call(app, Method::GET, "/api/boot", "").await.json()
}

pub(super) async fn granted(kernel: SharedKernel, root: &Path) -> Router {
    let router = app(kernel, Surface::Bundled(SURFACE)).unwrap();
    window::opened(router, &window::launcher(&root.join("keys"))).await
}

pub(super) fn projects() -> (tempfile::TempDir, SharedKernel) {
    let tmp = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = tmp.path();
    let mut kernel = LinuxKernel::new(root.join("data"), root.join("keys"), "127.0.0.1:0").unwrap();
    for name in ["river", "lake"] {
        let dir = root.join(name);
        fs::create_dir(&dir).unwrap();
        kernel = kernel.with_project(dir).unwrap();
    }
    (tmp, Arc::new(kernel))
}

#[tokio::test]
async fn live_calls_require_a_direct_same_origin_json_post() {
    let app = service().await;
    let body = json!({"project_id":"unknown","size":{"cols":80,"rows":24}});
    for (header, value) in [
        ("origin", "http://127.0.0.1:7778"),
        ("origin", "null"),
        ("host", "other.example:7777"),
        ("x-forwarded-host", "127.0.0.1:7777"),
        ("sec-fetch-site", "cross-site"),
        ("sec-fetch-site", "same-site"),
        ("sec-fetch-dest", "iframe"),
    ] {
        let mut req = request(OPEN, body.clone());
        req.headers_mut().insert(header, value.parse().unwrap());
        let denied = send(&app, req).await;
        assert_eq!(denied.status, StatusCode::FORBIDDEN);
        assert!(!denied.headers.contains_key("access-control-allow-origin"));
    }
    let no_origin = call(&app, Method::POST, OPEN, &body.to_string()).await;
    assert_eq!(no_origin.status, StatusCode::FORBIDDEN);
    for method in [Method::GET, Method::OPTIONS] {
        let mut req = request(OPEN, body.clone());
        *req.method_mut() = method;
        assert_eq!(send(&app, req).await.status, StatusCode::FORBIDDEN);
    }
    let mut form = request(OPEN, body.clone());
    form.headers_mut()
        .insert("content-type", "text/plain".parse().unwrap());
    assert_eq!(
        send(&app, form).await.status,
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );
    assert_eq!(post(&app, OPEN, body).await.status, StatusCode::GONE);
    assert_eq!(boot(&app).await.live, Default::default());
}

#[tokio::test]
async fn startup_grants_are_opaque_and_do_not_fall_back_to_a_host_shell() {
    let (tmp, kernel) = projects();
    assert!(app(kernel.clone(), Surface::Folder).is_err());
    let app = granted(kernel.clone(), tmp.path()).await;
    let live = boot(&app).await.live;
    let [first, second] = live.projects.as_slice() else {
        panic!()
    };
    assert_eq!(
        (first.name.as_str(), second.name.as_str()),
        ("river", "lake")
    );
    assert_ne!(first.project_id, second.project_id);
    assert!(
        !serde_json::to_string(&live)
            .unwrap()
            .contains(tmp.path().file_name().unwrap().to_str().unwrap())
    );
    let mut body = json!({"project_id":first.project_id, "size":{"cols":80,"rows":24}});
    let unavailable = post(&app, OPEN, body.clone()).await;
    assert_eq!(unavailable.status, StatusCode::SERVICE_UNAVAILABLE);
    for field in ["command", "input", "program", "path"] {
        body[field] = json!("not for execution");
        let denied = post(&app, OPEN, body.clone()).await;
        assert_eq!(denied.status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(!denied.json::<ApiError>().message.contains("execution"));
        body.as_object_mut().unwrap().remove(field);
    }
    assert_eq!(boot(&app).await.live, live);
    drop(app);
    let restarted = granted(kernel, tmp.path()).await;
    assert_eq!(post(&restarted, OPEN, body).await.status, StatusCode::GONE);
}

#[tokio::test]
async fn edit_and_watch_are_bound_to_the_granted_file_and_reject_stale_saves() {
    use akash_proto::{ProjectEntry, ProjectFile};
    use tokio::time::{Duration, sleep};
    let (tmp, kernel) = projects();
    let path = tmp.path().join("river").join("main.rs");
    let other = tmp.path().join("lake").join("main.rs");
    fs::write(&path, "first").unwrap();
    fs::write(&other, "first").unwrap();
    fs::write(tmp.path().join("river").join(".env"), "").unwrap();
    let app = granted(kernel, tmp.path()).await;
    let live = boot(&app).await.live;
    let river = &live.projects[0].project_id;
    let lake = &live.projects[1].project_id;
    let listing = post(
        &app,
        "/api/live/list",
        json!({"project_id":river,"path":""}),
    )
    .await;
    let entries = listing.json::<Vec<ProjectEntry>>();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].name, ".env");
    assert!(entries[0].private && !entries[0].blocked);
    assert_eq!(entries[1].name, "main.rs");
    assert!(!entries[1].private && !entries[1].directory);
    assert_eq!(entries[1].size, Some(5));
    assert_eq!(entries[1].changed, None);
    let mut private = json!({"project_id":river,"path":".env"});
    assert_eq!(
        post(&app, "/api/live/read", private.clone()).await.status,
        StatusCode::FORBIDDEN
    );
    private["allow_private"] = json!(true);
    assert_eq!(
        post(&app, "/api/live/read", private).await.status,
        StatusCode::OK
    );
    let file = json!({"project_id":river,"path":"main.rs"});
    let first = post(&app, "/api/live/read", file.clone())
        .await
        .json::<ProjectFile>();
    assert_eq!(first.text, "first");
    let save = |id: &akash_proto::ProjectId, revision: &str| json!({"project_id":id,"path":"main.rs","revision":revision,"text":"saved"});
    let wrong_grant = post(&app, "/api/live/save", save(lake, &first.revision)).await;
    assert_eq!(wrong_grant.status, StatusCode::CONFLICT);
    let mut watch = file.clone();
    watch["revision"] = json!(first.revision);
    let edit = async {
        sleep(Duration::from_millis(50)).await;
        fs::write(&path, "other").unwrap();
    };
    let (event, ()) = tokio::join!(next_file_change(&app, watch), edit);
    let changed = post(&app, "/api/live/read", file.clone())
        .await
        .json::<ProjectFile>();
    assert_eq!(event["revision"], changed.revision);
    assert_eq!(changed.text, "other");
    let stale = post(&app, "/api/live/save", save(river, &first.revision)).await;
    assert_eq!(stale.status, StatusCode::CONFLICT);
    let conflict = stale.json::<akash_proto::SaveConflict>();
    assert_eq!(conflict.current.text, "other");
    assert_eq!(conflict.current.revision, changed.revision);
    assert_eq!(conflict.proposed, "saved");
    assert_eq!(fs::read(&path).unwrap(), b"other");
    let saved = post(&app, "/api/live/save", save(river, &changed.revision)).await;
    let read = post(&app, "/api/live/read", file).await;
    assert_eq!(saved.body, read.body);
    assert_eq!(fs::read(&path).unwrap(), b"saved");
    assert_eq!(fs::read(&other).unwrap(), b"first");
}

#[tokio::test]
async fn code_about_secrets_opens_like_any_other_and_what_git_leaves_out_is_asked_for() {
    let (tmp, kernel) = projects();
    let root = tmp.path().join("river");
    fs::write(root.join(".gitignore"), "/secrets/\nlocal_*\n").unwrap();
    for path in [
        "src/token.rs",
        "local_secrets.py",
        "secrets/mail.txt",
        ".npmrc",
    ] {
        fs::create_dir_all(root.join(path).parent().unwrap()).unwrap();
        fs::write(root.join(path), "first").unwrap();
    }
    let app = granted(kernel, tmp.path()).await;
    let id = &boot(&app).await.live.projects[0].project_id;
    let list = json!({"project_id":id, "path":""});
    let entries = post(&app, "/api/live/list", list).await;
    let private = entries.json::<Vec<akash_proto::ProjectEntry>>();
    let private = private.iter().filter(|entry| entry.private);
    assert_eq!(
        private.map(|entry| &*entry.name).collect::<Vec<_>>(),
        [".npmrc", "local_secrets.py"]
    );
    let read = |path: &str, allow_private: bool| {
        let file = json!({"project_id":id, "path":path, "allow_private":allow_private});
        post(&app, "/api/live/read", file)
    };
    for path in ["local_secrets.py", "secrets/mail.txt", ".npmrc"] {
        assert_eq!(read(path, false).await.status, StatusCode::FORBIDDEN);
        assert_eq!(read(path, true).await.status, StatusCode::OK);
    }
    let open = read("src/token.rs", false).await;
    assert_eq!(open.status, StatusCode::OK);

    // Git is told to leave it out while it is open. Nobody loses what they typed.
    fs::write(root.join(".gitignore"), "token.rs\n").unwrap();
    let mut file = json!({"project_id":id, "path":"src/token.rs", "text":"second"});
    file["revision"] = open.json::<Value>()["revision"].clone();
    let saved = post(&app, "/api/live/save", file.clone()).await;
    assert_eq!(saved.status, StatusCode::OK);
    file.as_object_mut().unwrap().remove("text");
    let event = next_file_change(&app, file).await;
    assert_eq!(event["revision"], saved.json::<Value>()["revision"]);
}

#[tokio::test]
async fn file_streams_reject_duplicate_or_private_cursors_and_end_stale_grants_alone() {
    let (tmp, kernel) = projects();
    let app = granted(kernel, tmp.path()).await;
    let project = &boot(&app).await.live.projects[0].project_id;
    let file = json!({"project_id":project,"path":"book","revision":"0".repeat(64)});
    let duplicates = post(&app, "/api/stream", json!({"files":[file, file]})).await;
    assert_eq!(duplicates.status, StatusCode::UNPROCESSABLE_ENTITY);
    let mut private = file.clone();
    private["path"] = json!(".env");
    let refused = post(&app, "/api/stream", json!({"files":[private]})).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    let mut gone = file;
    gone["project_id"] = json!("missing");
    let mixed = post(
        &app,
        "/api/stream",
        json!({
            "terminals":[{"session_id":"missing"}], "files":[gone]
        }),
    )
    .await;
    let events = std::str::from_utf8(&mixed.body)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 2);
    assert!(
        events
            .iter()
            .any(|e| e["source"] == "terminal" && e["type"] == "ended")
    );
    assert!(
        events
            .iter()
            .any(|e| e["source"] == "file" && e["kind"] == "ended")
    );
}

#[tokio::test]
async fn saves_keep_terminators_and_undo_only_the_revision_the_person_saw() {
    let (tmp, kernel) = projects();
    let root = tmp.path().join("river");
    let app = granted(kernel, tmp.path()).await;
    let id = &boot(&app).await.live.projects[0].project_id;
    for (path, before, proposed, keep, after) in [
        (
            "no-final",
            "one\r\ntwo",
            "changed\ntwo",
            false,
            "changed\r\ntwo",
        ),
        ("enter", "one\r\ntwo", "one\ntwo\n", false, "one\r\ntwo\r\n"),
        ("backspace", "first\n", "first", false, "first"),
        ("lf", "first\n", "two\r\nthree", false, "two\nthree"),
        ("keep-final", "one\r\n", "two", true, "two\r\n"),
        (
            "keep-none",
            "one\r\ntwo",
            "one\nthree\n",
            true,
            "one\r\nthree",
        ),
        (
            "mixed",
            "a\r\nb\nc\r\n",
            "a\nnew\nb\nc\n",
            false,
            "a\r\nnew\r\nb\nc\r\n",
        ),
        (
            "mixed-end",
            "a\r\nb\nc",
            "a\nb\nc\n",
            false,
            "a\r\nb\nc\r\n",
        ),
        (".env.example", "example", "sample", false, "sample"),
    ] {
        fs::write(root.join(path), before).unwrap();
        let mut request =
            json!({"project_id":id, "path":path,"allow_private":path.starts_with('.')});
        let read = post(&app, "/api/live/read", request.clone())
            .await
            .json::<Value>();
        request["revision"] = read["revision"].clone();
        let mut save = request.clone();
        save["text"] = json!(proposed);
        save["keep_final_newline"] = json!(keep);
        let saved = post(&app, "/api/live/save", save).await.json::<Value>();
        assert_eq!(saved["text"], after);
        assert_eq!(fs::read_to_string(root.join(path)).unwrap(), after);
        assert_eq!(
            post(&app, "/api/live/undo", request.clone()).await.status,
            StatusCode::CONFLICT
        );
        request["revision"] = saved["revision"].clone();
        if path.starts_with('.') {
            let mut denied = request.clone();
            denied["allow_private"] = json!(false);
            assert_eq!(
                post(&app, "/api/live/undo", denied).await.status,
                StatusCode::FORBIDDEN
            );
        }
        let restored = post(&app, "/api/live/undo", request).await.json::<Value>();
        assert_eq!(restored, read);
        assert_eq!(fs::read_to_string(root.join(path)).unwrap(), before);
    }
}

#[tokio::test]
async fn a_failed_checkpoint_blocks_the_save_and_undo_survives_a_new_grant() {
    let (tmp, kernel) = projects();
    let path = tmp.path().join("river").join("file");
    fs::write(&path, "before").unwrap();
    let app = granted(kernel.clone(), tmp.path()).await;
    let first = &boot(&app).await.live.projects[0];
    let file = json!({"project_id":first.project_id, "path":"file"});
    let read = post(&app, "/api/live/read", file).await.json::<Value>();
    let save = json!({"project_id":first.project_id, "path":"file", "revision":read["revision"], "text":"after"});
    let busy = kernel
        .volume(&format!("checkpoints-{}", first.place.0))
        .unwrap();
    let refused = post(&app, "/api/live/save", save.clone()).await;
    assert_eq!(refused.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(fs::read(&path).unwrap(), b"before");
    drop(busy);
    let (a, b) = tokio::join!(
        post(&app, "/api/live/save", save.clone()),
        post(&app, "/api/live/save", save),
    );
    let (winner, stale) = if a.status == StatusCode::OK {
        (a, b)
    } else {
        (b, a)
    };
    assert_eq!(winner.status, StatusCode::OK);
    assert_eq!(stale.status, StatusCode::CONFLICT);
    let saved = winner.json::<Value>();
    assert_eq!(saved["text"], "after");
    drop(app);

    let restarted = granted(kernel, tmp.path()).await;
    let new = &boot(&restarted).await.live.projects[0];
    assert_ne!(new.project_id, first.project_id);
    let mut file = json!({"project_id":new.project_id, "path":"file"});
    let now = post(&restarted, "/api/live/read", file.clone())
        .await
        .json::<Value>();
    assert_ne!(now["revision"], saved["revision"]);
    file["revision"] = now["revision"].clone();
    let undone = post(&restarted, "/api/live/undo", file)
        .await
        .json::<Value>();
    assert_eq!(undone["text"], "before");
    assert_eq!(fs::read(path).unwrap(), b"before");
}

#[tokio::test]
async fn edits_require_file_revisions_and_never_merge_or_replace_directories() {
    let (tmp, kernel) = projects();
    let root = tmp.path().join("river");
    let app = granted(kernel.clone(), tmp.path()).await;
    let id = &boot(&app).await.live.projects[0].project_id;
    let folder = json!({"project_id":id,"path":"src","directory":true});
    assert_eq!(
        post(&app, "/api/live/create", folder.clone()).await.status,
        StatusCode::NO_CONTENT
    );
    let make = json!({"project_id":id,"path":"src/new","text":"first"});
    let created = post(&app, "/api/live/create", make.clone())
        .await
        .json::<Value>();
    assert_eq!(
        post(&app, "/api/live/create", make).await.status,
        StatusCode::CONFLICT
    );
    let nonempty = post(&app, "/api/live/delete", folder.clone()).await;
    assert_eq!(nonempty.status, StatusCode::CONFLICT);
    assert!(nonempty.json::<ApiError>().message.contains("empty"));
    let mut rename = json!({"project_id":id,"path":"src/new","to":"src/moved"});
    assert_eq!(
        post(&app, "/api/live/rename", rename.clone()).await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    rename["revision"] = created["revision"].clone();
    let moved = post(&app, "/api/live/rename", rename).await.json::<Value>();
    assert_ne!(created["revision"], moved["revision"]);
    let mut delete = json!({"project_id":id,"path":"src/moved","revision":created["revision"]});
    assert_eq!(
        post(&app, "/api/live/delete", delete.clone()).await.status,
        StatusCode::CONFLICT
    );
    assert_eq!(fs::read(root.join("src/moved")).unwrap(), b"first");
    delete["revision"] = moved["revision"].clone();
    let mut invalid = delete.clone();
    invalid["recursive"] = json!(true);
    assert_eq!(
        post(&app, "/api/live/delete", invalid).await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        post(&app, "/api/live/delete", delete).await.status,
        StatusCode::NO_CONTENT
    );
    let mut rename = folder;
    rename["to"] = json!("renamed");
    assert_eq!(
        post(&app, "/api/live/rename", rename).await.status,
        StatusCode::NO_CONTENT
    );
    let delete = json!({"project_id":id,"path":"renamed","directory":true});
    assert_eq!(
        post(&app, "/api/live/delete", delete).await.status,
        StatusCode::NO_CONTENT
    );
    assert!(fs::read_dir(root).unwrap().next().is_none());
    drop(app);
    let kept = akash_live::Workspace::new(kernel.clone())
        .unwrap()
        .checkpoints();
    let saved = kept.list(&*kernel.projects()[0]).unwrap();
    let prior = kept.version(&saved[0].id, "src/moved").unwrap().unwrap();
    assert_eq!(prior.data, b"first");
}

#[tokio::test]
async fn deleting_contents_requires_consent_and_a_checkpoint_covering_the_entire_folder() {
    let (tmp, kernel) = projects();
    let root = tmp.path().join("river");
    let src = root.join("src");
    let project = &*kernel.projects()[0];
    project.create("src/tools/run", b"run", true).unwrap();
    fs::create_dir(src.join("empty")).unwrap();
    fs::create_dir(src.join("node_modules")).unwrap();
    fs::write(src.join("image"), [0, 255]).unwrap();
    fs::write(src.join(".env.example"), "sample").unwrap();
    let app = granted(kernel.clone(), tmp.path()).await;
    let id = &boot(&app).await.live.projects[0].project_id;
    let delete = |allow_private: bool| {
        post(
            &app,
            "/api/live/delete",
            json!({"project_id":id, "path":"src", "directory":true,
                   "recursive":true, "allow_private":allow_private}),
        )
    };
    assert_eq!(delete(false).await.status, StatusCode::FORBIDDEN);
    let busy = kernel
        .volume(&format!("checkpoints-{}", project.identity()))
        .unwrap();
    assert_eq!(delete(true).await.status, StatusCode::INTERNAL_SERVER_ERROR);
    drop(busy);
    let skipped = delete(true).await;
    assert_eq!(skipped.status, StatusCode::CONFLICT);
    assert!(skipped.json::<ApiError>().message.contains("checkpoint"));
    assert_eq!(fs::read(src.join("tools/run")).unwrap(), b"run");
    assert!(src.join("empty").is_dir());
    assert_eq!(fs::read(src.join("image")).unwrap(), [0, 255]);

    fs::rename(src.join("node_modules"), root.join("node_modules")).unwrap();
    assert_eq!(delete(true).await.status, StatusCode::NO_CONTENT);
    assert!(!src.exists());
    assert!(root.join("node_modules").is_dir());
    drop(app);
    let kept = akash_live::Workspace::new(kernel.clone())
        .unwrap()
        .checkpoints();
    let saved = kept.list(project).unwrap();
    assert!(matches!(
        saved[0].covers,
        akash_proto::Covers::Project { .. }
    ));
    let prior = |path| kept.version(&saved[0].id, path).unwrap().unwrap();
    assert_eq!(prior("src/image").data, [0, 255]);
    assert_eq!(prior("src/.env.example").data, b"sample");
    assert_eq!(prior("src/tools/run").executable, cfg!(unix));
}

#[tokio::test]
async fn the_editor_rejects_paths_outside_the_grant_binary_files_and_large_files() {
    let (tmp, kernel) = projects();
    let root = tmp.path().join("river");
    fs::write(root.join("zero"), b"zero\0").unwrap();
    fs::write(root.join("binary"), [0xff]).unwrap();
    fs::write(root.join("large"), vec![b'a'; 256 * 1024 + 1]).unwrap();
    let app = granted(kernel, tmp.path()).await;
    let id = &boot(&app).await.live.projects[0].project_id;
    for (name, status) in [
        ("zero", 422),
        ("binary", 422),
        ("large", 413),
        (".git/config", 403),
        ("../lake/item", 403),
        ("/keys", 403),
        ("file:stream", 403),
        ("gone", 404),
    ] {
        let answer = post(
            &app,
            "/api/live/read",
            json!({"project_id":id, "path":name}),
        )
        .await;
        assert_eq!(answer.status.as_u16(), status, "{name}");
        assert_eq!(answer.header("cache-control"), "no-store");
        let message = answer.json::<ApiError>().message;
        match name {
            "zero" => assert!(message.contains("binary")),
            "binary" => assert!(message.contains("UTF-8")),
            "large" => assert!(message.contains("256 KiB")),
            _ => {}
        }
    }
    let missing = post(
        &app,
        "/api/live/list",
        json!({"project_id":"gone", "path":""}),
    )
    .await;
    assert_eq!(missing.status, StatusCode::GONE);
}

#[tokio::test]
async fn search_handles_path_typos_nested_ignores_and_unicode_without_reading_private_text() {
    let (tmp, kernel) = projects();
    let dir = tmp.path().join("river");
    fs::create_dir(dir.join(".git")).unwrap();
    fs::create_dir(dir.join("sources")).unwrap();
    fs::write(dir.join(".gitignore"), "*.log\n!public.log\n").unwrap();
    fs::write(dir.join("sources/.gitignore"), "/hidden\n").unwrap();
    for name in [
        ".env",
        ".git/config",
        "sources/hidden",
        "private.log",
        "public.log",
    ] {
        fs::write(dir.join(name), "match.42").unwrap();
    }
    fs::write(
        dir.join("sources/renderer.rs"),
        "first\r\n\u{1f34a} match.42 and MATCH.42 here\r\n",
    )
    .unwrap();
    let app = granted(kernel, tmp.path()).await;
    let id = &boot(&app).await.live.projects[0].project_id;
    let search = |kind: &str, query: &str, include: bool| {
        post(
            &app,
            "/api/live/search",
            json!({"project_id":id,"kind":kind,"query":query,"include_ignored":include}),
        )
    };
    // A page ends early once something was found, so a busy computer needs several.
    let found = async |kind: &str, query: &str, include: bool| {
        let mut page = search(kind, query, include).await.json::<Value>();
        let mut hits = Vec::new();
        loop {
            hits.append(page["matches"].as_array_mut().unwrap());
            if page["cursor"].is_null() {
                return hits;
            }
            let more = json!({"project_id":id,"cursor":page["cursor"]});
            page = post(&app, "/api/live/search/more", more).await.json();
        }
    };
    let names = found("name", "srcs/rendrer.rs", false).await;
    assert_eq!(names[0]["path"], "sources/renderer.rs");
    assert_eq!(
        names[0]["positions"],
        json!([0, 3, 4, 6, 7, 8, 9, 10, 11, 13, 14, 15, 16, 17, 18])
    );
    let names = found("name", "renedrer.rs", false).await;
    assert_eq!(names[0]["path"], "sources/renderer.rs");
    let hits = found("text", "match.42", false).await;
    assert_eq!(hits.len(), 3);
    assert_eq!(hits[0]["path"], "public.log");
    assert_eq!(hits[1]["line"], 2);
    assert_eq!(hits[1]["column"], 3);
    assert_eq!(hits[2]["column"], 16);
    assert_eq!(hits[2]["snippet"], "\u{1f34a} match.42 and MATCH.42 here");
    assert_eq!(hits[2]["highlight"], json!({"start":15,"end":23}));
    assert_eq!(found("regex", r"match\.\d+", true).await.len(), 5);
    assert_eq!(
        search("regex", "[", true).await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[tokio::test]
async fn a_new_project_search_invalidates_even_a_partially_consumed_page() {
    let (tmp, kernel) = projects();
    fs::write(tmp.path().join("river/many"), "word ".repeat(180)).unwrap();
    let app = granted(kernel, tmp.path()).await;
    let id = &boot(&app).await.live.projects[0].project_id;
    let first = post(
        &app,
        "/api/live/search",
        json!({"project_id":id,"kind":"text","query":"word"}),
    )
    .await
    .json::<Value>();
    let more = |cursor: &Value| {
        post(
            &app,
            "/api/live/search/more",
            json!({"project_id":id,"cursor":cursor}),
        )
    };
    assert_eq!(first["matches"][0]["column"], 1);
    let last = first["matches"].as_array().unwrap().last().unwrap();
    let second = more(&first["cursor"]).await.json::<Value>();
    assert_eq!(
        second["matches"][0]["column"],
        last["column"].as_u64().unwrap() + 5
    );
    assert_eq!(more(&first["cursor"]).await.status, StatusCode::CONFLICT);
    assert_eq!(
        post(
            &app,
            "/api/live/search",
            json!({"project_id":id,"kind":"name","query":"many"})
        )
        .await
        .status,
        StatusCode::OK
    );
    assert_eq!(more(&second["cursor"]).await.status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn repository_inspection_is_local_to_one_id_even_for_a_new_branch() {
    let (tmp, kernel) = projects();
    let git = tmp.path().join("river").join(".git");
    fs::create_dir(&git).unwrap();
    fs::write(git.join("HEAD"), "ref: refs/heads/trunk\n").unwrap();
    fs::write(tmp.path().join("river").join("new.rs"), "hello").unwrap();
    let app = granted(kernel, tmp.path()).await;
    let projects = boot(&app).await.live.projects;
    let inspect = |i: usize| {
        post(
            &app,
            "/api/live/repository",
            json!({"project_id": projects[i].project_id}),
        )
    };
    let snapshot = inspect(0).await.json::<akash_proto::Repository>();
    assert_eq!(snapshot.branch.as_deref(), Some("trunk"));
    assert_eq!(snapshot.changes[0].path, "new.rs");
    let project = json!({"project_id":projects[0].project_id});
    let branches = post(&app, "/api/live/branches", project.clone())
        .await
        .json::<akash_proto::BranchList>();
    assert_eq!(branches.current.as_deref(), Some("trunk"));
    assert!(branches.branches.is_empty());
    let history = post(&app, "/api/live/history", project)
        .await
        .json::<akash_proto::HistoryPage>();
    assert!(history.commits.is_empty() && history.next.is_none());
    assert_eq!(
        post(
            &app,
            "/api/live/history",
            json!({"project_id":projects[0].project_id, "line":1})
        )
        .await
        .status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let listing = post(
        &app,
        "/api/live/list",
        json!({"project_id":projects[0].project_id,"path":""}),
    )
    .await
    .json::<Value>();
    assert_eq!(listing[0]["name"], ".git");
    assert_eq!(listing[0]["blocked"], true);
    assert_eq!(listing[1]["changed"], true);
    assert_eq!(inspect(1).await.status, StatusCode::NOT_FOUND);
    let extra = json!({"project_id": projects[0].project_id, "path":"../lake"});
    assert_eq!(
        post(&app, "/api/live/repository", extra).await.status,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[tokio::test]
async fn a_restored_reference_and_every_call_on_an_ended_session_are_inert() {
    let app = service().await;
    let pin = json!({"id":"shell","x":1.0,"y":2.0,"width":640.0,"height":360.0,"z":1,
        "live":{"kind":"terminal","session_id":"gone"}});
    let saved = call(&app, Method::PUT, "/api/canvas/shell", &pin.to_string()).await;
    assert_eq!(saved.status, StatusCode::OK);
    for (action, body) in [
        ("input", json!({"session_id":"gone","input":"x"})),
        (
            "resize",
            json!({"session_id":"gone","size":{"cols":100,"rows":30}}),
        ),
        ("close", json!({"session_id":"gone"})),
    ] {
        let answer = post(&app, &format!("/api/live/terminal/{action}"), body).await;
        assert_eq!(answer.status, StatusCode::GONE);
        assert!(answer.json::<ApiError>().message.contains("ended"));
    }
    let restored = boot(&app).await;
    assert_eq!(serde_json::to_value(&restored.canvas[0]).unwrap(), pin);
    assert!(restored.live.terminals.is_empty());
}

#[tokio::test]
async fn the_window_stream_requires_a_direct_post_and_ends_stale_cursors_independently() {
    let app = service().await;
    let path = "/api/stream";
    let body = json!({"terminals":[{"session_id":"gone","after":55},{"session_id":"other"}]});
    let no_origin = call(&app, Method::POST, path, &body.to_string()).await;
    assert_eq!(no_origin.status, StatusCode::FORBIDDEN);
    let mut proxy = request(path, body.clone());
    proxy
        .headers_mut()
        .insert("x-forwarded-host", "127.0.0.1:7777".parse().unwrap());
    assert_eq!(send(&app, proxy).await.status, StatusCode::FORBIDDEN);
    let answer = post(&app, path, body).await;
    assert_eq!(answer.status, StatusCode::OK);
    assert_eq!(answer.header("content-type"), "application/x-ndjson");
    let mut ids = std::str::from_utf8(&answer.body)
        .unwrap()
        .lines()
        .map(|line| {
            let event: Value = serde_json::from_str(line).unwrap();
            assert_eq!(event["source"], "terminal");
            assert_eq!(event["type"], "ended");
            event["session_id"].as_str().unwrap().to_owned()
        })
        .collect::<Vec<_>>();
    ids.sort();
    assert_eq!(ids, ["gone", "other"]);
    for invalid in [
        json!({}),
        json!({"machine":false}),
        json!({"machine":"yes"}),
        json!({"terminals":[{"session_id":"a"},{"session_id":"a"}]}),
        json!({"terminals":[{"session_id":"a","command":"no"}]}),
    ] {
        assert_eq!(
            post(&app, path, invalid).await.status,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
}

#[tokio::test]
async fn machine_readings_can_stand_alone_or_share_the_window_stream() {
    use akash_proto::{FileState, StreamEvent, TerminalOutput};
    use futures_util::StreamExt;
    use tokio::time::{Duration, timeout};

    let app = service().await;
    let path = "/api/stream";
    let only = post(&app, path, json!({"machine":true})).await;
    assert_eq!(only.status, StatusCode::OK);
    assert_eq!(only.header("content-type"), "application/x-ndjson");
    assert_eq!(only.header("cache-control"), "no-store");
    let event = only.json::<Value>();
    assert_eq!(event["source"], "machine");
    assert_eq!(event["current"], json!({"scope":"unavailable","at_ms":NOW}));
    assert_eq!(event["workloads"], json!([]));
    #[cfg(windows)]
    assert_eq!(event["why_slow"], WINDOWS_UNAVAILABLE);
    #[cfg(not(windows))]
    assert!(
        event["why_slow"]
            .as_str()
            .unwrap()
            .contains("not available")
    );

    let mixed = request(
        path,
        json!({
            "machine": true,
            "world": true,
            "checkpoints": true,
            "runs": {"after": 0},
            "terminals": [{"session_id": "gone"}],
            "files": [{"project_id":"missing", "path":"book", "revision":"0".repeat(64)}]
        }),
    );
    let response = app.oneshot(mixed).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let first = response
        .into_body()
        .into_data_stream()
        .take(6)
        .map(|line| serde_json::from_slice::<StreamEvent>(&line.unwrap()).unwrap())
        .collect::<Vec<_>>();
    let lines = timeout(Duration::from_secs(5), first).await.unwrap();
    assert!(lines.iter().any(|line| matches!(line, StreamEvent::World)));
    assert!(lines.iter().any(|line| matches!(line,
        StreamEvent::Checkpoints { works, trouble } if works.is_empty() && trouble.is_empty()
    )));
    assert!(
        lines
            .iter()
            .any(|line| matches!(line, StreamEvent::Runs(_)))
    );
    assert!(
        lines
            .iter()
            .any(|line| matches!(line, StreamEvent::Machine { .. }))
    );
    assert!(lines.iter().any(|line| matches!(line,
        StreamEvent::Terminal { event, .. } if matches!(event.event, TerminalOutput::Ended)
    )));
    assert!(lines.iter().any(|line| matches!(line,
        StreamEvent::File { event } if event.state == FileState::Ended
    )));
}

#[tokio::test]
async fn a_place_stays_where_it_was_put() {
    let tmp = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("river")).unwrap();
    fs::create_dir(root.join("lake")).unwrap();
    let start = async |folders: &[&str]| {
        let mut kernel =
            LinuxKernel::new(root.join("data"), root.join("keys"), "127.0.0.1:0").unwrap();
        for name in folders {
            kernel = kernel.with_project(root.join(name)).unwrap();
        }
        granted(Arc::new(kernel), root).await
    };
    let world =
        async |app: &Router| -> World { call(app, Method::GET, "/api/world", "").await.json() };

    let app = start(&["river", "lake"]).await;
    let first = world(&app).await;
    assert_eq!(first.places[1].name, "river");
    assert!(first.places.iter().all(|p| p.spot.is_none()));
    let river = format!("/api/world/place/{}", first.places[1].id.0);
    let put = async |path: String, body: Value| {
        call(&app, Method::PUT, &path, &body.to_string())
            .await
            .status
    };
    let view = json!({"x": 1.0, "y": 2.0, "zoom": 0.5});
    assert_eq!(
        put(format!("{river}/spot"), json!({"x": 40.0, "y": -7.5})).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        put("/api/world/view".into(), view.clone()).await,
        StatusCode::NO_CONTENT
    );
    for (path, body, status) in [
        (
            format!("{river}/spot"),
            json!({"x": 1e300, "y": 0.0}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            "/api/world/view".into(),
            json!({"x": 0.0, "y": 0.0, "zoom": 0.0}),
            StatusCode::UNPROCESSABLE_ENTITY,
        ),
        (
            "/api/world/place/unknown/spot".into(),
            json!({"x": 0.0, "y": 0.0}),
            StatusCode::NOT_FOUND,
        ),
    ] {
        assert_eq!(put(path, body).await, status);
    }
    let open = call(&app, Method::DELETE, &river, "").await;
    assert_eq!(open.status, StatusCode::CONFLICT);
    drop(app);

    let app = start(&["river"]).await;
    let again = world(&app).await;
    let [lake, river] = again.places.as_slice() else {
        panic!("{again:?}")
    };
    assert_eq!(river.id, first.places[1].id);
    assert_ne!(river.project, first.places[1].project);
    assert_eq!(river.spot, Some(Spot { x: 40.0, y: -7.5 }));
    assert_eq!(serde_json::to_value(again.view).unwrap(), view);
    assert_eq!((lake.project.as_ref(), lake.spot), (None, None));

    let forgotten = format!("/api/world/place/{}", lake.id.0);
    let answer = call(&app, Method::DELETE, &forgotten, "").await;
    assert_eq!(answer.status, StatusCode::NO_CONTENT);
    assert_eq!(world(&app).await.places.len(), 1);
    assert!(root.join("lake").is_dir());
}

#[tokio::test]
async fn two_places_with_the_same_name_say_where_they_lie() {
    let tmp = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = tmp.path();
    for folder in ["home/app", "work/app", "work/river"] {
        fs::create_dir_all(root.join(folder)).unwrap();
    }
    let told = async |folders: &[&str]| {
        let mut kernel =
            LinuxKernel::new(root.join("data"), root.join("keys"), "127.0.0.1:0").unwrap();
        for name in folders {
            kernel = kernel.with_project(root.join(name)).unwrap();
        }
        let app = granted(Arc::new(kernel), root).await;
        let world: World = call(&app, Method::GET, "/api/world", "").await.json();
        let told = world.places.into_iter().map(|p| (p.name, p.hint));
        told.collect::<Vec<_>>()
    };
    let place = |name: &str, hint: Option<&str>| (name.to_owned(), hint.map(str::to_owned));

    let alone = [place("app", None), place("river", None)];
    assert_eq!(told(&["work/app", "work/river"]).await, alone);
    // The one whose folder isn't open any more counts too.
    let both = [
        place("app", Some("home")),
        place("app", Some("work")),
        place("river", None),
    ];
    assert_eq!(told(&["home/app", "work/river"]).await, both);
}

#[tokio::test(start_paused = true)]
async fn a_window_that_follows_the_world_hears_when_a_place_changes() {
    use futures_util::StreamExt;
    use tokio::time::{Duration, timeout};

    let (tmp, kernel) = projects();
    let app = granted(kernel, tmp.path()).await;
    let river = async || {
        let world: World = call(&app, Method::GET, "/api/world", "").await.json();
        world.places[1].standing.line.clone()
    };
    let req = request("/api/stream", json!({"world": true}));
    let response = app.clone().oneshot(req).await.unwrap();
    let mut events = response.into_body().into_data_stream();
    let mut next = async || {
        let line = events.next().await.unwrap().unwrap();
        serde_json::from_slice::<Value>(&line).unwrap()
    };
    assert_eq!(next().await, json!({"source": "world"}));
    assert_eq!(river().await, "");

    let git = tmp.path().join("river/.git");
    fs::create_dir_all(git.join("objects/pack")).unwrap();
    fs::write(git.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    fs::write(tmp.path().join("river/boat.txt"), "a boat").unwrap();
    while river().await != "One file changed on main." {
        assert_eq!(next().await, json!({"source": "world"}));
    }

    // The same sentence, but about another file.
    let soon = Duration::from_secs(30);
    while timeout(soon, next()).await.is_ok() {}
    fs::rename(
        tmp.path().join("river/boat.txt"),
        tmp.path().join("river/oar.txt"),
    )
    .unwrap();
    assert!(timeout(soon, next()).await.is_ok());
    assert_eq!(river().await, "One file changed on main.");
}

/// What is offered comes from the service's own records: its settings, places and history.
#[tokio::test]
async fn words_in_the_asking_field_become_offers() {
    let (tmp, kernel) = projects();
    let app = granted(kernel, tmp.path()).await;
    let ask = async |body: Value| post(&app, "/api/glance", body).await.json::<Glance>();
    let world = call(&app, Method::GET, "/api/world", "").await;
    let world = world.json::<World>();
    let river = world.places.iter().find(|p| p.name == "river").unwrap();

    let there = ask(json!({"seq":1,"query":"take me to river"})).await;
    let place = river.id.clone();
    assert_eq!(there.offers[0].deed, Deed::Go { place });
    assert!(there.hits.is_empty());

    let mut settings = boot(&app).await.settings;
    settings.text_size = 17;
    let settings = serde_json::to_string(&settings).unwrap();
    let saved = call(&app, Method::PUT, "/api/settings", &settings).await;
    assert_eq!(saved.status, StatusCode::OK);
    let bigger = ask(json!({"seq":2,"query":"bigger text"})).await;
    let labels: Vec<&str> = bigger.offers.iter().map(|o| o.label.as_str()).collect();
    let larger = [
        "Make the text larger, 17 to 19",
        "Make code larger, 15 to 17",
    ];
    assert_eq!(labels, larger);
    let undo = ask(json!({"seq":3,"query":"undo that"})).await;
    assert!(matches!(
        undo.offers[0].deed,
        Deed::Undo { change: Some(_) }
    ));
    assert_eq!(undo.offers[0].effect, "Text size is now 17. It was 15");

    let agent = json!({"seq":4,"query":"start an agent to fix the tests","at":river.id});
    let task = "fix the tests".into();
    let project = river.project.clone();
    assert_eq!(
        ask(agent).await.offers[0].deed,
        Deed::PrepareRun {
            project,
            task,
            practice: false,
        }
    );

    let question = "what does dark mode do in this project?";
    let asked = ask(json!({"seq":5,"query":question,"at":river.id})).await;
    // No setting. Nobody who could read the project is connected, so there is a search instead.
    let project = river.project.clone();
    let words = "find dark".into();
    let provider = ProviderId::Copilot;
    let deeds: Vec<Deed> = asked.offers.into_iter().map(|offer| offer.deed).collect();
    assert_eq!(
        deeds,
        [Deed::Find { project, words }, Deed::Connect { provider }]
    );

    // Nobody waits for a disk while writing, so a file is known a moment later.
    fs::create_dir(tmp.path().join("river/src")).unwrap();
    fs::write(tmp.path().join("river/src/boat_test.rs"), "").unwrap();
    let find = json!({"seq":6,"query":"open the boat test","at":river.id});
    let found = async {
        loop {
            if let [offer] = ask(find.clone()).await.offers.as_slice() {
                break offer.clone();
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    };
    let found = tokio::time::timeout(std::time::Duration::from_secs(20), found)
        .await
        .unwrap();
    let project = river.project.clone().unwrap();
    let path = "src/boat_test.rs".into();
    assert_eq!(
        found.deed,
        Deed::OpenFile {
            project,
            path,
            line: None
        }
    );
}

use std::fs;

use akash_kernel::LinuxKernel;
use serde_json::Value;

use super::*;

#[cfg(target_os = "linux")]
mod isolated;

const ORIGIN: &str = "http://127.0.0.1:7777";
const OPEN: &str = "/api/live/terminal/open";

fn request(path: &str, body: Value) -> Request<Body> {
    Request::post(path)
        .header("host", "127.0.0.1:7777")
        .header("origin", ORIGIN)
        .header("sec-fetch-site", "same-origin")
        .header("sec-fetch-dest", "empty")
        .header("content-type", "application/json")
        .body(body.to_string().into())
        .unwrap()
}

async fn post(app: &Router, path: &str, body: Value) -> Answer {
    send(app, request(path, body)).await
}

async fn boot(app: &Router) -> Boot {
    call(app, Method::GET, "/api/boot", "").await.json()
}

fn projects() -> (tempfile::TempDir, SharedKernel) {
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
    let app = service();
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
    assert!(app(kernel.clone(), Surface::Folder(tmp.path().join("river"))).is_err());
    let app = service_on(kernel.clone());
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
    let restarted = service_on(kernel);
    assert_eq!(post(&restarted, OPEN, body).await.status, StatusCode::GONE);
}

#[tokio::test]
async fn a_restored_reference_and_every_call_on_an_ended_session_are_inert() {
    let app = service();
    let pin = json!({"id":"shell","x":1.0,"y":2.0,"width":640.0,"height":360.0,"z":1,
        "live":{"kind":"terminal","session_id":"gone"}});
    let saved = call(&app, Method::PUT, "/api/canvas/shell", &pin.to_string()).await;
    assert_eq!(saved.status, StatusCode::OK);
    for (action, body) in [
        ("stream", json!({"session_id":"gone","after":0})),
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

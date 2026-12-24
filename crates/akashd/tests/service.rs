//! The whole service over HTTP, on a machine that only exists in memory.

use std::{path::Path, sync::Arc};

use akash_fs::AkashFs;
use akash_kernel::{LinuxKernel, MemoryKernel};
use akash_proto::{
    AgentEvent, ApiError, Boot, ItemBody, ItemDetail, Placement, ProviderId, ProviderState,
    ProviderStatus, Settings,
};
use akashd::{Surface, app};
use axum::{
    Router,
    body::{Body, Bytes, to_bytes},
    http::{HeaderMap, Method, Request, StatusCode, header},
};
use serde_json::{Value, json};
use tower::ServiceExt;

mod answers;
mod ending;
mod history;
mod live;
mod memory;
mod run;
mod window;

const NOW: i64 = 1_798_000_000_000;

static SURFACE: &[(&str, &[u8])] = &[
    ("index.html", b"<!doctype html><script>start()</script>"),
    ("akash-surface-1f2e3d4c5b6a7988.js", b"export {}"),
];

async fn service() -> Router {
    service_on(Arc::new(MemoryKernel::new(NOW).unwrap())).await
}

async fn service_on(kernel: Arc<MemoryKernel>) -> Router {
    let router = app(kernel.clone(), Surface::Bundled(SURFACE)).unwrap();
    window::opened(router, &kernel.window_ticket().unwrap()).await
}

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: Bytes,
}

impl Answer {
    fn json<T: serde::de::DeserializeOwned>(&self) -> T {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|error| panic!("{error} in {:?}", self.status))
    }

    fn header(&self, name: impl header::AsHeaderName) -> &str {
        self.headers
            .get(name)
            .map_or("", |value| value.to_str().unwrap())
    }
}

async fn send(app: &Router, request: Request<Body>) -> Answer {
    let response = app.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status,
        headers: parts.headers,
        body: to_bytes(body, usize::MAX).await.unwrap(),
    }
}

async fn call(app: &Router, method: Method, path: &str, body: &str) -> Answer {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("host", "127.0.0.1:7777")
        .header("content-type", "application/json")
        .body(body.to_owned().into())
        .unwrap();
    send(app, request).await
}

fn todo(id: &str) -> Value {
    json!({
        "id": id,
        "title": "Book the tickets",
        "created_ms": NOW - 1000,
        "updated_ms": NOW - 1000,
        "body": { "kind": "todo", "done": false, "priority": "normal" },
    })
}

fn pin(id: &str, z: i32, todo: &Value) -> Value {
    let card = json!({ "id": "c1", "kind": "todo", "variant": "checklist", "items": [todo] });
    let view = json!({
        "version": 1, "id": format!("view-{id}"), "request": "what is left to do",
        "title": "Left to do", "layout": "focus", "cards": [card],
        "provenance": { "by": "local" }, "created_ms": NOW,
    });
    json!({ "id": id, "x": 40.5, "y": 64.0, "width": 420.0, "z": z, "view": view })
}

#[tokio::test]
async fn every_refusal_has_plain_words_and_repeats_nothing() {
    let app = service().await;
    let secret = "sk-not-a-real-key";
    let bad_key = format!(r#"{{"method":"{secret}"}}"#);
    let huge = format!(r#"{{"name":"{}"}}"#, "a".repeat(100 << 10));
    for (method, path, body, status) in [
        (
            Method::POST,
            "/api/providers/claude/connect",
            bad_key.as_str(),
            422,
        ),
        (
            Method::POST,
            "/api/providers/sk-not-a-real-key/connect",
            r#"{"method":"sign_in"}"#,
            400,
        ),
        (Method::POST, "/api/ask", "{", 400),
        (Method::PUT, "/api/settings", huge.as_str(), 413),
        (Method::PUT, "/api/settings", r#"{"text_size":90}"#, 422),
        (
            Method::POST,
            "/api/setting",
            r#"{"to":{"setting":"text_size","value":90}}"#,
            422,
        ),
        (
            Method::POST,
            "/api/setting",
            r#"{"to":{"setting":"name","value":"sk-not-a-real-key"}}"#,
            422,
        ),
        (Method::GET, "/api/boot?utc_offset_min=soon", "", 400),
        (Method::GET, "/api/item/nobody", "", 404),
        (Method::DELETE, "/api/item/nobody", "", 404),
        (Method::GET, "/api/history?by=nobody", "", 400),
        (Method::POST, "/api/history/7/undo", "", 404),
        (Method::POST, "/api/history/last/undo", "", 400),
        (Method::GET, "/media/nothing.webp", "", 404),
        (Method::GET, "/api/unknown", "", 404),
        (Method::GET, "/missing.js", "", 404),
        (Method::DELETE, "/api/boot", "", 405),
        (Method::POST, "/", "", 405),
    ] {
        let answer = call(&app, method.clone(), path, body).await;
        assert_eq!(answer.status, status, "{method} {path}");
        let words = answer.json::<ApiError>().message;
        assert!(words.ends_with('.') && !words.contains(secret), "{words}");
    }

    let form = Request::post("/api/ask")
        .header("host", "127.0.0.1:7777")
        .header("content-type", "text/plain")
        .body(r#"{"ask":{"type":"request","request":"hi"}}"#.into())
        .unwrap();
    let answer = send(&app, form).await;
    assert_eq!(answer.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

#[tokio::test]
async fn other_websites_get_nothing_and_no_permission_to_ask() {
    let app = service().await;
    let preflight = Request::options("/api/settings")
        .header("host", "127.0.0.1:7777")
        .header("origin", "https://evil.example")
        .header("access-control-request-method", "PUT")
        .body(Body::empty())
        .unwrap();
    let rebound = Request::get("/api/boot")
        .header("host", "evil.example:7777")
        .body(Body::empty())
        .unwrap();
    for request in [preflight, rebound] {
        let answer = send(&app, request).await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN);
        answer.json::<ApiError>();
        assert_eq!(answer.header("cross-origin-resource-policy"), "same-origin");
        assert!(
            answer
                .headers
                .keys()
                .all(|name| !name.as_str().starts_with("access-control"))
        );
    }
}

#[tokio::test]
async fn a_local_preview_is_not_the_akash_window_even_on_the_same_host() {
    // The test service attaches a valid window proof. Origin and fetch metadata
    // must still keep a preview out.
    let app = service().await;
    for (origin, site) in [
        ("http://127.0.0.1:3000", "same-site"),
        ("http://localhost:3000", "cross-site"),
    ] {
        for request in [
            Request::get("/api/boot").header(header::ORIGIN, origin),
            Request::get("/")
                .header("sec-fetch-mode", "navigate")
                .header("sec-fetch-dest", "iframe"),
        ] {
            let request = request
                .header(header::HOST, "127.0.0.1:7777")
                .header("sec-fetch-site", site)
                .body(Body::empty())
                .unwrap();
            let answer = send(&app, request).await;
            assert_eq!(answer.status, StatusCode::FORBIDDEN);
            assert!(
                !answer
                    .headers
                    .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            );
            assert_eq!(answer.header(header::X_FRAME_OPTIONS), "DENY");
        }
    }
}

#[tokio::test]
async fn chatgpt_returns_on_the_browser_port_and_never_echoes_the_callback() {
    let app = service().await;
    let connect = Request::post("/api/providers/gpt/connect")
        .header("host", "127.0.0.1:7777")
        .header("x-forwarded-host", "127.0.0.1:7802")
        .header("origin", "http://127.0.0.1:7802")
        .header("content-type", "application/json")
        .body(r#"{"method":"sign_in"}"#.into())
        .unwrap();
    let started = send(&app, connect).await.json::<ProviderStatus>();
    let ProviderState::AwaitingSignIn {
        url, code: None, ..
    } = started.state
    else {
        panic!("Expected a browser sign-in")
    };
    assert!(url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A7802%2Fauth%2Fcallback"));
    let state = url
        .split('&')
        .find_map(|p| p.strip_prefix("state="))
        .unwrap();
    let path =
        format!("/auth/callback?state={state}&error=access_denied&error_description={state}");
    for (host, pending) in [("127.0.0.1:7777", true), ("127.0.0.1:7802", false)] {
        let request = Request::get(&path)
            .header("host", host)
            .header("sec-fetch-site", "cross-site")
            .header("sec-fetch-mode", "navigate")
            .header("sec-fetch-dest", "document")
            .body(Body::empty())
            .unwrap();
        let answer = send(&app, request).await;
        assert_eq!(answer.status, StatusCode::SEE_OTHER);
        assert_eq!(answer.header(header::LOCATION), "/#connection-failed");
        assert_eq!(answer.header(header::CACHE_CONTROL), "no-store");
        assert_eq!(answer.header(header::REFERRER_POLICY), "no-referrer");
        assert!(answer.body.is_empty());
        let gpt = call(&app, Method::GET, "/api/providers", "")
            .await
            .json::<Vec<ProviderStatus>>()
            .into_iter()
            .find(|p| p.id == ProviderId::Gpt)
            .unwrap();
        if pending {
            assert!(matches!(gpt.state, ProviderState::AwaitingSignIn { .. }));
        } else {
            assert!(matches!(gpt.state, ProviderState::Failed { .. }));
            assert!(!serde_json::to_string(&gpt).unwrap().contains(state));
        }
    }
}

#[tokio::test]
async fn the_surface_can_start_and_its_data_stays_out_of_the_cache() {
    let app = service().await;
    let page = call(&app, Method::GET, "/", "").await;
    assert_eq!(page.status, StatusCode::OK);
    let policy = page.header(header::CONTENT_SECURITY_POLICY);
    assert!(policy.contains("'wasm-unsafe-eval' 'sha256-"), "{policy}");
    let destinations: Vec<_> = policy
        .split("; ")
        .filter(|directive| {
            directive.starts_with("frame-src ") || directive.starts_with("connect-src ")
        })
        .collect();
    assert_eq!(
        destinations,
        [
            "connect-src 'self' http://localhost:* http://127.0.0.1:*",
            "frame-src https://www.youtube-nocookie.com https://player.vimeo.com https://open.spotify.com http://localhost:* http://127.0.0.1:*"
        ]
    );
    assert!(policy.contains("frame-ancestors 'none'"));
    assert_eq!(page.header(header::X_FRAME_OPTIONS), "DENY");
    assert_eq!(page.header(header::REFERRER_POLICY), "no-referrer");
    assert!(!page.headers.contains_key(header::SET_COOKIE));
    assert_eq!(page.header(header::CACHE_CONTROL), "no-cache");
    let inside = call(&app, Method::GET, "/lab", "").await;
    assert_eq!(inside.body, page.body);

    let again = Request::get("/")
        .header("host", "localhost:7777")
        .header("if-none-match", page.header(header::ETAG))
        .body(Body::empty())
        .unwrap();
    let again = send(&app, again).await;
    assert_eq!(again.status, StatusCode::NOT_MODIFIED);
    assert!(again.body.is_empty());

    let script = call(&app, Method::GET, "/akash-surface-1f2e3d4c5b6a7988.js", "").await;
    assert!(script.header(header::CACHE_CONTROL).contains("immutable"));
    let asset_policy = script.header(header::CONTENT_SECURITY_POLICY);
    assert!(
        asset_policy
            .split("; ")
            .any(|rule| rule == "connect-src 'self'")
    );
    assert!(!asset_policy.contains("frame-src"));
    assert!(
        script
            .header(header::CONTENT_TYPE)
            .starts_with("text/javascript")
    );

    let boot = call(&app, Method::GET, "/api/boot?utc_offset_min=-480", "").await;
    assert_eq!(boot.header(header::CACHE_CONTROL), "no-store");
    assert!(!boot.headers.contains_key(header::SET_COOKIE));
    assert!(
        !boot
            .header(header::CONTENT_SECURITY_POLICY)
            .contains("frame-src")
    );
    let boot = boot.json::<Boot>();
    assert_eq!((boot.now_ms, boot.vessel.as_str()), (NOW, "memory"));
}

#[tokio::test]
async fn a_rebuilt_surface_shows_on_reload() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("rebuilt-surface");
    let _ = std::fs::remove_dir_all(&root);
    let dist = root.join("dist");
    std::fs::create_dir_all(&dist).unwrap();
    let kernel = LinuxKernel::new(root.join("volumes"), root.join("keys"), "127.0.0.1:0")
        .unwrap()
        .with_surface(&dist);
    let app = app(Arc::new(kernel), Surface::Folder).unwrap();
    let not_built = call(&app, Method::GET, "/", "").await;
    assert_eq!(not_built.status, StatusCode::SERVICE_UNAVAILABLE);
    for page in ["first", "second"] {
        std::fs::write(dist.join("index.html"), page).unwrap();
        assert_eq!(call(&app, Method::GET, "/", "").await.body, page);
    }
}

#[tokio::test]
async fn an_answer_arrives_as_lines_and_ends_with_done() {
    let app = service().await;
    let ask = r#"{"ask":{"type":"request","request":"what needs me today?"}}"#;
    let answer = call(&app, Method::POST, "/api/ask", ask).await;
    assert_eq!(answer.header(header::CONTENT_TYPE), "application/x-ndjson");
    let events: Vec<AgentEvent> = answer
        .body
        .split_inclusive(|byte| *byte == b'\n')
        .map(|line| serde_json::from_slice(line).unwrap())
        .collect();
    assert!(matches!(events[0], AgentEvent::Thinking { .. }));
    let [.., answer, done] = &events[..] else {
        panic!("{events:?}");
    };
    assert!(matches!(
        answer,
        AgentEvent::View { .. } | AgentEvent::Notice { .. }
    ));
    assert!(matches!(done, AgentEvent::Done { .. }));
}

#[tokio::test]
async fn only_a_test_build_can_plant_items() {
    let app = service().await;
    let item = json!({
        "id": "todo-planted",
        "title": "Planted",
        "created_ms": NOW,
        "updated_ms": NOW,
        "body": { "kind": "todo", "done": false, "priority": "normal" },
    });
    let planted = call(&app, Method::PUT, "/api/test/item", &item.to_string()).await;
    let found = call(&app, Method::GET, "/api/item/todo-planted", "").await;
    let expected = if cfg!(feature = "test-hooks") {
        StatusCode::OK
    } else {
        StatusCode::NOT_FOUND
    };
    assert_eq!((planted.status, found.status), (expected, expected));
}

#[tokio::test]
async fn a_stored_pin_from_before_live_placements_still_loads() {
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let fs = AkashFs::open(kernel.clone()).unwrap();
    let saved = json!({
        "id":"saved","x":12.0,"y":18.0,"width":320.0,"z":3,
        "view":{"version":1,"id":"view-old","request":"hello","title":"Welcome",
            "layout":"focus","cards":[{"id":"c1","kind":"answer","variant":"headline","note":"Hello."}],
            "provenance":{"by":"local"},"created_ms":NOW}
    });
    fs.set_record("canvas", "saved", &serde_json::to_vec(&saved).unwrap())
        .unwrap();
    drop(fs);
    let app = service_on(kernel).await;
    let boot = call(&app, Method::GET, "/api/boot", "")
        .await
        .json::<Boot>();
    let [pin] = boot.canvas.as_slice() else {
        panic!("stored view was lost")
    };
    assert!(
        matches!(&pin.content, akash_proto::PlacementContent::View { view } if view.id == "view-old")
    );
    assert_eq!((pin.id.as_str(), pin.z), ("saved", 3));
}

#[tokio::test]
async fn disconnecting_keeps_a_setting_that_is_saved_at_the_same_moment() {
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let fs = AkashFs::open(kernel.clone()).unwrap();
    // Reading and writing this much takes long enough for the other request to get between.
    let before = json!({ "provider": "claude", "name": "Before", "theme": "a".repeat(4 << 20) });
    fs.set_record("settings", "person", before.to_string().as_bytes())
        .unwrap();
    drop(fs);

    let app = service_on(kernel).await;
    let rename = async {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        call(&app, Method::PUT, "/api/settings", r#"{"name":"After"}"#).await
    };
    let disconnect = call(&app, Method::DELETE, "/api/providers/claude", "");
    let (renamed, disconnected) = tokio::join!(rename, disconnect);
    assert_eq!(renamed.status, StatusCode::OK);
    assert_eq!(disconnected.status, StatusCode::OK);
    let boot = call(&app, Method::GET, "/api/boot", "").await;
    assert_eq!(boot.json::<Boot>().settings.name.as_deref(), Some("After"));
}

#[tokio::test]
async fn a_view_of_things_that_are_gone_cannot_take_the_place_of_a_pin() {
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let fs = AkashFs::open(kernel.clone()).unwrap();
    fs.put(serde_json::from_value(todo("todo-tickets")).unwrap())
        .unwrap();
    drop(fs);

    let app = service_on(kernel).await;
    for (todo, status) in [
        (todo("todo-tickets"), StatusCode::OK),
        (todo("todo-gone"), StatusCode::UNPROCESSABLE_ENTITY),
    ] {
        let body = pin("one", 1, &todo).to_string();
        let answer = call(&app, Method::PUT, "/api/canvas/one", &body).await;
        assert_eq!(answer.status, status);
        let canvas = call(&app, Method::GET, "/api/canvas", "").await;
        assert_eq!(canvas.json::<Vec<Placement>>().len(), 1);
    }
}

#[tokio::test]
async fn a_view_of_something_very_long_can_be_pinned() {
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let mut long = todo("todo-long");
    long["body"]["detail"] = json!("word ".repeat(600_000));
    let fs = AkashFs::open(kernel.clone()).unwrap();
    fs.put(serde_json::from_value(long.clone()).unwrap())
        .unwrap();
    drop(fs);

    let app = service_on(kernel).await;
    let body = pin("one", 1, &long).to_string();
    let answer = call(&app, Method::PUT, "/api/canvas/one", &body).await;
    assert_eq!(answer.status, StatusCode::OK);
}

#[tokio::test]
async fn settings_pins_and_finished_todos_survive_a_power_cut() {
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let todo = todo("todo-tickets");
    let fs = AkashFs::open(kernel.clone()).unwrap();
    fs.put(serde_json::from_value(todo.clone()).unwrap())
        .unwrap();
    drop(fs);

    let settings = json!({ "onboarded": true, "name": "Mira", "motion": "calm" });
    let app = service_on(kernel.clone()).await;
    for (method, path, body) in [
        (Method::PUT, "/api/settings", settings.clone()),
        (Method::PUT, "/api/canvas/front", pin("front", 2, &todo)),
        (Method::PUT, "/api/canvas/back", pin("back", 1, &todo)),
        (Method::PUT, "/api/canvas/gone", pin("gone", 3, &todo)),
        (Method::DELETE, "/api/canvas/gone", json!(null)),
        (
            Method::POST,
            "/api/item/todo-tickets/act",
            json!({ "action": "set_done", "done": true }),
        ),
    ] {
        let answer = call(&app, method.clone(), path, &body.to_string()).await;
        assert!(
            answer.status.is_success(),
            "{method} {path}: {:?}",
            answer.body
        );
    }

    let app = service_on(Arc::new(kernel.after_power_cut(7))).await;
    let boot = call(&app, Method::GET, "/api/boot", "")
        .await
        .json::<Boot>();
    assert_eq!(
        boot.settings,
        serde_json::from_value::<Settings>(settings).unwrap()
    );
    let canvas = boot.canvas.iter().map(|p| (p.id.as_str(), p.x, p.z));
    assert_eq!(
        canvas.collect::<Vec<_>>(),
        [("back", 40.5, 1), ("front", 40.5, 2)]
    );
    let todo = call(&app, Method::GET, "/api/item/todo-tickets", "")
        .await
        .json::<ItemDetail>()
        .item;
    assert!(matches!(todo.body, ItemBody::Todo(body) if body.done));
    assert_eq!(todo.updated_ms, NOW);
}

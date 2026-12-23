//! The whole service over HTTP, on a machine that only exists in memory.

use std::sync::Arc;

use akash_kernel::MemoryKernel;
use akash_proto::{AgentEvent, ApiError, Boot};
use akashd::{Surface, app};
use axum::{
    Router,
    body::{Body, Bytes, to_bytes},
    http::{HeaderMap, Method, Request, StatusCode, header},
};
use tower::ServiceExt;

const NOW: i64 = 1_798_000_000_000;

static SURFACE: &[(&str, &[u8])] = &[
    ("index.html", b"<!doctype html><script>start()</script>"),
    ("akash-surface-1f2e3d4c5b6a7988.js", b"export {}"),
];

fn service() -> Router {
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    app(kernel, Surface::Bundled(SURFACE)).unwrap()
}

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: Bytes,
}

impl Answer {
    fn json<T: serde::de::DeserializeOwned>(&self) -> T {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|error| panic!("{error} in {:?}: {:?}", self.status, self.body))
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

#[tokio::test]
async fn every_refusal_has_plain_words_and_repeats_nothing() {
    let app = service();
    let secret = "sk-not-a-real-key";
    let bad_key = format!(r#"{{"method":"{secret}"}}"#);
    let huge = format!(r#"{{"name":"{}"}}"#, "a".repeat(3 << 20));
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
        (Method::GET, "/api/boot?utc_offset_min=soon", "", 400),
        (Method::GET, "/api/item/nobody", "", 404),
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
    let app = service();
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
async fn the_surface_can_start_and_its_data_stays_out_of_the_cache() {
    let app = service();
    let page = call(&app, Method::GET, "/", "").await;
    assert_eq!(page.status, StatusCode::OK);
    let policy = page.header(header::CONTENT_SECURITY_POLICY);
    assert!(policy.contains("'wasm-unsafe-eval' 'sha256-"), "{policy}");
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
    assert!(
        script
            .header(header::CONTENT_TYPE)
            .starts_with("text/javascript")
    );

    let boot = call(&app, Method::GET, "/api/boot?utc_offset_min=-480", "").await;
    assert_eq!(boot.header(header::CACHE_CONTROL), "no-store");
    let boot = boot.json::<Boot>();
    assert_eq!((boot.now_ms, boot.vessel.as_str()), (NOW, "memory"));
}

#[tokio::test]
async fn an_answer_arrives_as_lines_and_ends_with_done() {
    let app = service();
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

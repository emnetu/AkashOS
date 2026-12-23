use std::{path::Path, process::Command, sync::Mutex};

use akash_kernel::{Kernel, LinuxKernel};
use akash_proto::{WINDOW_HEADER, WindowProof};
use axum::{http::HeaderValue, middleware};

use super::*;

fn unopened(kernel: Arc<impl Kernel>) -> Router {
    app(kernel, Surface::Bundled(SURFACE)).unwrap()
}

async fn enter(app: &Router, ticket: &str) -> Answer {
    let body = json!({"ticket":ticket}).to_string();
    call(app, Method::POST, "/api/enter", &body).await
}

async fn exchange(app: &Router, ticket: &str) -> String {
    let reply = enter(app, ticket).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.header(header::CACHE_CONTROL), "no-store");
    reply.json::<WindowProof>().proof
}

/// Exercise the real exchange before driving the rest of the service as the surface.
pub(super) async fn opened(router: Router, ticket: &str) -> Router {
    let mut proof = HeaderValue::from_str(&exchange(&router, ticket).await).unwrap();
    proof.set_sensitive(true);
    router.layer(middleware::map_request(move |mut req: Request<Body>| {
        if ["/api/", "/media/"]
            .iter()
            .any(|data| req.uri().path().starts_with(data))
        {
            req.headers_mut().insert(WINDOW_HEADER, proof.clone());
        }
        async { req }
    }))
}

async fn boot(app: &Router, headers: &[&str]) -> Answer {
    let mut request = Request::get("/api/boot").header("host", "127.0.0.1:7777");
    for proof in headers {
        request = request.header(WINDOW_HEADER, *proof);
    }
    send(app, request.body(Body::empty()).unwrap()).await
}

#[tokio::test]
async fn only_the_current_ticket_works_once_and_proofs_end_on_restart() {
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let first = unopened(kernel.clone());
    let ticket = kernel.window_ticket().unwrap();
    let mut wrong = ticket.clone();
    wrong.replace_range(..1, if ticket.starts_with('A') { "B" } else { "A" });
    assert_eq!(enter(&first, &wrong).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        enter(&first, &wrong.repeat(6)).await.status,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert!(kernel.window_ticket().as_ref() == Some(&ticket));
    let proof = exchange(&first, &ticket).await;
    let next = kernel.window_ticket().unwrap();
    assert!(ticket != next && ticket != proof && next != proof);
    assert_eq!(
        enter(&first, &ticket).await.status,
        StatusCode::UNAUTHORIZED
    );
    for values in [
        &[][..],
        &[ticket.as_str()],
        &[&next],
        &[&proof, &proof],
        &[&proof, &wrong],
    ] {
        assert_eq!(boot(&first, values).await.status, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(boot(&first, &[&proof]).await.status, StatusCode::OK);
    drop(first);
    assert!(kernel.window_ticket().is_none());

    let second = unopened(kernel.clone());
    assert_eq!(enter(&second, &next).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        boot(&second, &[&proof]).await.status,
        StatusCode::UNAUTHORIZED
    );
    let new_proof = exchange(&second, &kernel.window_ticket().unwrap()).await;
    assert_eq!(boot(&second, &[&new_proof]).await.status, StatusCode::OK);
}

#[tokio::test]
async fn a_picture_needs_the_proof_like_everything_else() {
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let picture = "/media/media-moth-01.webp";
    let app = unopened(kernel.clone());
    let refused = call(&app, Method::GET, picture, "").await;
    assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
    refused.json::<ApiError>();

    let app = opened(app, &kernel.window_ticket().unwrap()).await;
    let shown = call(&app, Method::GET, picture, "").await;
    assert_eq!(shown.status, StatusCode::OK);
    assert_eq!(shown.header(header::CONTENT_TYPE), "image/webp");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ten_simultaneous_exchanges_let_exactly_one_through() {
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let app = unopened(kernel.clone());
    let ticket = kernel.window_ticket().unwrap();
    let start = Arc::new(tokio::sync::Barrier::new(10));
    let mut attempts = tokio::task::JoinSet::new();
    for _ in 0..10 {
        let (start, app, ticket) = (start.clone(), app.clone(), ticket.clone());
        attempts.spawn(async move {
            start.wait().await;
            enter(&app, &ticket).await.status
        });
    }
    let statuses = attempts.join_all().await;
    assert_eq!(statuses.iter().filter(|s| **s == StatusCode::OK).count(), 1);
    assert_eq!(
        statuses
            .iter()
            .filter(|s| **s == StatusCode::UNAUTHORIZED)
            .count(),
        9
    );
    exchange(&app, &kernel.window_ticket().unwrap()).await;
}

#[derive(Clone, Default)]
struct Logs(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Logs {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn tickets_and_proofs_stay_out_of_logs_errors_boot_and_public_routes() {
    let logs = Logs::default();
    let capture = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .without_time()
        .with_writer(move || capture.clone())
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();
    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let app = unopened(kernel.clone());
    let ticket = kernel.window_ticket().unwrap();
    let proof = exchange(&app, &ticket).await;
    let next = kernel.window_ticket().unwrap();
    let clean = |text: &[u8]| {
        let text = String::from_utf8_lossy(text);
        for secret in [&ticket, &proof, &next] {
            assert!(!text.contains(secret));
        }
    };
    for reply in [
        boot(&app, &[&proof]).await,
        boot(&app, &[&ticket]).await,
        enter(&app, &ticket).await,
        enter(&app, &proof).await,
        call(
            &app,
            Method::POST,
            "/api/enter",
            &format!(r#"{{"{ticket}":false}}"#),
        )
        .await,
        call(
            &app,
            Method::GET,
            &format!("/api/item/{proof}?ticket={next}"),
            "",
        )
        .await,
        call(&app, Method::GET, "/", "").await,
        call(&app, Method::GET, "/api/health", "").await,
        call(&app, Method::GET, "/keys/window-ticket", "").await,
    ] {
        clean(&reply.body);
        for header in reply.headers.values() {
            clean(header.as_bytes());
        }
    }
    let lines = logs.0.lock().unwrap();
    assert!(String::from_utf8_lossy(&lines).contains("/api/enter"));
    clean(&lines);
}

pub(super) fn launcher(keys: &Path) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_akashd"))
        .arg("window-ticket")
        .env("AKASH_KEYS", keys)
        .env("RUST_LOG", "trace")
        .output()
        .unwrap();
    assert!(output.status.success() && output.stderr.is_empty());
    let output = String::from_utf8(output.stdout).unwrap();
    let ticket = output.strip_suffix('\n').unwrap();
    assert_eq!(ticket.len(), 43);
    assert!(
        ticket
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    );
    ticket.to_owned()
}

#[tokio::test]
async fn the_launch_command_reads_the_same_private_ticket_until_used() {
    let tmp = tempfile::tempdir().unwrap();
    let keys = tmp.path().join("keys");
    let kernel = LinuxKernel::new(tmp.path().join("data"), &keys, "127.0.0.1:0").unwrap();
    let app = unopened(Arc::new(kernel));
    let first = launcher(&keys);
    assert!(first == launcher(&keys));
    let proof = exchange(&app, &first).await;
    let next = launcher(&keys);
    assert!(first != next && proof != next);
    exchange(&app, &next).await;
    assert_eq!(boot(&app, &[&proof]).await.status, StatusCode::OK);
}

#[test]
fn the_terminal_check_fails_when_a_folder_has_no_terminal() {
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path().join("garden");
    std::fs::create_dir(&project).unwrap();
    let check = |project: &Path| {
        Command::new(env!("CARGO_BIN_EXE_akashd"))
            .arg("terminal-check")
            .env("AKASH_DATA", tmp.path().join("data"))
            .env("AKASH_KEYS", tmp.path().join("keys"))
            .env("AKASH_PROJECT", project)
            .output()
            .unwrap()
            .status
            .success()
    };
    assert!(check(Path::new("")));
    assert!(!check(&project));
}

#[cfg(any(windows, target_os = "linux"))]
#[tokio::test]
async fn another_local_address_with_the_browser_host_cannot_read_or_write() {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::{TcpListener, TcpSocket},
    };

    let kernel = Arc::new(MemoryKernel::new(NOW).unwrap());
    let listener = TcpListener::from_std(kernel.surface_listener().unwrap()).unwrap();
    let address = listener.local_addr().unwrap();
    let app = unopened(kernel);
    let check = async {
        for (method, path, body) in [
            ("GET", "/api/boot", ""),
            ("GET", "/api/item/note-three-am", ""),
            ("GET", "/media/media-moth-01.webp", ""),
            ("PUT", "/api/settings", "{}"),
            ("POST", "/api/live/read", "{}"),
            ("POST", "/api/live/terminal/open", "{}"),
        ] {
            let socket = TcpSocket::new_v4().unwrap();
            socket.bind("127.0.0.2:0".parse().unwrap()).unwrap();
            let mut stream = socket.connect(address).await.unwrap();
            let request = format!(
                "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:7777\r\n\
                 Origin: http://127.0.0.1:7777\r\nSec-Fetch-Site: same-origin\r\n\
                 Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(request.as_bytes()).await.unwrap();
            let mut response = String::new();
            stream.read_to_string(&mut response).await.unwrap();
            assert!(response.starts_with("HTTP/1.1 401 "), "{method} {path}");
        }
    };
    tokio::select! {
        result = axum::serve(listener, app) => panic!("server stopped: {result:?}"),
        () = check => {}
    }
}

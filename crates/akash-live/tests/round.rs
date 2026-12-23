//! Opt-in loopback exercise. Only disposable copies are granted to akashd.

use std::{
    collections::BTreeSet,
    env, fs,
    net::TcpListener,
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use akash_proto::{WINDOW_HEADER, WindowProof};
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};

struct Service(Child);

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Window {
    client: Client,
    origin: String,
    proof: String,
}

impl Window {
    async fn open(root: &Path, grants: Value) -> (Service, Self, Value) {
        let exe = env::var_os("AKASHD_EXE").expect("set AKASHD_EXE to a bundled akashd");
        let port = env::var("AKASH_ROUND_PORT").map_or(17812, |v| v.parse::<u16>().unwrap());
        let address = format!("127.0.0.1:{port}");
        drop(TcpListener::bind(&address).expect("choose an unused loopback port"));
        let origin = format!("http://{address}");
        let keys = root.join("keys");
        let mut service = Service(
            Command::new(&exe)
                .env("AKASH_ADDR", &address)
                .env("AKASH_DATA", root.join("data"))
                .env("AKASH_KEYS", &keys)
                .env("AKASH_PROJECTS", grants.to_string())
                .env_remove("AKASH_PROJECT")
                .env_remove("AKASH_SCRATCH")
                .env_remove("AKASH_SURFACE")
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap();
        let start = Instant::now();
        loop {
            assert!(service.0.try_wait().unwrap().is_none(), "akashd exited");
            if client
                .get(format!("{origin}/api/health"))
                .send()
                .await
                .is_ok_and(|r| r.status().is_success())
            {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(30), "no service");
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        println!("akashd pid={} port={port}", service.0.id());
        let ticket = Command::new(exe)
            .arg("window-ticket")
            .env("AKASH_KEYS", keys)
            .output()
            .unwrap();
        assert!(ticket.status.success());
        let ticket = String::from_utf8(ticket.stdout).unwrap();
        let proof = client
            .post(format!("{origin}/api/enter"))
            .header("origin", &origin)
            .json(&json!({"ticket": ticket.trim()}))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<WindowProof>()
            .await
            .unwrap()
            .proof;
        let boot = client
            .get(format!("{origin}/api/boot"))
            .header(WINDOW_HEADER, &proof)
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        (
            service,
            Self {
                client,
                origin,
                proof,
            },
            boot["live"]["projects"].clone(),
        )
    }

    async fn call(&self, route: &str, body: Value) -> reqwest::Response {
        self.request(&format!("live/{route}"), body).await
    }

    async fn request(&self, route: &str, body: Value) -> reqwest::Response {
        self.client
            .post(format!("{}/api/{route}", self.origin))
            .header("origin", &self.origin)
            .header(WINDOW_HEADER, &self.proof)
            .json(&body)
            .send()
            .await
            .unwrap()
    }

    async fn post(&self, route: &str, body: Value) -> Value {
        self.call(route, body)
            .await
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap()
    }

    async fn find(&self, id: &Value, kind: &str, query: &str, target: &str) -> f64 {
        let start = Instant::now();
        let mut page = self
            .post("search", json!({"project_id":id,"kind":kind,"query":query}))
            .await;
        while !page["matches"]
            .as_array()
            .unwrap()
            .iter()
            .any(|hit| hit["path"] == target)
        {
            assert!(
                !page["cursor"].is_null(),
                "missing {kind} match for {target}"
            );
            page = self
                .post(
                    "search/more",
                    json!({"project_id":id,"cursor":page["cursor"]}),
                )
                .await;
        }
        start.elapsed().as_secs_f64() * 1000.0
    }

    async fn external_changes(
        &self,
        root: &Path,
        project: &Value,
        path: &str,
        revision: &Value,
        large: &Value,
    ) {
        let mut files = vec![json!({"project_id":project, "path":path, "revision":revision})];
        let mut pending = BTreeSet::from([path.to_owned()]);
        for i in 0..5 {
            let name = format!("package-000/renderer-{i:03}.rs");
            let mut cursor = json!({"project_id":large,"path":name});
            let read = self.post("read", cursor.clone()).await;
            cursor["revision"] = read["revision"].clone();
            pending.insert(name);
            files.push(cursor);
        }
        let edits = async {
            tokio::time::sleep(Duration::from_millis(80)).await;
            let start = Instant::now();
            for cursor in &files {
                let base = if cursor["project_id"] == *project {
                    "copy"
                } else {
                    "large"
                };
                fs::write(
                    root.join(base).join(cursor["path"].as_str().unwrap()),
                    "external",
                )
                .unwrap();
            }
            start
        };
        let request = self.request("stream", json!({"files":files}));
        let (response, start) = tokio::join!(request, edits);
        let mut response = response.error_for_status().unwrap();
        let mut buffer = Vec::new();
        while !pending.is_empty() {
            let chunk = response
                .chunk()
                .await
                .unwrap()
                .expect("file stream stopped");
            buffer.extend_from_slice(&chunk);
            while let Some(end) = buffer.iter().position(|&b| b == b'\n') {
                let event: Value = serde_json::from_slice(&buffer[..end]).unwrap();
                buffer.drain(..=end);
                assert_eq!(event["source"], "file");
                assert_eq!(event["kind"], "changed");
                assert!(event.get("text").is_none());
                assert!(pending.remove(event["path"].as_str().unwrap()));
                let current = self
                    .post(
                        "read",
                        json!({
                            "project_id":event["project_id"], "path":event["path"]
                        }),
                    )
                    .await;
                assert_eq!(current["revision"], event["revision"]);
                assert_eq!(current["text"], "external");
            }
        }
        println!(
            "six edits noticed and reread on one subscription: {:.1} ms",
            start.elapsed().as_secs_f64() * 1000.0
        );
    }
}

fn separate_git_directories(root: &Path) {
    let git = |args: &[&str]| {
        assert!(
            Command::new("git")
                .current_dir(root)
                .env_clear()
                .env("HOME", root)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .args([
                    "--no-pager",
                    "-c",
                    "core.autocrlf=false",
                    "-c",
                    "user.name=River",
                    "-c",
                    "user.email=river@example.invalid"
                ])
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    };
    git(&["init", "-q", "-b", "main", "primary"]);
    fs::write(root.join("primary").join("label"), "initial").unwrap();
    git(&["-C", "primary", "add", "label"]);
    git(&["-C", "primary", "commit", "-qm", "Base"]);
    git(&[
        "-C",
        "primary",
        "worktree",
        "add",
        "-qb",
        "alternate",
        "../linked",
    ]);
    fs::write(root.join("linked").join("label"), "staged").unwrap();
    git(&["-C", "linked", "add", "label"]);

    git(&["init", "-q", "-b", "main", "parent"]);
    git(&[
        "-C",
        "parent",
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        "../primary",
        "module",
    ]);
    fs::write(root.join("parent").join("module").join("label"), "local").unwrap();
}

fn fixture(root: &Path) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap();
    // As in the repository tests, Git only constructs an independent fixture.
    assert!(
        Command::new("git")
            .args([
                "--no-pager",
                "-c",
                "core.autocrlf=false",
                "clone",
                "-q",
                "--no-hardlinks",
                "--single-branch"
            ])
            .arg(source)
            .arg(root.join("copy"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", root)
            .status()
            .unwrap()
            .success()
    );
    separate_git_directories(root);
    let large = root.join("large");
    fs::create_dir(&large).unwrap();
    for folder in 0..200 {
        let dir = large.join(format!("package-{folder:03}"));
        fs::create_dir(&dir).unwrap();
        for file in 0..100 {
            fs::write(
                dir.join(format!("renderer-{file:03}.rs")),
                format!("pub fn render_{file:03}() -> usize {{ {folder} }}\n"),
            )
            .unwrap();
        }
    }
    let hostile = root.join("hostile");
    fs::create_dir(&hostile).unwrap();
    fs::create_dir(hostile.join(".github")).unwrap();
    fs::create_dir(hostile.join(".git")).unwrap();
    for name in [
        ".env.example",
        ".eslintrc.json",
        ".git/HEAD",
        "bad\u{202e}name",
        "& file",
    ] {
        fs::write(hostile.join(name), "sample").unwrap();
    }
    fs::File::create(hostile.join("huge"))
        .unwrap()
        .set_len(1 << 30)
        .unwrap();
    fs::write(hostile.join("binary"), [0]).unwrap();
    fs::write(hostile.join("encoding"), [255]).unwrap();
    let other = root.join("outside");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("file"), "not granted").unwrap();
    fs::hard_link(other.join("file"), hostile.join("alias")).unwrap();
    #[cfg(windows)]
    junction::create(&other, hostile.join("link")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&other, hostile.join("link")).unwrap();
}

#[tokio::test]
#[ignore = "needs AKASHD_EXE built with an embedded surface, a free port and local Git"]
async fn developer_round() {
    let tmp = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let root = tmp.path();
    fixture(root);
    let copy = root.join("copy");
    let grants = json!([
        {"path":copy},
        {"path":root.join("large")},
        {"path":root.join("hostile")},
        {"path":root.join("linked"), "git_dir":root.join("primary").join(".git")},
        {"path":root.join("parent").join("module"),
         "git_dir":root.join("parent").join(".git").join("modules").join("module")},
    ]);
    let (_service, window, projects) = Window::open(root, grants).await;
    let id = |name: &str| {
        projects
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == name)
            .unwrap()["project_id"]
            .clone()
    };
    let project = id("copy");
    let large = id("large");
    let hostile = id("hostile");
    let name = window
        .find(
            &project,
            "name",
            "repositroy.rs",
            "crates/akash-live/src/repository.rs",
        )
        .await;
    let word = window
        .find(
            &project,
            "text",
            "check_project_path",
            "crates/akash-kernel/src/project.rs",
        )
        .await;
    let sample = "package-000/renderer-012.rs";
    let many_name = window.find(&large, "name", "renedrer-012", sample).await;
    let many_word = window.find(&large, "text", "render_012", sample).await;
    println!(
        "first matching result (ms): copy name={name:.1}, text={word:.1}; 20,000 files name={many_name:.1}, text={many_word:.1}"
    );

    let status = window
        .post("repository", json!({"project_id":project}))
        .await;
    assert_eq!(status["changes"], json!([]));
    let heads = window.post("branches", json!({"project_id":project})).await;
    assert_eq!(heads["current"], status["branch"]);
    let history = window.post("history", json!({"project_id":project})).await;
    assert!(history["commits"].as_array().unwrap().len() > 10);
    assert_eq!(history["commits"][0]["id"], status["commits"][0]["id"]);
    let linked = window
        .post("repository", json!({"project_id":id("linked")}))
        .await;
    assert_eq!(linked["branch"], "alternate");
    assert_eq!(linked["commits"][0]["subject"], "Base");
    assert_eq!(linked["partial"], false);
    assert_eq!(
        linked["changes"],
        json!([{"path":"label", "staged":"modified", "unstaged":null}])
    );
    let module = window
        .post("repository", json!({"project_id":id("module")}))
        .await;
    assert_eq!(module["commits"], linked["commits"]);
    assert_eq!(module["partial"], false);
    assert_eq!(
        module["changes"],
        json!([{"path":"label", "staged":null, "unstaged":"modified"}])
    );
    let changed = window
        .post(
            "diff",
            json!({"project_id":id("module"),"path":"label","comparison":{"kind":"working"}}),
        )
        .await;
    let lines = &changed["files"][0]["hunks"][0]["lines"];
    assert_eq!(lines[0]["text"], "initial");
    assert_eq!(lines[1]["text"], "local");
    let comparison = window
        .post(
            "diff",
            json!({
                "project_id":project,"comparison":{"kind":"working"}
            }),
        )
        .await;
    assert_eq!(status["partial"], false);
    assert_eq!(comparison["partial"], false);
    assert_eq!(comparison["files"], json!([]));

    let path = "crates/akash-kernel/src/project.rs";
    let start = Instant::now();
    let before = window
        .post("read", json!({"project_id":project,"path":path}))
        .await;
    let read_ms = start.elapsed().as_secs_f64() * 1000.0;
    let original = before["text"].as_str().unwrap();
    let proposed = original.replacen("host paths", "outside paths", 1);
    assert!(proposed != original);
    let start = Instant::now();
    let saved = window
        .post(
            "save",
            json!({
                "project_id":project,"path":path,"revision":before["revision"],"text":proposed
            }),
        )
        .await;
    let save_ms = start.elapsed().as_secs_f64() * 1000.0;
    let stale = window
        .call(
            "save",
            json!({
                "project_id":project,"path":path,"revision":before["revision"],"text":"other draft"
            }),
        )
        .await;
    assert_eq!(stale.status(), StatusCode::CONFLICT);
    let conflict = stale.json::<Value>().await.unwrap();
    assert!(conflict["message"].as_str().is_some_and(|s| !s.is_empty()));
    assert!(conflict["current"] == saved);
    assert_eq!(conflict["proposed"], "other draft");
    assert!(fs::read_to_string(copy.join(path)).unwrap() == proposed);
    let start = Instant::now();
    let diff = window
        .post(
            "diff",
            json!({
                "project_id":project,"path":path,"comparison":{"kind":"working"}
            }),
        )
        .await;
    let diff_ms = start.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(diff["partial"], false);
    let lines = diff["files"][0]["hunks"][0]["lines"].as_array().unwrap();
    assert!(lines.iter().any(|line| line["kind"] == "context"));
    for (kind, word) in [("removal", "host"), ("addition", "outside")] {
        let line = lines.iter().find(|line| line["kind"] == kind).unwrap();
        let span = &line["changed"][0];
        let start = span["start"].as_u64().unwrap() as usize;
        let end = span["end"].as_u64().unwrap() as usize;
        let changed: String = line["text"]
            .as_str()
            .unwrap()
            .chars()
            .skip(start)
            .take(end - start)
            .collect();
        assert_eq!(changed, word);
    }
    let start = Instant::now();
    let restored = window
        .post(
            "undo",
            json!({
                "project_id":project,"path":path,"revision":saved["revision"]
            }),
        )
        .await;
    let undo_ms = start.elapsed().as_secs_f64() * 1000.0;
    assert!(restored == before && fs::read_to_string(copy.join(path)).unwrap() == original);
    println!(
        "round (ms): read={read_ms:.1}, save={save_ms:.1}, diff={diff_ms:.1}, undo={undo_ms:.1}"
    );
    window
        .external_changes(root, &project, path, &restored["revision"], &large)
        .await;

    let entries = window
        .post("list", json!({"project_id":hostile,"path":""}))
        .await;
    assert_eq!(entries.as_array().unwrap().len(), 11);
    for (path, status) in [
        (".env.example", 403),
        ("binary", 422),
        ("encoding", 422),
        ("huge", 413),
        (".git/HEAD", 403),
        ("bad\u{202e}name", 403),
        ("alias", 403),
        ("link/file", 403),
        ("../outside/file", 403),
        ("& file", 200),
    ] {
        let response = window
            .call("read", json!({"project_id":hostile,"path":path}))
            .await;
        assert_eq!(response.status(), StatusCode::from_u16(status).unwrap());
    }
    assert!(
        [name, word, many_name, many_word]
            .into_iter()
            .all(|ms| ms < 100.0)
    );
}

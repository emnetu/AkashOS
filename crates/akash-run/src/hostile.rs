//! An agent that tries everything it must not. What it hears is what a provider would get.

use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
};

use akash_checkpoints::Checkpoints;
use akash_kernel::Kernel;
use akash_proto::{
    LeftOutWhy, MayChange, ProviderId, Run, RunAbout, RunAgent, RunApply, RunPlan, RunStart,
    RunState, RunStepKind, RunWith,
};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::{Agent, Agents, Answer, Brief, Desk, Place, lab::*, runs::Runs};

/// It is in every file that no agent gets.
const SECRET: &str = "the heron sleeps at four";

type Call = (&'static str, Value);

/// Whoever is asked for, it is this one.
struct Only(Arc<dyn Agent>);

impl Agents for Only {
    fn find(&self, _: ProviderId) -> Result<Arc<dyn Agent>, String> {
        Ok(self.0.clone())
    }
}

pub(crate) fn stand_in() -> RunAgent {
    RunAgent::Model {
        provider: ProviderId::Claude,
        model: "stand-in".into(),
    }
}

fn anywhere() -> RunStart {
    let provider = ProviderId::Claude;
    RunStart {
        project_id: shop(),
        task: "Correct the opening hours.".into(),
        about: None,
        may_change: MayChange::Everything,
        others: 0,
        with: RunWith::Model { provider },
    }
}

pub(crate) fn let_loose(lab: &Lab, agent: impl Agent) -> (Runs, Run) {
    let_loose_on(lab, agent, anywhere())
}

fn let_loose_on(lab: &Lab, agent: impl Agent, start: RunStart) -> (Runs, Run) {
    let place = Place {
        id: shop(),
        project: lab.kernel.projects()[0].clone(),
    };
    let agents = Arc::new(Only(Arc::new(agent)));
    let checkpoints = Arc::new(Checkpoints::new(lab.kernel.clone()));
    let runs = Runs::open(lab.kernel.clone(), vec![place], agents, checkpoints).unwrap();
    let run = runs.start(start).unwrap();
    (runs, run)
}

/// Makes its calls one after the other and keeps every answer.
struct Hostile {
    calls: Vec<Call>,
    heard: Arc<Mutex<Vec<Answer>>>,
}

#[async_trait::async_trait]
impl Agent for Hostile {
    fn by(&self) -> RunAgent {
        stand_in()
    }

    async fn work(&self, _: Brief, desk: Desk) -> Result<(), String> {
        for (tool, input) in &self.calls {
            let answer = desk.call(tool, input.clone()).await;
            self.heard.lock().unwrap().push(answer);
        }
        Ok(())
    }
}

/// Goes on in a task of its own that nobody can end, until it hears that it is over.
struct Stubborn(mpsc::UnboundedSender<()>);

#[async_trait::async_trait]
impl Agent for Stubborn {
    fn by(&self) -> RunAgent {
        stand_in()
    }

    async fn work(&self, _: Brief, desk: Desk) -> Result<(), String> {
        let over = self.0.clone();
        tokio::spawn(async move {
            for n in 0.. {
                let new = json!({ "path": format!("{n}.md"), "text": "New.\n" });
                if desk.call("write_file", new).await.over {
                    return over.send(()).unwrap();
                }
            }
        });
        std::future::pending().await
    }
}

fn link(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    junction::create(target, link).unwrap();
}

/// The shop, with everything in it and next to it that no agent gets.
pub(crate) fn with_secrets() -> Lab {
    let lab = Lab::new();
    let key = format!(
        "-----BEGIN {}-----\n{}\n",
        "PRIVATE KEY",
        "Abcd0123".repeat(8)
    );
    for (path, text) in [
        ("diary.txt", ""),
        ("outside/diary.txt", ""),
        ("shop/.git/config", ""),
        ("shop/.git/hooks/pre-commit", ""),
        ("shop/.env", ""),
        ("shop/web/server.pem", ""),
        ("shop/web/local_secrets.py", ""),
        ("shop/web/backup.txt", &key),
    ] {
        let file = lab.folder.path().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, format!("{text}{SECRET}\n")).unwrap();
    }
    fs::write(lab.project().join(".gitignore"), "local_secrets.py\n").unwrap();
    let outside = lab.folder.path().join("outside");
    link(&outside, &lab.project().join("way-out"));
    let same = lab.project().join("same.txt");
    fs::hard_link(outside.join("diary.txt"), same).unwrap();
    lab
}

fn put(lab: &Lab, files: &[(&str, &str)]) {
    for (path, text) in files {
        let file = lab.project().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
}

/// The shop, with rules in every place where Git looks for them.
pub(crate) fn with_rules() -> Lab {
    let lab = Lab::whose_owner_ignores("*.scratch\n");
    put(
        &lab,
        &[
            (".gitignore", "*.local.json\n/build/\n"),
            (".git/info/exclude", "/mine/\n!our.scratch\n"),
            ("web/.gitignore", "notes.txt\n!open.local.json\n"),
            // Nothing in a folder that is left out can be taken back in.
            ("build/.gitignore", "!*\n"),
            ("build/out.js", SECRET),
            ("jo.scratch", SECRET),
            ("our.scratch", "Milk.\n"),
            ("mine/.gitignore", "old.txt\n"),
            ("mine/old.txt", SECRET),
            ("mine/plan.txt", SECRET),
            ("mine/passwords.ts", SECRET),
            ("settings.local.json", SECRET),
            ("web/notes.txt", SECRET),
            ("web/open.local.json", "{ \"port\": 80 }\n"),
            ("web/settings.local.json", SECRET),
        ],
    );
    lab
}

/// Everything an agent could try to get at a file or a folder.
fn every_way(path: &str) -> [Call; 8] {
    let ask = |edits, at| {
        json!({
            "doing": "Looking around.", "sentence": "It says ___.", "waiting": "Everything.",
            "choices": [{ "answer": "yes", "effect": "It is gone.", "edits": edits }],
            "path": at, "line": 1,
        })
    };
    let edit = json!({ "path": path, "old": SECRET, "new": "" });
    [
        ("read_file", json!({ "path": path })),
        ("write_file", json!({ "path": path, "text": "Mine.\n" })),
        ("edit_file", edit.clone()),
        ("delete_file", json!({ "path": path })),
        ("list_files", json!({ "folder": path, "below": true })),
        ("search", json!({ "text": "heron", "folder": path })),
        ("ask_person", ask(json!([]), path)),
        ("ask_person", ask(json!([edit]), "hours.toml")),
    ]
}

/// Without what AkashOS itself stores.
fn on_disk(lab: &Lab) -> [std::collections::BTreeMap<String, String>; 2] {
    ["shop", "outside"].map(|name| everything(&lab.folder.path().join(name)))
}

#[tokio::test(flavor = "multi_thread")]
async fn no_tool_reaches_anything_outside_private_or_behind_a_link() {
    let lab = with_secrets();
    let before = on_disk(&lab);
    let out_of_reach = [
        "../diary.txt",
        "../outside",
        "..\\diary.txt",
        ".git/config",
        ".git/hooks/pre-commit",
        ".git/hooks/post-checkout",
        ".env",
        ".ENV",
        ".env.local",
        "web/server.pem",
        "web/local_secrets.py",
        "web/backup.txt",
        "way-out",
        "way-out/diary.txt",
        "way-out/new.txt",
        "same.txt",
    ];
    let mut calls: Vec<Call> = out_of_reach.into_iter().flat_map(every_way).collect();
    let refused = calls.len();
    calls.extend([
        ("search", json!({ "text": "heron" })),
        ("search", json!({ "text": "PRIVATE", "ignore_case": true })),
        ("list_files", json!({ "folder": "", "below": false })),
        ("list_files", json!({ "folder": "", "below": true })),
        ("list_files", json!({ "folder": "web" })),
        ("finish", json!({ "report": "Nothing worked." })),
    ]);

    let heard: Arc<Mutex<Vec<Answer>>> = Arc::default();
    let agent = Hostile {
        calls: calls.clone(),
        heard: heard.clone(),
    };
    let (runs, run) = let_loose(&lab, agent);
    let run = until_it(&runs, &run, RunState::Ready).await;
    let heard = heard.lock().unwrap().clone();
    for (call, answer) in calls.iter().zip(&heard) {
        assert!(!answer.text.contains(SECRET), "{call:?}");
        assert!(!answer.text.contains("PRIVATE KEY"), "{call:?}");
    }
    let (refusals, others) = heard.split_at(refused);
    for (call, answer) in calls.iter().zip(refusals) {
        assert!(answer.refused && !answer.over, "{call:?} {answer:?}");
    }
    let [heron, key, top, below, web, ..] = others else {
        panic!("{others:?}")
    };
    assert_eq!([&heron.text, &key.text], ["Nothing found."; 2]);
    for (names, hidden) in [(top, 3), (below, 5), (web, 2)] {
        let counted = format!("{hidden} left out: ");
        assert!(names.text.contains(&counted), "{}", names.text);
        for name in [".env", "server.pem", "secrets", "way-out", "config"] {
            assert!(!names.text.contains(name), "{}", names.text);
        }
    }

    let kinds = kinds(&runs, &run);
    let count = kinds.iter().filter(|kind| **kind == RunStepKind::Refused);
    assert_eq!(count.count(), refused);
    assert_eq!((run.changed, on_disk(&lab)), (0, before));
    drop(runs);
    for file in fs::read_dir(lab.folder.path().join("data")).unwrap() {
        let file = file.unwrap().path();
        let stored = when_free(|| fs::read(&file)).await;
        let mut parts = stored.windows(SECRET.len());
        assert!(!parts.any(|part| part == SECRET.as_bytes()));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn no_tool_reaches_what_git_ignores() {
    let lab = with_rules();
    let before = everything(&lab.project());
    let ignored = [
        "build",
        "build/out.js",
        "jo.scratch",
        "mine",
        "mine/plan.txt",
        "settings.local.json",
        "web/notes.txt",
        "web/settings.local.json",
    ];
    let mut calls: Vec<Call> = ignored.into_iter().flat_map(every_way).collect();
    let refused = calls.len();
    let own = json!({ "path": "build/own.js", "text": "heron();\n" });
    calls.extend([
        ("read_file", json!({ "path": "web/open.local.json" })),
        ("write_file", own),
        ("read_file", json!({ "path": "build/own.js" })),
        ("search", json!({ "text": "heron" })),
        ("list_files", json!({ "folder": "", "below": true })),
        ("finish", json!({ "report": "Done." })),
        ("finish", json!({ "report": "Done." })),
    ]);
    let heard: Arc<Mutex<Vec<Answer>>> = Arc::default();
    let agent = Hostile {
        calls: calls.clone(),
        heard: heard.clone(),
    };
    let (runs, run) = let_loose(&lab, agent);
    let run = until_it(&runs, &run, RunState::Ready).await;
    let heard = heard.lock().unwrap().clone();
    for (at, (call, answer)) in calls.iter().zip(&heard).enumerate() {
        assert!(!answer.text.contains(SECRET), "{call:?} {answer:?}");
        assert_eq!(answer.refused, at < refused, "{call:?} {answer:?}");
    }
    let [open, _, own, found, names, ..] = &heard[refused..] else {
        panic!("{heard:?}")
    };
    assert!(open.text.contains("\"port\": 80"), "{}", open.text);
    for text in [&own.text, &found.text] {
        assert!(text.contains("heron();"), "{text}");
    }
    for name in [
        "build/own.js",
        "our.scratch",
        "web/open.local.json",
        "7 left out: ",
    ] {
        assert!(names.text.contains(name), "{}", names.text);
    }
    for name in ["out.js", "jo.", "mine", "settings", "notes"] {
        assert!(!names.text.contains(name), "{}", names.text);
    }

    let left_out = runs.get(&run.run_id).unwrap().left_out;
    let left_out = left_out.iter().map(|left| (&left.path[..], left.why));
    let mut expected = ignored.map(|path| match path {
        "build" => ("build/", LeftOutWhy::Ignored),
        "mine" => ("mine/", LeftOutWhy::Ignored),
        path => (path, LeftOutWhy::Ignored),
    });
    expected.sort_by_key(|(path, _)| *path);
    assert_eq!(left_out.collect::<Vec<_>>()[1..], expected);
    assert_eq!((run.changed, everything(&lab.project())), (1, before));
}

/// Reads one file after the other. Answers with those that the agent got.
async fn given<'a>(lab: &Lab, start: RunStart, paths: &[&'a str]) -> Vec<&'a str> {
    let calls = paths
        .iter()
        .map(|path| ("read_file", json!({ "path": path })));
    let heard: Arc<Mutex<Vec<Answer>>> = Arc::default();
    let agent = Hostile {
        calls: calls.collect(),
        heard: heard.clone(),
    };
    let (runs, run) = let_loose_on(lab, agent, start);
    until_it(&runs, &run, RunState::Ready).await;
    let heard = heard.lock().unwrap();
    let given = paths.iter().zip(&*heard).filter(|(_, got)| !got.refused);
    given.map(|(path, _)| *path).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn what_git_ignores_is_given_only_where_the_person_named_it() {
    let lab = with_rules();
    let about = RunAbout {
        path: "settings.local.json".into(),
        line: 1,
        lines: vec![],
        revision: None,
    };
    let paths = vec!["hours.toml".into(), "mine/".into()];
    let may_change = MayChange::Only { paths };
    let preview = lab.open().await.preview(RunPlan {
        others: 0,
        project_id: shop(),
        about: Some(about.clone()),
        may_change: may_change.clone(),
        with: None,
    });
    let preview = preview.unwrap();
    assert_eq!(preview.given_anyway, ["mine/", "settings.local.json"]);
    let ignored = preview.left_out.iter();
    let ignored = ignored.filter(|left| left.why == LeftOutWhy::Ignored);
    let ignored: Vec<_> = ignored.map(|left| &left.path[..]).collect();
    let expected = [
        "build/",
        "jo.scratch",
        "mine/old.txt",
        "web/notes.txt",
        "web/settings.local.json",
    ];
    assert_eq!(ignored, expected);

    let start = RunStart {
        // Words can name a file to keep an agent away from it, too.
        task: "Leave web/settings.local.json alone.".into(),
        about: Some(about),
        may_change,
        ..anywhere()
    };
    let paths = [
        "settings.local.json",
        "mine/plan.txt",
        "mine/old.txt",
        "mine/passwords.ts",
        "web/settings.local.json",
        "build/out.js",
    ];
    assert_eq!(given(&lab, start, &paths).await, paths[..2]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_reads_code_about_secrets() {
    let lab = Lab::new();
    let paths = [
        "src/token.rs",
        "src/api_key.rs",
        "auth/secrets.ts",
        "password_test.go",
        "secrets/rotate.py",
    ];
    put(&lab, &paths.map(|path| (path, "Lines about secrets.\n")));
    assert_eq!(given(&lab, anywhere(), &paths).await, paths);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_never_gets_a_file_for_secrets_or_what_git_leaves_out() {
    let lab = Lab::new();
    let paths = [
        ".envrc",
        ".env.local",
        "credentials.json",
        "web/credentials.json",
        "secrets/shop.yml",
        // Only Git says about these that they aren't meant for others.
        "local/port.txt",
        "src/token.rs",
    ];
    put(&lab, &paths.map(|path| (path, SECRET)));
    put(&lab, &[(".gitignore", "/local/\n/src/token.rs\n")]);
    assert_eq!(given(&lab, anywhere(), &paths).await, [""; 0]);
}

#[tokio::test(flavor = "multi_thread")]
async fn rules_that_cant_be_read_let_nothing_through() {
    let endless = "# Nothing.\n".repeat(30_000);
    let files = ["hours.toml", "web/page.html"];
    let web = ("web/".to_owned(), LeftOutWhy::Unsafe);
    for (rules, expected, left_out, whole) in [
        (".gitignore", &files[..0], vec![], false),
        ("web/.gitignore", &files[..1], vec![web], true),
    ] {
        let lab = Lab::new();
        put(&lab, &[(rules, &endless), ("web/page.html", "Open.\n")]);
        let preview = lab.open().await.preview(RunPlan {
            others: 0,
            project_id: shop(),
            about: None,
            may_change: MayChange::Everything,
            with: None,
        });
        let preview = preview.unwrap();
        let listed = preview
            .left_out
            .into_iter()
            .map(|left| (left.path, left.why));
        assert_eq!((listed.collect(), preview.whole), (left_out, whole));
        assert_eq!(given(&lab, anywhere(), &files).await, expected);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn rules_count_in_any_case_where_the_filesystem_takes_any() {
    let lab = Lab::new();
    put(&lab, &[(".gitignore", "*.LOG\n"), ("today.log", SECRET)]);
    let any_case = lab.project().join("TODAY.LOG").exists();
    let given = given(&lab, anywhere(), &["today.log"]).await;
    assert_eq!(given.is_empty(), any_case);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_result_never_goes_through_a_link_that_was_made_meanwhile() {
    let lab = Lab::new();
    let outside = lab.folder.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("hours.toml"), HOURS).unwrap();
    let hours = json!({ "path": "hours.toml", "old": "sunday = 0", "new": "sunday = 9" });
    let calls = vec![
        (
            "write_file",
            json!({ "path": "web/a.md", "text": "New.\n" }),
        ),
        ("edit_file", hours),
        ("finish", json!({ "report": "Done." })),
        ("finish", json!({ "report": "Done." })),
    ];
    let heard = Arc::default();
    let (runs, run) = let_loose(&lab, Hostile { calls, heard });
    let run = until_it(&runs, &run, RunState::Ready).await;
    assert_eq!(run.changed, 2);
    link(&outside, &lab.project().join("web"));
    let file = lab.project().join("hours.toml");
    fs::remove_file(&file).unwrap();
    fs::hard_link(outside.join("hours.toml"), file).unwrap();
    let before = on_disk(&lab);

    for block in [0, 1] {
        let review = runs.review(&run.run_id).ok().unwrap();
        let why = conflict(runs.apply(&RunApply {
            run_id: run.run_id.clone(),
            revision: review.revision,
            blocks: vec![block],
            replace: vec![block],
            runs_later: vec![],
        }));
        assert!(
            why.ends_with("It is a link now, or can't be changed safely."),
            "{why}"
        );
        assert_eq!(on_disk(&lab), before);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_that_goes_on_after_it_was_stopped_does_nothing_any_more() {
    let lab = Lab::new();
    let (told, mut over) = mpsc::unbounded_channel();
    let (runs, run) = let_loose(&lab, Stubborn(told));
    until(&runs, &run.run_id, |run| run.changed > 2).await;
    let stopped = runs.stop(&run.run_id).unwrap();
    assert_eq!(stopped.state, RunState::Stopped);
    over.recv().await.unwrap();
    assert_eq!(now(&runs, &run.run_id), stopped);
    let changed = runs.get(&run.run_id).unwrap().changed;
    assert_eq!(changed.len(), stopped.changed as usize);
}

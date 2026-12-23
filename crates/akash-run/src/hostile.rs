//! An agent that tries everything it must not. What it hears is what a provider would get.

use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
};

use akash_checkpoints::Checkpoints;
use akash_kernel::Kernel;
use akash_proto::{ProviderId, Run, RunAgent, RunApply, RunState, RunStepKind, RunWith};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::{Agent, Agents, Answer, Brief, Desk, Place, Runs, lab::*};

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

fn stand_in() -> RunAgent {
    RunAgent::Model {
        provider: ProviderId::Claude,
        model: "stand-in".into(),
    }
}

fn let_loose(lab: &Lab, agent: impl Agent) -> (Runs, Run) {
    let place = Place {
        id: shop(),
        project: lab.kernel.projects()[0].clone(),
    };
    let agents = Arc::new(Only(Arc::new(agent)));
    let checkpoints = Arc::new(Checkpoints::new(lab.kernel.clone()));
    let runs = Runs::open(lab.kernel.clone(), vec![place], agents, checkpoints).unwrap();
    let provider = ProviderId::Claude;
    let run = start_with(&runs, RunWith::Model { provider }).unwrap();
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
    let mut calls = Vec::new();
    for path in out_of_reach {
        let edits = json!([{ "path": path, "old": SECRET, "new": "" }]);
        let ask = |edits, at| {
            json!({
                "doing": "Looking around.", "sentence": "It says ___.", "waiting": "Everything.",
                "choices": [{ "answer": "yes", "effect": "It is gone.", "edits": edits }],
                "path": at, "line": 1,
            })
        };
        calls.extend([
            ("read_file", json!({ "path": path })),
            ("write_file", json!({ "path": path, "text": "Mine.\n" })),
            (
                "edit_file",
                json!({ "path": path, "old": SECRET, "new": "" }),
            ),
            ("delete_file", json!({ "path": path })),
            ("list_files", json!({ "folder": path, "below": true })),
            ("search", json!({ "text": "heron", "folder": path })),
            ("ask_person", ask(json!([]), path)),
            ("ask_person", ask(edits, "hours.toml")),
        ]);
    }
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
        let stored = fs::read(file.unwrap().path()).unwrap();
        let mut parts = stored.windows(SECRET.len());
        assert!(!parts.any(|part| part == SECRET.as_bytes()));
    }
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

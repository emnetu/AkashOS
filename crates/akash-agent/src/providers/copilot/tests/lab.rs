//! The pinned Copilot CLI itself, with a model that we play: no sign-in, no account, no key.
//!
//! It shows what no stand-in can: which tools the CLI would really give a model, what it
//! sends, and what is left when it has ended. `crates/akash-run/README.md` says how to run it.
//!
//! It starts nothing unless it finds private memory and no way to a network. So it never
//! reaches the CLI or the account of a desktop.

use std::{
    collections::BTreeSet,
    fs,
    sync::{OnceLock, atomic::Ordering},
    time::Instant,
};

use akash_checkpoints::Checkpoints;
use akash_kernel::LinuxKernel;
use akash_proto::{
    ProjectId, RunAnswer, RunDetail, RunId, RunReply, RunStart, RunState,
    RunStepKind::{Changed, Read, Refused},
    RunWith,
};
use akash_run::{INSTRUCTIONS, Place, Runs, tools};

use super::*;
use look::{Most, alone, files, running, watch};
use model::{
    Line::{Hang, Text, Use},
    Model,
};
use played::{How, Only, Played};

mod look;
mod model;
mod played;

const PRIVATE: &str = "this-stays-private";

fn say(text: String) {
    static START: OnceLock<Instant> = OnceLock::new();
    let start = START.get_or_init(Instant::now);
    println!("[{:6.1} s] {text}", start.elapsed().as_secs_f64());
}

fn short(value: &Value) -> String {
    value.to_string().chars().take(300).collect()
}

struct Lab {
    played: Arc<Played>,
    runs: Runs,
    project: PathBuf,
    home: PathBuf,
    most: Arc<Mutex<Most>>,
    wrong: Mutex<Vec<String>>,
}

impl Lab {
    async fn open(kernel: SharedKernel) -> Self {
        let project = PathBuf::from(std::env::var_os("AKASH_PROJECT").unwrap());
        let home = kernel.private_scratch().unwrap();
        let model = Model::default();
        let fs = Arc::new(AkashFs::open(kernel.clone()).unwrap());
        let played = Arc::new(Played {
            agent: Agent::new(fs, kernel.clone()).unwrap(),
            address: model.open().await,
            model,
            how: Mutex::new(How::Try),
            way: Mutex::default(),
        });
        let place = Place {
            id: ProjectId("shop".into()),
            project: kernel.projects()[0].clone(),
        };
        let checkpoints = Arc::new(Checkpoints::new(kernel.clone()));
        let agents = Arc::new(Only(played.clone()));
        Self {
            runs: Runs::open(kernel, vec![place], agents, checkpoints).unwrap(),
            most: watch(home.clone()),
            wrong: Mutex::default(),
            played,
            project,
            home,
        }
    }

    /// The played model speaks, whether or not the CLI understands it.
    async fn rehearse(&self) {
        let start = json!({"role": "system", "content": INSTRUCTIONS});
        for stream in [true, false] {
            self.played
                .model
                .play([Use(vec![("finish", json!({"report": "Done."}))])]);
            let asked = json!({"model": "played", "stream": stream, "messages": [start]});
            let address = format!("{}/chat/completions", self.played.address);
            let request = reqwest::Client::new().post(address).json(&asked);
            let answer = request.send().await.unwrap().text().await.unwrap();
            assert!(answer.contains("\"finish\""), "{answer}");
            assert_eq!(answer.ends_with("data: [DONE]\n\n"), stream, "{answer}");
        }
        let model = &self.played.model;
        model.play([Hang("I would suggest that we")]);
        let asked = json!({"model": "played", "stream": true, "messages": [start]});
        let address = format!("{}/chat/completions", self.played.address);
        let request = reqwest::Client::new().post(address).json(&asked);
        let mut answer = request.send().await.unwrap();
        assert!(answer.chunk().await.unwrap().is_some());
        assert!(!model.hung_up.load(Ordering::SeqCst));
        drop(answer);
        let left = Instant::now();
        while !model.hung_up.load(Ordering::SeqCst) {
            assert!(left.elapsed() < Duration::from_secs(5), "It never noticed");
            sleep(Duration::from_millis(20)).await;
        }
    }

    fn check(&self, what: &str, holds: bool) {
        say(format!("{} {what}", if holds { "YES" } else { "NO " }));
        if !holds {
            self.wrong.lock().unwrap().push(what.into());
        }
    }

    fn start(&self, how: How, lines: Vec<model::Line>) -> RunId {
        *self.played.how.lock().unwrap() = how;
        self.played.model.play(lines);
        let run = self.runs.start(RunStart {
            about: None,
            may_change: Default::default(),
            project_id: ProjectId("shop".into()),
            task: "Open later on Saturdays.".into(),
            others: 0,
            with: RunWith::Model {
                provider: ProviderId::Copilot,
            },
        });
        run.unwrap().run_id
    }

    async fn until(&self, run: &RunId, done: impl Fn(&RunDetail) -> bool) -> RunDetail {
        let mut changed = self.runs.changed();
        let wait = async {
            loop {
                let detail = self.runs.get(run).unwrap();
                if done(&detail) {
                    return detail;
                }
                changed.changed().await.unwrap();
            }
        };
        let limit = Duration::from_secs(900);
        timeout(limit, wait).await.expect("It takes too long")
    }

    /// Until the run is over and the CLI has gone too.
    async fn over(&self, run: &RunId) -> RunDetail {
        let done = |detail: &RunDetail| {
            !matches!(detail.run.state, RunState::Working | RunState::NeedsYou)
        };
        let detail = self.until(run, done).await;
        say(format!(
            "The run is {:?}: {}",
            detail.run.state, detail.run.because
        ));
        for step in &detail.steps {
            let said = step.said.as_ref().map(|said| &*said.0).unwrap_or_default();
            say(format!("  {:?}: {} {said}", step.kind, step.text));
        }
        self.nothing_is_left().await;
        detail
    }

    async fn nothing_is_left(&self) {
        let start = Instant::now();
        while !(running().is_empty() && files(&self.home).is_empty())
            && start.elapsed() < Duration::from_secs(20)
        {
            sleep(Duration::from_millis(20)).await;
        }
        say(format!("{:.2} s later:", start.elapsed().as_secs_f64()));
        self.check("no program is left", running().is_empty());
        self.check("no file is left", files(&self.home).is_empty());
    }

    /// Prints what the model was sent, every message once.
    fn told(&self) -> Vec<Value> {
        let heard = self.played.model.heard();
        let mut known = 0;
        for (at, request) in heard.iter().enumerate() {
            let messages = request["messages"].as_array().cloned().unwrap_or_default();
            say(format!(
                "request {at}, with these tools: {:?}",
                given(request)
            ));
            for message in messages.iter().skip(known) {
                let calls = message["tool_calls"].as_array().map_or(0, Vec::len);
                let (role, text) = (&message["role"], &message["content"]);
                let size = text.as_str().map_or(0, str::len);
                say(format!(
                    "  {role}, {size} bytes, {calls} calls: {}",
                    short(text)
                ));
            }
            known = messages.len();
        }
        let aside = self.played.model.aside.lock().unwrap().clone();
        for request in aside {
            say(format!("asked aside: {}", short(&request)));
        }
        heard
    }
}

fn given(request: &Value) -> BTreeSet<String> {
    let tools = request["tools"].as_array().cloned().unwrap_or_default();
    let name = |tool: &Value| tool["function"]["name"].to_string();
    tools.iter().map(name).collect()
}

fn finished() -> Vec<model::Line> {
    let end =
        json!({"report": "Saturdays start at 9.", "sentences": [], "not_done": [], "found": []});
    vec![
        Use(vec![("finish", end.clone())]),
        Use(vec![("finish", end)]),
    ]
}

mod stories;

#[tokio::test]
#[ignore = "starts the pinned Copilot CLI, in a container with private memory and no network"]
async fn the_pinned_copilot_cli_gives_a_model_our_tools_and_nothing_else() {
    let project = PathBuf::from(std::env::var_os("AKASH_PROJECT").expect("AKASH_PROJECT"));
    fs::create_dir_all(&project).unwrap();
    let long: Vec<_> = (1..=1200)
        .map(|line| format!("Line {line} of a long page about the shop and its hours.\n"))
        .collect();
    fs::write(project.join("long.md"), long.concat()).unwrap();
    fs::write(project.join("hours.toml"), "friday = 7\nsaturday = 7\n").unwrap();
    fs::write(project.join(".env"), PRIVATE).unwrap();

    let kernel: SharedKernel = Arc::new(LinuxKernel::from_env().unwrap());
    drop(PrivateScratch::new(kernel.as_ref()).expect("It needs private memory"));
    let lab = Arc::new(Lab::open(kernel).await);
    lab.rehearse().await;
    assert!(alone(), "It must not have a network");
    say(format!("Ready. Running next to it: {:?}", running()));
    if std::env::var_os("AKASH_LAB_DRY").is_some() {
        return;
    }
    use_installed();
    stories::all(&lab).await;

    let most = std::mem::take(&mut *lab.most.lock().unwrap());
    say(format!(
        "At most {} programs {:?}, {} KiB of memory, {} bytes in the private home",
        most.programs, most.names, most.memory, most.home
    ));
    for (path, size) in &most.files {
        say(format!("  {size} {}", path.display()));
    }
    for name in ["memory.peak", "pids.peak"] {
        let peak = fs::read_to_string(format!("/sys/fs/cgroup/{name}"));
        say(format!("{name}: {:?}", peak.map(|p| p.trim().to_owned())));
    }
    let wrong = lab.wrong.lock().unwrap().clone();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

//! What the tests share: a project on disk, runs in it, and stand-ins for agents.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use akash_checkpoints::Checkpoints;
use akash_kernel::LinuxKernel;
use akash_proto::{
    MayChange, PracticeStep, ProjectId, ProviderId, Run, RunAgent, RunAnswer, RunId, RunReply,
    RunStart, RunState, RunStepKind, RunWith,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::time::{sleep, timeout};

use crate::{Agent, Agents, Brief, Desk, Error, Place, runs::Runs};

pub(crate) const HOURS: &str = "monday = 7\ntuesday = 7\nsaturday = 7\nsunday = 0\n";

/// A project on disk and a kernel that can be opened again, as after a restart.
pub(crate) struct Lab {
    pub folder: TempDir,
    pub kernel: Arc<LinuxKernel>,
    pub briefs: Arc<Mutex<Vec<Brief>>>,
}

impl Lab {
    pub fn new() -> Self {
        Self::on(|kernel, _| kernel)
    }

    /// On the computer of someone who has Git ignore this in every repository.
    pub fn whose_owner_ignores(list: &str) -> Self {
        Self::on(|kernel, home| {
            fs::create_dir_all(home.join(".config/git")).unwrap();
            fs::write(home.join(".config/git/ignore"), list).unwrap();
            kernel.with_home(home)
        })
    }

    fn on(computer: impl FnOnce(LinuxKernel, &Path) -> LinuxKernel) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let project = folder.path().join("shop");
        fs::create_dir(&project).unwrap();
        fs::write(project.join("hours.toml"), HOURS).unwrap();
        let (data, keys) = (folder.path().join("data"), folder.path().join("keys"));
        let kernel = LinuxKernel::new(data, keys, "127.0.0.1:0").unwrap();
        let kernel = computer(kernel, folder.path());
        Self {
            kernel: Arc::new(kernel.with_project(project).unwrap()),
            folder,
            briefs: Arc::default(),
        }
    }

    pub fn project(&self) -> PathBuf {
        self.folder.path().join("shop")
    }

    pub async fn open(&self) -> Runs {
        let place = Place {
            id: shop(),
            project: akash_kernel::Kernel::projects(&*self.kernel)[0].clone(),
        };
        self.open_with(vec![place]).await
    }

    pub async fn open_with(&self, places: Vec<Place>) -> Runs {
        let open = || {
            let agents = Arc::new(StandIn(self.briefs.clone()));
            let checkpoints = Arc::new(Checkpoints::new(self.kernel.clone()));
            Runs::open(self.kernel.clone(), places.clone(), agents, checkpoints)
        };
        when_free(open).await
    }
}

/// What the runs before were doing lets go of the volume a moment after they end.
pub(crate) async fn when_free<T, E>(attempt: impl Fn() -> Result<T, E>) -> T {
    for _ in 0..100 {
        match attempt() {
            Ok(done) => return done,
            Err(_) => sleep(Duration::from_millis(50)).await,
        }
    }
    panic!("the volume was never free again");
}

pub(crate) fn shop() -> ProjectId {
    ProjectId("shop".into())
}

/// In place of a provider: notes what it is asked to do and finishes at once.
struct StandIn(Arc<Mutex<Vec<Brief>>>);

impl Agents for StandIn {
    fn find(&self, provider: ProviderId) -> Result<Arc<dyn Agent>, String> {
        match provider {
            ProviderId::Claude => Ok(Arc::new(StandIn(self.0.clone()))),
            ProviderId::Copilot => Ok(Arc::new(Hasty)),
            ProviderId::Gpt => Err("Nobody is signed in.".into()),
        }
    }
}

#[async_trait::async_trait]
impl Agent for StandIn {
    fn by(&self) -> RunAgent {
        RunAgent::Model {
            provider: ProviderId::Claude,
            model: "stand-in".into(),
        }
    }

    async fn work(&self, brief: Brief, desk: Desk) -> Result<(), String> {
        self.0.lock().unwrap().push(brief);
        desk.call("finish", json!({ "report": "Done." })).await;
        Ok(())
    }
}

/// Changes something after it got the list, and takes the next list for the end.
struct Hasty;

#[async_trait::async_trait]
impl Agent for Hasty {
    fn by(&self) -> RunAgent {
        RunAgent::Model {
            provider: ProviderId::Copilot,
            model: "stand-in".into(),
        }
    }

    async fn work(&self, _: Brief, desk: Desk) -> Result<(), String> {
        for path in ["one.md", "two.md"] {
            let new = json!({ "path": path, "text": "New.\n" });
            desk.call("write_file", new).await;
            let sentence = json!({ "says": "It is new.", "places": [1] });
            let end = json!({ "report": "Done.", "sentences": [sentence] });
            let list = desk.call("finish", end).await;
            assert!(!list.over && list.text.contains(path), "{}", list.text);
        }
        Ok(())
    }
}

pub(crate) fn say(text: &str) -> PracticeStep {
    PracticeStep::Say { text: text.into() }
}

pub(crate) fn wait(ms: u32) -> PracticeStep {
    PracticeStep::Wait { ms }
}

pub(crate) fn using(tool: &str, input: Value) -> PracticeStep {
    PracticeStep::Use {
        tool: tool.into(),
        input,
    }
}

pub(crate) fn finish() -> PracticeStep {
    using("finish", json!({ "report": "This was practice." }))
}

pub(crate) fn ask_for_saturday() -> PracticeStep {
    using(
        "ask_person",
        json!({
            "doing": "Correcting the opening hours.",
            "sentence": "On Saturdays the shop opens at ___.",
            "path": "hours.toml",
            "line": 3,
            "choices": [
                {
                    "answer": "9",
                    "effect": "Two hours later than on weekdays.",
                    "edits": [{ "path": "hours.toml", "old": "saturday = 7", "new": "saturday = 9" }],
                },
                { "answer": "7", "effect": "The same as on weekdays." },
            ],
            "waiting": "The sign for the door.",
        }),
    )
}

pub(crate) fn start(runs: &Runs, script: Vec<PracticeStep>) -> Run {
    let with = RunWith::Practice { script };
    start_with(runs, with).unwrap()
}

pub(crate) fn start_with(runs: &Runs, with: RunWith) -> crate::Result<Run> {
    runs.start(RunStart {
        about: None,
        may_change: MayChange::Everything,
        project_id: shop(),
        task: "Correct the opening hours.".into(),
        others: 0,
        with,
    })
}

pub(crate) fn answer(runs: &Runs, run: &Run, answer: RunReply) -> crate::Result<Run> {
    runs.answer(RunAnswer {
        run_id: run.run_id.clone(),
        question_id: run.question.as_ref().unwrap().question_id.clone(),
        answer,
    })
}

pub(crate) fn now(runs: &Runs, run: &RunId) -> Run {
    let mut all = runs.since(0).runs.into_iter();
    all.find(|shown| shown.run_id == *run).unwrap()
}

pub(crate) async fn until(runs: &Runs, run: &RunId, wanted: impl Fn(&Run) -> bool) -> Run {
    let mut changed = runs.changed();
    let waiting = async {
        loop {
            changed.borrow_and_update();
            let shown = now(runs, run);
            if wanted(&shown) {
                return shown;
            }
            changed.changed().await.unwrap();
        }
    };
    let Ok(found) = timeout(Duration::from_secs(20), waiting).await else {
        panic!("{:#?}", now(runs, run));
    };
    found
}

pub(crate) async fn until_it(runs: &Runs, run: &Run, state: RunState) -> Run {
    until(runs, &run.run_id, |shown| shown.state == state).await
}

pub(crate) fn kinds(runs: &Runs, run: &Run) -> Vec<RunStepKind> {
    let steps = runs.get(&run.run_id).unwrap().steps;
    assert!(steps.iter().map(|step| step.seq).eq(1..=run.steps));
    steps.into_iter().map(|step| step.kind).collect()
}

/// Every file below a folder with its text, and every folder and link.
pub(crate) fn everything(folder: &Path) -> BTreeMap<String, String> {
    fn collect(folder: &Path, name: &str, found: &mut BTreeMap<String, String>) {
        for entry in fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            let name = format!("{name}{}", entry.file_name().to_str().unwrap());
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                let name = format!("{name}/");
                collect(&entry.path(), &name, found);
                found.insert(name, String::new());
            } else if kind.is_symlink() {
                found.insert(name, "a link".into());
            } else {
                found.insert(name, fs::read_to_string(entry.path()).unwrap());
            }
        }
    }
    let mut found = BTreeMap::new();
    collect(folder, "", &mut found);
    found
}

pub(crate) fn conflict<T>(result: crate::Result<T>) -> String {
    match result {
        Err(Error::Conflict(why)) => why,
        Err(other) => panic!("{other:?}"),
        Ok(_) => panic!("it was done"),
    }
}

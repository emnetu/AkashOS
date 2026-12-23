use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use akash_checkpoints::Checkpoints;
use akash_kernel::LinuxKernel;
use akash_proto::{
    Deed, Pace, PracticeStep, ProjectId, ProviderId, QuestionState, Run, RunAgent, RunAnswer,
    RunId, RunReply, RunResume, RunStart, RunState, RunStepKind, RunWith,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::time::{sleep, timeout};

use crate::{Agent, Agents, Brief, Desk, Error, Place, Runs};

const HOURS: &str = "monday = 7\ntuesday = 7\nsaturday = 7\nsunday = 0\n";

/// A project on disk and a kernel that can be opened again, as after a restart.
struct Lab {
    folder: TempDir,
    kernel: Arc<LinuxKernel>,
    briefs: Arc<Mutex<Vec<Brief>>>,
}

impl Lab {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let project = folder.path().join("shop");
        fs::create_dir(&project).unwrap();
        fs::write(project.join("hours.toml"), HOURS).unwrap();
        let (data, keys) = (folder.path().join("data"), folder.path().join("keys"));
        let kernel = LinuxKernel::new(data, keys, "127.0.0.1:0").unwrap();
        Self {
            kernel: Arc::new(kernel.with_project(project).unwrap()),
            folder,
            briefs: Arc::default(),
        }
    }

    fn project(&self) -> PathBuf {
        self.folder.path().join("shop")
    }

    async fn open(&self) -> Runs {
        let place = Place {
            id: shop(),
            project: akash_kernel::Kernel::projects(&*self.kernel)[0].clone(),
        };
        // What the runs before were doing lets go of the volume a moment after they end.
        for _ in 0..100 {
            let agents = Arc::new(StandIn(self.briefs.clone()));
            let checkpoints = Arc::new(Checkpoints::new(self.kernel.clone()));
            let places = vec![place.clone()];
            match Runs::open(self.kernel.clone(), places, agents, checkpoints) {
                Ok(runs) => return runs,
                Err(_) => sleep(Duration::from_millis(50)).await,
            }
        }
        panic!("the volume was never free again");
    }
}

fn shop() -> ProjectId {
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

fn say(text: &str) -> PracticeStep {
    PracticeStep::Say { text: text.into() }
}

fn wait(ms: u32) -> PracticeStep {
    PracticeStep::Wait { ms }
}

fn using(tool: &str, input: Value) -> PracticeStep {
    PracticeStep::Use {
        tool: tool.into(),
        input,
    }
}

fn finish() -> PracticeStep {
    using("finish", json!({ "report": "This was practice." }))
}

fn ask_for_saturday() -> PracticeStep {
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

fn start(runs: &Runs, script: Vec<PracticeStep>) -> Run {
    let with = RunWith::Practice { script };
    start_with(runs, with).unwrap()
}

fn start_with(runs: &Runs, with: RunWith) -> crate::Result<Run> {
    runs.start(RunStart {
        project_id: shop(),
        task: "Correct the opening hours.".into(),
        with,
    })
}

fn answer(runs: &Runs, run: &Run, answer: RunReply) -> crate::Result<Run> {
    runs.answer(RunAnswer {
        run_id: run.run_id.clone(),
        question_id: run.question.as_ref().unwrap().question_id.clone(),
        answer,
    })
}

fn now(runs: &Runs, run: &RunId) -> Run {
    let mut all = runs.since(0).runs.into_iter();
    all.find(|shown| shown.run_id == *run).unwrap()
}

async fn until(runs: &Runs, run: &RunId, wanted: impl Fn(&Run) -> bool) -> Run {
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

async fn until_it(runs: &Runs, run: &Run, state: RunState) -> Run {
    until(runs, &run.run_id, |shown| shown.state == state).await
}

fn kinds(runs: &Runs, run: &Run) -> Vec<RunStepKind> {
    let steps = runs.get(&run.run_id).unwrap().steps;
    assert!(steps.iter().map(|step| step.seq).eq(1..=run.steps));
    steps.into_iter().map(|step| step.kind).collect()
}

fn conflict<T>(result: crate::Result<T>) -> String {
    match result {
        Err(Error::Conflict(why)) => why,
        Err(other) => panic!("{other:?}"),
        Ok(_) => panic!("it was done"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_ends_an_agent_in_the_middle_of_a_sentence() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let words = "one two three four five six seven eight nine ten ".repeat(20);
    let run = start(&runs, vec![say(&words), finish()]);
    let begun = |run: &Run| run.saying.as_ref().is_some_and(|said| said.0.len() > 20);
    until(&runs, &run.run_id, begun).await;

    let stopped = runs.stop(&run.run_id).unwrap();
    assert_eq!(stopped.state, RunState::Stopped);
    assert_eq!(stopped.saying, None);
    let steps = runs.get(&run.run_id).unwrap().steps;
    let [.., said, end] = &steps[..] else {
        panic!("{steps:#?}");
    };
    assert_eq!(said.text, "Was in the middle of saying this.");
    let said = &said.said.as_ref().unwrap().0;
    assert!(words.starts_with(said) && said.len() < words.len() / 2);
    assert_eq!(end.kind, RunStepKind::Stopped);

    let cursor = runs.since(0).cursor;
    sleep(Duration::from_millis(300)).await;
    assert!(runs.since(cursor).runs.is_empty());
    assert_eq!(runs.stop(&run.run_id).unwrap(), stopped);
}

#[tokio::test(flavor = "multi_thread")]
async fn sixteen_agents_work_at_once_and_no_more() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let long = || vec![wait(600_000)];
    let working: Vec<Run> = (0..16).map(|_| start(&runs, long())).collect();
    let practice = RunWith::Practice { script: long() };
    let full = start_with(&runs, practice.clone());
    assert!(matches!(full, Err(Error::Full(_))));

    runs.stop(&working[3].run_id).unwrap();
    start_with(&runs, practice).unwrap();
    let again = RunResume {
        run_id: working[3].run_id.clone(),
        words: None,
    };
    assert!(matches!(runs.resume(again), Err(Error::Full(_))));
    let standing = runs.standing(&shop()).unwrap();
    assert_eq!(standing.line, "16 practice runs are at work.");
    assert_eq!(standing.pace, Pace::Working);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_brings_its_lines_and_is_seen_to_be_read() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let run = start(&runs, vec![ask_for_saturday(), wait(200), finish()]);
    let asking = until_it(&runs, &run, RunState::NeedsYou).await;
    let question = asking.question.clone().unwrap();
    let place = question.place.as_ref().unwrap();
    assert_eq!((place.line, place.first_line), (3, 1));
    assert_eq!(place.lines[2], "saturday = 7");
    let writes = &question.choices[0].writes[0];
    assert_eq!((writes.line, writes.was.len()), (3, 1));
    assert_eq!(writes.becomes, ["saturday = 9"]);
    assert!(question.choices[1].writes.is_empty());

    let need = runs.standing(&shop()).unwrap().needs.remove(0);
    assert_eq!(
        need.asks,
        "A practice run asks: “On Saturdays the shop opens at ….”"
    );
    assert_eq!(need.offers[1].label, "“7”");
    let deed = Deed::AnswerRun {
        run: run.run_id.clone(),
        question: question.question_id.clone(),
        choice: 0,
    };
    assert_eq!(need.offers[0].deed, deed);

    let no_such = answer(&runs, &asking, RunReply::Choice { choice: 2 });
    assert!(matches!(no_such, Err(Error::Invalid(_))));
    // It said that only the person can know this.
    let left = answer(&runs, &asking, RunReply::Agent);
    assert!(matches!(left, Err(Error::Invalid(_))));

    let answered = answer(&runs, &asking, RunReply::Choice { choice: 0 }).unwrap();
    let state = answered.question.unwrap().state;
    let QuestionState::Answered { used, .. } = state else {
        panic!("{state:?}");
    };
    assert_eq!(used.unwrap().lines[2], "saturday = 9");
    let twice = conflict(answer(&runs, &asking, RunReply::Choice { choice: 1 }));
    assert!(twice.contains("already has an answer"), "{twice}");

    let done = until_it(&runs, &run, RunState::Ready).await;
    let state = done.question.as_ref().unwrap().state.clone();
    let QuestionState::Answered { read_ms, .. } = state else {
        panic!("{state:?}");
    };
    assert!(read_ms.is_some());
    use RunStepKind::*;
    let steps = [Started, Looked, Asked, Answered, Changed, Looked, Finished];
    assert_eq!(kinds(&runs, &done), steps);
    assert_eq!(done.changed, 1);
    let hours = fs::read_to_string(lab.project().join("hours.toml")).unwrap();
    assert_eq!(hours, HOURS);
}

#[tokio::test(flavor = "multi_thread")]
async fn words_count_as_used_where_the_agent_changes_what_it_asked_about() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let edit = |old: &str, new: &str| {
        let input = json!({ "path": "hours.toml", "old": old, "new": new });
        using("edit_file", input)
    };
    let script = vec![
        ask_for_saturday(),
        edit("sunday = 0", "sunday = 1"),
        wait(300),
        edit("saturday = 7", "saturday = 8"),
        finish(),
    ];
    let run = start(&runs, script);
    let asking = until_it(&runs, &run, RunState::NeedsYou).await;
    let text = "Open at eight.".to_owned();
    answer(&runs, &asking, RunReply::Words { text }).unwrap();
    let used = |run: &Run| match run.question.as_ref().map(|question| &question.state) {
        Some(QuestionState::Answered { used, .. }) => used.clone(),
        other => panic!("{other:?}"),
    };
    let elsewhere = until(&runs, &run.run_id, |run| run.changed == 1).await;
    assert_eq!(used(&elsewhere), None);
    let there = until(&runs, &run.run_id, |run| used(run).is_some()).await;
    assert_eq!(used(&there).unwrap().lines[2], "saturday = 8");
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_restart_nobody_works_and_an_answer_sets_the_agent_to_work_again() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let asking = start(&runs, vec![ask_for_saturday(), finish()]);
    let asking = until_it(&runs, &asking, RunState::NeedsYou).await;
    let working = start(&runs, vec![say("Now I work."), wait(600_000), finish()]);
    until(&runs, &working.run_id, |run| run.steps == 3).await;
    let before = runs.since(0).cursor;
    drop(runs);

    let runs = lab.open().await;
    assert!(runs.since(0).cursor > before);
    assert_eq!(now(&runs, &asking.run_id), asking);
    let stopped = now(&runs, &working.run_id);
    assert_eq!(stopped.state, RunState::Stopped);
    assert!(stopped.because.starts_with("AkashOS was restarted"));
    let standing = runs.standing(&shop()).unwrap();
    assert_eq!(
        standing.line,
        "1 practice run waits for your answer, 1 stopped when AkashOS was restarted."
    );

    answer(&runs, &asking, RunReply::Choice { choice: 1 }).unwrap();
    let done = until_it(&runs, &asking, RunState::Ready).await;
    use RunStepKind::*;
    let steps = [Started, Looked, Asked, Answered, Finished];
    assert_eq!(kinds(&runs, &done), steps);

    let on = |words: Option<&str>| {
        runs.resume(RunResume {
            run_id: working.run_id.clone(),
            words: words.map(str::to_owned),
        })
    };
    assert_eq!(on(None).unwrap().state, RunState::Working);
    assert!(conflict(on(None)).contains("at work already"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_follows_its_lines_and_is_taken_back_when_they_are_gone() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let hours = lab.project().join("hours.toml");
    let again = using(
        "ask_person",
        json!({
            "doing": "Correcting the opening hours.",
            "sentence": "On Saturdays the shop opens at ___.",
            "path": "hours.toml",
            "line": 5,
            "waiting": "The sign for the door.",
        }),
    );
    let run = start(&runs, vec![ask_for_saturday(), again, finish()]);
    let first = until_it(&runs, &run, RunState::NeedsYou).await;
    let look = || runs.0.check_questions(true);
    let question = |run: &Run| run.question.clone().unwrap();

    look();
    assert_eq!(now(&runs, &run.run_id), first);
    fs::write(&hours, format!("# Hours\n{HOURS}")).unwrap();
    look();
    let moved = now(&runs, &run.run_id);
    assert_eq!(question(&moved).question_id, question(&first).question_id);
    assert_eq!(question(&moved).place.unwrap().line, 4);
    assert_eq!(question(&moved).choices[0].writes[0].line, 4);

    // An editor that is just saving. One look isn't enough to disturb anyone.
    fs::write(&hours, "").unwrap();
    look();
    fs::write(&hours, format!("# Hours\n{HOURS}")).unwrap();
    look();
    assert_eq!(now(&runs, &run.run_id), moved);

    let other = HOURS.replace("saturday = 7", "saturday = 10");
    fs::write(&hours, format!("# Hours\n\n{other}")).unwrap();
    look();
    look();
    let asked_again = |run: &Run| run.question.as_ref().unwrap().question_id.0 == "2";
    let second = until(&runs, &run.run_id, asked_again).await;
    assert_eq!(second.state, RunState::NeedsYou);
    assert_eq!(question(&second).first, question(&first).question_id);
    assert_eq!(question(&second).asked_ms, question(&first).asked_ms);
    assert_eq!(question(&second).place.unwrap().lines[3], "saturday = 10");
    let late = conflict(answer(&runs, &moved, RunReply::Choice { choice: 0 }));
    assert!(late.contains("something else"), "{late}");

    fs::remove_file(&hours).unwrap();
    look();
    look();
    let done = until_it(&runs, &run, RunState::Ready).await;
    let QuestionState::Withdrawn { why, path, .. } = question(&done).state else {
        panic!("{done:#?}");
    };
    assert_eq!(path.as_deref(), Some("hours.toml"));
    assert!(why.contains("could go on without an answer"), "{why}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_nobody_waits_with_says_what_is_outdated() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let run = start(&runs, vec![ask_for_saturday(), finish()]);
    until_it(&runs, &run, RunState::NeedsYou).await;
    drop(runs);

    let runs = lab.open().await;
    let hours = lab.project().join("hours.toml");
    let look = || {
        runs.0.check_questions(true);
        let need = runs.standing(&shop()).unwrap().needs.remove(0);
        let question = now(&runs, &run.run_id).question.unwrap();
        (question.outdated, need.offers.len())
    };
    assert_eq!(look(), (vec![], 2));
    fs::write(&hours, "").unwrap();
    look();
    assert_eq!(look(), (vec!["hours.toml".to_owned()], 0));
    fs::write(&hours, HOURS).unwrap();
    assert_eq!(look(), (vec![], 2));

    // The answer still counts, but its lines can't be put anywhere now.
    fs::write(&hours, "closed = true\n").unwrap();
    let asking = now(&runs, &run.run_id);
    answer(&runs, &asking, RunReply::Choice { choice: 0 }).unwrap();
    let done = until_it(&runs, &run, RunState::Ready).await;
    assert_eq!(done.changed, 0);
    assert!(done.question.unwrap().choices[0].writes.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_finished_run_goes_back_with_the_persons_words() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let model = |provider| start_with(&runs, RunWith::Model { provider });
    assert_eq!(conflict(model(ProviderId::Gpt)), "Nobody is signed in.");
    let run = model(ProviderId::Claude).unwrap();
    let done = until_it(&runs, &run, RunState::Ready).await;
    assert_eq!(done.report.unwrap().0, "Done.");

    let back = |words: Option<&str>| {
        runs.resume(RunResume {
            run_id: run.run_id.clone(),
            words: words.map(str::to_owned),
        })
    };
    assert!(conflict(back(None)).contains("what should be different"));
    let on = back(Some(" Leave Sunday alone. ")).unwrap();
    assert_eq!((on.state, on.report), (RunState::Working, None));
    until_it(&runs, &run, RunState::Ready).await;

    let briefs = lab.briefs.lock().unwrap();
    assert!(briefs[0].before.is_none());
    let opening = briefs[1].opening();
    assert!(opening.contains("Correct the opening hours."));
    assert!(opening.contains("Finished and handed over its work. “Done.”"));
    assert!(opening.contains("Now the person says to you:\nLeave Sunday alone."));
}

#[tokio::test(flavor = "multi_thread")]
async fn updates_tell_what_changed_and_what_is_gone() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let one = start(&runs, vec![finish()]);
    until_it(&runs, &one, RunState::Ready).await;
    let two = start(&runs, vec![wait(600_000)]);
    until(&runs, &two.run_id, |run| run.steps == 2).await;
    let all = runs.since(0);
    let ids: Vec<_> = all.runs.iter().map(|run| &run.run_id).collect();
    assert_eq!(ids, [&two.run_id, &one.run_id]);

    assert!(conflict(runs.remove(&two.run_id)).contains("Stop this agent first"));
    runs.stop(&two.run_id).unwrap();
    let news = runs.since(all.cursor);
    assert_eq!(news.runs.len(), 1);
    assert_eq!(news.present, None);
    runs.remove(&one.run_id).unwrap();
    let news = runs.since(news.cursor);
    assert!(news.runs.is_empty());
    assert_eq!(news.present, Some(vec![two.run_id.clone()]));
    assert!(matches!(runs.get(&one.run_id), Err(Error::Missing(_))));
    assert!(runs.0.store.steps(&one.run_id).unwrap().is_empty());

    // From before this store was lost: everything is new.
    assert_eq!(runs.since(u64::MAX).runs.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_demonstration_works_without_a_script_and_is_always_called_practice() {
    let lab = Lab::new();
    fs::write(lab.project().join("practice-run.md"), "Mine.\n").unwrap();
    let runs = lab.open().await;
    let run = start(&runs, Vec::new());
    assert_eq!(run.by, RunAgent::Practice);
    let asking = until_it(&runs, &run, RunState::NeedsYou).await;
    let writes = &asking.question.as_ref().unwrap().choices[0].writes;
    assert_eq!(writes[0].path, "practice-run-2.md");
    answer(&runs, &asking, RunReply::Agent).unwrap();
    let done = until_it(&runs, &run, RunState::Ready).await;
    assert_eq!(done.changed, 2);
    let quiet = "It doesn't mention 1 of the places it changed. It says that 1 thing isn't done.";
    assert!(done.because.ends_with(quiet), "{}", done.because);
    assert!(done.report.unwrap().0.contains("No model took part"));
    let detail = runs.get(&run.run_id).unwrap();
    assert!(detail.steps[0].text.contains("No model takes part"));

    let back = runs.resume(RunResume {
        run_id: run.run_id.clone(),
        words: Some("Another colour, please.".into()),
    });
    back.unwrap();
    let again = until_it(&runs, &run, RunState::Ready).await;
    assert_eq!((again.changed, again.because), (2, done.because));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_gets_its_places_again_after_it_changed_something() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let provider = ProviderId::Copilot;
    let run = start_with(&runs, RunWith::Model { provider }).unwrap();
    let done = until_it(&runs, &run, RunState::Ready).await;
    use RunStepKind::*;
    let steps = [Started, Looked, Changed, Looked, Changed, Looked, Finished];
    assert_eq!(kinds(&runs, &done), steps);
    assert_eq!(done.report.unwrap().0, "Done.");
    let quiet = "It doesn't say what each change is for.";
    assert!(done.because.ends_with(quiet), "{}", done.because);
}

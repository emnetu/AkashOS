//! The person decides otherwise. Here the test itself is the agent, step by step.

use akash_proto::{QuestionId, RunAgent, RunAnswer, RunApply, RunQuestion, RunReply};
use tokio::{
    join,
    sync::{mpsc, oneshot},
};

use super::*;
use crate::{
    Agent, Answer, Brief, Desk, Error,
    hostile::{let_loose, stand_in},
};

/// It works until the last part is dropped.
type AtWork = (Brief, Desk, oneshot::Sender<()>);

struct Puppet(mpsc::UnboundedSender<AtWork>);

#[async_trait::async_trait]
impl Agent for Puppet {
    fn by(&self) -> RunAgent {
        stand_in()
    }

    async fn work(&self, brief: Brief, desk: Desk) -> Result<(), String> {
        let (at_work, ended) = oneshot::channel();
        let _ = self.0.send((brief, desk, at_work));
        let _ = ended.await;
        Ok(())
    }
}

fn let_work(lab: &Lab) -> (Runs, Run, mpsc::UnboundedReceiver<AtWork>) {
    let (sender, at_work) = mpsc::unbounded_channel();
    let (runs, run) = let_loose(lab, Puppet(sender));
    (runs, run, at_work)
}

async fn take(desk: &Desk, step: PracticeStep) -> Answer {
    let PracticeStep::Use { tool, input } = step else {
        unreachable!();
    };
    desk.call(&tool, input).await
}

/// Asks, hears that the file is another one now, and finds the answer in it.
async fn find(lab: &Lab, runs: &Runs, run: &Run, desk: &Desk, question: &str, opens: u32) {
    let asks = match question {
        "1" => ask_for_saturday(),
        _ => ask_for_saturday_again(),
    };
    let writes = someone_writes(lab, runs, run, question, opens);
    let (looks, ()) = join!(take(desk, asks), writes);
    assert!(looks.text.contains("found_answer"), "{}", looks.text);
    let found = take(desk, found(&opens.to_string(), "hours.toml", 3)).await;
    assert!(!found.refused, "{}", found.text);
}

fn decide(runs: &Runs, run: &Run, question: &str, answer: RunReply) -> crate::Result<Run> {
    runs.answer(RunAnswer {
        run_id: run.run_id.clone(),
        question_id: QuestionId(question.into()),
        answer,
    })
}

fn at_nine() -> RunReply {
    RunReply::Choice { choice: 0 }
}

fn words(text: &str) -> RunReply {
    RunReply::Words { text: text.into() }
}

/// When the agent heard the answer, and the line where it used it.
fn became(question: &RunQuestion) -> (bool, Option<u32>) {
    let QuestionState::Answered { read_ms, used, .. } = &question.state else {
        panic!("{question:?}");
    };
    (read_ms.is_some(), used.as_ref().map(|place| place.line))
}

fn sign() -> PracticeStep {
    let new = json!({ "path": "sign.md", "text": "Open from 10.\n" });
    using("write_file", new)
}

fn opens(was: u32, is: u32) -> PracticeStep {
    let (old, new) = (format!("saturday = {was}"), format!("saturday = {is}"));
    let input = json!({ "path": "hours.toml", "old": old, "new": new });
    using("edit_file", input)
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_at_work_hears_what_the_person_decided_before_it_asks_or_finishes() {
    let lab = Lab::new();
    let (runs, run, mut at_work) = let_work(&lab);
    let (_, desk, working) = at_work.recv().await.unwrap();
    find(&lab, &runs, &run, &desk, "1", 10).await;
    find(&lab, &runs, &run, &desk, "2", 11).await;

    let left_to_it = decide(&runs, &run, "1", RunReply::Agent);
    let Err(Error::Invalid(why)) = left_to_it else {
        panic!("It has already decided this itself");
    };
    assert!(why.starts_with("The agent goes on with what it found."));
    let decided = decide(&runs, &run, "1", at_nine()).unwrap();
    assert_eq!(decided.state, RunState::Working);
    let shown = &decided.earlier[0].place.as_ref().unwrap().lines;
    assert!(shown.contains(&"saturday = 10".into()), "{shown:?}");
    let twice = conflict(decide(&runs, &run, "1", at_nine()));
    assert_eq!(twice, "This question already has an answer.");
    let step = runs.get(&run.run_id).unwrap().steps.pop().unwrap();
    assert_eq!(step.text, "You decided this yourself.");
    assert_eq!(step.said.unwrap().0, "9");
    desk.heard();
    assert_eq!(
        became(&now(&runs, &run.run_id).earlier[0]),
        (false, None),
        "nobody has told it yet"
    );

    let wants_to_finish = take(&desk, finish()).await;
    assert!(wants_to_finish.refused && !wants_to_finish.over);
    for part in ["You aren't finished", "chose answer 1: 9", "yourself: 10"] {
        let text = &wants_to_finish.text;
        assert!(text.contains(part), "{text}");
    }
    desk.heard();
    decide(&runs, &run, "2", words("8")).unwrap();
    let wants_to_ask = take(&desk, ask_for_saturday_again()).await;
    let text = &wants_to_ask.text;
    assert!(
        wants_to_ask.refused && text.contains("answered: 8"),
        "{text}"
    );
    assert!(!text.contains("chose answer 1: 9"), "{text}");

    let changes = take(&desk, opens(11, 8)).await;
    assert!(!changes.text.contains("The person"), "{}", changes.text);
    desk.heard();
    let run = now(&runs, &run.run_id);
    assert_eq!(became(&run.earlier[0]), (true, None));
    assert_eq!(became(run.question.as_ref().unwrap()), (true, Some(3)));

    take(&desk, finish()).await;
    assert!(take(&desk, finish()).await.over);
    drop(working);
    until_it(&runs, &run, RunState::Ready).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_decision_also_comes_with_whatever_ends_a_later_question() {
    let lab = Lab::new();
    let (runs, run, mut at_work) = let_work(&lab);
    let (_, desk, _working) = at_work.recv().await.unwrap();
    find(&lab, &runs, &run, &desk, "1", 10).await;
    find(&lab, &runs, &run, &desk, "2", 11).await;
    let asked = |question: &'static str| {
        until(&runs, &run.run_id, move |run| {
            let asks = run.question.as_ref();
            asks.is_some_and(|asks| asks.question_id.0 == question)
        })
    };

    let answers = async {
        asked("3").await;
        let decided = decide(&runs, &run, "1", at_nine()).unwrap();
        assert_eq!(decided.state, RunState::NeedsYou);
        decide(&runs, &run, "3", words("8")).unwrap();
    };
    let (heard, ()) = join!(take(&desk, ask_for_saturday_again()), answers);
    assert!(heard.text.starts_with("The person answered: 8\n"));
    assert!(heard.text.contains("chose answer 1: 9"), "{}", heard.text);

    let changes = async {
        asked("4").await;
        decide(&runs, &run, "2", words("half past nine")).unwrap();
        someone_writes(&lab, &runs, &run, "4", 12).await;
    };
    let (heard, ()) = join!(take(&desk, ask_for_saturday_again()), changes);
    assert!(heard.text.starts_with("There is no answer yet."));
    assert!(heard.text.contains("half past nine"), "{}", heard.text);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_that_has_ended_goes_on_with_what_the_person_decided() {
    let lab = Lab::new();
    let (runs, run, mut at_work) = let_work(&lab);
    let (_, desk, working) = at_work.recv().await.unwrap();
    find(&lab, &runs, &run, &desk, "1", 10).await;
    for step in [sign(), finish(), finish()] {
        take(&desk, step).await;
    }
    drop(working);
    let run = until_it(&runs, &run, RunState::Ready).await;
    let apply = RunApply {
        run_id: run.run_id.clone(),
        revision: runs.review(&run.run_id).ok().unwrap().revision,
        blocks: vec![0],
        replace: vec![],
        runs_later: vec![],
    };
    runs.apply(&apply).unwrap();
    let why = conflict(decide(&runs, &run, "1", at_nine()));
    assert_eq!(why, "Its result is in your project. Undo that first.");
    runs.undo(&run.run_id).unwrap();

    let run = decide(&runs, &run, "1", at_nine()).unwrap();
    assert_eq!(run.state, RunState::Working);
    assert_eq!(run.because, "It has your answer and goes on.");
    assert!(run.report.is_none());
    let (brief, desk, working) = at_work.recv().await.unwrap();
    let answered = brief.before.unwrap().answered;
    assert_eq!(answered.len(), 1);
    assert!(answered[0].1.contains("chose answer 1: 9"), "{answered:?}");
    let lists = take(&desk, finish()).await.text;
    assert!(!lists.contains("has decided"), "it knows that: {lists}");
    assert!(take(&desk, finish()).await.over);
    drop(working);
    until_it(&runs, &run, RunState::Ready).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_that_ends_before_it_heard_the_decision_isnt_finished() {
    let lab = Lab::new();
    let (runs, run, mut at_work) = let_work(&lab);
    let (_, desk, working) = at_work.recv().await.unwrap();
    find(&lab, &runs, &run, &desk, "1", 10).await;
    take(&desk, sign()).await;
    assert!(!take(&desk, finish()).await.refused);
    decide(&runs, &run, "1", at_nine()).unwrap();
    drop(working);
    let run = until_it(&runs, &run, RunState::Ready).await;
    assert!(run.report.is_none());
    let because = "It ended before it had heard your decision. It changed 1 file in its copy. \
                   Your project is untouched.";
    assert_eq!(run.because, because);
}

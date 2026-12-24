use std::{collections::BTreeSet, fs, sync::Arc, time::Duration};

use akash_proto::{
    AskedBy, Deed, Pace, PracticeStep, ProviderId, QuestionState, Run, RunAgent, RunReply,
    RunResume, RunState, RunStepKind, RunWith, Said,
};
use serde_json::json;
use tokio::{sync::Notify, time::sleep};

use crate::{
    Agent, Brief, Desk, Error,
    hostile::{let_loose, stand_in},
    lab::*,
};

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

/// Begins a sentence and takes it back when it is told to.
struct Hesitant(Arc<Notify>);

#[async_trait::async_trait]
impl Agent for Hesitant {
    fn by(&self) -> RunAgent {
        stand_in()
    }

    async fn work(&self, _: Brief, desk: Desk) -> Result<(), String> {
        desk.saying("The shop opens ");
        self.0.notified().await;
        desk.unsaid().await;
        std::future::pending().await
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn words_that_an_agent_takes_back_are_nowhere() {
    let lab = Lab::new();
    let take_back = Arc::new(Notify::new());
    let (runs, run) = let_loose(&lab, Hesitant(take_back.clone()));
    until(&runs, &run.run_id, |run| run.saying.is_some()).await;
    take_back.notify_one();
    until(&runs, &run.run_id, |run| run.saying.is_none()).await;
    let stopped = runs.stop(&run.run_id).unwrap();
    use RunStepKind::*;
    assert_eq!(kinds(&runs, &stopped), [Started, Looked, Stopped]);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_an_agent_thought_is_a_step_in_its_own_words() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let text = "Sunday is closed, so only Saturday is left.".to_owned();
    let think = PracticeStep::Think { text: text.clone() };
    let run = start(&runs, vec![think, finish()]);
    let done = until_it(&runs, &run, RunState::Ready).await;
    let mut steps = runs.get(&done.run_id).unwrap().steps.into_iter();
    let thought = steps.find(|step| step.kind == RunStepKind::Thought);
    assert_eq!(thought.unwrap().said, Some(Said(text)));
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

    let names: BTreeSet<&String> = working.iter().map(|run| &run.name).collect();
    assert_eq!(names.len(), 16);

    runs.stop(&working[3].run_id).unwrap();
    let next = start_with(&runs, practice).unwrap();
    assert!(!names.contains(&next.name));
    let again = RunResume {
        run_id: working[3].run_id.clone(),
        words: None,
        may_change: None,
    };
    assert!(matches!(runs.resume(again), Err(Error::Full(_))));
    let standing = runs.standing(&shop()).unwrap();
    assert_eq!(standing.line, "16 practice runs are working.");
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
        "“Correct the opening hours”: practice run Kite asks “On Saturdays the shop opens at ….”"
    );
    assert_eq!(need.offers[1].label, "“7”");
    let deed = Deed::AnswerRun {
        run: run.run_id.clone(),
        question: question.question_id.clone(),
        choice: 0,
        also: Vec::new(),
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
    let need = runs.standing(&shop()).unwrap().needs.remove(0);
    assert_eq!(
        need.asks,
        "“Correct the opening hours”: practice run Kite is finished. 1 changed file waits for your review."
    );
    let hours = fs::read_to_string(lab.project().join("hours.toml")).unwrap();
    assert_eq!(hours, HOURS);
}

#[tokio::test(flavor = "multi_thread")]
async fn agents_that_ask_the_same_are_one_need() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let other = json!({
        "doing": "Correcting the opening hours.", "sentence": "On Sundays it opens at ___.",
        "path": "hours.toml", "line": 4, "waiting": "The sign for the door.",
    });
    let mut asking = Vec::new();
    for ask in [
        ask_for_saturday(),
        using("ask_person", other),
        ask_for_saturday(),
    ] {
        let run = start(&runs, vec![ask, finish()]);
        asking.push(until_it(&runs, &run, RunState::NeedsYou).await);
    }
    let needs = || runs.standing(&shop()).unwrap().needs;
    let [both, sunday] = &needs()[..] else {
        panic!("{:#?}", needs());
    };
    assert_eq!(
        both.asks,
        "Practice run Kite and practice run Finch ask the same: “On Saturdays the shop opens at ….”"
    );
    assert_eq!((both.holds_up.len(), both.offers.len()), (2, 2));
    assert!(both.offers[1].effect.starts_with("Answers all 2."));
    let first = asking[0].question.as_ref().unwrap();
    let last = asking[2].question.as_ref().unwrap();
    let deed = Deed::AnswerRun {
        run: asking[0].run_id.clone(),
        question: first.question_id.clone(),
        choice: 1,
        also: vec![AskedBy {
            run: asking[2].run_id.clone(),
            question: last.question_id.clone(),
        }],
    };
    assert_eq!(both.offers[1].deed, deed);
    assert_eq!(both.since_ms, first.asked_ms);
    assert_eq!(
        sunday.asks,
        "“Correct the opening hours”: practice run Teal asks “On Sundays it opens at ….”"
    );

    answer(&runs, &asking[0], RunReply::Choice { choice: 1 }).unwrap();
    let mut left = needs();
    left.retain(|need| need.asks.contains("Saturdays"));
    assert_eq!((left.len(), left[0].holds_up.len()), (1, 1));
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
    assert!(stopped.cut_off);
    assert!(stopped.because.starts_with("AkashOS was restarted"));
    let standing = runs.standing(&shop()).unwrap();
    assert_eq!(
        standing.line,
        "2 practice runs: 1 asks you something, 1 stopped when AkashOS was restarted."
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
            may_change: None,
        })
    };
    assert_eq!(on(None).unwrap().state, RunState::Working);
    assert!(conflict(on(None)).contains("at work already"));
}

#[tokio::test(flavor = "multi_thread")]
async fn once_it_is_closed_every_agent_has_ended_and_none_starts() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let working = start(&runs, vec![say("Now I work."), wait(600_000), finish()]);
    until(&runs, &working.run_id, |run| run.steps == 3).await;
    let work = runs.0.task_of(&working.run_id).unwrap();

    runs.close();
    let provider = ProviderId::Claude;
    let late = start_with(&runs, RunWith::Model { provider }).unwrap();
    sleep(Duration::from_millis(300)).await;
    assert!(work.is_finished());
    assert!(lab.briefs.lock().unwrap().is_empty());
    assert_eq!(now(&runs, &working.run_id).steps, 3);
    drop(runs);

    let runs = lab.open().await;
    for run in [working, late] {
        let stopped = now(&runs, &run.run_id);
        assert_eq!(stopped.state, RunState::Stopped);
        assert!(stopped.cut_off);
        let why = "AkashOS was restarted while it worked.";
        assert!(stopped.because.starts_with(why), "{}", stopped.because);
    }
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

#[tokio::test(start_paused = true)]
async fn somebody_looks_after_open_questions_all_the_time() {
    let lab = Lab::new();
    let runs = lab.open().await;
    let run = start(&runs, vec![ask_for_saturday(), finish()]);
    until_it(&runs, &run, RunState::NeedsYou).await;
    fs::write(lab.project().join("hours.toml"), "").unwrap();
    // The clock jumps ahead whenever nobody has anything to do.
    let mut changed = runs.changed();
    while now(&runs, &run.run_id).state == RunState::NeedsYou {
        changed.changed().await.unwrap();
    }
    let done = until_it(&runs, &run, RunState::Ready).await;
    assert!(kinds(&runs, &done).contains(&RunStepKind::Withdrawn));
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
            may_change: None,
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
    let quiet = "Its report leaves out 1 of its 2 changes. It says that 1 thing isn't done.";
    assert!(done.because.ends_with(quiet), "{}", done.because);
    assert!(done.report.unwrap().0.contains("No model took part"));
    let detail = runs.get(&run.run_id).unwrap();
    assert!(detail.steps[0].text.contains("No model takes part"));

    let back = runs.resume(RunResume {
        run_id: run.run_id.clone(),
        words: Some("Another colour, please.".into()),
        may_change: None,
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
    let quiet = "Its report doesn't say what each change is for.";
    assert!(done.because.ends_with(quiet), "{}", done.because);
}

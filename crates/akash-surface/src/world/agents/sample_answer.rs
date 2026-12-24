//! Only a successful answer from this window can create an Undo. The shared stream
//! can retire that receipt or show a restore performed in another window.
use akash_proto::{
    Deed, PastChange, QuestionId, QuestionState, Run, RunAgent, RunAnswer, RunAnswerUndo, RunId,
    RunUpdates,
};
use futures_util::future::join;
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use super::{Crew, World, live, messages, question};

const STALE: &str = "This answer can’t be taken back any more.";

fn receipt(answer: &RunAnswer, reply: &Run) -> Option<RunAnswerUndo> {
    let q = reply.question.as_ref()?;
    let QuestionState::Answered {
        answer: confirmed,
        seen: Some(seen),
        ..
    } = &q.state
    else {
        return None;
    };
    (reply.by == RunAgent::Sample
        && reply.run_id == answer.run_id
        && q.question_id == answer.question_id
        && confirmed == &answer.answer
        && !seen.is_empty())
    .then(|| RunAnswerUndo {
        run_id: answer.run_id.clone(),
        question_id: answer.question_id.clone(),
        seen: seen.clone(),
    })
}

fn matches(receipt: &RunAnswerUndo, run: &Run) -> bool {
    run.by == RunAgent::Sample
        && run.run_id == receipt.run_id
        && run.question.as_ref().is_some_and(|q| {
            q.question_id == receipt.question_id
                && matches!(&q.state, QuestionState::Answered { seen: Some(seen), .. } if seen == &receipt.seen)
        })
}

fn deed(receipt: &RunAnswerUndo) -> Deed {
    Deed::UndoSampleAnswer {
        run: receipt.run_id.clone(),
        question: receipt.question_id.clone(),
    }
}

pub(crate) enum NextAnswer {
    History,
    /// The last local action still blocks an older Undo, but is no longer reversible.
    Expired,
    Available {
        name: String,
        deed: Deed,
    },
}

/// A streamed answer from another window has no place in this window's Undo order.
pub(crate) fn next_answer(world: World, history: Option<&PastChange>) -> NextAnswer {
    if world.sample_day.get_untracked().is_none() {
        return NextAnswer::History;
    }
    let crew = Crew::of(world);
    if !crew.mail.answer_is_next(history) {
        return NextAnswer::History;
    }
    if let Some(local) = crew.answer_undo.get_untracked()
        && crew.mail.last_answer(&local).is_some()
        && let Some(run) = crew.find(&local.run_id)
        && matches(&local, &run)
    {
        return NextAnswer::Available {
            name: run.name,
            deed: deed(&local),
        };
    }
    NextAnswer::Expired
}

pub(super) fn full_day(updates: &RunUpdates) -> bool {
    updates.present.as_ref().is_some_and(|ids| {
        !ids.is_empty()
            && ids.len() == updates.runs.len()
            && updates.runs.iter().all(|r| r.by == RunAgent::Sample)
            && ids
                .iter()
                .all(|id| updates.runs.iter().filter(|r| r.run_id == *id).count() == 1)
    })
}

fn reopened(updates: &RunUpdates, request: &RunAnswerUndo, first: &QuestionId) -> bool {
    full_day(updates)
        && updates
            .runs
            .iter()
            .find(|r| r.run_id == request.run_id)
            .and_then(question::waiting)
            .is_some_and(|q| &q.first == first && q.question_id != request.question_id)
}

pub(super) fn watch(crew: Crew) {
    Effect::new(move |_| {
        let Some(local) = crew.answer_undo.get() else {
            return;
        };
        if crew.world.sample_day.get().is_some()
            && crew
                .runs
                .with(|runs| runs.iter().any(|r| matches(&local, r)))
        {
            return;
        }
        crew.answer_undo.set(None);
        clear_line(crew, &local);
    });
}

fn clear_line(crew: Crew, local: &RunAnswerUndo) {
    crew.world.said.maybe_update(|line| {
        let Some(said) = line
            .as_mut()
            .filter(|s| s.undo.as_ref() == Some(&deed(local)))
        else {
            return false;
        };
        if said.before.take().is_some() {
            // History owns the rest of this receipt, including "Bring it back".
            said.undo = None;
        } else {
            *line = None;
        }
        true
    });
}

pub(super) fn answer(crew: Crew, request: RunAnswer) {
    let world = crew.world;
    let id = request.run_id.clone();
    if !crew.begin(&id) {
        return;
    }
    let revision = crew.restored.get_untracked();
    let turn = world.key();
    let line = world.said.get_untracked();
    spawn_local(async move {
        let (head, result) = join(
            messages::head(),
            live::post::<Run>("/api/run/answer", &request, None),
        )
        .await;
        crew.end(&id);
        if crew.restored.get_untracked() != revision || world.sample_day.get_untracked().is_none() {
            return;
        }
        let run = match result {
            Ok(run) => run,
            Err(e) => return world.trouble(e.message),
        };
        if !crew.find(&id).is_some_and(|r| {
            r.by == RunAgent::Sample
                && r.question
                    .is_some_and(|q| q.question_id == request.question_id)
        }) {
            return;
        }
        if let Err(why) = crew.received(&id, &run) {
            return world.trouble(why);
        }
        let Some(local) = receipt(&request, &run) else {
            return;
        };
        if crew.find(&id).is_some_and(|r| matches(&local, &r))
            && crew.mail.answered(turn, head, &local)
        {
            if world.said.get_untracked() == line {
                world.say(format!("{} has your answer.", run.name), Some(deed(&local)));
            }
            crew.answer_undo.set(Some(local));
        }
    });
}

pub(super) fn undo(crew: Crew, run: RunId, question: QuestionId) {
    let world = crew.world;
    let Some(local) = crew.answer_undo.get_untracked().filter(|local| {
        world.sample_day.get_untracked().is_some()
            && local.run_id == run
            && local.question_id == question
    }) else {
        return world.trouble(STALE);
    };
    let Some(current) = crew.find(&run).filter(|r| matches(&local, r)) else {
        crew.answer_undo.set(None);
        return world.trouble(STALE);
    };
    let Some(Ok(before)) = crew.mail.last_answer(&local) else {
        return world.trouble("Check the latest change before taking this answer back.");
    };
    if !crew.begin(&run) {
        return;
    }
    let Some(first) = current.question.map(|q| q.first) else {
        return world.trouble(STALE);
    };
    let cursor = crew.cursor.get_value();
    let revision = crew.restored.get_untracked();
    clear_line(crew, &local);
    let line = world.said.get_untracked();
    spawn_local(async move {
        let latest = messages::head().await;
        if !latest.is_ok_and(|seq| seq <= before)
            || crew.mail.last_answer(&local) != Some(Ok(before))
            || crew.answer_undo.get_untracked().as_ref() != Some(&local)
            || world.sample_day.get_untracked().is_none()
            || crew.restored.get_untracked() != revision
        {
            crew.end(&run);
            return world.trouble("Something changed. Check the latest change before undoing.");
        }
        let reply = live::post::<RunUpdates>("/api/run/answer/undo", &local, None).await;
        crew.end(&run);
        if world.sample_day.get_untracked().is_none() {
            return;
        }
        let result = match reply {
            Ok(updates) if updates.cursor > cursor && reopened(&updates, &local, &first) => {
                Ok(updates)
            }
            Ok(_) => Err("Taking back the answer wasn’t confirmed.".to_owned()),
            Err(e) => Err(e.message),
        };
        // The stream can win the race with this POST. Never play an older day over it.
        match result {
            Ok(updates) => {
                if updates.cursor > crew.cursor.get_value()
                    && crew.restored.get_untracked() == revision
                {
                    crew.update(&updates);
                }
                crew.mail.undid_answer(&local);
                if world.said.get_untracked() == line
                    && crew.find(&run).is_some_and(|r| {
                        question::waiting(&r)
                            .is_some_and(|q| q.first == first && q.question_id != question)
                    })
                {
                    world.say(format!("Took back your answer to {}.", current.name), None);
                }
            }
            Err(why) if crew.restored.get_untracked() == revision => {
                crew.answer_undo.set(None);
                if world.said.get_untracked() == line {
                    world.trouble(why);
                }
            }
            Err(_) => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::super::{receive, sample};
    use super::*;
    use akash_proto::{RunReply, RunState};

    fn decision() -> (RunAnswer, Run) {
        let mut run = sample::kite();
        run.by = RunAgent::Sample;
        let question = run.question.as_mut().unwrap();
        let answer = RunAnswer {
            run_id: run.run_id.clone(),
            question_id: question.question_id.clone(),
            answer: RunReply::Choice { choice: 1 },
        };
        question.state = QuestionState::Answered {
            at_ms: 12,
            answer: answer.answer.clone(),
            read_ms: None,
            used: None,
            seen: Some("decision".into()),
        };
        run.state = RunState::Working;
        (answer, run)
    }

    #[test]
    fn only_the_exact_confirmed_sample_choice_has_a_receipt() {
        let (mut request, mut run) = decision();
        let local = receipt(&request, &run).unwrap();
        assert!(matches(&local, &run));
        request.answer = RunReply::Choice { choice: 0 };
        assert_eq!(receipt(&request, &run), None);
        request.answer = RunReply::Choice { choice: 1 };
        request.question_id = QuestionId("revised".into());
        assert_eq!(receipt(&request, &run), None);
        request.question_id = local.question_id.clone();
        run.by = RunAgent::Practice;
        assert!(!matches(&local, &run));
        assert_eq!(receipt(&request, &run), None);
        run.by = RunAgent::Sample;
        let QuestionState::Answered { seen, .. } = &mut run.question.as_mut().unwrap().state else {
            unreachable!()
        };
        *seen = None;
        assert!(!matches(&local, &run));
        assert_eq!(receipt(&request, &run), None);
    }

    #[test]
    fn a_full_restore_replaces_longer_histories_and_reopens_the_same_question_once() {
        let (request, mut old) = decision();
        let local = receipt(&request, &old).unwrap();
        let mut restored = old.clone();
        old.steps += 4;
        let first = restored.question.as_ref().unwrap().first.clone();
        let q = restored.question.as_mut().unwrap();
        q.question_id = QuestionId("new".into());
        q.state = QuestionState::Open;
        restored.state = RunState::NeedsYou;
        let mut runs = vec![old.clone()];
        let mut updates = RunUpdates {
            cursor: 60,
            runs: vec![restored.clone()],
            present: None,
        };
        assert!(!reopened(&updates, &local, &first));
        receive(&mut runs, 58, &updates);
        assert_eq!(runs, [old]);
        updates.present = Some(vec![restored.run_id.clone()]);
        assert!(reopened(&updates, &local, &first));
        assert!(!reopened(&updates, &local, &QuestionId("other".into())));
        receive(&mut runs, 59, &updates);
        assert_eq!(runs, [restored]);
        assert!(!matches(&local, &runs[0]));
    }
}

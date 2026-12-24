//! One pictured question at a time in a project. The answer belongs to the exact
//! question and picture that were shown, not to a newer choice with the same number.

use akash_proto::{
    Deed, MadeId, QuestionId, QuestionState, Run, RunId, RunQuestion, RunReply, RunState,
};
use leptos::prelude::*;

use super::Crew;
use crate::{
    canvas::cards::format::typeset,
    world::icon::{Icon, Sign},
};

pub(super) fn pictured(run: &Run) -> Option<&RunQuestion> {
    let q = run.question.as_ref()?;
    (run.state == RunState::NeedsYou
        && q.state == QuestionState::Open
        && q.outdated.is_empty()
        && !q.choices.is_empty()
        && q.choices.iter().all(|choice| choice.picture.is_some()))
    .then_some(q)
}

fn picked(q: &RunQuestion, at: u32) -> bool {
    match &q.state {
        QuestionState::Answered {
            answer: RunReply::Choice { choice },
            ..
        } => *choice == at,
        QuestionState::Answered {
            answer: RunReply::Agent,
            ..
        } => at == 0,
        _ => false,
    }
}

fn still(run: &Run, question: &QuestionId, at: u32, made: &MadeId) -> bool {
    pictured(run).is_some_and(|q| {
        q.question_id == *question
            && q.choices
                .get(at as usize)
                .and_then(|choice| choice.picture.as_ref())
                .is_some_and(|picture| picture.made_id == *made)
    })
}

pub(super) fn answer(
    crew: Crew,
    run: RunId,
    choice: u32,
    made: Option<MadeId>,
) -> Option<impl IntoView> {
    let current = crew.find(&run)?;
    let q = current.question?;
    let option = q.choices.get(choice as usize)?;
    let picture = &option.picture.as_ref()?.made_id;
    if made.as_ref().is_some_and(|id| id != picture) {
        return None;
    }
    let id = StoredValue::new(run);
    let image = picture.clone();
    let revision = q.question_id.clone();
    let state = Memo::new(move |_| {
        crew.runs.with(|runs| {
            let Some(run) = runs.iter().find(|r| id.with_value(|id| r.run_id == *id)) else {
                return (false, false);
            };
            let chosen = run
                .question
                .as_ref()
                .is_some_and(|q| q.question_id == revision && picked(q, choice));
            (still(run, &revision, choice, &image), chosen)
        })
    });
    let busy = move || {
        crew.pending
            .with(|busy| id.with_value(|id| busy.contains(id)))
    };
    let open = move || state.get().0;
    let chosen = move || state.get().1;
    let primary = choice == 0 && q.suggestion.is_some();
    let answer = typeset(&option.answer.0);
    let effect = typeset(&option.effect.0);
    let press = move |event: web_sys::MouseEvent| {
        if event.is_trusted() && event.detail() < 2 && state.get_untracked().0 {
            crew.world.run(Deed::AnswerRun {
                run: id.get_value(),
                question: q.question_id.clone(),
                choice,
                also: Vec::new(),
            });
        }
    };
    Some(view! {
        <button class="w-agents-picture-answer"
            class:primary=move || open() && primary
            class:secondary=move || open() && !primary
            class:w-made-picked=move || !open()
            data-choice=move || open().then_some(choice)
            data-picked=chosen
            title=effect
            disabled=move || !open() || busy()
            on:keydown=|event| if super::held_enter(&event) { event.prevent_default(); }
            on:click=press>
            {move || chosen().then(|| view! { <Sign icon=Icon::Check /> })}
            <span dir="auto">{answer}</span>
            {move || open().then(|| view! { <kbd aria-hidden="true">{choice + 1}</kbd> })}
        </button>
    })
}

#[cfg(test)]
mod tests {
    use super::{super::sample, *};
    use akash_proto::{Made, MadeFile, MadeWhat};

    #[test]
    fn an_old_picture_cannot_answer_a_revised_or_already_answered_question() {
        let mut run = sample::kite();
        let q = run.question.as_mut().unwrap();
        let revision = q.question_id.clone();
        let id = MadeId("view".into());
        q.choices.truncate(1);
        q.choices[0].picture = Some(Made {
            made_id: id.clone(),
            file: MadeFile("view".into()),
            at_ms: 1,
            path: "view.png".into(),
            what: MadeWhat::Picture {
                width: 40,
                height: 30,
            },
            title: None,
            says: None,
            project_id: None,
            project: run.project.clone(),
            by: vec![],
            step: 1,
            version: 1,
            before: None,
        });
        assert!(still(&run, &revision, 0, &id));
        assert!(!still(&run, &revision, 0, &MadeId("other".into())));
        assert!(!still(&run, &QuestionId("other".into()), 0, &id));
        let q = run.question.as_mut().unwrap();
        q.state = QuestionState::Answered {
            at_ms: 10,
            answer: RunReply::Choice { choice: 0 },
            read_ms: None,
            used: None,
        };
        assert!(picked(q, 0));
        assert!(!picked(q, 1));
        assert!(!still(&run, &revision, 0, &id));
    }
}

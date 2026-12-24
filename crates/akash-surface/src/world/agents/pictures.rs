//! One pictured question at a time in a project. The answer belongs to the exact
//! question and picture that were shown, not to a newer choice with the same number.

use akash_proto::{
    Deed, Made, MadeId, MadeWhat, PictureOf, PictureSize, QuestionId, QuestionState, Run, RunId,
    RunQuestion, RunReply, RunState,
};
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, KeyboardEvent};

use super::{Crew, Place, World, question};
use crate::{
    canvas::cards::format::typeset,
    live,
    world::icon::{Icon, Sign},
};

pub(super) fn pictured(run: &Run) -> Option<&RunQuestion> {
    let q = run.question.as_ref()?;
    let shown = match q.state {
        QuestionState::Open => run.state == RunState::NeedsYou,
        QuestionState::Answered { .. } => true,
        QuestionState::Withdrawn { .. } => run.state == RunState::Stopped,
        _ => false,
    };
    (shown
        && q.outdated.is_empty()
        && !q.choices.is_empty()
        && q.choices.iter().all(|choice| choice.picture.is_some()))
    .then_some(q)
}

pub(super) fn first<'a>(runs: impl Iterator<Item = &'a Run>) -> Option<(&'a Run, &'a RunQuestion)> {
    runs.filter_map(|run| Some((run, pictured(run)?)))
        .max_by_key(|(_, q)| (q.state == QuestionState::Open, q.asked_ms))
}

pub(super) fn choices(run: &Run) -> Option<Vec<Made>> {
    pictured(run)?
        .choices
        .iter()
        .map(|choice| choice.picture.clone())
        .collect()
}

pub(super) fn title(made: &Made) -> String {
    made.title
        .as_ref()
        .map(|title| typeset(&title.0))
        .unwrap_or_else(|| made.path.clone())
}

/// Use the same small image as the wall, never a page or an agent's original bytes.
#[component]
pub(super) fn Thumbnail(made: Made) -> impl IntoView {
    let title = title(&made);
    let picture = matches!(made.what, MadeWhat::Picture { .. }).then(|| {
        live::made(PictureOf {
            made_id: made.made_id,
            size: PictureSize::Small,
        })
    });
    view! {
        <span class="w-agents-thumb">
            {move || {
                let source = picture.as_ref().and_then(|p| p.with(live::Picture::source));
                match source {
                    Some(src) => view! { <img src=src alt=title.clone() draggable="false" /> }.into_any(),
                    None => view! { <bdi>{title.clone()}</bdi> }.into_any(),
                }
            }}
        </span>
    }
}

#[component]
pub(super) fn Pair(run: RunId, pictures: Vec<Made>) -> impl IntoView {
    let pairs = pictures
        .into_iter()
        .zip(0..)
        .map(|(made, choice)| {
            let id = made.made_id.clone();
            view! {
                <div>
                    <Thumbnail made />
                    <PictureAnswer run=run.clone() choice made=id />
                </div>
            }
        })
        .collect_view();
    view! { <div class="w-agents-pair-of-pictures">{pairs}</div> }
}

/// The pictures keep their places through the receipt. Only an open question takes an answer.
pub fn picture_choices(world: World, place: Place) -> Vec<(RunId, u32, Made)> {
    let crew = Crew::of(world);
    place.project.track();
    place.name.track();
    crew.runs.with(|runs| {
        let here = runs.iter().filter(|run| crew.in_place(run, place));
        let Some((run, q)) = first(here) else {
            return Vec::new();
        };
        q.choices
            .iter()
            .zip(0..)
            .filter_map(|(choice, at)| Some((run.run_id.clone(), at, choice.picture.clone()?)))
            .collect()
    })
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
        q.state == QuestionState::Open
            && q.question_id == *question
            && q.choices
                .get(at as usize)
                .and_then(|choice| choice.picture.as_ref())
                .is_some_and(|picture| picture.made_id == *made)
    })
}

fn choose(crew: Crew, run: RunId, question: QuestionId, choice: u32, made: &MadeId) {
    if !crew
        .find(&run)
        .is_some_and(|r| still(&r, &question, choice, made))
    {
        crew.world
            .trouble("That picture no longer belongs to this question.");
        return;
    }
    crew.world.run(Deed::AnswerRun {
        run,
        question,
        choice,
        also: Vec::new(),
    });
}

/// Use the identity on the visible button, never the current occupant of that number.
pub fn picture_key(world: World, event: &KeyboardEvent) -> bool {
    if !question::plain(event)
        || event.shift_key()
        || world.asking.is_open()
        || event.default_prevented()
    {
        return false;
    }
    let key = event.key();
    let [digit @ b'1'..=b'4'] = key.as_bytes() else {
        return false;
    };
    let scope = match (world.inside.get_untracked(), world.at.get_untracked().thing) {
        (true, Some(key)) => format!("#thing-{key}[data-near][data-chosen] [data-picture-keys]"),
        (false, _) => ".w-made-row[data-chosen]".to_owned(),
        _ => return false,
    };
    let choice = u32::from(*digit - b'1');
    let selector = format!("{scope} .w-agents-picture-answer[data-choice='{choice}']");
    let Ok(buttons) = document().query_selector_all(&selector) else {
        return false;
    };
    let visible = |button: &Element| {
        let rect = button.get_bounding_client_rect();
        let Some(frame) = document().document_element() else {
            return false;
        };
        rect.width() > 0.0
            && rect.height() > 0.0
            && rect.left() >= 0.0
            && rect.top() >= 0.0
            && rect.right() <= f64::from(frame.client_width())
            && rect.bottom() <= f64::from(frame.client_height())
            && document()
                .element_from_point(
                    (rect.x() + rect.width() / 2.0) as f32,
                    (rect.y() + rect.height() / 2.0) as f32,
                )
                .is_some_and(|top| button.contains(Some(&top)))
    };
    let mut matches = (0..buttons.length())
        .filter_map(|i| buttons.item(i)?.dyn_into::<Element>().ok())
        .filter(visible);
    let Some(button) = matches.next() else {
        return false;
    };
    if matches.next().is_some() {
        return false;
    }
    if !event.repeat()
        && !button.has_attribute("disabled")
        && let (Some(run), Some(question), Some(made)) = (
            button.get_attribute("data-run"),
            button.get_attribute("data-question"),
            button.get_attribute("data-made"),
        )
    {
        choose(
            Crew::of(world),
            RunId(run),
            QuestionId(question),
            choice,
            &MadeId(made),
        );
    }
    true
}

#[component]
pub fn PictureAnswer(run: RunId, choice: u32, made: MadeId) -> impl IntoView {
    let crew = Crew::of(World::expect());
    let id = StoredValue::new(run);
    let image = StoredValue::new(made);
    let shown = Memo::new(move |_| {
        crew.runs.with(|runs| {
            let run = runs.iter().find(|r| id.with_value(|id| r.run_id == *id))?;
            let q = run.question.as_ref()?;
            let picture = q.choices.get(choice as usize)?.picture.as_ref()?;
            image.with_value(|made| (*made == picture.made_id).then(|| q.question_id.clone()))
        })
    });
    move || {
        let question = shown.get()?;
        let current = crew.find(&id.get_value())?;
        let q = current.question.filter(|q| q.question_id == question)?;
        button(crew, id, q, choice, image)
    }
}

fn button(
    crew: Crew,
    id: StoredValue<RunId>,
    q: RunQuestion,
    choice: u32,
    image: StoredValue<MadeId>,
) -> Option<impl IntoView> {
    let option = q.choices.get(choice as usize)?;
    let revision = q.question_id.clone();
    let question = q.question_id.clone();
    let state = Memo::new(move |_| {
        crew.runs.with(|runs| {
            let Some(run) = runs.iter().find(|r| id.with_value(|id| r.run_id == *id)) else {
                return (false, false);
            };
            let chosen = run
                .question
                .as_ref()
                .is_some_and(|q| q.question_id == revision && picked(q, choice));
            (
                image.with_value(|made| still(run, &revision, choice, made)),
                chosen,
            )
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
    let effect = crew
        .find(&id.get_value())
        .map(|run| format!("{}: “{}”", run.name, typeset(&option.effect.0)));
    let press = move |event: web_sys::MouseEvent| {
        if event.is_trusted() && event.detail() < 2 && state.get_untracked().0 {
            choose(
                crew,
                id.get_value(),
                question.clone(),
                choice,
                &image.get_value(),
            );
        }
    };
    Some(view! {
        <button class="w-agents-picture-answer"
            class:primary=move || open() && primary
            class:secondary=move || open() && !primary
            class:w-made-picked=move || !open()
            data-run=id.get_value().0
            data-question=q.question_id.0
            data-made=image.get_value().0
            data-choice=move || open().then_some(choice)
            data-picked=chosen
            aria-pressed=move || chosen().to_string()
            title=move || if open() { effect.clone() } else { None }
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
    use akash_proto::{MadeFile, MadeWhat};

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
            seen: None,
        };
        assert!(picked(q, 0));
        assert!(!picked(q, 1));
        run.state = RunState::Working;
        assert_eq!(pictured(&run).unwrap().question_id, revision);
        assert!(!still(&run, &revision, 0, &id));
        let mut next = run.clone();
        next.state = RunState::NeedsYou;
        let q = next.question.as_mut().unwrap();
        q.asked_ms -= 1;
        q.state = QuestionState::Open;
        assert_eq!(first([&run, &next].into_iter()).unwrap().0, &next);
        next.question.as_mut().unwrap().outdated.push("view".into());
        assert!(!still(&next, &revision, 0, &id));
        assert_eq!(first([&next, &run].into_iter()).unwrap().0, &run);

        run.state = RunState::Stopped;
        run.question.as_mut().unwrap().state = QuestionState::Withdrawn {
            at_ms: 12,
            why: "You stopped the agent.".into(),
            path: None,
        };
        assert_eq!(choices(&run).unwrap()[0].made_id, id);
        assert!(!still(&run, &revision, 0, &id));
    }
}

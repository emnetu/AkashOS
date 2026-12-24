//! One pictured question at a time in a project. The answer belongs to the exact
//! question and picture that were shown, not to a newer choice with the same number.

use akash_proto::{
    Deed, Made, MadeId, MadeWhat, PictureOf, PictureSize, QuestionId, QuestionState, Run, RunId,
    RunQuestion, RunReply, RunState,
};
use leptos::{html, prelude::*};
use wasm_bindgen::JsCast;
use web_sys::{HtmlElement, KeyboardEvent};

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
pub(super) fn Thumbnail(
    made: Made,
    #[prop(optional)] loaded: Option<RwSignal<bool>>,
) -> impl IntoView {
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
                    Some(src) => view! {
                        <img src=src alt=title.clone() draggable="false"
                            on:load=move |_| if let Some(loaded) = loaded { loaded.set(true); } />
                    }.into_any(),
                    None => view! { <bdi>{title.clone()}</bdi> }.into_any(),
                }
            }}
        </span>
    }
}

#[component]
fn Inspection(made: Made, inspected: RwSignal<Option<Made>>) -> impl IntoView {
    let world = World::expect();
    let dialog = NodeRef::<html::Dialog>::new();
    let label = format!("inspect-{}", world.key());
    let name = title(&made);
    let picture = live::made(PictureOf {
        made_id: made.made_id,
        size: PictureSize::Whole,
    });
    Effect::new(move |_| {
        if let Some(el) = dialog.get()
            && !el.open()
            && el.show_modal().is_err()
        {
            inspected.set(None);
            world.trouble("The picture couldn’t open.");
        }
    });
    view! {
        <dialog class="w-agents-inspection" node_ref=dialog aria-labelledby=label
            data-keys="own" on:close=move |_| inspected.set(None)
            on:keydown=move |event: KeyboardEvent| {
                event.stop_propagation();
                if super::held_enter(&event) { event.prevent_default(); }
            }>
            <header>
                <h2 id=label.clone()><bdi>{name.clone()}</bdi></h2>
                <button class="secondary" on:click=move |_| {
                    if let Some(el) = dialog.get_untracked() { el.close(); }
                }>"Close"</button>
            </header>
            {move || picture.with(|state| match state {
                live::Picture::Coming => view! { <p role="status">"Opening picture…"</p> }.into_any(),
                live::Picture::Lost => view! { <p role="alert">"This picture isn’t available."</p> }.into_any(),
                live::Picture::There(_) => view! {
                    <img src=state.source() alt=name.clone() draggable="false" />
                }.into_any(),
            })}
        </dialog>
    }
}

fn recommendation(run: &Run) -> Option<String> {
    let q = question::waiting(run)?;
    let answer = &q.choices.first()?.answer.0;
    let reason = &q.suggestion.as_ref()?.0;
    Some(format!(
        "{} recommends “{}”. “{}”",
        run.name,
        typeset(answer),
        typeset(reason)
    ))
}

#[component]
pub(super) fn Pair(run: RunId, pictures: Vec<Made>) -> impl IntoView {
    let crew = Crew::of(World::expect());
    let inspected = RwSignal::new(None::<Made>);
    let loaded = (0..pictures.len())
        .map(|_| RwSignal::new(false))
        .collect::<Vec<_>>();
    let ready = Memo::new({
        let loaded = loaded.clone();
        move |_| loaded.iter().all(|one| one.get())
    });
    let pairs = pictures
        .into_iter()
        .zip(loaded)
        .zip(0..)
        .map(|((made, loaded), choice)| {
            let id = made.made_id.clone();
            let name = format!("Inspect {}, {}", choice + 1, title(&made));
            let preview = NodeRef::<html::Button>::new();
            let inspect = made.clone();
            view! {
                <div>
                    <button class="link w-agents-inspect" node_ref=preview data-inspect=choice
                        aria-label=name aria-haspopup="dialog" aria-keyshortcuts=(choice + 1).to_string()
                        on:click=move |_| {
                            if inspected.with_untracked(Option::is_none)
                                && let Some(button) = preview.get_untracked()
                            {
                                // The digit shortcut must return to the same picture too.
                                let _ = button.focus();
                                inspected.set(Some(inspect.clone()));
                            }
                        }>
                        <Thumbnail made loaded />
                        <kbd aria-hidden="true">{choice + 1}</kbd>
                    </button>
                    <PictureAnswer run=run.clone() choice made=id ready preview />
                </div>
            }
        })
        .collect_view();
    let advice = Memo::new(move |_| {
        crew.runs
            .with(|runs| recommendation(runs.iter().find(|r| r.run_id == run)?))
    });
    view! {
        <div class="w-agents-pair-of-pictures">
            {pairs}
            {move || advice.get().map(|line| view! { <p class="w-agents-recommend" dir="auto">{line}</p> })}
        </div>
        {move || inspected.get().map(|made| view! { <Inspection made inspected /> })}
    }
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

/// A digit only inspects the visible picture, even after an answer.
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
    let selector = format!("{scope} button.w-agents-inspect[data-inspect='{choice}']");
    let Ok(buttons) = document().query_selector_all(&selector) else {
        return false;
    };
    let visible = |button: &HtmlElement| {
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
        .filter_map(|i| buttons.item(i)?.dyn_into::<HtmlElement>().ok())
        .filter(visible);
    let Some(button) = matches.next() else {
        return false;
    };
    if matches.next().is_some() {
        return false;
    }
    if !event.repeat() {
        button.click();
    }
    true
}

#[component]
pub fn PictureAnswer(
    run: RunId,
    choice: u32,
    made: MadeId,
    #[prop(optional)] ready: Option<Memo<bool>>,
    #[prop(optional)] preview: Option<NodeRef<html::Button>>,
) -> impl IntoView {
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
        button(crew, id, q, choice, image, ready, preview)
    }
}

fn button(
    crew: Crew,
    id: StoredValue<RunId>,
    q: RunQuestion,
    choice: u32,
    image: StoredValue<MadeId>,
    ready: Option<Memo<bool>>,
    preview: Option<NodeRef<html::Button>>,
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
    let answer = typeset(&option.answer.0);
    let effect = typeset(&option.effect.0);
    let description = format!("effect-{}", crew.world.key());
    let described = description.clone();
    let press = move |event: web_sys::MouseEvent| {
        if event.is_trusted()
            && event.detail() < 2
            && state.get_untracked().0
            && ready.is_none_or(|r| r.get_untracked())
        {
            // The answer becomes disabled immediately. Leave the keys on its picture.
            if let Some(button) = preview.and_then(|node| node.get_untracked()) {
                let _ = button.focus();
            }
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
            class:secondary=open
            class:w-made-picked=move || !open()
            data-run=id.get_value().0
            data-question=q.question_id.0
            data-made=image.get_value().0
            data-choice=move || open().then_some(choice)
            data-picked=chosen
            aria-pressed=move || chosen().to_string()
            aria-describedby=move || open().then(|| described.clone())
            disabled=move || !open() || busy() || ready.is_some_and(|r| !r.get())
            on:keydown=|event| if super::held_enter(&event) { event.prevent_default(); }
            on:click=press>
            {move || chosen().then(|| view! { <Sign icon=Icon::Check /> })}
            <span>{move || if open() { "Choose " } else { "" }}{choice + 1}" · "<bdi>{answer}</bdi></span>
        </button>
        {move || open().then(|| view! {
            <p class="w-agents-effect" id=description.clone()><q dir="auto">{effect.clone()}</q></p>
        })}
    })
}

#[cfg(test)]
mod tests {
    use super::{super::sample, *};
    use akash_proto::{MadeFile, MadeWhat};

    fn pair() -> Run {
        let mut run = sample::kite();
        let q = run.question.as_mut().unwrap();
        q.choices.truncate(2);
        for (choice, (id, at)) in q.choices.iter_mut().zip([("windows", 1), ("moon", 2)]) {
            choice.picture = Some(Made {
                made_id: MadeId(id.into()),
                file: MadeFile(id.into()),
                at_ms: at,
                path: format!("{id}.png"),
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
        }
        run
    }

    #[test]
    fn the_recommendation_names_the_first_choice_without_picking_either_picture() {
        let mut run = pair();
        let q = run.question.as_ref().unwrap();
        let advice = recommendation(&run).unwrap();
        assert!(advice.contains(&run.name));
        assert!(advice.contains(&q.choices[0].answer.0));
        assert!(!picked(q, 0) && !picked(q, 1));
        let before = choices(&run).unwrap();
        assert_eq!(before[0].made_id.0, "windows");
        assert_eq!(before[1].made_id.0, "moon");
        for choice in [0, 1] {
            let q = run.question.as_mut().unwrap();
            q.state = QuestionState::Answered {
                at_ms: 10,
                answer: RunReply::Choice { choice },
                read_ms: None,
                used: None,
                seen: None,
            };
            assert!(picked(q, choice));
            assert!(!picked(q, 1 - choice));
            assert_eq!(choices(&run).unwrap(), before);
            assert!(recommendation(&run).is_none());
        }
    }

    #[test]
    fn an_old_picture_cannot_answer_a_revised_or_already_answered_question() {
        let mut run = pair();
        let revision = run.question.as_ref().unwrap().question_id.clone();
        let id = MadeId("windows".into());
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

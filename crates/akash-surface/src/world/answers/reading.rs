//! While somebody reads a project for an answer: what they are at, how far they are, and the
//! key that stops them. If they end halfway it says why, and they can read on.

use std::{borrow::Cow, sync::Arc, time::Duration};

use akash_proto::{Run, RunState, RunStep, RunStepKind};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use super::{Body, Here, State, WHOLE, project, waiting::Asked};
use crate::world::{
    agents::reader,
    keys::{self, Keys},
};

const BEGIN: &str = "Working out what to read";
/// Nobody stops what is over sooner.
const MOMENT: Duration = Duration::from_secs(1);
/// Right after it began, the stream can still tell of a time without it.
const LOST: Duration = Duration::from_secs(3);

#[component]
pub fn Reading(body: Body) -> impl IntoView {
    let Here { world, thing, .. } = Here::expect();
    let run = Memo::new(move |was: Option<&Option<Run>>| {
        let now = reader::one(world, &body.reads()?);
        now.or_else(|| was.cloned().flatten())
    });
    let state =
        Memo::new(move |_| run.with(|run| run.as_ref().map_or(RunState::Working, |run| run.state)));
    let says = Memo::new(move |was: Option<&String>| {
        let says = run.with(|run| {
            let run = run.as_ref()?;
            match run.state {
                RunState::Stopped | RunState::Failed => Some(why(&run.because).into()),
                RunState::NeedsYou => Some("It has a question for you first".into()),
                _ => doing(&run.last),
            }
        });
        says.or(was.cloned()).unwrap_or_else(|| BEGIN.into())
    });
    // What they read for the question before isn't news.
    let known = StoredValue::new(None);
    let read = move || {
        run.with(|run| {
            let run = run.as_ref()?;
            let again = run.last.kind == RunStepKind::Resumed;
            let before = known
                .get_value()
                .unwrap_or(if again { run.read } else { 0 });
            known.set_value(Some(before));
            (run.read > before).then_some(run.read)
        })
    };
    let moment = RwSignal::new(false);
    after(MOMENT, move || {
        moment.try_set(true);
    });

    Effect::new(move |_| thing.line.set(says.get()));

    let lost = Memo::new(move |_| {
        let id = body.reads();
        id.is_some_and(|id| reader::one(world, &id).is_none())
    });
    Effect::new(move |_| {
        if lost.get() {
            after(LOST, move || {
                if lost.try_get_untracked() == Some(true) {
                    let why = "Whoever read for this isn't here any more.";
                    body.state.set(State::Nothing(project::refusal(why.into())));
                }
            });
        }
    });

    let ready = Memo::new(move |_| {
        run.with(|run| {
            let run = run.as_ref().filter(|run| run.state == RunState::Ready)?;
            Some((run.run_id.clone(), run.last.seq))
        })
    });
    Effect::new(move |_| {
        if world.sample_day.get().is_some() {
            body.state.set(State::Nothing(project::no_files()));
            return;
        }
        let Some(at) = ready.get() else {
            return;
        };
        spawn_local(async move {
            if world.sample_day.get_untracked().is_some() {
                return;
            }
            let answer = project::answer(at.0.clone()).await;
            // It was closed in the meantime, or they already read on.
            if world.sample_day.get_untracked().is_some()
                || ready.try_get_untracked().flatten() != Some(at)
            {
                return;
            }
            body.state.set(match answer {
                Ok(view) => State::There(Arc::new(view)),
                Err(why) => State::Nothing(project::refusal(why)),
            });
        });
    });

    let cut = move || matches!(state.get(), RunState::Stopped | RunState::Failed);
    let turn = move |_| {
        if !project::unavailable(world)
            && let Some(id) = body.reads()
        {
            reader::turn(world, &id);
        }
    };
    let answer = move |_| {
        if let Some(run) = run.get() {
            reader::show_question(world, &run);
        }
    };
    view! {
        <header class="w-answer-head" data-reading=move || if cut() { "cut" } else { "on" }>
            <Asked body />
            <h1 data-size="sentence" aria-live="polite">
                {says}
            </h1>
            <p class="w-answer-far line">
                <span>{move || read().map(files)}</span>
                <Show when=move || state.get() == RunState::NeedsYou>
                    <button type="button" class="secondary" data-field=WHOLE on:click=answer>
                        "See the question"
                    </button>
                </Show>
                <Show when=move || state.get() == RunState::Failed>
                    <button
                        type="button"
                        class="link"
                        data-field=WHOLE
                        on:click=move |_| body.begin(world, false, || {})
                    >
                        "Ask again"
                    </button>
                </Show>
                <button
                    type="button"
                    class="link"
                    aria-keyshortcuts=keys::spoken("F9")
                    data-field=WHOLE
                    data-soon=move || (!moment.get()).then_some("")
                    on:click=turn
                >
                    {move || if cut() { "Read on" } else { "Stop" }}
                    <Keys of="F9" attr:aria-hidden="true" />
                </button>
            </p>
        </header>
    }
}

/// Why it ended. They may change nothing, so nobody needs to hear that they didn't.
fn why(because: &str) -> &str {
    let known = " It changed nothing. Your project is untouched.";
    because.strip_suffix(known).unwrap_or(because)
}

fn files(read: u32) -> String {
    match read {
        1 => "1 file read".into(),
        read => format!("{read} files read"),
    }
}

/// What they are at. Nothing if this step doesn't tell, and then the last one still holds.
fn doing(step: &RunStep) -> Option<String> {
    match (step.kind, &step.path, &step.said) {
        (RunStepKind::Read, Some(path), _) => Some(format!("Reading {}", end_of(path))),
        (RunStepKind::Looked, _, Some(words)) => Some(format!("Searching for “{}”", words.0)),
        (RunStepKind::Looked, Some(folder), _) => Some(format!("Looking into {}", end_of(folder))),
        (RunStepKind::Looked, ..) => Some("Looking at the names of its files".into()),
        (RunStepKind::Started | RunStepKind::Answered | RunStepKind::Resumed, ..) => {
            Some(BEGIN.into())
        }
        _ => None,
    }
}

/// A path with as many of its folders as fit into the line. The last name says the most.
fn end_of(path: &str) -> Cow<'_, str> {
    const MOST: usize = 56;
    let fits = |end: &&str| end.chars().count() < MOST;
    let mut ends = path.match_indices('/').map(|(at, _)| &path[at..]);
    match ends.clone().find(fits).or(ends.next_back()) {
        Some(end) if path.chars().count() > MOST => format!("…{end}").into(),
        _ => path.into(),
    }
}

fn after(time: Duration, then: impl FnOnce() + 'static) {
    let timer = set_timeout_with_handle(then, time);
    on_cleanup(move || {
        if let Ok(timer) = timer {
            timer.clear();
        }
    });
}

#[cfg(test)]
mod tests {
    use akash_proto::Said;

    use super::*;

    #[test]
    fn it_says_what_is_read_and_keeps_saying_so_while_a_step_tells_nothing() {
        let step = |kind, path: Option<&str>, said: Option<&str>| {
            doing(&RunStep {
                seq: 1,
                at_ms: 0,
                kind,
                text: "Read lines 1 to 40 of this file.".into(),
                path: path.map(Into::into),
                said: said.map(|said| Said(said.into())),
                run: None,
                shows: None,
            })
        };
        let says = |text: &str| Some(text.to_owned());
        let read = step(RunStepKind::Read, Some("src/board.rs"), None);
        assert_eq!(read, says("Reading src/board.rs"));
        let deep = format!(
            "src/{}/late.rs",
            "timetable/".repeat(6).trim_end_matches('/')
        );
        let read = step(RunStepKind::Read, Some(&deep), None);
        let end = format!("…/{}late.rs", "timetable/".repeat(4));
        assert_eq!(read, says(&format!("Reading {end}")));
        let search = step(RunStepKind::Looked, None, Some("ferries"));
        assert_eq!(search, says("Searching for “ferries”"));
        let names = step(RunStepKind::Looked, None, None);
        assert_eq!(names, says("Looking at the names of its files"));
        assert_eq!(step(RunStepKind::Said, None, Some("Let me see.")), None);
        assert_eq!(step(RunStepKind::Finished, None, None), None);
        assert_eq!(step(RunStepKind::Resumed, None, None), says(BEGIN));
    }
}

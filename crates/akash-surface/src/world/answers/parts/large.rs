//! One picture, as large as there is room for it, with its words below it or beside it.

use leptos::prelude::*;

use super::pictures::Shot;
use crate::{live, world::answers::Drill};

/// The longest words of all of them hold the place, unseen, and the words that are shown stand
/// in it. So going from one to the next changes the height of nothing.
#[component]
pub fn Large(
    shots: Vec<Shot>,
    /// Which of them is shown.
    #[prop(into)]
    at: Signal<usize>,
    /// As high as it gets, in pixels.
    tall: f64,
    /// Whether its words stand beside it.
    beside: bool,
    /// Whether the headline has said its name.
    #[prop(optional)]
    titled: bool,
) -> impl IntoView {
    let words = move |shot: &Shot, shown: bool| {
        let Shot {
            name,
            says,
            facts,
            way,
            ..
        } = shot.clone();
        view! {
            <div class:shown=shown>
                {(!titled).then(|| view! { <h3 class="says">{name}</h3> })}
                {says.map(|says| view! { <q>{says}</q> })}
                {(!facts.is_empty()).then(|| view! { <p class="facts">{facts.join(" \u{b7} ")}</p> })}
                {way
                    .map(|way| {
                        view! {
                            <p>
                                <Drill way>"See what goes with it"</Drill>
                            </p>
                        }
                    })}
            </div>
        }
    };
    let longest = shots.iter().max_by_key(|shot| shot.described().len());
    let held = longest
        .filter(|_| shots.len() > 1)
        .map(|shot| words(shot, false));
    let shots = StoredValue::new(shots);
    let shown = move |draw: &dyn Fn(&Shot) -> AnyView| {
        let at = at.get();
        shots.with_value(|shots| shots.get(at).map(draw))
    };
    view! {
        <figure
            class="large"
            data-beside=beside.then_some("")
            style=("--tall", format!("{tall:.0}px"))
        >
            {move || shown(&|shot| framed(shot, true).into_any())}
            <figcaption>{held} {move || shown(&|shot| words(shot, true).into_any())}</figcaption>
        </figure>
    }
}

/// A picture in the place it takes, whether it is there yet or not.
pub fn framed(shot: &Shot, large: bool) -> impl IntoView + use<> {
    let picture = live::picture(&shot.source);
    let coming = picture.clone();
    let (there, broken) = (RwSignal::new(false), RwSignal::new(false));
    let lost = move || broken.get() || picture.with(|picture| *picture == live::Picture::Lost);
    // The words below a large one say the rest.
    let (alt, missing) = if large {
        (shot.name.clone(), "This picture can\u{2019}t be read.")
    } else {
        (shot.described(), "Can\u{2019}t be read")
    };
    view! {
        <span
            class="frame"
            class:there=move || there.get()
            style=("--ratio", format!("{:.4}", shot.ratio))
            style:background-color=shot.colour.clone()
        >
            <img
                src=move || coming.with(live::Picture::source)
                alt=alt
                decoding="async"
                draggable="false"
                on:load=move |_| there.set(true)
                on:error=move |_| broken.set(true)
            />
            {move || {
                lost().then(|| view! { <span class="gone">{missing}</span> })
            }}
        </span>
    }
}

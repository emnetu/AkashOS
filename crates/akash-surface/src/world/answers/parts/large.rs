//! One picture, as large as there is room for it, and its words below. An upright one that is
//! the whole answer has them beside it.

use leptos::{html, prelude::*};

use super::pictures::Shot;
use crate::world::answers::Drill;

#[component]
pub fn Large(
    shot: Shot,
    /// As high as it gets, in pixels.
    tall: f64,
    /// Whether the headline has said its name.
    #[prop(optional)]
    titled: bool,
) -> impl IntoView {
    let beside = (titled && shot.ratio < 0.9).then_some("");
    let picture = framed(&shot, true);
    let Shot {
        name,
        says,
        facts,
        ratio,
        way,
        ..
    } = shot;
    view! {
        <figure
            class="large"
            data-beside=beside
            style=("--ratio", format!("{ratio:.4}"))
            style=("--tall", format!("{tall:.0}px"))
        >
            {picture}
            <figcaption>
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
            </figcaption>
        </figure>
    }
}

/// A picture in the place it takes, whether it is there yet or not.
pub fn framed(shot: &Shot, large: bool) -> impl IntoView + use<> {
    let image = NodeRef::<html::Img>::new();
    let (there, lost) = (RwSignal::new(false), RwSignal::new(false));
    Effect::new(move |_| {
        // The browser may have had it before anybody listened.
        if image
            .get()
            .is_some_and(|image| image.complete() && image.natural_width() > 0)
        {
            there.set(true);
        }
    });
    // The words below a large one say the rest.
    let alt = if large {
        shot.name.clone()
    } else {
        shot.described()
    };
    view! {
        <span class="frame" class:there=move || there.get() style:background-color=shot.colour.clone()>
            <img
                node_ref=image
                src=shot.source.clone()
                alt=alt
                loading=if large { "eager" } else { "lazy" }
                decoding="async"
                draggable="false"
                on:load=move |_| there.set(true)
                on:error=move |_| lost.set(true)
            />
            {move || {
                lost.get().then(|| view! { <span class="gone">"This picture can\u{2019}t be read."</span> })
            }}
        </span>
    }
}

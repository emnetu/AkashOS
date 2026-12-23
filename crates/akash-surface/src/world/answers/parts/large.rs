//! One picture, as large as there is room for it, with its words below it or beside it.

use std::sync::Arc;

use leptos::{html, prelude::*, task::spawn_local};

use super::pictures::Shot;
use crate::{live, world::answers::Drill};

/// The words of all of them share a place, and only those of the one that is shown can be
/// read. So going from one to the next changes the height of nothing.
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
    let words = shots.iter().cloned().enumerate().map(|(place, shot)| {
        let Shot {
            name,
            says,
            facts,
            way,
            ..
        } = shot;
        view! {
            <div class:shown=move || at.get() == place>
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
    });
    let words = words.collect_view();
    view! {
        <figure
            class="large"
            data-beside=beside.then_some("")
            style=("--tall", format!("{tall:.0}px"))
        >
            {move || shots.get(at.get()).map(|shot| framed(shot, true))}
            <figcaption>{words}</figcaption>
        </figure>
    }
}

/// A picture in the place it takes, whether it is there yet or not.
pub fn framed(shot: &Shot, large: bool) -> impl IntoView + use<> {
    let image = NodeRef::<html::Img>::new();
    let (there, lost) = (RwSignal::new(false), RwSignal::new(false));
    let picture = RwSignal::new(None::<Arc<live::Picture>>);
    let source = shot.source.clone();
    spawn_local(async move {
        match live::picture(&source).await {
            Ok(got) => drop(picture.try_set(Some(Arc::new(got)))),
            Err(_) => drop(lost.try_set(true)),
        }
    });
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
        <span
            class="frame"
            class:there=move || there.get()
            style=("--ratio", format!("{:.4}", shot.ratio))
            style:background-color=shot.colour.clone()
        >
            <img
                node_ref=image
                src=move || picture.with(|got| got.as_ref().map(|got| got.address()))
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

//! What the chosen pull request changes, beside the rows: in a sentence and in pictures, what
//! somebody said about it, and what speaks for it and against it. That is what a decision
//! takes. Every line of it is one step closer.

use leptos::prelude::*;

use super::{
    Files,
    acts_view::Acts,
    page::outside,
    rows::Row,
    says::{self, Part},
    seen,
    sides::Sides,
    speaks::{self, Speaks},
    words,
};
use crate::world::{
    icon::{Icon, Sign},
    work::{back, state::Work},
};

#[component]
pub fn Change(work: Work) -> impl IntoView {
    let pulls = work.pulls;
    let name = Memo::new(move |_| {
        let number = pulls.chosen.with(|row| Some(row.as_ref()?.pull.number));
        let of_next = || {
            pulls
                .waiting
                .with(|next| Some(says::named_next(next.as_ref()?)))
        };
        number.map(words::named).or_else(of_next)
    });
    let tallest = pulls.tallest();
    let tallest = move || tallest.get().unwrap_or_default();
    view! {
        <article class="w-work-one" aria-label=move || name.get() style=("--tall", tallest)
            style:display=move || work.review_alone().then_some("grid")>
            <div class="w-work-shows">
                <Show when=move || work.review_alone()>
                    <div class="line">
                        <button class="link" data-field="pull-back" on:click=move |_| work.back_to_pulls()>
                            "Back to pull requests " <kbd>"Esc"</kbd>
                        </button>
                        <strong>{move || name.get()}</strong>
                    </div>
                </Show>
                <Sides work />
                <Spoken work />
                <For work />
            </div>
            <Acts work />
        </article>
    }
}

/// One fact about the chosen one. What shows it stays while others change.
pub fn fact<T: Clone + PartialEq + Send + Sync + 'static>(
    work: Work,
    read: impl Fn(&Row) -> T + Send + Sync + 'static,
) -> Memo<Option<T>> {
    let chosen = work.pulls.chosen;
    Memo::new(move |_| chosen.with(|row| row.as_ref().map(&read)))
}

pub fn written(says: Vec<Part>) -> AnyView {
    let part = |part| match part {
        Part::Own(says) => says.into_any(),
        Part::Name(name) => view! { <bdi>{name}</bdi> }.into_any(),
        Part::Code(name) => view! { <code><bdi>{name}</bdi></code> }.into_any(),
    };
    says.into_iter().map(part).collect_view().into_any()
}

#[component]
fn Spoken(work: Work) -> impl IntoView {
    let spoken = fact(work, |row| speaks::spoken(&row.pull));
    move || {
        let said = spoken.get().flatten()?;
        let when = move || {
            let clock = back::clock(work.area.world);
            said.at_ms
                .map(|ms| format!(", {}", words::when(ms, &clock)))
        };
        Some(view! {
            <p class="w-work-says">
                <span><bdi>{said.by}</bdi> {when} ": "</span>
                <q><bdi>{said.words}</bdi></q>
            </p>
        })
    }
}

/// What speaks for it and against it, and the ways to all of it.
#[component]
fn For(work: Work) -> impl IntoView {
    let facts = fact(work, |row| speaks::facts(&row.pull));
    let of = fact(work, |row| seen(&row.pull));
    let size = fact(work, |row| words::size(&row.pull.size));
    let address = fact(work, |row| row.pull.address.clone());
    // A size alone opens nothing.
    let has_lines = Memo::new(move |_| {
        if work.area.world.sample_day.get().is_some() {
            return false;
        }
        let changes = of.with(|of| of.as_ref().map(|of| work.changes(of)));
        let is_missing = |files: &Files| matches!(files, Files::Missing);
        changes.is_some_and(|changes| !changes.files.with(is_missing))
    });
    let one = |(speaks, says): (Speaks, Vec<Part>)| {
        let icon = match speaks {
            Speaks::For => Icon::Check,
            Speaks::Against => Icon::Cross,
            Speaks::Neither => Icon::Ring,
        };
        let against = (speaks == Speaks::Against).then_some("");
        view! { <li data-against=against><Sign icon /> <span>{written(says)}</span></li> }
    };
    let open = move |_| {
        let number = of.with_untracked(|of| of.as_ref().map(|of| of.number));
        number
            .into_iter()
            .for_each(|number| work.open_lines(number));
    };
    let size = move || {
        let size = size.get()?;
        let says = match has_lines.get() {
            true => view! { <button class="link" on:click=open>{size}</button> }.into_any(),
            false => view! { <span>{size}</span> }.into_any(),
        };
        Some(view! { <li><Sign icon=Icon::File /> {says}</li> })
    };
    let outside = move || {
        if work.area.world.sample_day.get().is_some() {
            return None;
        }
        let there = outside(&address.get()?, "Open on GitHub", "link")?;
        Some(view! { <li>{there}</li> })
    };
    view! {
        <Show when=move || of.with(Option::is_some)>
            <ul class="w-work-for">
                {move || facts.get().map(|facts| facts.into_iter().map(one).collect_view())}
                {size}
                {outside}
            </ul>
        </Show>
    }
}

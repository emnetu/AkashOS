//! What the chosen pull request changes, beside the rows: in a sentence and in pictures, what
//! somebody said about it, and what speaks for it and against it. That is what a decision
//! takes. Every line of it is one step closer.

use akash_proto::{PictureOf, PictureSize, PullForSame, PullPicture, PullShot};
use leptos::prelude::*;

use super::{
    Files,
    acts_view::Acts,
    page::outside,
    rows::Row,
    says::{self, Part, Speaks},
    seen, words,
};
use crate::{
    live::{self, Picture},
    world::{
        icon::{Icon, Sign},
        work::{back, head::parts, state::Work},
    },
};

/// So many of its files show where there is no picture of it.
const FILES: usize = 9;

#[component]
pub fn Change(work: Work) -> impl IntoView {
    let name = fact(work, |row| words::named(row.pull.number));
    view! {
        <article class="w-work-one" aria-label=move || name.get()>
            <div class="w-work-shows">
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
        Part::Branch(name) => view! { <code><bdi>{name}</bdi></code> }.into_any(),
    };
    says.into_iter().map(part).collect_view().into_any()
}

/// What stands side by side.
#[derive(Clone, PartialEq)]
enum Beside {
    /// Somebody else's went in for the same issue, so both say what they do.
    Another(u64, Box<PullForSame>),
    Shots(PullPicture),
    /// Nobody made a picture of it.
    Paths,
}

#[component]
fn Sides(work: Work) -> impl IntoView {
    let what = fact(work, |row| says::what(&row.pull));
    let beside = fact(work, |row| {
        let mut others = row.pull.same_work.iter();
        let merged = others.find(|other| other.merged).cloned();
        let shots = row.pull.pictures.first().cloned();
        match (merged, shots) {
            (Some(other), _) => Beside::Another(row.pull.number, Box::new(other)),
            (None, Some(shots)) => Beside::Shots(shots),
            (None, None) => Beside::Paths,
        }
    });
    let clock = move || back::clock(work.area.world);
    let is_told = move || beside.with(|beside| matches!(beside, Some(Beside::Another(..))));
    let sides = move || {
        Some(match beside.get()? {
            Beside::Another(number, other) => {
                let since = move || words::when(other.at_ms, &clock());
                let caption = format!(", {}. In since ", other.number);
                view! {
                    <div class="w-work-pair" style=("--many", "2") style=("--ratio", "1.6")>
                        <figure>
                            <p class="plane">{what}</p>
                            <figcaption>{format!("Yours, {number}")}</figcaption>
                        </figure>
                        <figure>
                            <p class="plane"><bdi>{other.title.0.clone()}</bdi></p>
                            <figcaption>
                                "By " <bdi>{other.by.name.0.clone()}</bdi> {caption} {since} "."
                            </figcaption>
                        </figure>
                    </div>
                }
                .into_any()
            }
            Beside::Shots(PullPicture { before, after }) => {
                let shots = [before.as_ref(), after.as_ref()];
                let many = shots.iter().flatten().count().to_string();
                let ratio = shots.into_iter().flatten().next_back().map_or(1.6, ratio);
                let is_new = before.is_none();
                view! {
                    <div class="w-work-pair" style=("--many", many) style=("--ratio", ratio.to_string())>
                        {before.map(|shot| view! { <Shown work shot is="Before" /> })}
                        {after.map(|shot| {
                            view! { <Shown work shot is=if is_new { "New" } else { "After" } /> }
                        })}
                    </div>
                }
                .into_any()
            }
            Beside::Paths => view! { <Paths work /> }.into_any(),
        })
    };
    view! {
        <Show when=move || !is_told()>
            <p class="w-work-what"><bdi>{what}</bdi></p>
        </Show>
        {sides}
    }
}

fn ratio(shot: &PullShot) -> f64 {
    match (shot.width, shot.height) {
        (0, _) | (_, 0) => 1.6,
        // Of a very tall one only the top is read, as far as it helps to compare.
        (width, height) => (f64::from(width) / f64::from(height)).max(0.75),
    }
}

/// How large a picture is asked for. A small one is as wide as it stands in most windows.
pub fn picture_of(shot: &PullShot) -> PictureOf {
    const WIDE: f64 = 2_200.0;
    let width = window().inner_width().ok().and_then(|width| width.as_f64());
    let points = width.unwrap_or_default() * window().device_pixel_ratio();
    PictureOf {
        made_id: shot.made_id.clone(),
        size: match points < WIDE {
            true => PictureSize::Small,
            false => PictureSize::Whole,
        },
    }
}

/// A picture in the place it takes, there or not. It is drawn with the rest of the page and
/// not after it.
#[component]
fn Shown(work: Work, shot: PullShot, is: &'static str) -> impl IntoView {
    let picture = live::made(picture_of(&shot));
    let coming = picture.clone();
    let is_lost = move || picture.with(|picture| *picture == Picture::Lost);
    let when = move || words::when(shot.at_ms, &back::clock(work.area.world));
    let alt = match is {
        "Before" => "What it looked like before",
        _ => "What it looks like with this change",
    };
    view! {
        <figure>
            <div class="w-work-shot">
                <img
                    src=move || coming.with(Picture::source)
                    alt=alt
                    decoding="sync"
                    draggable="false"
                />
                <Show when=is_lost.clone()>
                    <p>"This picture isn't there any more."</p>
                </Show>
            </div>
            <figcaption>{is} ", " {when}</figcaption>
        </figure>
    }
}

/// Its files, where nothing shows better what it changes. Each of them leads to its lines.
#[component]
fn Paths(work: Work) -> impl IntoView {
    let of = fact(work, |row| seen(&row.pull));
    let changes = Memo::new(move |_| of.with(|of| of.as_ref().map(|of| work.changes(of))));
    let rows = move || {
        let changes = changes.get()?;
        let Files::Here(read) = changes.files.get() else {
            return None;
        };
        let row = |at: usize| {
            let file = &read.files[at];
            let number = of.with_untracked(|of| of.as_ref().map(|of| of.number));
            view! {
                <li>
                    <button
                        class="w-work-path link"
                        aria-label=file.path.clone()
                        on:click=move |_| {
                            changes.at.set(at);
                            changes.depth.set_value(None);
                            number.into_iter().for_each(|number| work.open_lines(number));
                        }
                    >
                        {parts(&file.path)}
                    </button>
                    <small>{words::signs(file)}</small>
                </li>
            }
        };
        let shown = read.files.len().min(FILES);
        Some((0..shown).map(row).collect_view())
    };
    view! { <ul class="w-work-paths" aria-label="Its files">{rows}</ul> }
}

#[component]
fn Spoken(work: Work) -> impl IntoView {
    let spoken = fact(work, |row| says::spoken(&row.pull));
    move || {
        let said = spoken.get().flatten()?;
        let when = move || {
            let clock = back::clock(work.area.world);
            said.at_ms.map(|ms| format!(", {}", words::when(ms, &clock)))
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
    let facts = fact(work, |row| says::facts(&row.pull));
    let size = fact(work, |row| (row.pull.number, words::size(&row.pull.size)));
    let address = fact(work, |row| row.pull.address.clone());
    let one = |(speaks, says): (Speaks, Vec<Part>)| {
        let icon = match speaks {
            Speaks::For => Icon::Check,
            Speaks::Against => Icon::Cross,
            Speaks::Neither => Icon::Clock,
        };
        let against = (speaks == Speaks::Against).then_some("");
        view! { <li data-against=against><Sign icon /> <span>{written(says)}</span></li> }
    };
    view! {
        <ul class="w-work-for">
            {move || facts.get().map(|facts| facts.into_iter().map(one).collect_view())}
            {move || size.get().map(|(number, size)| view! {
                <li>
                    <Sign icon=Icon::File />
                    <button class="link" on:click=move |_| work.open_lines(number)>{size}</button>
                </li>
            })}
            {move || address.get().and_then(|address| {
                Some(view! { <li>{outside(&address, "Open on GitHub", "link")?}</li> })
            })}
        </ul>
    }
}

//! The sheet itself, in the form that suits how many projects there are.
//!
//! A few share the window with what is going on in them. Many are sorted once: what needed
//! someone, large; what was going on, with a sentence; and the quiet ones as names only.

use leptos::{either::Either, html, prelude::*};

use super::super::{
    areas, flag,
    state::{Place, World},
};
use super::{
    rows::{MANY, Rows},
    tile::{Needs, Tile},
};

#[component]
pub fn Everything() -> impl IntoView {
    let world = World::expect();
    let node = NodeRef::<html::Section>::new();
    Effect::new(move |_| {
        if let Some(node) = node.get() {
            world.far.carry(node.into());
        }
    });
    let needs: Needs = Memo::new(move |_| flag::needs(world));
    let count = Memo::new(move |_| {
        world
            .places
            .with(|places| places.iter().filter(|place| !place.desk).count())
    });
    let many = Memo::new(move |_| count.get() >= MANY);
    let form = move || match count.get() {
        0 => "none",
        1 => "one",
        2 => "two",
        n if n < MANY => "few",
        _ => "many",
    };
    view! {
        <section
            class="w-far"
            aria-label="All projects"
            node_ref=node
            data-form=form
            inert=move || world.inside.get()
        >
            <Heading count />
            {move || {
                if many.get() {
                    Either::Left(view! { <Many needs /> })
                } else {
                    Either::Right(view! { <Few needs count /> })
                }
            }}
        </section>
    }
}

#[component]
fn Heading(count: Memo<usize>) -> impl IntoView {
    let world = World::expect();
    move || match count.get() {
        // The one project there is fills the window, and its name is the title.
        1 => None,
        0 => Some(Either::Left(view! {
            <header class="w-all">
                <h1>"No projects yet"</h1>
                <p>"A project stands here once AkashOS is started with its folder."</p>
            </header>
        })),
        n => Some(Either::Right(view! {
            <header class="w-all">
                <h1>{n} " projects"</h1>
                {areas::find_file(world, None)}
            </header>
        })),
    }
}

/// Up to nine: each with its sentence, and below it what is going on there.
#[component]
fn Few(needs: Needs, count: Memo<usize>) -> impl IntoView {
    let world = World::expect();
    let places = Memo::new(move |_| {
        world
            .far
            .rows
            .with(|rows| rows.all().collect::<Vec<Place>>())
    });
    let room = Signal::derive(move || match count.get() {
        0 | 1 => 8,
        2 => 5,
        _ => 3,
    });
    let across = move |place: Place| {
        let at = places.with(|places| places.iter().position(|other| *other == place));
        6 / beside(count.get(), at.unwrap_or_default())
    };
    let all = move || count.get() < 3;
    view! {
        <div class="w-few" role="list" aria-label="Projects">
            <For each=move || places.get() key=|place| place.key let:place>
                <div
                    class="w-briefing"
                    role="none"
                    style=("--across", move || across(place).to_string())
                >
                    {move || view! { <Tile place needs all=all() /> }}
                    <div class="w-nearby">{areas::brief(world, place, room)}</div>
                </div>
            </For>
        </div>
    }
}

/// How many of `count` cards stand in the row of this one: three, or two where one of them
/// would be left alone.
fn beside(count: usize, at: usize) -> usize {
    let in_threes = match count % 3 {
        1 if count > 1 => count - 4,
        left => count - left,
    };
    match count {
        0..=2 => count.max(1),
        _ if at < in_threes => 3,
        _ => 2,
    }
}

#[component]
fn Many(needs: Needs) -> impl IntoView {
    let world = World::expect();
    let rows = world.far.rows;
    let urgent = Memo::new(move |_| rows.with(|rows| rows.needs.clone()));
    view! {
        <Show when=move || !urgent.with(Vec::is_empty)>
            <div
                class="w-urgent"
                role="list"
                aria-label="What needs you"
                style=("--across", move || urgent.with(|all| all.len().min(3)).to_string())
            >
                <For each=move || urgent.get() key=|place| place.key let:place>
                    <Tile place needs />
                </For>
            </div>
        </Show>
        <div class="w-lower" role="list" aria-label="Projects">
            <Columns needs kind="working" of=|rows| &rows.working />
            <Columns needs kind="quiet" of=|rows| &rows.quiet />
        </div>
    }
}

/// Columns of one kind. All of them have rows of the same height, as many as the longest.
#[component]
fn Columns(needs: Needs, kind: &'static str, of: fn(&Rows) -> &Vec<Vec<Place>>) -> impl IntoView {
    let rows = World::expect().far.rows;
    let count = Memo::new(move |_| rows.with(|rows| of(rows).len()));
    let shows = |place: &&Place| !place.desk || place.things.with(|things| !things.is_empty());
    let longest = Memo::new(move |_| {
        rows.with(|rows| {
            let lengths = of(rows)
                .iter()
                .map(|column| column.iter().filter(shows).count());
            lengths.max().unwrap_or_default()
        })
    });
    view! {
        <For each=move || 0..count.get() key=|at| *at let:at>
            <div
                class="w-column"
                role="none"
                data-kind=kind
                style=("--rows", move || longest.get().to_string())
            >
                <For
                    each=move || rows.with(|rows| of(rows).get(at).cloned().unwrap_or_default())
                    key=|place| place.key
                    let:place
                >
                    <Tile place needs />
                </For>
            </div>
        </For>
    }
}

#[cfg(test)]
mod tests {
    use super::beside;

    #[test]
    fn no_card_is_ever_left_alone_in_a_row() {
        let rows =
            |count: usize| -> Vec<usize> { (0..count).map(|at| beside(count, at)).collect() };
        assert_eq!(rows(1), [1]);
        assert_eq!(rows(2), [2, 2]);
        assert_eq!(rows(3), [3, 3, 3]);
        assert_eq!(rows(4), [2, 2, 2, 2]);
        assert_eq!(rows(5), [3, 3, 3, 2, 2]);
        assert_eq!(rows(7), [3, 3, 3, 2, 2, 2, 2]);
        assert_eq!(rows(9), [3; 9]);
    }
}

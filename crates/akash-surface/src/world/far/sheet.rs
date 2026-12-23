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
    let at = move |place: Place| {
        let at = places.with(|places| places.iter().position(|other| *other == place));
        at.unwrap_or_default()
    };
    let all = Signal::derive(move || count.get() < 3);
    view! {
        <div class="w-few" role="list" aria-label="Projects">
            <For each=move || places.get() key=|place| place.key let:place>
                <div
                    class="w-briefing"
                    role="none"
                    data-first=move || at(place) < beside(count.get(), 0)
                    style=("--across", move || (6 / beside(count.get(), at(place))).to_string())
                >
                    <Tile place needs all />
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
        <div
            class="w-lower"
            role="list"
            aria-label="Projects"
            style=("--work-rows", move || longest(rows, |rows| &rows.working).to_string())
            style=("--quiet-rows", move || longest(rows, |rows| &rows.quiet).to_string())
        >
            <Columns needs kind="working" of=|rows| &rows.working />
            <Columns needs kind="quiet" of=|rows| &rows.quiet />
        </div>
    }
}

type Of = fn(&Rows) -> &Vec<Vec<Place>>;

/// How many rows the columns of one kind need. An empty desk takes none.
fn longest(rows: RwSignal<Rows>, of: Of) -> usize {
    let shows = |place: &&Place| !place.desk || place.things.with(|things| !things.is_empty());
    rows.with(|rows| {
        let columns = of(rows).iter();
        let lengths = columns.map(|column| column.iter().filter(shows).count());
        lengths.max().unwrap_or_default().max(1)
    })
}

/// Columns of one kind. All of them have rows of the same height.
#[component]
fn Columns(needs: Needs, kind: &'static str, of: Of) -> impl IntoView {
    let rows = World::expect().far.rows;
    let count = Memo::new(move |_| rows.with(|rows| of(rows).len()));
    let column = move |at: usize| rows.with(|rows| of(rows).get(at).cloned().unwrap_or_default());
    view! {
        <For each=move || 0..count.get() key=|at| *at let:at>
            <div class="w-column" role="none" data-kind=kind>
                <For each=move || column(at) key=|place| place.key let:place>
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

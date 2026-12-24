//! The sheet itself, in the form that suits how many projects there are.
//!
//! A few share the window with what is going on in them. Many are sorted once: what needed
//! someone, large; what was going on, with a sentence; and the quiet ones as names only. A
//! large window has room for what goes on in those that aren't quiet, too.

use akash_proto::Pace;
use leptos::{either::Either, html, prelude::*};
use wasm_bindgen::JsCast;
use web_sys::{Element, PointerEvent};

use super::super::{
    answers, areas, flag,
    state::{Key, Place, World},
};
use super::{
    rows::{self, MANY, Rows},
    share::Shares,
    tile::{Card, Shared},
};

#[component]
pub fn Everything() -> impl IntoView {
    let world = World::expect();
    let node = NodeRef::<html::Section>::new();
    Effect::new(move |_| {
        if let Some(node) = node.get() {
            world.far.carry(node);
        }
    });
    let preview = RwSignal::new(None);
    let selected = Memo::new(move |_| {
        let key = preview.get().or_else(|| world.at.get().place);
        world.places.with(|places| {
            let mut projects = places.iter().filter(|p| !p.desk);
            projects
                .clone()
                .find(|p| Some(p.key) == key)
                .or_else(|| projects.next())
                .map(|p| p.key)
        })
    });
    let shared = Shared {
        preview,
        selected,
        needs: Memo::new(move |_| flag::needs(world)),
        named: Memo::new(move |_| world.asking.names(world)),
    };
    let pointed = RwSignal::new(None);
    let point = move |event: PointerEvent| {
        let target = event.target().and_then(|at| at.dyn_into::<Element>().ok());
        let card = target.and_then(|at| at.closest("[id^='card-']").ok().flatten());
        let key = card.and_then(|card| card.id().strip_prefix("card-")?.parse().ok());
        if pointed.get_untracked() != key {
            pointed.set(key);
        }
    };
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
            data-browser=move || !world.sample && (1..super::rows::MANY).contains(&count.get())
            inert=move || world.inside.get()
            on:pointerover=point
            on:pointerleave=move |_| pointed.set(None)
        >
            <Heading count pointed />
            {move || {
                if many.get() {
                    Either::Left(view! { <Many shared /> })
                } else {
                    Either::Right(view! { <Few shared count /> })
                }
            }}
        </section>
    }
}

#[component]
fn Heading(count: Memo<usize>, pointed: RwSignal<Option<Key>>) -> impl IntoView {
    let world = World::expect();
    // In a small window a quiet project is only its name, and its sentence stands here.
    let hint = Memo::new(move |_| {
        let key = pointed.get().or_else(|| world.at.get().place)?;
        let place = world.place(key).filter(|place| !place.desk)?;
        let standing = place.standing.get();
        let quiet = standing.pace == Pace::Quiet && standing.needs.is_empty();
        (quiet && !standing.line.is_empty()).then_some(standing.line)
    });
    move || match count.get() {
        // The one project there is fills the window, and its name is the title.
        1 => None,
        0 if world.sample_day.get().is_some() => Some(Either::Left(
            view! { <header class="w-all"><h1>"No projects"</h1></header> }.into_any(),
        )),
        0 => Some(Either::Left(areas::first_start(world).unwrap_or_else(
            || {
                view! {
                    <header class="w-all">
                        <h1>"No projects yet"</h1>
                        <p>"A project stands here once AkashOS is started with its folder."</p>
                    </header>
                }
                .into_any()
            },
        ))),
        n => Some(Either::Right(view! {
            <header class="w-all">
                <h1>{n} " projects"</h1>
                <p class="w-hinted" aria-hidden="true">
                    {hint}
                </p>
                {areas::find_file(world, None)}
            </header>
        })),
    }
}

/// Up to nine: each with its sentence, and below it what is going on there.
#[component]
fn Few(shared: Shared, count: Memo<usize>) -> impl IntoView {
    let world = World::expect();
    let places = Memo::new(move |_| {
        let rows = world.far.rows;
        rows.with(|rows| rows.all().collect::<Vec<Place>>())
    });
    let shares = Memo::new(move |_| {
        let holds = |place: &Place| place.desk && answers::on_desk(world, *place).is_some();
        let desk = places.with(|places| places.iter().any(holds));
        let text = world.shell.settings.with(|settings| settings.text_size);
        let room = world.room.get();
        Shares::new(count.get(), desk, &room, text.into())
    });
    view! { <Told shared label="Projects" places shares /> }
}

/// Cards with what is going on in each project.
#[component]
fn Told(
    shared: Shared,
    label: &'static str,
    places: Memo<Vec<Place>>,
    shares: Memo<Shares>,
) -> impl IntoView {
    let count = move || places.with(|places| places.iter().filter(|place| !place.desk).count());
    let share = move |place: Place| {
        Signal::derive(move || {
            let at = places.with(|places| places.iter().position(|other| *other == place));
            shares.with(|shares| shares.of(at.unwrap_or_default()))
        })
    };
    view! {
        <div
            class="w-few"
            role="list"
            aria-label=label
            data-count=move || count().to_string()
            style=("--columns", move || shares.with(Shares::columns).to_string())
        >
            <For each=move || places.get() key=|place| place.key let:place>
                <Card place shared share=share(place) />
            </For>
        </div>
    }
}

/// What needs someone goes across the whole window, and below it are the others in columns.
/// In a large window what is going on stands above with it, and only the names are below.
#[component]
fn Many(shared: Shared) -> impl IntoView {
    let world = World::expect();
    let rows = world.far.rows;
    let window = Memo::new(move |_| rows::window(world));
    Effect::new(move |_| {
        let window = window.get();
        rows.maybe_update(|rows| rows.deal(window));
    });
    let is_told = Memo::new(move |_| rows.with(|rows| rows.is_told));
    let now = Memo::new(move |_| rows.with(|rows| rows.now().collect::<Vec<_>>()));
    let shares = Memo::new(move |_| {
        let shares = rows.with(|rows| rows.shares(window.get()));
        shares.unwrap_or_default()
    });
    view! {
        {move || {
            if is_told.get() {
                Either::Left(view! { <Told shared label="What is going on" places=now shares /> })
            } else {
                Either::Right(view! { <Urgent shared /> })
            }
        }}
        <div
            class="w-lower"
            role="list"
            aria-label="Projects"
            style=("--main", move || rows.with(|rows| rows.across).to_string())
            style=("--work-rows", move || longest(world, Rows::told).to_string())
            style=("--quiet-rows", move || longest(world, |rows| &rows.quiet).to_string())
            style=("--work-across", move || rows.with(|rows| rows.told().len()).to_string())
            style=("--quiet-across", move || rows.with(Rows::quiet_across).to_string())
        >
            <Columns shared kind="working" of=Rows::told />
            <Columns shared kind="quiet" of=|rows| &rows.quiet />
        </div>
    }
}

#[component]
fn Urgent(shared: Shared) -> impl IntoView {
    let rows = World::expect().far.rows;
    let urgent = Memo::new(move |_| rows.with(|rows| rows.needs.clone()));
    let across = move || rows.with(|rows| rows.needs.len().min(rows.across));
    view! {
        <Show when=move || !urgent.with(Vec::is_empty)>
            <div
                class="w-urgent"
                role="list"
                aria-label="What needs you"
                style=("--across", move || across().to_string())
            >
                <For each=move || urgent.get() key=|place| place.key let:place>
                    <Card place shared />
                </For>
            </div>
        </Show>
    }
}

type Of = fn(&Rows) -> &[Vec<Place>];

/// How many rows the columns of one kind need. An empty desk takes none.
fn longest(world: World, of: Of) -> usize {
    let shows = |place: &&Place| !place.desk || answers::on_desk(world, **place).is_some();
    world.far.rows.with(|rows| {
        let columns = of(rows).iter();
        let lengths = columns.map(|column| column.iter().filter(shows).count());
        lengths.max().unwrap_or_default().max(1)
    })
}

/// Columns of one kind. All of them have rows of the same height.
#[component]
fn Columns(shared: Shared, kind: &'static str, of: Of) -> impl IntoView {
    let rows = World::expect().far.rows;
    let count = Memo::new(move |_| rows.with(|rows| of(rows).len()));
    let column = move |at: usize| rows.with(|rows| of(rows).get(at).cloned().unwrap_or_default());
    view! {
        <div class="w-part" role="none" data-kind=kind hidden=move || count.get() == 0>
            <For each=move || 0..count.get() key=|at| *at let:at>
                <div class="w-column" role="none">
                    <For each=move || column(at) key=|place| place.key let:place>
                        <Card place shared />
                    </For>
                </div>
            </For>
        </div>
    }
}

//! What needs someone who comes back to their code, in a column beside it.
//!
//! While they are away it says what the flag says. From their first key on nothing joins it:
//! what is settled leaves it, and what comes later is in the flag alone.

use akash_proto::Need;
use leptos::{
    either::Either,
    html,
    prelude::*,
    task::{spawn_local, tick},
};
use wasm_bindgen::JsCast;
use web_sys::{HtmlElement, KeyboardEvent};

use super::{
    super::{
        areas, flag, focus,
        keys::{self, Keys},
        state::{At, Key, New, Place, Thing, World},
    },
    Body,
    back::{self, clock},
    head::stay,
    state::{Area, Work},
};

const ID: &str = "needed";
const TITLE: &str = "Where you're needed";
/// In a smaller window the code beside it would get too narrow.
const LEAST: f64 = 1200.0;

/// What someone is needed for, and the project it is about.
type Row = (Need, Key);

#[derive(Clone, Copy)]
pub struct Needed {
    rows: RwSignal<Vec<Row>>,
    /// Put away, until someone was away again.
    shut: RwSignal<bool>,
    /// It has said that they were away, so nothing else has to.
    pub had: RwSignal<bool>,
    thing: RwSignal<Option<Thing>>,
    /// The one that was here before. A way back can still lead to it.
    left: StoredValue<Option<Key>>,
}

/// What still needs someone, in the order it had. What came later isn't among it.
fn still(rows: &[Row], open: &[Row]) -> Vec<Row> {
    let now = |id: &str| open.iter().find(|(need, _)| need.id == id).cloned();
    rows.iter().filter_map(|(need, _)| now(&need.id)).collect()
}

impl Needed {
    pub fn new() -> Self {
        Self {
            rows: RwSignal::new(Vec::new()),
            shut: RwSignal::new(false),
            had: RwSignal::new(false),
            thing: RwSignal::new(None),
            left: StoredValue::new(None),
        }
    }

    pub fn begin(self, area: Area) {
        let world = area.world;
        Effect::new(move |was: Option<Option<i64>>| {
            let gone = area.away.gone.get();
            let left_ms = gone.map(|gone| gone.left_ms);
            let is_new = was.flatten() != left_ms;
            if is_new {
                self.shut.set(false);
                self.had.set(false);
            }
            let rows = gone.map(|gone| {
                let open = flag::needs(world);
                match is_new || gone.came_ms.is_none() {
                    true => open,
                    false => self.rows.with_untracked(|rows| still(rows, &open)),
                }
            });
            let rows = rows.unwrap_or_default();
            if self.rows.with_untracked(|was| *was != rows) {
                self.rows.set(rows);
            }
            left_ms
        });
        Effect::new(move |_| {
            let place = self.wanted(area);
            let has_other = |thing: &Thing| thing.place != place.map(|place| place.key);
            if let Some(thing) = self.thing.get_untracked().filter(has_other) {
                self.take_away(area, thing);
            }
            let Some(place) = place else { return };
            if self.thing.with_untracked(Option::is_none) {
                let new = New {
                    id: ID.to_owned(),
                    title: TITLE.to_owned(),
                    line: String::new(),
                    body: areas::Body::Work(Body::Needed(place.key)),
                };
                let thing = world.beside(place, new);
                world.fill(thing);
                self.thing.set(Some(thing));
            }
            self.had.set(true);
        });
        // Whatever was opened from here leads back to where it was.
        Effect::new(move |_| {
            let At { place, thing } = world.at.get();
            let place = place.filter(|_| thing.is_some() && thing == self.left.get_value());
            if let Some(place) = place.and_then(|key| world.place(key)) {
                area.work(place).go_in();
            }
        });
    }

    /// The project whose code it stands beside. The cards of agents make room for it, a page
    /// or a terminal someone has put there doesn't.
    fn wanted(self, area: Area) -> Option<Place> {
        let world = area.world;
        area.away.gone.get()?;
        let place = world.place(area.away.from.get()?)?;
        let is_needed = !self.shut.get() && !self.rows.with(Vec::is_empty);
        let code = area.work(place).thing();
        let is_agent = |body: &areas::Body| matches!(body, areas::Body::Agents(_));
        let gives_way = |thing: &Thing| {
            let own = [code, self.thing.get_untracked()];
            own.contains(&Some(*thing)) || thing.body.with_value(is_agent)
        };
        let is_free = place.things.with(|things| things.iter().all(gives_way));
        let is_wide = world.view.sky.get().w >= LEAST;
        (is_needed && is_free && is_wide).then_some(place)
    }

    fn take_away(self, area: Area, thing: Thing) {
        let world = area.world;
        self.thing.set(None);
        self.left.set_value(Some(thing.key));
        let is_here = world.at.get_untracked().thing == Some(thing.key);
        let place = thing.place.and_then(|key| world.place(key));
        if let Some(place) = place.filter(|_| is_here) {
            area.work(place).go_in();
        }
        world.close(thing);
    }

    /// Whether someone in it is still with the code of this project.
    pub fn is_at(self, thing: Option<Key>) -> bool {
        thing.is_some() && thing == self.thing.get().map(|own| own.key)
    }

    /// Whether `Esc` in the code leads here. In a comparison it leads back to the file.
    pub fn is_next(self, work: Work) -> bool {
        let place = self.thing.get().and_then(|thing| thing.place);
        place == Some(work.place.key) && !work.reading.open.get()
    }

    /// `Esc` in the code goes into the list, and there it goes back. Holding it goes one way.
    pub fn leads(self, work: Work, event: &KeyboardEvent) {
        let is_free = !event.default_prevented() && !event.is_composing();
        if is_free && keys::pressed("Esc", event) && untrack(|| self.is_next(work)) {
            event.prevent_default();
            if !event.repeat() {
                self.enter(work.area.world);
            }
        }
    }

    fn enter(self, world: World) {
        let Some(thing) = self.thing.get_untracked() else {
            return;
        };
        focus::remember(world);
        world.at.set(At {
            place: thing.place,
            thing: Some(thing.key),
        });
        world.fill(thing);
        world.show(world.rect(thing));
        focus::into(world, thing);
    }
}

fn open(world: World, (need, place): &Row) {
    if let Some(place) = world.place(*place) {
        flag::show(world, place, need);
    }
}

/// What is left of the code when someone is in the list.
fn back_to(work: Work) -> String {
    match work.current.get() {
        _ if work.reading.open.get() => "Back to the comparison ".to_owned(),
        Some(file) => format!("Back to line {} ", file.span.get().head.line + 1),
        None => format!("Back to {} ", work.place.name.get()),
    }
}

/// The browser still has the caret selected in the code. Whoever comes back to a row gets
/// that back too, and it would take the focus along. The code knows its caret by itself.
fn let_go() {
    if let Ok(Some(selection)) = document().get_selection() {
        let _ = selection.remove_all_ranges();
    }
}

/// Everything in the list that can be pressed, from top to bottom.
fn steps(list: &HtmlElement) -> Vec<HtmlElement> {
    let Ok(steps) = list.query_selector_all("[data-step]") else {
        return Vec::new();
    };
    (0..steps.length())
        .filter_map(|at| steps.item(at)?.dyn_into().ok())
        .collect()
}

#[component]
pub fn List(area: Area, place: Place, thing: Thing) -> impl IntoView {
    let world = area.world;
    let needed = area.needed;
    let work = area.work(place);
    let rows = needed.rows;
    let list = NodeRef::<html::Div>::new();
    // The row someone chose, if it isn't the line above the rows.
    let chosen = RwSignal::new(None::<usize>);
    let is_here = move || world.at.get().thing == Some(thing.key);

    Effect::new(move |_| {
        let frame = list.get().and_then(|list| list.closest(".w-full").ok()?);
        if let Some(frame) = frame {
            let _ = frame.set_attribute("data-work", ID);
        }
    });
    // Whoever settled the row they are on goes on with the next one.
    Effect::new(move |was: Option<usize>| {
        let count = rows.with(Vec::len);
        if was.is_some_and(|was| count < was) {
            spawn_local(async move {
                tick().await;
                // With the last row the whole list has gone.
                let Some(list) = list.try_get_untracked().flatten() else {
                    return;
                };
                let active = document().active_element();
                let is_in = active.is_some_and(|active| list.contains(Some(&active)));
                if is_in || !untrack(is_here) || world.asking.is_open() {
                    return;
                }
                let at = chosen.get_untracked().map_or(0, |at| at + 1);
                if let Some(next) = steps(&list).into_iter().take(at + 1).next_back() {
                    let _ = next.focus();
                }
            });
        }
        count
    });

    let press = move |event: KeyboardEvent| {
        if event.default_prevented() {
            return;
        }
        if keys::pressed("Esc", &event) {
            event.prevent_default();
            if !event.repeat() {
                work.go_in();
            }
            return;
        }
        let ways = ["Up", "Down", "Right"];
        let way = ways.into_iter().find(|way| keys::pressed(way, &event));
        let Some((way, list)) = way.zip(list.get_untracked()) else {
            return;
        };
        event.prevent_default();
        let steps = steps(&list);
        let active = document().active_element();
        let at = steps
            .iter()
            .position(|step| active.as_deref() == Some(&**step));
        let next = match (way, at) {
            ("Right", Some(at)) if at > 0 => return steps[at].click(),
            ("Right", _) => return,
            ("Up", Some(at)) => at.saturating_sub(1),
            (_, Some(at)) => at + 1,
            (_, None) => 1,
        };
        if let Some(next) = steps.get(next) {
            let _ = next.focus();
        }
    };

    let away = Memo::new(move |_| Some(back::away(area.away.gone.get()?, &clock(world))));
    let order = move || {
        let reason = rows.with(|rows| back::order(rows.iter().map(|(need, _)| need)))?;
        Some(view! { <p class="w-work-order">{reason}</p> })
    };
    let foot =
        move || {
            if is_here() {
                let row = chosen
                    .get()
                    .and_then(|at| rows.with(|rows| rows.get(at).cloned()));
                let act = row.map(|row| {
                let label = flag::run_action(&row.0).unwrap_or("Open it");
                view! {
                    <button class="primary" on:mousedown=stay on:click=move |_| open(world, &row)>
                        {label} " " <Keys of="Enter" />
                    </button>
                }
            });
                Either::Left(view! {
                    {act}
                    <button class="secondary" on:mousedown=stay on:click=move |_| work.go_in()>
                        {move || back_to(work)} <Keys of="Esc" />
                    </button>
                })
            } else {
                let code = work.thing().map(|code| code.key);
                let is_next = world.at.get().thing == code && needed.is_next(work);
                Either::Right(is_next.then(|| view! {
                <button class="link" on:mousedown=stay on:click=move |_| needed.enter(world)>
                    "To this list " <Keys of="Esc" />
                </button>
            }))
            }
        };
    view! {
        <div
            node_ref=list
            class="w-work-needed"
            tabindex="-1"
            on:keydown=press
            on:focusin=|_| let_go()
        >
            <header>
                <span role="status">{away}</span>
                " "
                <button
                    class="link word"
                    data-step
                    data-field="put-away"
                    on:focus=move |_| chosen.set(None)
                    on:click=move |_| needed.shut.set(true)
                >
                    "Put this away"
                </button>
            </header>
            <h3>{TITLE}</h3>
            {order}
            <ul>
                <ForEnumerate
                    each=move || rows.get()
                    key=|(need, _)| need.id.clone()
                    children=move |at, (need, _)| {
                        view! { <li><Line world rows id=need.id at chosen /></li> }
                    }
                />
            </ul>
            <footer class="line">{foot}</footer>
        </div>
    }
}

/// One of them. The same question can get other words while it stands here.
#[component]
fn Line(
    world: World,
    rows: RwSignal<Vec<Row>>,
    id: String,
    at: ReadSignal<usize>,
    chosen: RwSignal<Option<usize>>,
) -> impl IntoView {
    let row =
        Memo::new(move |_| rows.with(|rows| rows.iter().find(|(need, _)| need.id == id).cloned()));
    let said = move || {
        let (need, place) = row.get()?;
        let project = world.place(place).map(|place| place.called());
        let waits = back::waits(&need, &clock(world));
        Some(view! {
            <span><b>{project}</b> " " {need.asks}</span>
            <small>{waits}</small>
        })
    };
    view! {
        <button
            data-step
            data-first=move || (at.get() == 0).then_some("")
            data-field=move || format!("need-{}", at.get() + 1)
            on:focus=move |_| chosen.set(Some(at.get_untracked()))
            on:click=move |_| {
                if let Some(row) = row.get_untracked() {
                    open(world, &row);
                }
            }
        >
            {said}
        </button>
    }
}

#[cfg(test)]
mod tests {
    use akash_proto::{NeedFrom, RunId};

    use super::*;

    fn row(id: &str, asks: &str) -> Row {
        let need = Need {
            id: id.into(),
            asks: asks.into(),
            since_ms: 0,
            by_ms: None,
            holds_up: Vec::new(),
            from: NeedFrom::Run {
                run: RunId(id.into()),
            },
            offers: Vec::new(),
        };
        (need, 1)
    }

    #[test]
    fn nothing_joins_the_list_or_changes_places_in_it() {
        let rows = [
            row("kite", "Which one?"),
            row("lark", "How many?"),
            row("rue", "When?"),
        ];
        let open = [
            row("wren", "Who?"),
            row("rue", "When?"),
            row("kite", "Which of them?"),
        ];
        assert_eq!(
            still(&rows, &open),
            [row("kite", "Which of them?"), row("rue", "When?")]
        );
        assert!(still(&rows, &[]).is_empty());
    }
}

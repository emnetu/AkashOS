//! Records that share their fields, one below the other. All of them can be found, and what
//! wasn't read says so and why. What can be done has a box, and stays where it is when it is
//! done.

use leptos::{ev, html, prelude::*};

use super::{
    Cell, Column, Head, Heading, Icon, Row, Sign, Tick, Voice, breakable, cell::arrange, stops,
    thousands,
};
use crate::world::answers::Here;

/// A list this long can be searched.
const LONG: usize = 15;
/// What a press on the rest adds.
const MORE: usize = 20;
/// A name this short stays on one line, and so does another value where columns are few.
const SHORT: usize = 24;
const BRIEF: usize = 16;

/// So many rows are shown at first that the whole answer is seen at its reading size, in a
/// window of this height.
fn at_first(window: f64, two_lines: bool) -> usize {
    /// What an answer has above and below its rows, and the air around it.
    const AROUND: f64 = 424.0;
    let row = if two_lines { 57.5 } else { 40.5 };
    ((window - AROUND) / row).clamp(5.0, 12.0) as usize
}

#[component]
pub fn Table(
    head: Head,
    columns: Vec<Column>,
    #[prop(into)] rows: Signal<Vec<Row>>,
    /// What they are: "messages".
    noun: &'static str,
    /// Ticks a record off, or takes it back.
    #[prop(optional, into)]
    turn: Option<Callback<(String, bool)>>,
) -> impl IntoView {
    let here = Here::expect();
    let root = NodeRef::<html::Section>::new();
    // Every row reads from it, and it is made once.
    let rows = Memo::new(move |_| rows.get());
    let ticks =
        turn.is_some() && rows.with_untracked(|rows| rows.iter().any(|row| row.done.is_some()));
    let words = RwSignal::new(String::new());
    let sorted = RwSignal::new(None::<(usize, bool)>);
    let count = rows.with_untracked(Vec::len);
    // Two or three rows more are no reason for a button.
    let two_lines = rows.with_untracked(|rows| {
        let mut names = rows.iter().filter_map(|row| row.cells.first());
        names.any(|name| !name.fits_a_line())
    });
    let most = at_first(here.world.view.screen().h, two_lines);
    let shown = RwSignal::new(if count > most + 3 { most } else { count });
    let found = Memo::new(move |_| {
        rows.with(|rows| words.with(|words| arrange(rows, words, sorted.get())))
    });
    let left = move || found.with(Vec::len).saturating_sub(shown.get());
    let seen = Memo::new(move |_| {
        let shown = shown.get();
        found.with(|found| found.iter().copied().take(shown).collect::<Vec<_>>())
    });
    // The one row `Tab` leads to: where the keys were last, or else the first.
    let last = RwSignal::new(None::<usize>);
    let stop = Memo::new(move |_| {
        let was = last.get();
        seen.with(|seen| {
            let was = was.filter(|was| seen.contains(was));
            let stops = |at: &usize| rows.with(|rows| rows.get(*at).is_some_and(Row::stops));
            was.or_else(|| seen.iter().copied().find(stops))
        })
    });

    let find = (count >= LONG).then(|| {
        let label = format!("Find in {} {noun}", thousands(count));
        view! {
            <label class="field line find">
                <Sign icon=Icon::Search />
                <input
                    data-field="find"
                    placeholder=label.clone()
                    aria-label=label
                    autocomplete="off"
                    spellcheck="false"
                    prop:value=words
                    on:input=move |event| words.set(event_target_value(&event))
                />
            </label>
        }
    });
    let several = count > 2;
    let width = columns.len();
    let named = StoredValue::new(
        columns
            .iter()
            .map(|column| (column.name.clone(), column.number))
            .collect::<Vec<_>>(),
    );
    let heads = columns
        .into_iter()
        .enumerate()
        .map(|(at, column)| {
            let Column {
                name,
                number,
                falling,
            } = column;
            let now = move || {
                sorted
                    .get()
                    .filter(|(on, _)| *on == at)
                    .map(|(_, down)| down)
            };
            let sort = move |_| {
                let down = now().map_or(falling, |down| !down);
                sorted.set(Some((at, down)));
            };
            let order = move || now().map(|down| if down { "descending" } else { "ascending" });
            let arrow = move || now().map(|down| if down { "\u{2193}" } else { "\u{2191}" });
            view! {
                <th scope="col" class:number=number aria-sort=order>
                    {if several {
                        view! {
                            <button type="button" on:click=sort>
                                {name}
                                <span aria-hidden="true">{arrow}</span>
                            </button>
                        }
                            .into_any()
                    } else {
                        name.into_any()
                    }}
                </th>
            }
        })
        .collect_view();

    let row = move |at: usize| {
        let row = Memo::new(move |_| rows.with(|rows| rows.get(at).cloned()));
        let Some(first) = row.get_untracked() else {
            return ().into_any();
        };
        let (id, way) = (first.id, first.way);
        let is_done =
            Memo::new(move |_| row.with(|row| row.as_ref().and_then(|row| row.done) == Some(true)));
        let tab = move || if stop.get() == Some(at) { "0" } else { "-1" };
        let turn = turn.filter(|_| first.done.is_some());
        let mut tick = turn.map(|turn| {
            let of = first.cells.first().map(|name| name.text.clone());
            let turned = id.clone();
            view! {
                <Tick
                    of=of.unwrap_or_default()
                    done=is_done
                    turn=move |done| turn.run((turned.clone(), done))
                    attr:data-field=stops::name(&id)
                    attr:tabindex=tab
                />
            }
        });
        let cells = (0..first.cells.len()).map(|column| {
            let cell = Memo::new(move |_| {
                row.with(|row| {
                    let cell = row.as_ref().and_then(|row| row.cells.get(column));
                    cell.cloned().unwrap_or_default()
                })
            });
            let tick = tick.take();
            let way = way.clone().filter(|_| column == 0);
            let text = move || {
                cell.with(|cell| {
                    let text = breakable(&cell.text);
                    match cell.voice {
                        _ if cell.needs => view! {
                            <span class="needs">
                                <Sign icon=Icon::Flag />
                                {text}
                            </span>
                        }
                        .into_any(),
                        Voice::Plain => text.into_any(),
                        Voice::Said => view! { <q>{cell.text.clone()}</q> }.into_any(),
                        Voice::Code => view! { <code>{text}</code> }.into_any(),
                    }
                })
            };
            let name = match way {
                Some(way) => {
                    let (kind, target) = way.named();
                    // Beside a box the name is for the pointer: the keys open it from there.
                    let boxed = turn.is_some();
                    view! {
                        <button
                            type="button"
                            class="link"
                            data-testid="drill"
                            data-field=(!boxed).then(|| stops::name(&id))
                            data-to=kind
                            data-item-id=target
                            tabindex=move || if boxed { "-1" } else { tab() }
                            on:click=move |_| here.follow(way.clone())
                        >
                            {text}
                        </button>
                    }
                    .into_any()
                }
                None => text.into_any(),
            };
            let short = move || {
                cell.with(|cell| match column {
                    0 => cell.length().0 < SHORT,
                    _ => width <= 3 && cell.small.is_none() && cell.length().0 < BRIEF,
                })
            };
            // Further on, what is small follows the words like more of them.
            let beside = move || column > 0 || cell.with(Cell::fits_a_line);
            let (name_of, number) =
                named.with_value(|named| named.get(column).cloned().unwrap_or_default());
            view! {
                <td
                    data-name=name_of
                    class:number=number
                    class:sorted=move || sorted.get().is_some_and(|(on, _)| on == column)
                    class:missing=move || cell.with(|cell| cell.missing)
                    class:strong=move || cell.with(|cell| cell.strong)
                    class:short=short
                    class:beside=beside
                >
                    {tick}
                    {name}
                    {move || {
                        cell.with(|cell| cell.small.clone())
                            .map(|small| {
                                // A sentence can break, and an address can't.
                                let long = small.contains(' ') && small.chars().count() > SHORT;
                                view! {
                                    <small data-long=long.then_some("")>{breakable(&small)}</small>
                                }
                            })
                    }}
                </td>
            }
        });
        // In a row with a box one key opens, and the other ticks it off or takes it back.
        let (target, opens) = (id.clone(), way.clone());
        let keys = move |event: ev::KeyboardEvent| {
            let Some(turn) = turn.filter(|_| !stops::is_command(&event)) else {
                return;
            };
            let key = event.key();
            if key != "Enter" && key != " " {
                return;
            }
            event.prevent_default();
            match &opens {
                _ if event.repeat() => {}
                Some(way) if key == "Enter" => here.follow(way.clone()),
                _ => turn.run((target.clone(), !is_done.get_untracked())),
            }
        };
        view! {
            <tr
                data-testid="item"
                data-item-id=id.clone()
                data-done=move || is_done.get().then_some("")
                on:focusin=move |_| last.set(Some(at))
                on:keydown=keys
            >
                {cells.collect_view()}
            </tr>
        }
        .into_any()
    };
    let more = move |_| {
        let next = found.with_untracked(|found| found.get(shown.get_untracked()).copied());
        shown.update(|shown| *shown += MORE);
        let id = next.and_then(|next| rows.with_untracked(|rows| Some(rows.get(next)?.id.clone())));
        // The keys go on with the first of them, once it is there.
        if let Some((list, id)) = root.get_untracked().zip(id) {
            request_animation_frame(move || stops::go_to(&list, &id));
        }
    };
    let none = move || {
        found.with(Vec::is_empty).then(|| {
            view! {
                <tr class="missing">
                    <td colspan=width.to_string()>
                        {move || format!("Nothing matches \u{201c}{}\u{201d}.", words.get().trim())}
                    </td>
                </tr>
            }
        })
    };
    view! {
        <section
            class="part table"
            data-ticks=ticks.then_some("")
            node_ref=root
            on:keydown=move |event| stops::go(&event, most)
        >
            <Heading head />
            {find}
            <table>
                <thead>
                    <tr>{heads}</tr>
                </thead>
                <tbody>
                    <For each=move || seen.get() key=|at| *at children=row />
                    {none}
                </tbody>
            </table>
            {move || {
                (left() > 0)
                    .then(|| {
                        view! {
                            <p class="rest">
                                <button type="button" class="link" data-field="rest" on:click=more>
                                    {format!("{} more {noun}", thousands(left()))}
                                </button>
                            </p>
                        }
                    })
            }}
        </section>
    }
}

#[cfg(test)]
mod tests {
    use super::at_first;

    #[test]
    fn a_low_window_shows_fewer_rows_but_never_none() {
        assert_eq!(at_first(790.0, false), 9);
        assert_eq!(at_first(790.0, true), 6);
        assert_eq!(at_first(300.0, false), 5);
        assert_eq!(at_first(2000.0, true), 12);
    }
}

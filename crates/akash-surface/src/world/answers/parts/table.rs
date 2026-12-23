//! Records that share their fields, one below the other. All of them can be found, and what
//! wasn't read says so and why.

use leptos::prelude::*;

use super::{
    Cell, Column, Head, Heading, Icon, Row, Sign, Voice, breakable, cell::arrange, thousands,
};
use crate::world::answers::Here;

/// A list this long can be searched.
const LONG: usize = 15;
/// What a press on the rest adds.
const MORE: usize = 20;
/// A name this short stays on one line.
const SHORT: usize = 24;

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
) -> impl IntoView {
    let here = Here::expect();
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
        let cells = (0..first.cells.len()).map(|column| {
            let cell = Memo::new(move |_| {
                row.with(|row| {
                    let cell = row.as_ref().and_then(|row| row.cells.get(column));
                    cell.cloned().unwrap_or_default()
                })
            });
            let way = first.way.clone().filter(|_| column == 0);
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
                    view! {
                        <button
                            type="button"
                            class="link"
                            data-testid="drill"
                            data-to=kind
                            data-item-id=target
                            on:click=move |_| here.follow(way.clone())
                        >
                            {text}
                        </button>
                    }
                    .into_any()
                }
                None => text.into_any(),
            };
            let short = move || column == 0 && cell.with(|cell| cell.length().0 < SHORT);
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
                    {name}
                    {move || {
                        cell.with(|cell| cell.small.clone())
                            .map(|small| view! { <small>{breakable(&small)}</small> })
                    }}
                </td>
            }
        });
        view! {
            <tr data-testid="item" data-item-id=first.id.clone()>
                {cells.collect_view()}
            </tr>
        }
        .into_any()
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
        <section class="part table">
            <Heading head />
            {find}
            <table>
                <thead>
                    <tr>{heads}</tr>
                </thead>
                <tbody>
                    <For
                        each=move || found.get().into_iter().take(shown.get())
                        key=|at| *at
                        children=row
                    />
                    {none}
                </tbody>
            </table>
            {move || {
                (left() > 0)
                    .then(|| {
                        view! {
                            <p class="rest">
                                <button
                                    type="button"
                                    class="link"
                                    on:click=move |_| shown.update(|shown| *shown += MORE)
                                >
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

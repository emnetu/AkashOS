//! Notes. Your own words on your own paper: a page keeps to its ruled lines, and a stack
//! is the sheets torn off and laid side by side.

use akash_proto::{Card, DrillTarget, Item, ItemBody};
use leptos::prelude::*;

use super::{
    Desk, Drill, Ground, beside,
    format::{sentences, typeset},
};

pub fn draw(card: Card) -> impl IntoView {
    let notes: Vec<_> = card
        .items
        .into_iter()
        .filter_map(|item| match &item.body {
            ItemBody::Note(note) => Some((note.text.clone(), item)),
            _ => None,
        })
        .collect();
    match card.variant.as_str() {
        "stack" => stack(notes).into_any(),
        _ => notes.into_iter().next().map(page).into_any(),
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum Block<'a> {
    Words(&'a str),
    /// Something you say to yourself, in brackets.
    Aside(&'a str),
    List(Vec<&'a str>),
    /// A list that is really a sum: what it is for, and the figure.
    Sum(Vec<(&'a str, &'a str)>),
}

pub(crate) fn blocks(text: &str) -> Vec<Block<'_>> {
    let mut found = Vec::new();
    for part in text.split("\n\n").map(str::trim).filter(|p| !p.is_empty()) {
        let first = part
            .find("- ")
            .filter(|at| *at == 0 || part[..*at].ends_with('\n'));
        let (words, list) = part.split_at(first.unwrap_or(part.len()));
        let words = words.trim_end();
        if words.starts_with('(') && words.ends_with(')') {
            found.push(Block::Aside(words));
        } else if !words.is_empty() {
            found.push(Block::Words(words));
        }
        let mut rows = Vec::new();
        let mut after = None;
        for line in list.split_inclusive('\n') {
            match line.strip_prefix("- ") {
                Some(row) => rows.push(row.trim_end()),
                None => {
                    let at = line.as_ptr() as usize - part.as_ptr() as usize;
                    after = Some(part[at..].trim());
                    break;
                }
            }
        }
        if !rows.is_empty() {
            let sum: Option<Vec<_>> = rows.iter().map(|row| figure(row)).collect();
            found.push(sum.map_or(Block::List(rows), Block::Sum));
        }
        found.extend(after.filter(|p| !p.is_empty()).map(Block::Words));
    }
    found
}

fn figure(row: &str) -> Option<(&str, &str)> {
    let (what, amount) = row.rsplit_once(": ")?;
    let plain = |c: char| c.is_ascii_digit() || matches!(c, '.' | ',' | '$' | '%');
    (amount.len() < 9 && amount.chars().all(plain)).then_some((what, amount))
}

fn page((text, item): (String, Item)) -> impl IntoView {
    let desk = Desk::expect();
    let changed = item.updated_ms;
    let body = blocks(&text)
        .into_iter()
        .map(|block| match block {
            Block::Words(words) => view! { <p>{typeset(words)}</p> }.into_any(),
            Block::Aside(words) => view! { <p class="aside">{typeset(words)}</p> }.into_any(),
            Block::List(rows) => view! {
                <ul>{rows.into_iter().map(|row| view! { <li>{typeset(row)}</li> }).collect_view()}</ul>
            }
            .into_any(),
            Block::Sum(rows) => view! {
                <dl>
                    {rows
                        .into_iter()
                        .map(|(what, amount)| {
                            view! {
                                <div>
                                    <dt>{typeset(what)}</dt>
                                    <dd>{amount.to_owned()}</dd>
                                </div>
                            }
                        })
                        .collect_view()}
                </dl>
            }
            .into_any(),
        })
        .collect_view();
    view! {
        <div class="sheet page" data-testid="item" data-item-id=item.id.0.clone()>
            <Ground />
            <div class="margin small quiet">
                <p>{move || desk.clock.get().day(changed)}</p>
                <p>{item.tags.join(", ")}</p>
                {beside(&item)}
            </div>
            <div class="written ruled">
                <h3>{typeset(&item.title)}</h3>
                {body}
            </div>
        </div>
    }
}

/// What fits on a torn-off sheet, and whether the note goes on. It stops at the end of a
/// line or a sentence, never inside one.
pub(crate) fn glance(text: &str) -> (String, bool) {
    const ROOM: usize = 180;
    let mut shown = String::new();
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    for line in lines {
        let line = match line.strip_prefix("- ") {
            Some(row) => format!("\u{2013} {row}"),
            None => line.to_owned(),
        };
        let left = ROOM.saturating_sub(shown.chars().count());
        let whole = line.chars().count() <= left;
        let part = match whole {
            true => &line,
            false if line.starts_with('(') => "",
            false => sentences(&line, left),
        };
        if part.is_empty() && !shown.is_empty() {
            return (typeset(&shown), true);
        }
        if !shown.is_empty() {
            shown.push('\n');
        }
        shown.push_str(if part.is_empty() { &line } else { part });
        if !whole {
            return (typeset(&shown), true);
        }
    }
    (typeset(&shown), false)
}

/// Shares sheets out over columns, each to the shortest so far, so the edges end up level.
/// Every sheet comes with its height.
pub(crate) fn share_out<T>(
    sheets: impl IntoIterator<Item = (usize, T)>,
    columns: usize,
) -> Vec<Vec<T>> {
    let mut found: Vec<(usize, Vec<T>)> = (0..columns.max(1)).map(|_| (0, Vec::new())).collect();
    for (height, sheet) in sheets {
        if let Some((tall, column)) = found.iter_mut().min_by_key(|(tall, _)| *tall) {
            *tall += height;
            column.push(sheet);
        }
    }
    found.into_iter().map(|(_, column)| column).collect()
}

fn stack(notes: Vec<(String, Item)>) -> impl IntoView {
    let count = notes.len();
    let columns = match count {
        0..=1 => 1,
        2 | 4 => 2,
        _ => 3,
    };
    let sheets = notes.into_iter().enumerate().map(|(place, (text, item))| {
        let (words, more) = glance(&text);
        let lines: usize = words.lines().map(|l| 1 + l.chars().count() / 30).sum();
        (4 + lines, torn(place, words, more, item))
    });
    view! {
        <div
            class="torn-off"
            role="list"
            data-count=count.to_string()
            style=("--columns", columns.to_string())
        >
            {share_out(sheets, columns)
                .into_iter()
                .map(|column| view! { <div role="presentation">{column}</div> })
                .collect_view()}
        </div>
    }
}

fn torn(place: usize, words: String, more: bool, item: Item) -> impl IntoView {
    let desk = Desk::expect();
    let changed = item.updated_ms;
    let id = item.id.clone();
    let short = words.chars().count() < 80;
    view! {
        <div
            class="sheet torn"
            role="listitem"
            data-testid="item"
            data-item-id=id.0
            data-lead=(place == 0).to_string()
            style:order=place.to_string()
        >
            <Ground />
            <Drill class="torn-open written" to=DrillTarget::Item { id: item.id }>
                <span class="torn-name">{typeset(&item.title)}</span>
                <span class="torn-words" data-short=short.to_string()>
                    {words}
                    {more.then(|| view! { <span class="torn-more">" \u{2026}"</span> })}
                </span>
                <time class="small quiet">{move || desk.clock.get().day(changed)}</time>
            </Drill>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_keeps_its_lines_lists_and_sums() {
        let text = "Two sentences.\nNo \"journey\".\n\n- One\n- Two\n\n(Wait.)\n\nCosts:\n- Post: 22\n- Fees: 7";
        assert_eq!(
            blocks(text),
            [
                Block::Words("Two sentences.\nNo \"journey\"."),
                Block::List(vec!["One", "Two"]),
                Block::Aside("(Wait.)"),
                Block::Words("Costs:"),
                Block::Sum(vec![("Post", "22"), ("Fees", "7")]),
            ]
        );
        assert_eq!(
            blocks("- One\nand more\n- Two"),
            [Block::List(vec!["One"]), Block::Words("and more\n- Two")]
        );
    }

    #[test]
    fn an_excerpt_stops_at_the_end_of_a_sentence() {
        assert_eq!(
            glance("One.\n\n- Two"),
            ("One.\n\u{2013} Two".into(), false)
        );
        let long = "This sentence is here to be long. ".repeat(7);
        let (words, more) = glance(&long);
        assert!(more && words.ends_with("long.") && words.chars().count() <= 180);
        let unbroken = "word ".repeat(60);
        assert_eq!(glance(&unbroken), (unbroken.trim().into(), true));
    }

    #[test]
    fn sheets_fill_the_shortest_column_first() {
        let sheets = [9, 4, 4, 4, 4].into_iter().zip('a'..);
        assert_eq!(
            share_out(sheets, 3),
            [vec!['a'], vec!['b', 'd'], vec!['c', 'e']]
        );
        assert_eq!(share_out([(5, ())], 1), [vec![()]]);
    }
}

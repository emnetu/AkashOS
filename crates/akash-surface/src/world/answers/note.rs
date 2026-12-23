//! Notes: a few of them at a glance, or one whole.

use akash_proto::{Item, ItemBody};
use leptos::prelude::*;

use super::{
    Drill, Here, Way,
    parts::{Head, Heading, Text},
};
use crate::canvas::cards::{
    format::typeset,
    note::{Block, blocks, glance, share_out},
};

/// A longer one is read like a letter.
const LONG: usize = 6_000;

fn notes(items: Vec<Item>) -> impl Iterator<Item = (String, Item)> {
    items.into_iter().filter_map(|item| match &item.body {
        ItemBody::Note(note) => Some((note.text.clone(), item)),
        _ => None,
    })
}

/// Notes side by side, as much of each as fits.
pub fn stack(head: Head, items: Vec<Item>, alone: bool, room: f64) -> AnyView {
    let here = Here::expect();
    let columns = match items.len() {
        _ if room < 560.0 => 1,
        1 => 1,
        2 | 4 => 2,
        _ if room < 860.0 => 2,
        _ => 3,
    };
    let sheets = notes(items).enumerate().map(|(place, (text, item))| {
        let (shown, more) = glance(&text);
        let height = 4 + shown
            .lines()
            .map(|line| 1 + line.chars().count() / 30)
            .sum::<usize>();
        (height, (place, item, shown, more))
    });
    let columns = share_out(sheets, columns).into_iter().map(|sheets| {
        let sheets = sheets.into_iter().map(|(place, item, shown, more)| {
            let (id, way) = (item.id.to_string(), Way::item(&item));
            let title = typeset(&item.title);
            let label = format!("{title}, the whole note");
            let edited = item.updated_ms;
            let lines = shown.lines().map(|line| view! { <p>{typeset(line)}</p> });
            let lines = lines.collect_view();
            view! {
                <article
                    class="w-answer-note"
                    class:plane=alone
                    style:order=place.to_string()
                    data-testid="item"
                    data-item-id=id
                >
                    <h3>{title}</h3>
                    {lines}
                    <p class="line">
                        <Drill way label>
                            {if more { "Read on" } else { "Open the note" }}
                        </Drill>
                        <time class="tail">{move || here.clock.get().stamp(edited)}</time>
                    </p>
                </article>
            }
        });
        view! { <div class="w-answer-slips">{sheets.collect_view()}</div> }
    });
    let columns = columns.collect::<Vec<_>>();
    let count = columns.len();
    view! {
        <Heading head />
        <div class="w-answer-notes" style:--columns=count.to_string()>
            {columns}
        </div>
    }
    .into_any()
}

/// One whole note.
pub fn page(items: Vec<Item>) -> AnyView {
    let Some((text, item)) = notes(items).next() else {
        return ().into_any();
    };
    let id = item.id.to_string();
    let related = (!item.links.is_empty()).then(|| Way::related(&item));
    let written = if text.trim().is_empty() {
        view! { <p>"There is nothing in this note yet."</p> }.into_any()
    } else if text.len() > LONG {
        let name = format!("The note: {}", typeset(&item.title));
        view! { <Text text name /> }.into_any()
    } else {
        let blocks = blocks(&text).into_iter().map(block).collect_view();
        view! { <div class="w-answer-text">{blocks}</div> }.into_any()
    };
    view! {
        <article class="w-answer-letter" data-testid="item" data-item-id=id>
            {written}
            {related
                .map(|way| {
                    view! {
                        <p class="line">
                            <Drill way>"See what goes with it"</Drill>
                        </p>
                    }
                })}
        </article>
    }
    .into_any()
}

fn block(block: Block<'_>) -> AnyView {
    match block {
        Block::Words(text) => view! { <p>{typeset(text)}</p> }.into_any(),
        Block::Aside(text) => view! { <p class="aside">{typeset(text)}</p> }.into_any(),
        Block::List(lines) => {
            let lines = lines
                .into_iter()
                .map(|line| view! { <li>{typeset(line)}</li> });
            view! { <ul>{lines.collect_view()}</ul> }.into_any()
        }
        Block::Sum(lines) => {
            let lines = lines.into_iter().map(|(what, much)| {
                view! {
                    <dt>{typeset(what)}</dt>
                    <dd>{typeset(much)}</dd>
                }
            });
            view! { <dl>{lines.collect_view()}</dl> }.into_any()
        }
    }
}

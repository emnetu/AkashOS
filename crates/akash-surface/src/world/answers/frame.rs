//! One answer: its sentence, its pieces, and where it came from.

use std::sync::Arc;

use akash_proto::{Card, CardKind, Emphasis, Layout, Provenance, ViewSpec};
use leptos::prelude::*;

use super::{
    Drill, Here, Way, kept, mail, note,
    parts::{Head, Heading},
    room::{columns, height, width},
    rows::Rows,
    said::{Top, facts, invented, is_opened, maker, only, size, title},
};
use crate::canvas::{
    cards::{
        Around, TOLD,
        format::{each, typeset},
        note::share_out,
    },
    frame::WHOLE,
};

const GAP: f64 = 20.0;
/// How much of the width the most important piece gets beside the others.
const LEAD: f64 = 0.54;
#[component]
pub fn Frame(view: Arc<ViewSpec>) -> impl IntoView {
    let here = Here::expect();
    let clock = here.clock;
    let (whole, told) = (only(&view, &WHOLE), only(&view, &TOLD));
    let Top {
        heading,
        rest,
        name,
        count,
    } = Top::of(&view);
    let asked = (!is_opened(&view)).then(|| title(&view));
    let item = view.cards.first().and_then(|card| card.items.first());
    let item = item.filter(|_| whole).cloned();
    let about = move || {
        let mut said: Vec<(bool, String)> = Vec::new();
        said.extend(asked.clone().map(|asked| (false, asked)));
        said.extend(name.clone().map(|name| (true, name)));
        if let Some(item) = &item {
            said.extend(facts(&here.now(item), clock.get()));
        }
        said.extend(count.clone().map(|count| (false, count)));
        let said = said.into_iter().map(|(strong, text)| {
            if strong {
                view! { <strong>{text}</strong> }.into_any()
            } else {
                view! { <span>{text}</span> }.into_any()
            }
        });
        said.collect_view()
    };
    let made = {
        let view = view.clone();
        move || {
            let maker = maker(&view, clock.get());
            match invented(&view) {
                Some(sample) => format!("{sample} \u{b7} {maker}"),
                None => maker,
            }
        }
    };
    let next = view.followups.clone().into_iter().map(|request| {
        view! { <Drill way=Way::ask(&request)>{typeset(&request)}</Drill> }
    });
    let next = next.collect_view();
    let heading = heading.map(|text| view! { <h1 data-size=size(&text)>{text.clone()}</h1> });
    let provenance = match view.provenance {
        Provenance::Local => "local",
        Provenance::Model { .. } => "model",
    };
    view! {
        <section
            class="w-answer-view"
            data-testid="view"
            data-view-id=view.id.clone()
            data-pinned=move || here.thing.kept.get().to_string()
            data-provenance=provenance
            data-whole=whole.then_some("")
            data-told=told.then_some("")
            aria-label=title(&view)
        >
            <header class="w-answer-head">
                <p class="w-answer-about">{about}</p>
                {heading}
                <kept::Keep view=view.clone() />
                {rest.map(|text| view! { <p class="w-answer-says">{text}</p> })}
            </header>
            {pieces(&view)}
            <footer class="w-answer-foot line">
                {next} <small class="tail">{made}</small>
            </footer>
        </section>
    }
}

/// The most important card stands on a plane, the others beside or below it on the ground.
fn pieces(view: &ViewSpec) -> impl IntoView + use<> {
    let told = only(view, &TOLD);
    let summary = view.summary.clone();
    let around = Around {
        made_ms: view.created_ms,
        alone: view.cards.len() == 1,
        title: view.title.clone(),
        said: summary.clone().filter(|_| told),
        heard: summary
            .as_deref()
            .filter(|_| !told)
            .map(typeset)
            .unwrap_or_default(),
        compared: view.cards.len() == 1
            && view.summary.is_some()
            && matches!(view.provenance, Provenance::Local),
    };
    let mut cards = view.cards.clone();
    let lead = cards
        .iter()
        .position(|card| card.emphasis == Emphasis::Hero);
    if let Some(lead) = lead {
        cards[..=lead].rotate_right(1);
    }
    let width = width(view);
    let split = view.layout == Layout::Split && cards.len() > 1;
    let shares: Vec<(f64, Vec<Card>)> = if split {
        let others = cards.split_off(1);
        let room = width - GAP;
        vec![(room * LEAD, cards), (room * (1.0 - LEAD), others)]
    } else {
        let columns = columns(view);
        let room = (width - GAP * (columns as f64 - 1.0)) / columns as f64;
        let tall = cards.into_iter().map(|card| (height(&card) as usize, card));
        share_out(tall, columns)
            .into_iter()
            .map(|cards| (room, cards))
            .collect()
    };
    let mut main = true;
    let shares = shares.into_iter().map(|(room, cards)| {
        let pieces = cards
            .into_iter()
            .map(|card| piece(card, &around, room, std::mem::take(&mut main)));
        view! { <div class="w-answer-share">{pieces.collect_view()}</div> }
    });
    let shares = shares.collect_view();
    view! {
        <div class="w-answer-pieces" data-split=split.then_some("")>
            {shares}
        </div>
    }
}

fn piece(card: Card, around: &Around, room: f64, main: bool) -> AnyView {
    let same = |title: &str| title.to_lowercase() == around.title.to_lowercase();
    let head = Head {
        says: card
            .title
            .as_deref()
            .filter(|title| !(around.alone && same(title)))
            .map(typeset),
        about: card
            .note
            .as_deref()
            .filter(|_| card.kind != CardKind::Answer)
            .filter(|_| !(TOLD.contains(&card.variant.as_str()) && around.said.is_none()))
            .map(typeset),
    };
    let kind = match card.kind {
        CardKind::Answer => "answer",
        CardKind::Email => "email",
        CardKind::Metric => "metric",
        CardKind::Chart => "chart",
        CardKind::Media => "media",
        CardKind::Todo => "todo",
        CardKind::Note => "note",
        CardKind::File => "file",
        CardKind::Agenda => "agenda",
    };
    let emphasis = match card.emphasis {
        Emphasis::Hero => "hero",
        Emphasis::Regular => "regular",
        Emphasis::Quiet => "quiet",
    };
    let variant = card.variant.clone();
    let alone = around.alone;
    // Text, pictures and slips have an edge of their own, or need none.
    let bare = match card.variant.as_str() {
        "digest" | "stack" => alone,
        "grid" | "filmstrip" | "covers" | "headline" | "brief" => true,
        variant => WHOLE.contains(&variant),
    };
    let Card { items, note, .. } = card;
    let drawn = match variant.as_str() {
        "digest" => mail::digest(head, items, &around.heard, alone, room),
        "letter" => mail::letter(items),
        "stack" => note::stack(head, items, alone, room),
        "page" => note::page(items),
        "headline" | "brief" => {
            let said = note.unwrap_or_default();
            let said = each(&said).map(typeset).collect::<Vec<_>>().join(" ");
            view! {
                <Heading head />
                <p class="w-answer-says">{said}</p>
            }
            .into_any()
        }
        _ => view! { <Rows head items /> }.into_any(),
    };
    view! {
        <div
            class="w-answer-piece"
            class:plane=main && !bare
            data-testid="card"
            data-kind=kind
            data-variant=variant
            data-emphasis=emphasis
        >
            {drawn}
        </div>
    }
    .into_any()
}

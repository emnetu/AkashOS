//! One answer: its sentence, its pieces, and where it came from.

use std::sync::Arc;

use akash_proto::{
    Card, CardKind, Emphasis, Evidence, Item, ItemKind, Layout, Provenance, ProviderId, ViewSpec,
};
use leptos::prelude::*;

use super::{
    Drill, Here, Way, events, kept, mail, note, numbers,
    parts::{Head, Heading},
    pictures, proof,
    question::name,
    room::{columns, height},
    rows::{Days, Rows},
    said::{Top, around, facts, invented, is_opened, maker, only, read, size, title},
    tasks,
    waiting::{Connect, is_alone},
};
use crate::{
    canvas::{
        cards::{
            Around, TOLD,
            format::{each, typeset},
            note::share_out,
        },
        frame::WHOLE,
    },
    world::system::{Deletion, connect},
};

#[component]
pub fn Frame(
    view: Arc<ViewSpec>,
    fresh: bool,
    #[prop(optional_no_strip)] missing: Option<ProviderId>,
    children: Children,
) -> impl IntoView {
    let here = Here::expect();
    let clock = here.clock;
    let (whole, told) = (only(&view, &WHOLE), only(&view, &TOLD));
    let offset_min = clock.get_untracked().offset_min;
    let Top {
        heading,
        rest,
        count,
    } = Top::of(&view, offset_min);
    let evidence = view.evidence.as_deref();
    // An answer that begins with a long text has the question as its heading.
    let untitled = |all: &Evidence| !all.reply.is_empty() && proof::quoted(all).is_none();
    let asked = !is_opened(&view) && !evidence.is_some_and(untitled);
    let asked = asked.then(|| title(&view));
    let item = view.cards.first().and_then(|card| card.items.first());
    let item = item.filter(|_| whole).cloned();
    let deletion = item
        .as_ref()
        .map(|item| view! { <Deletion id=item.id.clone() /> });
    let about = move || {
        let mut said: Vec<(bool, String)> = Vec::new();
        said.extend(asked.clone().map(|asked| (false, asked)));
        // A picture has them below it.
        let item = item.as_ref().filter(|item| item.kind() != ItemKind::Media);
        if let Some(item) = item {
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
            let from = [
                invented(&view),
                Some(read(&view, clock.get())),
                Some(maker(&view)),
            ];
            from.into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" \u{b7} ")
        }
    };
    // A model may say more about what people wrote. What AkashOS keeps itself needs none.
    let better = view.evidence.is_none() && matches!(view.provenance, Provenance::Local);
    let connect = better.then(|| {
        let why = missing.map(|id| format!(" \u{b7} {} wasn't connected", name(id)));
        let provider = missing.unwrap_or(ProviderId::Copilot);
        let show = move || {
            !here.thing.kept.get()
                && match missing {
                    Some(id) => connect::connected(here.world, id).is_none(),
                    None => is_alone(here.world),
                }
        };
        view! {
            {why}
            <Show when=show>
                " \u{b7} "
                <Connect class="link" provider />
            </Show>
        }
    });
    let next = view.followups.clone().into_iter().map(|request| {
        view! { <Drill way=Way::ask(&request)>{typeset(&request)}</Drill> }
    });
    let next = next.collect_view();
    let more = evidence.map(proof::more);
    // It was made before somebody ticked something off in it.
    let listed = StoredValue::new(tasks::of(&view));
    let still = move |said: String| {
        move || {
            let since = listed.with_value(|tasks| tasks::since(&said, tasks, here));
            since.unwrap_or_else(|| said.clone())
        }
    };
    let heading = heading.map(|text| match evidence {
        Some(evidence) => proof::sentence(&view.title, evidence),
        None => {
            let size = size(&text);
            view! { <h1 data-size=size>{still(text)}</h1> }.into_any()
        }
    });
    let proof = match evidence {
        Some(evidence) => proof::parts(evidence).into_any(),
        None => pieces(&view, offset_min).into_any(),
    };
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
            data-fresh=fresh.then_some("")
            data-whole=whole.then_some("")
            data-told=told.then_some("")
            aria-label=title(&view)
        >
            <header class="w-answer-head">
                <p class="w-answer-about">{about}</p>
                {heading}
                <kept::Keep view=view.clone() />
                {more}
                {rest.map(|text| view! { <p class="w-answer-says">{still(text)}</p> })}
            </header>
            {proof}
            <footer class="w-answer-foot line">
                {deletion} {next} <small class="tail">{made} {children()} {connect}</small>
            </footer>
        </section>
    }
}

/// The most important card stands on a plane, the others beside or below it on the ground.
fn pieces(view: &ViewSpec, offset_min: i32) -> impl IntoView + use<> {
    let around = around(view);
    let mut cards = view.cards.clone();
    let lead = cards
        .iter()
        .position(|card| card.emphasis == Emphasis::Hero);
    if let Some(lead) = lead {
        cards[..=lead].rotate_right(1);
    }
    let split = view.layout == Layout::Split && cards.len() > 1;
    let shares = if split {
        let others = cards.split_off(1);
        vec![cards, others]
    } else {
        let tall = cards.into_iter().map(|card| (height(&card) as usize, card));
        share_out(tall, columns(view))
    };
    let mut main = true;
    let shares = shares.into_iter().map(|cards| {
        let pieces = cards
            .into_iter()
            .map(|card| piece(card, &around, offset_min, std::mem::take(&mut main)));
        view! { <div class="w-answer-share">{pieces.collect_view()}</div> }
    });
    let shares = shares.collect_view();
    view! {
        <div class="w-answer-pieces" data-split=split.then_some("")>
            {shares}
        </div>
    }
}

/// One whole thing among other cards needs its name, and that opens it.
fn named(items: Vec<Item>, page: fn(Vec<Item>) -> AnyView) -> AnyView {
    let name = items.first().map(|item| {
        let (way, title) = (Way::item(item), typeset(&item.title));
        view! {
            <header>
                <h3 class="says">
                    <Drill way>{title}</Drill>
                </h3>
            </header>
        }
    });
    view! {
        {name}
        {page(items)}
    }
    .into_any()
}

fn piece(card: Card, around: &Around, offset_min: i32, main: bool) -> AnyView {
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
    // Text, pictures and slips have an edge of their own, or need none.
    let bare = match card.variant.as_str() {
        "grid" | "filmstrip" | "covers" | "headline" | "brief" => true,
        variant => WHOLE.contains(&variant),
    };
    let days = Days::of(&card);
    let formed = match card.kind {
        CardKind::Metric | CardKind::Chart => {
            numbers::piece(&card, head.clone(), around, offset_min)
        }
        CardKind::Media => pictures::piece(&card, head.clone(), around),
        CardKind::Agenda => events::piece(&card, head.clone(), around),
        _ => None,
    };
    let Card { items, note, .. } = card;
    let drawn = match variant.as_str() {
        _ if formed.is_some() => formed.into_any(),
        "letter" => mail::letter(items),
        "page" if around.alone => note::page(items),
        "page" => named(items, note::page),
        "task" if around.alone => tasks::page(items),
        "headline" | "brief" => {
            let said = note.unwrap_or_default();
            let said = each(&said).map(typeset).collect::<Vec<_>>().join(" ");
            view! {
                <Heading head />
                <p class="w-answer-says">{said}</p>
            }
            .into_any()
        }
        _ => view! { <Rows head items heard=around.heard.clone() days /> }.into_any(),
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

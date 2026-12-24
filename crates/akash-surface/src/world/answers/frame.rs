//! One answer: its sentence, its pieces, and where it came from.

use std::sync::Arc;

use akash_proto::{
    Card, CardKind, Emphasis, Evidence, Item, ItemKind, Layout, Provenance, ProviderId, Room,
    ViewSpec,
};
use leptos::prelude::*;

use super::{
    Body, Drill, Here, Way, events, kept, mail, note, numbers,
    parts::{Head, Heading},
    pictures, proof,
    room::{columns, height},
    rows::{Days, Rows},
    said::{Top, around, facts, invented, is_opened, maker, only, read, size, these, title},
    tasks,
    waiting::{Connect, Typed},
    words::Said,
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
    world::{
        memory,
        system::{Deletion, connect},
    },
};

#[component]
pub fn Frame(
    body: Body,
    view: Arc<ViewSpec>,
    #[prop(optional_no_strip)] missing: Option<ProviderId>,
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
    // An answer that begins with a long text has only the question above it.
    let untitled = |all: &Evidence| !all.reply.is_empty() && proof::quoted(all).is_none();
    let heading = heading.filter(|_| !evidence.is_some_and(untitled));
    let asked = (!is_opened(&view)).then(|| {
        let words = body.question().unwrap_or_else(|| title(&view));
        view! { <Typed body words /> }
    });
    let item = view.cards.first().and_then(|card| card.items.first());
    let item = item.filter(|_| whole).cloned();
    let deletion = item
        .as_ref()
        .map(|item| view! { <Deletion id=item.id.clone() /> });
    // A picture has them below it.
    let item = item.filter(|item| item.kind() != ItemKind::Media);
    let about = item.map(|item| {
        move || {
            let said = facts(&here.now(&item), clock.get()).into_iter();
            let said = said.map(|(strong, text)| {
                if strong {
                    view! { <strong>{text}</strong> }.into_any()
                } else {
                    view! { <span>{text}</span> }.into_any()
                }
            });
            said.collect_view()
        }
    });
    // The question has its line to itself. Without one, they lead to the name.
    let (above, after) = if asked.is_some() {
        (None, about)
    } else {
        (about, None)
    };
    let count = count.map(|count| view! { <span>{count}</span> });
    let made = {
        let view = view.clone();
        move || {
            let from = [invented(&view), read(&view, clock.get()), maker(&view)];
            from.into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" \u{b7} ")
        }
    };
    // Somebody was chosen to say something about it, and can't. What AkashOS keeps itself
    // needs nobody.
    let better = view.evidence.is_none() && view.words.is_none();
    let connect = missing.filter(|_| better).map(|provider| {
        let show =
            move || !here.thing.kept.get() && connect::connected(here.world, provider).is_none();
        view! {
            <Show when=show>
                <Connect class="link" provider />
            </Show>
        }
    });
    let next = view.followups.clone().into_iter().map(|request| {
        view! { <Drill way=Way::ask(&request)>{typeset(&request)}</Drill> }
    });
    let next = next.collect_view();
    let words = view.words.as_ref().map(|words| {
        let reads = these(&view);
        view! { <Said body provider=words.provider room=words.room reads /> }
    });
    // A few words stand beside the sentence, many beside the pieces.
    let few = view.words.as_ref().is_some_and(|it| it.room == Room::Short);
    let (beside, below) = if few { (words, None) } else { (None, words) };
    // Whoever says something about it says there what they were given for it.
    let cited = move || {
        let over = body.over.get();
        over.then(|| memory::cited(here.world, body.asking))
    };
    let shared = view.words.is_none().then_some(cited);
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
            data-whole=whole.then_some("")
            data-told=told.then_some("")
            aria-label=title(&view)
        >
            <header class="w-answer-head">
                <div class="w-answer-line">
                    <p class="w-answer-about">{asked} {above} {count}</p>
                    <kept::Keep body view=view.clone() />
                </div>
                <div class="w-answer-lead">
                    {heading}
                    {more}
                    {after.map(|facts| view! { <p class="w-answer-about">{facts}</p> })}
                    {rest.map(|text| view! { <p class="w-answer-says">{still(text)}</p> })}
                </div>
                {beside}
            </header>
            {below}
            {proof}
            <footer class="w-answer-foot line">
                {next} {connect} {deletion} <small class="tail">{made} {shared}</small>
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

//! One answer: its sentence, its pieces, and where it came from.

use std::{collections::HashSet, sync::Arc};

use akash_proto::{
    Card, CardKind, Emphasis, Item, ItemBody, ItemKind, Layout, Provenance, ViewSpec,
};
use leptos::prelude::*;

use super::{
    Drill, Here, Way, kept, mail, note,
    parts::Head,
    question::name,
    rows::{self, Rows},
};
use crate::canvas::{
    cards::{
        Around, TOLD,
        format::{Clock, capital, count, each, first, typeset},
        note::share_out,
    },
    frame::{WHOLE, added, is_named},
};

/// As wide as anything gets beside a project.
const WIDE: f64 = 1136.0;
const GAP: f64 = 20.0;
/// How much of the width the most important piece gets beside the others.
const LEAD: f64 = 0.54;

/// What it is called in the world: the question, or the one thing it shows.
pub fn title(view: &ViewSpec) -> String {
    if is_opened(view) {
        typeset(&view.title)
    } else {
        capital(&typeset(&view.request))
    }
}

/// What it says from far away.
pub fn line(view: &ViewSpec) -> String {
    let said = view.summary.as_deref().map(|said| first(said).0);
    typeset(said.unwrap_or(&view.title))
}

/// Somebody opened one item. Then there was no question worth repeating.
fn is_opened(view: &ViewSpec) -> bool {
    let mut items = view.cards.iter().flat_map(|card| &card.items);
    let opened = view.request.strip_prefix("Open ");
    opened.is_some_and(|it| it == view.title || items.any(|item| item.title == it))
}

pub fn width(view: &ViewSpec) -> f64 {
    let widest = view.cards.iter().map(room).fold(0.0, f64::max);
    match (view.cards.len(), view.layout) {
        (0 | 1, _) | (_, Layout::Column) => widest.max(super::NARROW),
        (_, Layout::Focus) => widest.max(832.0),
        _ => WIDE,
    }
}

/// The width at which a card is easy to read when it stands alone.
fn room(card: &Card) -> f64 {
    let items = card.items.len();
    match card.variant.as_str() {
        "digest" if items == 1 => 576.0,
        "digest" if items == 2 => 900.0,
        "digest" => WIDE,
        "inbox" | "list" if items >= 15 => WIDE,
        "letter" | "lightbox" => 868.0,
        "timeline" => 608.0,
        "week" if items > 3 => 1056.0,
        "event" | "stat" | "goal" => 640.0,
        "stack" if items == 1 => 440.0,
        "stack" if items > 4 || items == 3 => 992.0,
        "stack" | "task" | "preview" | "headline" | "brief" => 704.0,
        "line" | "compare" | "grid" | "filmstrip" | "covers" => 992.0,
        "bars" => 832.0,
        _ => 832.0,
    }
}

/// How high a card will be, roughly. It decides where there is room for it.
fn height(card: &Card) -> f64 {
    let items = card.items.len() as f64;
    let rows = |of: f64| (items / of).ceil();
    let text = |item: Option<&Item>| match item.map(|item| &item.body) {
        Some(ItemBody::Email(mail)) => mail.text.len() as f64,
        Some(ItemBody::Note(note)) => note.text.len() as f64,
        _ => 0.0,
    };
    match card.variant.as_str() {
        "digest" => 60.0 + 180.0 * items,
        "letter" | "page" => (120.0 + text(card.items.first()) / 75.0 * 30.0).min(720.0),
        "grid" => 220.0 * rows(3.0),
        "covers" => 240.0 * rows(4.0),
        "stack" => 200.0 * rows(3.0),
        "lightbox" => 560.0,
        "line" | "bars" | "compare" => 320.0,
        "stat" | "goal" => 160.0,
        "filmstrip" | "week" | "preview" => 260.0,
        "headline" | "brief" => 80.0 + card.note.as_ref().map_or(0.0, |it| it.len() as f64 / 3.0),
        "timeline" => 60.0 + 72.0 * items,
        "grouped" => 180.0 + 44.0 * items,
        _ => 100.0 + 48.0 * items.min(12.0),
    }
}

pub fn tall(view: &ViewSpec) -> f64 {
    let all = view.cards.iter().map(height);
    let pieces = if columns(view) == 1 {
        all.sum()
    } else {
        all.clone().fold(0.0, f64::max).max(all.sum::<f64>() * 0.6)
    };
    220.0 + pieces
}

fn columns(view: &ViewSpec) -> usize {
    match view.layout {
        Layout::Split | Layout::Board | Layout::Gallery if view.cards.len() > 1 => 2,
        _ => 1,
    }
}

/// Whether it is one card, drawn in one of these ways.
fn only(view: &ViewSpec, variants: &[&str]) -> bool {
    matches!(view.cards.as_slice(), [card] if variants.contains(&card.variant.as_str()))
}

/// What stands above the pieces. Nothing is said twice, so it depends on what they say
/// themselves.
struct Top {
    heading: Option<String>,
    rest: Option<String>,
    /// The name of the view, where a figure takes the place of the heading.
    name: Option<String>,
    /// How many things there are, if the sentence says only one thing.
    count: Option<String>,
}

impl Top {
    fn of(view: &ViewSpec) -> Self {
        let mut top = Self {
            heading: None,
            rest: None,
            name: None,
            count: None,
        };
        if only(view, &TOLD) {
            top.name = (!is_named(view)).then(|| typeset(&view.title));
        } else if only(view, &WHOLE) {
            let item = view.cards.iter().find_map(|card| card.items.first());
            top.heading = Some(typeset(item.map_or(&view.title, |item| &item.title)));
            top.rest = added(view).as_deref().map(typeset);
        } else if let Some(said) = view.summary.as_deref() {
            let (heading, rest) = first(said);
            top.heading = Some(typeset(heading));
            top.rest = rest.map(typeset);
            top.count = rest.is_none().then(|| counted(view)).flatten();
        } else {
            top.heading = Some(typeset(&view.title));
            top.count = counted(view);
        }
        top
    }
}

/// "Three messages, two tasks". An answer in words has nothing to count.
fn counted(view: &ViewSpec) -> Option<String> {
    let mut seen = HashSet::new();
    let mut kinds: Vec<(ItemKind, usize)> = Vec::new();
    for item in view.cards.iter().flat_map(|card| &card.items) {
        if !seen.insert(&item.id) {
            continue;
        }
        match kinds.iter_mut().find(|(kind, _)| *kind == item.kind()) {
            Some((_, count)) => *count += 1,
            None => kinds.push((item.kind(), 1)),
        }
    }
    let words = |kind: Option<ItemKind>, items: usize| {
        format!("{} {}", count(items as i64), rows::noun(kind, items))
    };
    let said = match kinds.as_slice() {
        [] => return None,
        [(kind, items)] => words(Some(*kind), *items),
        [(kind, items), (other, more)] => {
            format!(
                "{}, {}",
                words(Some(*kind), *items),
                words(Some(*other), *more)
            )
        }
        _ => words(None, seen.len()),
    };
    Some(capital(&said))
}

/// What is known about one thing, beside its name. The first can be who it is from.
fn facts(item: &Item, clock: Clock) -> Vec<(bool, String)> {
    let plain = |text: String| (false, text);
    let day = |ms: i64| format!("{}, {}", clock.day(ms), clock.time(ms));
    let mut facts = Vec::new();
    match &item.body {
        ItemBody::Email(mail) => {
            facts.push((true, mail.from.name.clone()));
            facts.extend(mail.from.address.clone().map(plain));
            facts.push(plain(day(mail.sent_ms)));
        }
        ItemBody::Todo(task) => {
            facts.extend(task.project.as_deref().map(typeset).map(plain));
            facts.push(plain(match task.due_ms {
                _ if task.done => "Done".into(),
                Some(due) => clock.due(due).0,
                None => "No date".into(),
            }));
        }
        ItemBody::Media(media) => {
            facts.extend(media.album.as_deref().map(typeset).map(plain));
            facts.extend(media.place.as_deref().map(typeset).map(plain));
            facts.push(plain(clock.day(item.created_ms)));
        }
        ItemBody::File(file) => {
            facts.push(plain(file.format.clone()));
            facts.push(plain(rows::size(file.size_bytes)));
            facts.push(plain(format!(
                "Edited {}",
                lower(&clock.day(item.updated_ms))
            )));
        }
        ItemBody::Event(event) => {
            facts.push(plain(format!(
                "{} to {}",
                day(event.start_ms),
                clock.time(event.end_ms)
            )));
            facts.extend(event.place.as_deref().map(typeset).map(plain));
        }
        ItemBody::Note(_) => {
            facts.push(plain(format!(
                "Edited {}",
                lower(&clock.day(item.updated_ms))
            )));
            facts.extend(item.tags.iter().map(|tag| plain(typeset(tag))));
        }
        ItemBody::Metric(_) => {}
    }
    facts
}

/// "Today" and "Yesterday" in the middle of a line. The names of days stay as they are.
fn lower(day: &str) -> String {
    match day {
        "Today" | "Yesterday" | "Tomorrow" => day.to_lowercase(),
        day => day.into(),
    }
}

/// Who put it together, and when, if that isn't just now.
fn maker(view: &ViewSpec, clock: Clock) -> String {
    const JUST_NOW: i64 = 2 * 60_000;
    let made = match &view.provenance {
        Provenance::Local => "Arranged locally".to_owned(),
        Provenance::Model { provider, model } if model.is_empty() => {
            format!("Composed by {}", name(*provider))
        }
        Provenance::Model { model, .. } => format!("Composed by {model}"),
    };
    let at = view.created_ms;
    if clock.now_ms - at < JUST_NOW {
        made
    } else if clock.days_away(at) == 0 {
        format!("{made}, {}", clock.time(at))
    } else {
        format!("{made}, {} {}", lower(&clock.day(at)), clock.time(at))
    }
}

/// Invented data says so wherever it is shown.
fn invented(view: &ViewSpec) -> Option<String> {
    let items: Vec<_> = view.cards.iter().flat_map(|card| &card.items).collect();
    let invented = items.iter().filter(|item| item.sample).count();
    let kind = items.first().map(|item| item.kind());
    let same = items.iter().all(|item| Some(item.kind()) == kind);
    match invented {
        0 => None,
        some if some < items.len() => Some("Some of it is sample data".into()),
        _ if !same => Some("Sample data".into()),
        _ => Some(match kind? {
            ItemKind::Email => "Sample mail".into(),
            kind => format!("Sample {}", rows::noun(Some(kind), 2)),
        }),
    }
}

/// Short sentences stand large. A long one is set like text, so that it can be read.
fn size(heading: &str) -> &'static str {
    match heading.chars().count() {
        0..=64 => "title",
        65..=130 => "large",
        _ => "sentence",
    }
}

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
                <super::parts::Heading head />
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

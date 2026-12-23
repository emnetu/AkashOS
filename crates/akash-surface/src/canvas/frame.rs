//! One generated view: its sentence, its pieces and where it came from.

use akash_proto::{DrillTarget, ItemBody, Provenance, ProviderId, ViewSpec};
use leptos::prelude::*;

use super::cards::{
    Around, CardView, Desk, Drill, TOLD,
    format::{each, first, typeset},
};

/// Variants that show one thing in full. The piece is the view, so it needs no caption.
pub(crate) const WHOLE: [&str; 6] = ["letter", "lightbox", "task", "page", "preview", "event"];

#[component]
pub fn Frame(
    spec: ViewSpec,
    #[prop(into)] pinned: Signal<bool>,
    on_pin: Callback<()>,
    on_dismiss: Callback<()>,
) -> impl IntoView {
    let desk = Desk::expect();
    let only = |variants: &[&str]| {
        spec.cards.len() == 1 && variants.contains(&spec.cards[0].variant.as_str())
    };
    let (whole, told) = (only(&WHOLE), only(&TOLD));
    let layout = format!("{:?}", spec.layout).to_lowercase();
    let provenance = match spec.provenance {
        Provenance::Local => "local",
        Provenance::Model { .. } => "model",
    };
    let by = maker(&spec.provenance);
    let made_ms = spec.created_ms;
    let made = move || {
        let clock = desk.clock.get();
        let time = clock.time(made_ms);
        if clock.days_away(made_ms) == 0 {
            format!("{by}, {time}")
        } else {
            format!("{by}, {} {time}", clock.day(made_ms))
        }
    };
    let title = typeset(&spec.title);
    let summary = if whole {
        added(&spec)
    } else {
        spec.summary.clone()
    };
    let summary = summary.as_deref().map(typeset);
    let has_label = whole || told || summary.is_some();
    let opened = spec.request == format!("Open {}", spec.title);
    let width = format!("{}rem", width(&spec));
    let around = Around {
        made_ms,
        alone: spec.cards.len() == 1,
        title: spec.title.clone(),
        said: spec.summary.clone().filter(|_| told),
        heard: String::new(),
        compared: spec.cards.len() == 1
            && spec.summary.is_some()
            && matches!(spec.provenance, Provenance::Local),
    };
    let named = (whole || told) && is_named(&spec);
    let around = Around {
        heard: summary.clone().filter(|_| !told).unwrap_or_default(),
        ..around
    };
    let says = summary.is_some() && !told;
    let heading = match summary {
        // What was opened speaks for itself, under what a model has to say about it.
        Some(said) if whole && opened => view! {
            <h2 class="unseen">{title}</h2>
            <p class="say-more gist">{said}</p>
        }
        .into_any(),
        None if whole => view! { <h2 class="unseen">{title}</h2> }.into_any(),
        _ if told && named => view! { <h2 class="unseen">{title}</h2> }.into_any(),
        _ if told => view! { <h2 class="view-title small">{title}</h2> }.into_any(),
        Some(said) => {
            let (lead, rest) = first(&said);
            view! {
                <p class=if named { "unseen" } else { "view-title small" }>{title}</p>
                <h2 class="say" data-size=size(lead)>
                    {lead.to_owned()}
                </h2>
                {rest.map(|rest| view! { <p class="say-more gist">{rest.to_owned()}</p> })}
            }
            .into_any()
        }
        None => view! {
            <h2 class="say" data-size=size(&title)>
                {title.clone()}
            </h2>
        }
        .into_any(),
    };
    view! {
        <section
            class="view"
            data-testid="view"
            data-view-id=spec.id
            data-pinned=move || pinned.get().to_string()
            data-provenance=provenance
            data-layout=layout
            data-whole=whole.to_string()
            data-says=says.to_string()
            data-told=told.to_string()
            style=("--w", width)
            aria-label=spec.title
        >
            <span class="paper" aria-hidden="true">
                <i></i>
            </span>
            <header class="view-head" data-said=has_label.to_string()>
                {heading}
                <div class="tools small">
                    <button
                        type="button"
                        class="pin"
                        data-testid="pin"
                        aria-pressed=move || pinned.get().to_string()
                        on:click=move |_| on_pin.run(())
                    >
                        <i aria-hidden="true"></i>
                        <span>{move || if pinned.get() { "Unpin" } else { "Pin" }}</span>
                    </button>
                    <button type="button" class="dismiss" on:click=move |_| on_dismiss.run(())>
                        "Dismiss"
                    </button>
                </div>
            </header>
            <div class="pieces">
                {spec
                    .cards
                    .into_iter()
                    .map(|card| view! { <CardView card around=around.clone() /> })
                    .collect_view()}
            </div>
            <footer class="colophon">
                <ul>
                    {spec
                        .followups
                        .into_iter()
                        .map(|request| {
                            view! {
                                <li>
                                    <Drill
                                        class="followup"
                                        to=DrillTarget::Ask {
                                            request: request.clone(),
                                        }
                                    >
                                        {typeset(&request)}
                                    </Drill>
                                </li>
                            }
                        })
                        .collect_view()}
                </ul>
                <p class="small quiet">{made}</p>
            </footer>
        </section>
    }
}

/// What the view's sentence adds to the one sheet under it. Somebody who opens a letter
/// reads the letter, so what is on it is not said again.
pub(crate) fn added(spec: &ViewSpec) -> Option<String> {
    let said = spec.summary.as_ref()?;
    let Some(item) = spec.cards.iter().find_map(|card| card.items.first()) else {
        return Some(said.clone());
    };
    let text = match &item.body {
        ItemBody::Email(email) => Some(&email.text),
        ItemBody::Note(note) => Some(&note.text),
        ItemBody::File(file) => Some(&file.summary),
        ItemBody::Media(media) => Some(&media.caption),
        ItemBody::Todo(todo) => todo.detail.as_ref(),
        ItemBody::Event(event) => event.detail.as_ref(),
        ItemBody::Metric(_) => None,
    };
    let quoted = |one: &str| text.is_some_and(|text| text.contains(one));
    if !matches!(spec.provenance, Provenance::Local) {
        // Nothing a model wrote is left out, unless all of it is there.
        return (!each(said).all(quoted)).then(|| said.clone());
    }
    // The service names what it found before it says when it is.
    let there = |one: &str| {
        let named = one.trim_start_matches('\u{201c}').starts_with(&item.title);
        named || quoted(one)
    };
    let opened = spec.request == format!("Open {}", spec.title);
    if opened || there(first(said).0) {
        return None;
    }
    // Who wrote and when is in the margin, unless that was the question.
    let signed = |one: &str| match &item.body {
        ItemBody::Email(email) => {
            let name = email.from.name.split(' ').next().unwrap_or_default();
            one.starts_with(name) && one.contains(" wrote ")
        }
        _ => false,
    };
    let left = each(said).enumerate();
    let left = left.filter(|(at, one)| *at == 0 || !there(one) && !signed(one));
    Some(left.map(|(_, one)| one).collect::<Vec<_>>().join(" "))
}

/// Whether the title is already in what the card is going to say.
pub(crate) fn is_named(spec: &ViewSpec) -> bool {
    let title = spec.title.to_lowercase();
    let mut names = spec.cards.iter().flat_map(|card| &card.items);
    spec.summary.as_ref().map_or_else(
        || names.any(|item| item.title.to_lowercase() == title),
        |said| said.to_lowercase().contains(&title),
    )
}

/// A short answer is set large. A long one has to be read.
fn size(text: &str) -> &'static str {
    match text.chars().count() {
        0..=64 => "say",
        65..=130 => "head",
        _ => "title",
    }
}

/// How much wall a view asks for, in rem.
fn width(spec: &ViewSpec) -> f32 {
    let widest = spec
        .cards
        .iter()
        .map(|card| match (card.variant.as_str(), card.items.len()) {
            ("digest", 1) => 36.0,
            ("digest", 2) => 56.0,
            ("digest", _) => 60.0,
            ("inbox", 15..) => 78.0,
            ("page", _) => 47.0,
            ("timeline", _) => 38.0,
            ("week", 1..=3) => 44.0,
            ("week", _) => 66.0,
            ("event", _) => 32.0,
            ("checklist", _) => 34.0,
            ("grouped", _) => 46.0,
            ("task", _) => 44.0,
            ("stack", 1) => 24.0,
            ("stack", 2 | 4) => 44.0,
            ("stack", _) => 62.0,
            ("stat", _) => 34.0,
            ("goal", _) => 40.0,
            ("bars", _) => 52.0,
            ("line" | "compare", _) => 56.0,
            _ => 48.0,
        });
    widest.fold(0.0, f32::max)
}

fn maker(provenance: &Provenance) -> String {
    match provenance {
        Provenance::Local => "Arranged on this machine".into(),
        Provenance::Model { model, .. } if !model.is_empty() => format!("Composed by {model}"),
        Provenance::Model { provider, .. } => format!(
            "Composed by {}",
            match provider {
                ProviderId::Claude => "Claude",
                ProviderId::Gpt => "GPT",
                ProviderId::Copilot => "Copilot",
            }
        ),
    }
}

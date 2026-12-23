//! One generated view: its sentence, its pieces and where it came from.

use akash_proto::{DrillTarget, Provenance, ProviderId, ViewSpec};
use leptos::prelude::*;

use super::cards::{CardView, Desk, Drill, format::typeset};

/// Variants that show one thing in full. The piece is the view, so it needs no caption.
const WHOLE: [&str; 7] = [
    "letter", "lightbox", "task", "page", "preview", "event", "goal",
];

#[component]
pub fn Frame(
    spec: ViewSpec,
    #[prop(into)] pinned: Signal<bool>,
    on_pin: Callback<()>,
    on_dismiss: Callback<()>,
) -> impl IntoView {
    let desk = Desk::expect();
    let whole = spec.cards.len() == 1 && WHOLE.contains(&spec.cards[0].variant.as_str());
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
    let summary = spec.summary.as_deref().map(typeset);
    let has_label = whole || summary.is_some();
    let width = format!("{}rem", width(&spec));
    let heading = match summary {
        _ if whole => view! { <h2 class="unseen">{title}</h2> }.into_any(),
        Some(said) => view! {
            <p class="view-title small">{title}</p>
            <h2 class="say" data-size=size(&said)>
                {said.clone()}
            </h2>
        }
        .into_any(),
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
                {spec.cards.into_iter().map(|card| view! { <CardView card /> }).collect_view()}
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

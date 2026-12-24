//! Doing things. A button and a sentence lead to the same deed, and every deed ends here.

use akash_proto::{Deed, Offer, WhyNot};
use leptos::{either::Either, html, prelude::*};
use wasm_bindgen::JsCast;
use web_sys::{FocusOptions, HtmlElement};

use super::{agents, areas, flag, focus, help, keys::Keys, memory, state::World, system};

/// What was just done, in one sentence, with the way back beside it.
#[derive(Clone, Default, PartialEq)]
pub struct Said {
    pub text: String,
    /// Withdraw this particular status as soon as the flag has a need.
    pub no_needs: bool,
    /// More to press beside it: "Bring it back", "Back to Codex", "Try again".
    pub more: Vec<(String, Deed)>,
    /// Said right before "Undo" when that is about something else: "Before that: deleted
    /// Lease draft".
    pub before: Option<String>,
    pub undo: Option<Deed>,
    pub wrong: bool,
}

impl World {
    /// Says what was done. `undo` puts it back.
    pub fn say(&self, text: impl Into<String>, undo: Option<Deed>) {
        self.said.set(Some(Said {
            text: text.into(),
            undo,
            ..Said::default()
        }));
    }

    pub fn trouble(&self, text: impl Into<String>) {
        self.said.set(Some(Said {
            text: text.into(),
            wrong: true,
            ..Said::default()
        }));
    }

    /// Carries out a deed. Anything without a way back was confirmed before it comes here.
    pub fn run(&self, deed: Deed) {
        let world = *self;
        match deed {
            Deed::ShowWorld => world.look_out(),
            Deed::Go { place } => {
                let known = world.places.with_untracked(|places| {
                    places
                        .iter()
                        .find(|known| known.id.with_value(|id| *id == place))
                        .copied()
                });
                match known {
                    Some(place) => world.go(place),
                    None => world.trouble("That project isn't here any more."),
                }
            }
            Deed::ShowNeeds => flag::next(world, false),
            Deed::Help => help::open(world),
            Deed::NotPossible { what, why } => match why {
                WhyNot::NoMatch => world.asking.no_match(what),
                WhyNot::Yet => world.trouble(format!("AkashOS can't {what} yet.")),
                WhyNot::OutOfReach => world.trouble(format!(
                    "AkashOS can't {what}. The computer around it looks after that."
                )),
            },
            deed => {
                if world.lasting(|| areas::run(world, deed)).is_some() {
                    world.trouble("AkashOS can't do this here yet.");
                }
            }
        }
    }

    /// All keyboard paths check the order while the current receipt is still visible.
    pub fn undo(&self) {
        if system::is_changing(*self) || memory::is_writing(*self) {
            return self.say("Wait for the last change to finish.", None);
        }
        let undo = self.said.get_untracked().and_then(|said| said.undo);
        // A sample answer already verifies its own receipt and the History head.
        if !matches!(undo, Some(Deed::UndoSampleAnswer { .. })) && agents::take_back(*self) {
            return;
        }
        self.said.set(None);
        self.run(undo.unwrap_or(Deed::Undo { change: None }));
    }
}

/// The choices of a question. What the one under the hand or the caret does is said below
/// them. One without a way back asks again, right there, before it happens.
#[component]
pub fn Offers(offers: Vec<Offer>) -> impl IntoView {
    let world = World::expect();
    let offers = StoredValue::new(offers);
    let looked_at = RwSignal::new(0_usize);
    let sure = RwSignal::new(None::<usize>);
    let row = NodeRef::<html::Div>::new();
    // The buttons are exchanged under the hand, so the caret has to be told where to go.
    let change = move |to: Option<usize>, focus: usize| {
        sure.set(to);
        leptos::task::spawn_local(async move {
            leptos::task::tick().await;
            let button = row
                .get_untracked()
                .and_then(|row| row.children().item(u32::try_from(focus).ok()?))
                .and_then(|button| button.dyn_into::<HtmlElement>().ok());
            if let Some(button) = button {
                let options = FocusOptions::new();
                options.set_prevent_scroll(true);
                let _ = button.focus_with_options(&options);
            }
        });
    };
    let press = move |at: usize| {
        let Some(offer) = offers.with_value(|offers| offers.get(at).cloned()) else {
            return;
        };
        if offer.way_back || sure.get_untracked() == Some(at) {
            sure.set(None);
            world.run(offer.deed);
        } else {
            change(Some(at), 0);
        }
    };
    let effect = move || {
        offers.with_value(|offers| {
            offers
                .get(sure.get().unwrap_or(looked_at.get()))
                .map(|offer| offer.effect.clone())
        })
    };
    let buttons = move || match sure.get() {
        Some(at) => Either::Left(view! {
            <button
                class="w-offer"
                data-testid="sure"
                data-final
                // Neither the second half of a double click nor a key held down means it.
                on:click=move |event| {
                    if event.detail() < 2 {
                        press(at);
                    }
                }
                on:keydown=move |event| {
                    if event.repeat() {
                        event.prevent_default();
                    }
                }
            >
                {offers.with_value(|offers| offers[at].label.clone())}
            </button>
            <button class="w-offer" data-testid="not-now" on:click=move |_| change(None, at)>
                "Not now"
            </button>
        }),
        None => Either::Right(offers.with_value(|offers| {
            offers
                .iter()
                .enumerate()
                .map(|(at, offer)| {
                    view! {
                        <button
                            class="w-offer"
                            data-testid="offer"
                            data-suggested=at == 0
                            on:pointerenter=move |_| looked_at.set(at)
                            on:focus=move |_| looked_at.set(at)
                            on:click=move |_| press(at)
                        >
                            {offer.label.clone()}
                        </button>
                    }
                })
                .collect_view()
        })),
    };
    view! {
        <div class="w-offers" node_ref=row>
            {buttons}
        </div>
        <p class="w-effect" aria-live="polite">
            {effect}
        </p>
    }
}

/// What was just done. It stands above the asking field and goes when something else is said.
/// Whoever has just asked for something that isn't there reads about that first.
#[component]
pub fn Told() -> impl IntoView {
    let world = World::expect();
    let more = move |(label, deed): (String, Deed)| {
        let press = move |_| {
            focus::go_on(world);
            world.said.set(None);
            world.asking.goes_further();
            world.run(deed.clone());
        };
        view! {
            <button class="w-offer" on:click=press>
                {label}
            </button>
        }
    };
    let told = move |said: Said| {
        view! {
            <span data-wrong=said.wrong>{said.text}</span>
            {said.more.into_iter().map(more).collect_view()}
            {said.before.map(|before| view! { <span class="w-before">{before}</span> })}
            {said
                .undo
                .map(|deed| {
                    // The button belongs to this receipt, even if it is no longer the newest.
                    let undo = move |_| {
                        focus::go_on(world);
                        world.said.set(None);
                        world.run(deed.clone());
                    };
                    view! {
                        <button class="w-offer" on:click=undo>
                            "Undo "
                            <Keys of="Ctrl Z" />
                        </button>
                    }
                })}
        }
    };
    view! {
        <div class="w-said" role="status" data-testid="said">
            {move || match world.asking.waiting() {
                Some(number) => Either::Left(view! {
                    <span>"Asking…"</span>
                    <button class="w-offer" on:mousedown=|event| event.prevent_default()
                        on:click=move |_| world.asking.cancel(world, number)>"Cancel"</button>
                }),
                None => Either::Right(world.asking.sent.missed.get().or_else(|| world.said.get()).map(told)),
            }}
        </div>
    }
}

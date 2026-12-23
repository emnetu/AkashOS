//! Before there is an answer, and when there is none.

use std::time::Duration;

use akash_proto::{Deed, Notice, NoticeReason, ProviderId, ProviderState, Stage};
use leptos::prelude::*;

use super::{Asks, Body, Here, State, question::name, said::size};
use crate::{onboarding::plan, world::state::World};

/// Someone who waits longer than this is told for whom, and how to go on without it.
const LONG: Duration = Duration::from_secs(8);

#[component]
pub fn Asking(body: Body) -> impl IntoView {
    let Here { world, thing, .. } = Here::expect();
    let long = RwSignal::new(false);
    let timer = set_timeout_with_handle(
        move || {
            long.try_set(true);
        },
        LONG,
    );
    on_cleanup(move || {
        if let Ok(timer) = timer {
            timer.clear();
        }
    });
    let late = Memo::new(move |_| {
        let locally = body
            .state
            .with(|state| matches!(state, State::Asking { locally: true, .. }));
        let provider = world.shell.settings.with(|settings| settings.provider)?;
        (long.get() && !locally).then(|| name(provider))
    });
    let doing = move || match late.get() {
        Some(name) => format!("Still waiting for {name}"),
        None => body.state.with(|state| match state {
            State::Asking { stage, .. } => doing(*stage).into(),
            _ => String::new(),
        }),
    };
    view! {
        <header class="w-answer-head" data-reading="on">
            <Asked />
            <h1 data-size="sentence" aria-live="polite">
                {doing}
            </h1>
            <p class="w-answer-far line">
                {move || {
                    late.get()
                        .map(|_| {
                            view! {
                                <button
                                    type="button"
                                    class="secondary"
                                    on:click=move |_| body.begin(world, true, || {})
                                >
                                    "Ask without a model"
                                </button>
                            }
                        })
                }}
                <button type="button" class="link" on:click=move |_| world.close(thing)>
                    "Cancel"
                </button>
            </p>
        </header>
    }
}

fn doing(stage: Stage) -> &'static str {
    match stage {
        Stage::Listening => "Listening",
        Stage::Gathering => "Finding the pieces",
        Stage::Composing => "Laying them out",
        Stage::Checking => "Checking the view",
    }
}

#[component]
pub fn Nothing(body: Body, notice: Notice) -> impl IntoView {
    let Here { world, .. } = Here::expect();
    let Notice {
        reason,
        title,
        detail,
        can_compose_locally,
    } = notice;
    let shell = world.shell;
    let limited = move || reason == NoticeReason::UsageLimit && plan::using(shell);
    // Without a model nobody reads a project, however often someone asks.
    let reads = body.asks.with_value(|asks| matches!(asks, Asks::Reader(_)));
    let alone = move || reads && is_alone(world);
    view! {
        <section class="w-answer-view">
        <header class="w-answer-head" role="alert" data-testid="notice" data-reason=named(reason)>
            <Asked />
            <h1 data-size=size(&title)>{title.clone()}</h1>
            {(!detail.is_empty()).then(|| view! { <p class="w-answer-says">{detail}</p> })}
        </header>
        <p class="line">
            {can_compose_locally
                .then(|| {
                    view! {
                        <button
                            type="button"
                            class="secondary"
                            on:click=move |_| body.begin(world, true, || {})
                        >
                            "Ask without a model"
                        </button>
                    }
                })}
            <Show
                when=alone
                fallback=move || {
                    view! {
                        <button
                            type="button"
                            class="link"
                            on:click=move |_| body.begin(world, false, || {})
                        >
                            "Ask again"
                        </button>
                    }
                }
            >
                <Connect class="primary" />
            </Show>
            {move || {
                limited()
                    .then(|| {
                        view! {
                            <a
                                class="link"
                                href=plan::USAGE
                                target="_blank"
                                rel="noopener noreferrer"
                            >
                                "See what is left in ChatGPT"
                            </a>
                        }
                    })
            }}
        </p>
        </section>
    }
}

/// Whether there is no model yet that could do more.
pub fn is_alone(world: World) -> bool {
    let connected = |state: &ProviderState| matches!(state, ProviderState::Connected { .. });
    let providers = world.shell.providers;
    providers.with(|all| !all.iter().any(|one| connected(&one.state)))
}

/// The way to a first model.
#[component]
pub fn Connect(class: &'static str) -> impl IntoView {
    let Here { world, .. } = Here::expect();
    let provider = ProviderId::Copilot;
    view! {
        <button type="button" class=class on:click=move |_| world.run(Deed::Connect { provider })>
            "Connect "
            {name(provider)}
        </button>
    }
}

/// The question stands where it will stand above the answer.
#[component]
pub fn Asked() -> impl IntoView {
    let Here { thing, .. } = Here::expect();
    view! { <p class="w-answer-about">{move || thing.title.get()}</p> }
}

fn named(reason: NoticeReason) -> &'static str {
    match reason {
        NoticeReason::InvalidView => "invalid_view",
        NoticeReason::NothingFound => "nothing_found",
        NoticeReason::ProviderUnreachable => "provider_unreachable",
        NoticeReason::ProviderRejected => "provider_rejected",
        NoticeReason::UsageLimit => "usage_limit",
        NoticeReason::Memory => "memory",
        NoticeReason::Internal => "internal",
    }
}

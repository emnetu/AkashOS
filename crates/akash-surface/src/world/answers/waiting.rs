//! Before there is an answer, and when there is none.

use std::time::Duration;

use akash_proto::{Deed, Notice, NoticeReason, ProviderId, Stage};
use leptos::prelude::*;

use super::{Asks, Body, Composer, Here, State, WHOLE, question::name, whom};
use crate::{canvas::cards::format::typeset, onboarding::plan};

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
        let Composer::Model(provider) = body.composer.get_value() else {
            return None;
        };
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
            <Asked body />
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
                                    data-field=WHOLE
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

/// What has nothing to show is a line, and what one can do about it is on the next.
#[component]
pub fn Nothing(body: Body, notice: Notice) -> impl IntoView {
    let Here { world, .. } = Here::expect();
    let Notice {
        reason,
        title,
        detail,
        can_compose_locally,
        ..
    } = notice;
    let shell = world.shell;
    let limited = move || reason == NoticeReason::UsageLimit && plan::using(shell);
    // Nobody reads the project before somebody may. What is missing changes as soon as one
    // of them is connected.
    let reads = body.asks.with_value(|asks| matches!(asks, Asks::Reader(_)));
    let unread = reads && reason == NoticeReason::ProviderUnreachable;
    let says = (unread || !detail.is_empty()).then(|| {
        let says = move || {
            if unread {
                whom::why(world)
            } else {
                typeset(&detail)
            }
        };
        view! { <span>{says}</span> }
    });
    // The same question to the same things finds the same nothing.
    let again = reason != NoticeReason::NothingFound;
    view! {
        <section class="w-answer-view">
        <header class="w-answer-head" role="alert" data-testid="notice" data-reason=named(reason)>
            <Asked body />
            <h1 data-size="line">{typeset(&title)}</h1>
            <p class="w-answer-next line">
            {says}
            {can_compose_locally
                .then(|| {
                    view! {
                        <button
                            type="button"
                            class="secondary"
                            data-field=WHOLE
                            on:click=move |_| body.begin(world, true, || {})
                        >
                            "Ask without a model"
                        </button>
                    }
                })}
            <Show
                when=move || unread
                fallback=move || {
                    again
                        .then(|| {
                            view! {
                                <button
                                    type="button"
                                    class="link"
                                    data-field=WHOLE
                                    on:click=move |_| body.begin(world, false, || {})
                                >
                                    "Ask again"
                                </button>
                            }
                        })
                }
            >
                <whom::Let body />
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
        </header>
        </section>
    }
}

/// The way to the chosen provider, or to a first model.
#[component]
pub fn Connect(
    class: &'static str,
    #[prop(default = ProviderId::Copilot)] provider: ProviderId,
) -> impl IntoView {
    let Here { world, .. } = Here::expect();
    view! {
        <button type="button" class=class data-field=WHOLE on:click=move |_| world.run(Deed::Connect { provider })>
            "Connect "
            {name(provider)}
        </button>
    }
}

/// The question stands where it will stand above the answer.
#[component]
pub fn Asked(body: Body) -> impl IntoView {
    let Here { thing, .. } = Here::expect();
    let asked = match body.question() {
        Some(words) => view! { <Typed body words /> }.into_any(),
        None => (move || thing.title.get()).into_any(),
    };
    view! { <p class="w-answer-about">{asked}</p> }
}

/// The question in the letters it was typed in. It is what stood in the field, and has come
/// to rest here.
#[component]
pub fn Typed(body: Body, words: String) -> impl IntoView {
    view! {
        <span class="w-answer-asked" data-asked=body.asked.then_some("")>
            {words}
        </span>
    }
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

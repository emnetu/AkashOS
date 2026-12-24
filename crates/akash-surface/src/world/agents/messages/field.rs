//! The addressed line takes the asking line's place only while someone writes.

use akash_proto::RunAudience;
use leptos::prelude::*;
use web_sys::KeyboardEvent;

use super::{Crew, World, address, focus, keys, question};

#[component]
pub fn Messages() -> impl IntoView {
    let crew = Crew::of(World::expect());
    let mail = crew.mail;
    view! {
        <Show when=move || mail.target.with(Option::is_some)>
            <Write crew />
        </Show>
        <Show when=move || mail.shown.with(Option::is_some) && crew.world.said.with(Option::is_none)>
            <Sent crew />
        </Show>
    }
}

#[component]
fn Write(crew: Crew) -> impl IntoView {
    let mail = crew.mail;
    let address = Memo::new(move |_| mail.target.with(|t| Some(t.as_ref()?.address.clone())));
    let fixed = move || address.with(|to| to.as_ref().is_some_and(|a| a.pull.is_some()));
    let who = move || {
        address.with(|to| {
            let to = to.as_ref()?;
            Some(match to.pull {
                Some(number) => format!("To {}, about {number}", to.who),
                None => format!("To {}", to.who),
            })
        })
    };
    let readers = Memo::new(move |_| {
        address.with(|to| {
            let to = to.as_ref()?;
            Some(crew.runs.with(|runs| {
                to.check(runs)?;
                Ok::<_, &'static str>(match to.ids.as_slice() {
                    [id] => {
                        let run = runs
                            .iter()
                            .find(|run| run.run_id == *id)
                            .ok_or("That agent isn’t here any more.")?;
                        address::when(run, matches!(to.to, RunAudience::Runs { .. }))
                    }
                    _ => "Each gets the same words.",
                })
            }))
        })
    });
    let ready = move || {
        !mail.busy.get()
            && readers.with(|result| matches!(result, Some(Ok(_))))
            && mail
                .words
                .with(|s| !s.trim().is_empty() && s.trim().chars().count() <= 4000)
    };
    let back = move || {
        mail.leave();
        focus::go_on(crew.world);
    };
    let key = move |event: KeyboardEvent| {
        if !question::trusted(&event) {
            return;
        }
        if keys::pressed("Esc", &event) {
            event.prevent_default();
            if !event.repeat() {
                back();
            }
        } else if keys::pressed("Enter", &event)
            && event_target::<web_sys::Element>(&event).tag_name() == "TEXTAREA"
        {
            event.prevent_default();
            if !event.repeat() && untrack(ready) {
                mail.send(crew);
            }
        }
    };
    let send = move || {
        if mail.busy.get() {
            return "Sending…".into();
        }
        match address.with(|to| to.as_ref().map(|a| a.ids.len())) {
            Some(n) if n > 1 => format!("Send to {n}"),
            _ => "Send".into(),
        }
    };
    view! {
        <section class="w-agents-write" data-agent-message data-testid="agent-message"
            aria-label="Message to agents" data-keys="own" on:keydown=key>
            <div>
                <Show when=fixed fallback=move || view! {
                    <button class="link" aria-keyshortcuts=keys::spoken("Ctrl K")
                        disabled=mail.busy on:click=move |_| mail.widen(crew)>
                        <bdi>{who}</bdi> <keys::Keys of="Ctrl K" />
                    </button>
                }>
                    <strong><bdi>{who}</bdi></strong>
                </Show>
                <small>{move || readers.get().map(|result| result.unwrap_or_else(|why| why))}</small>
            </div>
            <textarea node_ref=mail.field class="field" rows="2" aria-label="What you want to say"
                prop:value=mail.words readonly=mail.busy
                on:input=move |event| {
                    let text = event_target_value(&event);
                    mail.problem.set((text.trim().chars().count() > 4000)
                        .then(|| "The message can have at most 4,000 characters.".into()));
                    mail.words.set(text);
                } />
            <button class="primary" disabled=move || !ready()
                on:click=move |event| if event.is_trusted() && event.detail() < 2 && untrack(ready) {
                    mail.send(crew);
                }>
                {send} <keys::Keys of="Enter" />
            </button>
            <button class="link" on:click=move |_| back()>"Back" <keys::Keys of="Esc" /></button>
            {move || mail.problem.get().map(|why| view! { <p role="alert">{why}</p> })}
        </section>
    }
}

#[component]
fn Sent(crew: Crew) -> impl IntoView {
    let mail = crew.mail;
    let clock = crew.clock();
    let dismiss = move || {
        mail.shown.set(None);
        focus::go_on(crew.world);
    };
    let count = move || mail.current(|r| Some(r.waiting())).unwrap_or(0);
    let take = move |event: web_sys::MouseEvent| {
        if event.is_trusted()
            && event.detail() < 2
            && let Some(id) = mail.shown.get_untracked()
        {
            mail.withdraw(crew, id);
        }
    };
    view! {
        <section class="w-agents-sent" data-testid="agent-receipt" aria-label="Message receipt"
            on:keydown=move |event| {
                if question::trusted(&event) && keys::pressed("Esc", &event) {
                    event.prevent_default();
                    dismiss();
                } else if super::super::held_enter(&event) {
                    event.prevent_default();
                }
            }>
            <div class="line">
                <button class="link" aria-expanded=move || mail.expanded.get().to_string()
                    on:click=move |_| mail.expanded.update(|open| *open = !*open)>
                    <span role="status">{move || mail.current(|r| Some(r.line(clock)))}</span>
                </button>
                <button class="link" disabled=move || mail.busy.get() || count() == 0
                    hidden=move || count() == 0 on:click=take>
                    {move || match count() {
                        0 | 1 => "Take it back".to_owned(),
                        n => format!("Take it back from {n}"),
                    }}
                </button>
                <button class="link" on:click=move |_| dismiss()>"Close"</button>
            </div>
            <Show when=move || mail.expanded.get()>
                <div class="w-agents-roll" tabindex="0">
                    {move || mail.current(|r| {
                        let people = r.people.iter().map(|person| {
                            let delivery = &person.delivery;
                            view! {
                                <li>
                                    <bdi>{person.name.clone()}</bdi> ": " {delivery.line(clock)}
                                    {delivery.answer().map(|a| view! { " " <q dir="auto">{a.to_owned()}</q> })}
                                </li>
                            }
                        }).collect_view();
                        Some(view! {
                            <p><strong>{r.subject()}</strong> " · " <bdi>{r.text.clone()}</bdi></p>
                            <ul>{people}</ul>
                        })
                    })}
                </div>
            </Show>
        </section>
    }
}

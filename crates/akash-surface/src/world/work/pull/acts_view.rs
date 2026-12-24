//! The buttons under a pull request. Each stands at the same spot for every one of them, with
//! a sentence under it that says what it does. Once it is decided, what comes of it stands
//! there, and what leads back from it.

use leptos::prelude::*;
use web_sys::{KeyboardEvent, MouseEvent};

use super::{
    acts::Does,
    change::written,
    offer::{Can, Offer},
    rows::Done,
    says::{self, Part, own},
};
use crate::world::{
    keys::{self, Keys},
    work::state::Work,
};

#[component]
pub fn Acts(work: Work) -> impl IntoView {
    let pulls = work.pulls;
    let sample = move || work.area.world.sample_day.get().is_some();
    let offers = Memo::new(move |_| {
        let mut offers = pulls.offers();
        if sample()
            && let Some(row) = pulls.at_hand()
        {
            for offer in &mut offers {
                describe_sample(offer, &row.pull);
            }
        }
        offers
    });
    let leads = Memo::new(move |_| offers.with(|offers| pulls.leads(offers)));
    let many = Memo::new(move |_| offers.with(Vec::len));
    let back = Memo::new(move |_| {
        let number = pulls.at_hand()?.pull.number;
        // "Undo" above the field is the same, and nothing stands there twice.
        pulls.way_back().filter(|_| !work.is_told_above(number))
    });
    let told = Memo::new(move |_| {
        if let Some(next) = pulls.waiting.get() {
            if sample() {
                return vec![own(next.line)];
            }
            return vec![own(format!(
                "{} Nobody on GitHub can see it yet.",
                next.line
            ))];
        }
        let told = || {
            let pull = pulls.at_hand()?.pull;
            let did = pulls.did(pull.number)?;
            (many.get() == 0).then(|| {
                if sample() && did.what == Done::Answered {
                    vec![own("Answered in the sample day.")]
                } else {
                    says::decided(&pull, &did)
                }
            })
        };
        told().unwrap_or_default()
    });
    let offer = move |at: usize| Memo::new(move |_| offers.with(|all| all.get(at).cloned()));
    let first = move |at: usize| Memo::new(move |_| at == 0 && leads.get());
    view! {
        <footer class="w-work-acts" on:keydown=|key| counts_once(&key) data-actions=move || many.get()>
            // They stay while others are chosen, and the focus with them.
            <For each=move || 0..many.get() key=|at| *at let:at>
                <One work offer=offer(at) leads=first(at) at />
            </For>
            <p role="status">{move || written(told.get())}</p>
            <Show when=move || back.with(Option::is_some)>
                <One work offer=back leads=Memo::new(|_| false) at=1 />
            </Show>
        </footer>
    }
}

/// Keep the plan's effects, refusals and undo limits. Nothing a person
/// writes in the sample reaches GitHub or another person.
fn describe_sample(offer: &mut Offer, pull: &akash_proto::PullRequest) {
    if offer.does == Does::Answer {
        offer.label = "Answer in sample".into();
        offer.doing = "Answering …".into();
    }
    if offer.can == Can::Sent {
        offer.says = vec![own("Waiting for the sample to update.")];
        return;
    }
    if !matches!(offer.can, Can::Now | Can::Soon) {
        return;
    }
    match offer.does {
        Does::Answer => {
            offer.says = vec![own("Only in the sample. Nobody else can read it.")];
        }
        Does::SendBack => {
            if let Some(agent) = &pull.agent {
                offer.says = vec![
                    own("Write to "),
                    Part::Name(agent.name.clone()),
                    own(" in the sample day."),
                ];
            }
        }
        Does::Merge(_) | Does::Close => offer.says.insert(0, own("Sample only. ")),
        Does::TakeBack => {}
    }
}

/// A key that is held down presses a button once.
pub fn counts_once(key: &KeyboardEvent) {
    if key.repeat() && matches!(key.key().as_str(), "Enter" | " ") {
        key.prevent_default();
    }
}

/// A button, and what it does. Where it can't be pressed the reason stands there, and whoever
/// goes through the page with the keyboard still comes by it.
#[component]
fn One(work: Work, offer: Memo<Option<Offer>>, leads: Memo<bool>, at: usize) -> impl IntoView {
    let says = format!("w-work-act-{}-{at}", work.place.key);
    let can = Memo::new(move |_| offer.with(|offer| Some(offer.as_ref()?.can)));
    let is = move |which: Can| can.get() == Some(which);
    // Keep the key's place while another button is waiting for confirmation.
    // Answer never has a shortcut, even when it comes first.
    let can_lead = move || {
        at == 0 && offer.with(|one| one.as_ref().is_some_and(|one| one.does != Does::Answer))
    };
    let label =
        move |at: usize| move || offer.with(|offer| Some(offer.as_ref()?.labels()[at].to_owned()));
    let what: Memo<Vec<Part>> = Memo::new(move |_| {
        offer.with(|offer| {
            offer
                .as_ref()
                .map(|offer| offer.says.clone())
                .unwrap_or_default()
        })
    });
    let press = move |event: MouseEvent| {
        let does = offer.with_untracked(|offer| offer.as_ref().map(|offer| offer.does));
        if let Some(does) = does.filter(|_| event.is_trusted() && event.detail() < 2) {
            work.act(does);
        }
    };
    view! {
        <div style=("--at", (at + 1).to_string())>
            <button
                class=move || if leads.get() { "primary" } else { "secondary" }
                aria-describedby=says.clone()
                aria-disabled=move || (!is(Can::Now)).then_some("true")
                aria-busy=move || is(Can::Sent).then_some("true")
                aria-keyshortcuts=move || leads.get().then(|| keys::spoken("Ctrl Enter"))
                data-soon=move || (is(Can::Soon) || is(Can::Sent)).then_some("")
                on:click=press
            >
                // As wide as the longer of both, so nothing moves when it is pressed.
                <span class="w-work-does" data-other=label(1)>{label(0)}</span>
                <Show when=can_lead><Keys of="Ctrl Enter" /></Show>
            </button>
            <p id=says>{move || written(what.get())}</p>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::super::samples::pull;
    use super::*;

    #[test]
    fn simulated_replies_are_private_and_refusals_still_say_why() {
        let mut answer = Offer {
            does: Does::Answer,
            label: "Answer on GitHub".into(),
            doing: "Publishing …".into(),
            says: vec![own("Everybody there can read it.")],
            can: Can::Now,
        };
        describe_sample(&mut answer, &pull(1176));
        assert_eq!(answer.label, "Answer in sample");
        assert_eq!(
            answer.says,
            [own("Only in the sample. Nobody else can read it.")]
        );
        answer.can = Can::No;
        answer.says = vec![own("Once AkashOS answers again.")];
        describe_sample(&mut answer, &pull(1176));
        assert_eq!(answer.says, [own("Once AkashOS answers again.")]);
    }
}

//! Who reads a project for a question. The line that was pressed says who it is. But whoever
//! works without a model was promised that nothing leaves this computer, and is asked first.

use akash_proto::ProviderId;
use leptos::prelude::*;

use super::{Asks, Body, Here, WHOLE, project, question::name, waiting::Connect};
use crate::world::{
    state::World,
    system::connect::{self, Composer},
};

/// Who reads if the chosen model can't.
const OTHER: ProviderId = ProviderId::Copilot;

pub fn connected(world: World) -> Vec<ProviderId> {
    connect::ORDER
        .into_iter()
        .filter(|&id| connect::connected(world, id).is_some())
        .collect()
}

/// Nobody, if AkashOS works without a model and the person let nobody read.
pub fn reads(world: World, allowed: Option<ProviderId>) -> Option<ProviderId> {
    who(allowed, connect::composer(world), &connected(world))
}

fn who(
    allowed: Option<ProviderId>,
    chosen: Composer,
    connected: &[ProviderId],
) -> Option<ProviderId> {
    let first = match (allowed, chosen) {
        (Some(id), _) | (None, Composer::Model(id)) => id,
        _ => return None,
    };
    let can = |id: &ProviderId| id.works_on_projects() && connected.contains(id);
    [first, OTHER].into_iter().find(can)
}

/// Why nobody reads yet, and where it goes if somebody does.
pub fn why(world: World) -> String {
    let goes = "What Copilot reads goes to GitHub.";
    match missing(connect::composer(world), &connected(world)) {
        Some(missing) => format!("{missing} {goes}"),
        None => goes.into(),
    }
}

fn missing(chosen: Composer, connected: &[ProviderId]) -> Option<String> {
    Some(match chosen {
        Composer::Missing(id) => format!("{} isn’t connected.", name(id)),
        _ if connected.is_empty() => "None is connected.".into(),
        Composer::Local => "You work without one.".into(),
        Composer::Model(_) if connected.contains(&OTHER) => return None,
        Composer::Model(id) => format!("{} can’t read a project yet.", name(id)),
    })
}

/// Lets somebody read for this question, or leads to where they are connected.
#[component]
pub fn Let(body: Body) -> impl IntoView {
    let Here { world, .. } = Here::expect();
    let there = Memo::new(move |_| connect::connected(world, OTHER).is_some());
    let ask = move |_| {
        if project::unavailable(world) {
            return;
        }
        body.asks.update_value(|asks| {
            if let Asks::Reader(asked) = asks {
                asked.allowed = Some(OTHER);
            }
        });
        body.begin(world, false, || {});
    };
    view! {
        <Show when=move || there.get() fallback=|| view! { <Connect class="primary" /> }>
            <button type="button" class="primary" data-field=WHOLE on:click=ask>
                "Ask "
                {name(OTHER)}
            </button>
        </Show>
    }
}

#[cfg(test)]
mod tests {
    use akash_proto::ProviderId::{Claude, Copilot, Gpt};

    use super::*;
    use Composer::{Local, Missing, Model};

    #[test]
    fn whoever_works_without_a_model_is_asked_first() {
        let both = [Claude, Copilot];
        assert_eq!(who(None, Model(Copilot), &both), Some(Copilot));
        assert_eq!(who(None, Model(Claude), &both), Some(Copilot));
        assert_eq!(who(None, Model(Claude), &[Claude]), None);
        assert_eq!(who(None, Local, &both), None);
        assert_eq!(who(Some(Copilot), Local, &both), Some(Copilot));
        assert_eq!(who(Some(Copilot), Local, &[Claude]), None);
    }

    #[test]
    fn a_missing_choice_does_not_let_another_model_read_the_project() {
        assert_eq!(who(None, Missing(Claude), &[Copilot]), None);
        assert_eq!(
            who(Some(Copilot), Missing(Claude), &[Copilot]),
            Some(Copilot)
        );
        assert_eq!(who(Some(Copilot), Missing(Copilot), &[]), None);
    }

    #[test]
    fn it_says_what_is_missing() {
        let said = |chosen, connected: &[ProviderId]| missing(chosen, connected);
        assert_eq!(said(Local, &[]).as_deref(), Some("None is connected."));
        let without = said(Local, &[Copilot]);
        assert_eq!(without.as_deref(), Some("You work without one."));
        let claude = said(Model(Claude), &[Claude]);
        assert_eq!(claude.as_deref(), Some("Claude can’t read a project yet."));
        let gone = said(Missing(Copilot), &[Claude]);
        assert_eq!(gone.as_deref(), Some("Copilot isn’t connected."));
        assert_eq!(said(Model(Gpt), &[Gpt, Copilot]), None);
    }
}

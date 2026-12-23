//! Who reads a project for a question. The line that was pressed says who it is. But whoever
//! works without a model was promised that nothing leaves this computer, and is asked first.

use akash_proto::{ProviderId, ProviderState};
use leptos::prelude::*;

use super::{Asks, Body, Here, WHOLE, question::name, waiting::Connect};
use crate::world::state::World;

/// Who reads if the chosen model can't.
const OTHER: ProviderId = ProviderId::Copilot;

pub fn connected(world: World) -> Vec<ProviderId> {
    let is_connected = |state: &ProviderState| matches!(state, ProviderState::Connected { .. });
    world.shell.providers.with(|all| {
        let connected = all.iter().filter(|one| is_connected(&one.state));
        connected.map(|one| one.id).collect()
    })
}

fn chosen(world: World) -> Option<ProviderId> {
    world.shell.settings.with(|settings| settings.provider)
}

/// Nobody, if AkashOS works without a model and the person let nobody read.
pub fn reads(world: World, allowed: Option<ProviderId>) -> Option<ProviderId> {
    who(allowed, chosen(world), &connected(world))
}

fn who(
    allowed: Option<ProviderId>,
    chosen: Option<ProviderId>,
    connected: &[ProviderId],
) -> Option<ProviderId> {
    let can = |id: &ProviderId| id.works_on_projects() && connected.contains(id);
    [allowed.or(chosen)?, OTHER].into_iter().find(can)
}

/// Why nobody reads yet, and where it goes if somebody does.
pub fn why(world: World) -> String {
    let goes = "What Copilot reads goes to GitHub.";
    match missing(chosen(world), &connected(world)) {
        Some(missing) => format!("{missing} {goes}"),
        None => goes.into(),
    }
}

fn missing(chosen: Option<ProviderId>, connected: &[ProviderId]) -> Option<String> {
    Some(match chosen {
        _ if connected.is_empty() => "None is connected.".into(),
        None => "You work without one.".into(),
        Some(_) if connected.contains(&OTHER) => return None,
        Some(id) if id.works_on_projects() => format!("{} isn’t connected.", name(id)),
        Some(id) => format!("{} can’t read a project yet.", name(id)),
    })
}

/// Lets somebody read for this question, or leads to where they are connected.
#[component]
pub fn Let(body: Body) -> impl IntoView {
    let Here { world, .. } = Here::expect();
    let there = Memo::new(move |_| connected(world).contains(&OTHER));
    let ask = move |_| {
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

    #[test]
    fn whoever_works_without_a_model_is_asked_first() {
        let both = [Claude, Copilot];
        assert_eq!(who(None, Some(Copilot), &both), Some(Copilot));
        assert_eq!(who(None, Some(Claude), &both), Some(Copilot));
        assert_eq!(who(None, Some(Claude), &[Claude]), None);
        assert_eq!(who(None, None, &both), None);
        assert_eq!(who(Some(Copilot), None, &both), Some(Copilot));
        assert_eq!(who(Some(Copilot), None, &[Claude]), None);
    }

    #[test]
    fn it_says_what_is_missing() {
        let said = |chosen, connected: &[ProviderId]| missing(chosen, connected);
        assert_eq!(said(None, &[]).as_deref(), Some("None is connected."));
        let without = said(None, &[Copilot]);
        assert_eq!(without.as_deref(), Some("You work without one."));
        let claude = said(Some(Claude), &[Claude]);
        assert_eq!(claude.as_deref(), Some("Claude can’t read a project yet."));
        let gone = said(Some(Copilot), &[Claude]);
        assert_eq!(gone.as_deref(), Some("Copilot isn’t connected."));
        assert_eq!(said(Some(Gpt), &[Gpt, Copilot]), None);
    }
}

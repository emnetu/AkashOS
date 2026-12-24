//! Why the list of pull requests isn't newer, and what somebody can do about it.

use akash_proto::{GitHubTrouble, GitHubWayOut, GitHubWhy};
use leptos::prelude::*;
use web_sys::MouseEvent;

use super::{page::outside, words};
use crate::world::work::{back, state::Work};

#[component]
pub fn Trouble(work: Work) -> impl IntoView {
    let now = work.pulls.now;
    let trouble = Memo::new(move |_| {
        let is_wanted = |trouble: &GitHubTrouble| trouble.why != GitHubWhy::NoRemote;
        now.with(|now| now.as_ref()?.trouble.clone().filter(is_wanted))
    });
    let way_out = move |way_out: GitHubWayOut| match way_out {
        GitHubWayOut::SayYes => {
            let yes = move |event: MouseEvent| {
                if event.is_trusted() && event.detail() < 2 {
                    work.allow_github();
                }
            };
            Some(view! { <button class="link" on:click=yes>"Let it read them"</button> }.into_any())
        }
        GitHubWayOut::TryAgain => {
            let again = move |_| work.ask_github();
            Some(view! { <button class="link" on:click=again>"Try again"</button> }.into_any())
        }
        GitHubWayOut::Wait { until_ms } => {
            let at = move || words::when(until_ms, &back::clock(work.area.world));
            Some(view! { <small>"AkashOS asks again at " {at}</small> }.into_any())
        }
        GitHubWayOut::Type { command } => Some(view! { <code>{command}</code> }.into_any()),
        GitHubWayOut::Open { address } => outside(&address, "Open GitHub", "link"),
    };
    move || {
        trouble.get().map(|trouble| {
            view! { <p class="w-work-trouble">{trouble.says} " " {way_out(trouble.way_out)}</p> }
        })
    }
}

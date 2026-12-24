//! What a pull request is, and what speaks for and against it. The order is always the same,
//! so news about it never moves what stands above.

use akash_proto::{PullCheck, PullCheckState, PullMerging, PullTurn};
use leptos::prelude::*;

use super::{
    Files,
    page::{View, outside},
    rows::Did,
    says,
    talk::{Talk, Words},
    words,
};
use crate::world::work::{back, head::parts};

/// So many checks and files show before the rest is counted.
const CHECKS: usize = 6;
const FILES: usize = 12;

#[component]
pub fn Facts(view: View) -> impl IntoView {
    let title = view.fact(|pull| pull.title.clone());
    let about = view.fact(|pull| words::plain(&pull.about.0));
    let about = Signal::derive(move || about.get().unwrap_or_default());
    view! {
        <section class="w-work-facts" aria-label="What it is">
            <h4 class="w-work-title"><bdi>{move || title.get().map(|title| title.0)}</bdi></h4>
            <Standing view />
            <Words text=about />
            <Merging view />
            <Checks view />
            <Talk view />
            <Touched view />
        </section>
    }
}

/// Whose turn it is, or that nobody's is any more.
#[component]
fn Standing(view: View) -> impl IntoView {
    let pulls = view.work.pulls;
    let standing = view.fact(|pull| pull.standing.clone());
    let did = Memo::new(move |_| pulls.did(pulls.at_hand()?.pull.number));
    let is_settled = move || did.with(|did| did.as_ref().is_some_and(Did::is_settled));
    let is_yours = move || {
        let turn = standing.with(|standing| standing.as_ref().map(|standing| standing.turn));
        turn == Some(PullTurn::Yours) && !pulls.is_gone() && !is_settled()
    };
    let decided = move || {
        let (row, did) = (pulls.at_hand()?, did.get()?);
        let clock = back::clock(view.work.area.world);
        Some(says::line(&row, Some(&did), false, &clock))
    };
    let line = move || {
        if let Some(decided) = decided() {
            return Some(decided);
        }
        if pulls.is_gone() {
            return Some("It isn't open any more.".to_owned());
        }
        standing.with(|standing| standing.as_ref().map(|standing| standing.line.clone()))
    };
    let since = move || {
        let since_ms = standing.with(|standing| standing.as_ref()?.since_ms)?;
        let clock = back::clock(view.work.area.world);
        let is_told = pulls.is_gone() || did.with(Option::is_some);
        (!is_told).then(|| format!("Since {}", words::when(since_ms, &clock)))
    };
    view! {
        <p class="w-work-standing">
            <span class:needs=is_yours>{line}</span> " " <small>{since}</small>
        </p>
        <Show when=move || view.pull.with(Option::is_none) && !pulls.is_gone()>
            <p class="w-work-late">"Reading it from GitHub"</p>
        </Show>
    }
}

/// Whether it fits onto the branch it goes into.
#[component]
fn Merging(view: View) -> impl IntoView {
    let merging = view.fact(|pull| (pull.merging, pull.into.clone()));
    move || {
        let (merging, into) = merging.get()?;
        let (says, names) = words::merging(merging);
        let stops = matches!(
            merging,
            PullMerging::Conflicts | PullMerging::Behind | PullMerging::Blocked
        );
        let branch = names.then(|| view! { " " <code><bdi>{into.0}</bdi></code> });
        Some(view! { <p class="w-work-fact" data-against=stops.then_some("")>{says} {branch}</p> })
    }
}

#[component]
fn Checks(view: View) -> impl IntoView {
    let checks = view.fact(|pull| pull.checks.clone());
    let all = RwSignal::new(false);
    let is_fine = |check: &PullCheck| {
        matches!(
            check.state,
            PullCheckState::Passed | PullCheckState::Skipped
        )
    };
    // Those that passed are only listed while there's room for all.
    let shown = move || {
        let mut checks = checks.get().unwrap_or_default();
        if checks.len() > CHECKS && !all.get() {
            checks.retain(|check| !is_fine(check));
            checks.truncate(CHECKS);
        }
        checks
    };
    let count = Memo::new(move |_| checks.with(|checks| checks.as_ref().map_or(0, Vec::len)));
    let stops = move || {
        let has =
            |state| checks.with(|checks| checks.iter().flatten().any(|check| check.state == state));
        has(PullCheckState::Failed) || has(PullCheckState::NeedsApproval)
    };
    let says = move || checks.with(|checks| checks.as_deref().map(words::checks));
    view! {
        <div class="w-work-fact" data-against=move || stops().then_some("")>
            <p>{says}</p>
            <ul>
                <For each=shown key=|check| format!("{check:?}") let:check>
                    <li>
                        <bdi>{check.name.0.clone()}</bdi>
                        <small>{words::check(&check)}</small>
                        {(!is_fine(&check)).then(|| {
                            outside(check.address.as_deref()?, "See why", "link")
                        }).flatten()}
                    </li>
                </For>
            </ul>
            <Show when=move || { count.get() > CHECKS }>
                <button class="link" on:click=move |_| all.update(|all| *all = !*all)>
                    {move || match all.get() {
                        true => "Show fewer".to_owned(),
                        false => format!("Show all {}", count.get()),
                    }}
                </button>
            </Show>
        </div>
    }
}

/// How much it changes, and in which files. Each of them leads to its lines.
#[component]
fn Touched(view: View) -> impl IntoView {
    let size = view.fact(|pull| words::size(&pull.size));
    let is_short = view.fact(|pull| pull.shortened);
    let all = RwSignal::new(false);
    let files = move || {
        let changes = view.changes.get()?;
        let Files::Here(read) = changes.files.get() else {
            return None;
        };
        let count = read.files.len();
        let shown = if all.get() || count <= FILES {
            count
        } else {
            FILES
        };
        let row = |at: usize| {
            let file = &read.files[at];
            let is_here = move || (changes.at.get() == at).then_some("true");
            view! {
                <li>
                    <button
                        class="w-work-path link"
                        aria-label=file.path.clone()
                        aria-current=is_here
                        on:click=move |_| {
                            view.go(at);
                            view.work.go_in();
                        }
                    >
                        {parts(&file.path)}
                    </button>
                    <small>{words::signs(file)}</small>
                </li>
            }
        };
        let rows = (0..shown).map(row).collect_view();
        let more = (count > shown).then(|| {
            view! {
                <button class="link" on:click=move |_| all.set(true)>
                    {format!("Show all {count}")}
                </button>
            }
        });
        Some(view! { <ul>{rows}</ul> {more} })
    };
    view! {
        <nav class="w-work-fact" aria-label="Its files">
            <p>{size}</p>
            {files}
        </nav>
        <Show when=move || is_short.get() == Some(true)>
            <p class="w-work-fact">"This is more than AkashOS reads. GitHub has all of it."</p>
        </Show>
    }
}

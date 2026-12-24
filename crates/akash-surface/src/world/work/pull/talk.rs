//! What people say about a pull request: its author, those who reviewed it, whoever still waits
//! for an answer, and the issues it is for.

use akash_proto::{PullForSame, PullIssue, PullReview, PullTalk, PullVerdict};
use leptos::prelude::*;

use super::{
    Files,
    page::{View, outside},
    words,
};
use crate::{
    canvas::cards::format::Clock,
    world::work::{back, head::parts},
};

/// So many of a kind show here. GitHub has the others.
const MOST: usize = 4;

/// Somebody else's words. They are text and nothing else, and long ones begin here.
#[component]
pub fn Words(#[prop(into)] text: Signal<String>) -> impl IntoView {
    let all = RwSignal::new(false);
    let is_long = Memo::new(move |_| text.with(|text| words::beginning(text) != text));
    let shown = move || {
        text.with(|text| match all.get() || !is_long.get() {
            true => text.clone(),
            false => format!("{} …", words::beginning(text)),
        })
    };
    view! {
        <Show when=move || text.with(|text| !text.is_empty())>
            <div class="w-work-words">
                <p><bdi>{shown}</bdi></p>
                <Show when=move || is_long.get()>
                    <button class="link" on:click=move |_| all.update(|all| *all = !*all)>
                        {move || if all.get() { "Show less" } else { "Show all of it" }}
                    </button>
                </Show>
            </div>
        </Show>
    }
}

#[component]
pub fn Talk(view: View) -> impl IntoView {
    view! {
        <Reviews view />
        <Unanswered view />
        <Issues view />
    }
}

#[component]
fn Reviews(view: View) -> impl IntoView {
    let reviews = view.fact(|pull| pull.reviews.clone());
    let waits_for = view.fact(|pull| pull.waits_for.clone());
    let clock = move || back::clock(view.work.area.world);
    let is_first = move || {
        let has_none = reviews.with(|all| all.as_ref().is_some_and(Vec::is_empty));
        has_none && waits_for.with(|all| all.as_ref().is_some_and(Vec::is_empty))
    };
    let one = move |review: PullReview| {
        let asks = review.verdict == PullVerdict::ChangesRequested;
        let verdict = words::verdict(&review);
        let earlier = review.earlier.then_some(", for an earlier commit");
        let when = move || words::when(review.at_ms, &clock());
        view! {
            <div class="w-work-fact" data-against=asks.then_some("")>
                <p>
                    <bdi>{review.by.name.0}</bdi> " " {verdict} " "
                    <small>{when} {earlier}</small>
                </p>
                <Words text=words::plain(&review.words.0) />
            </div>
        }
    };
    let asked = move || {
        let names = waits_for.get().filter(|names| !names.is_empty())?;
        let names = names.into_iter().enumerate().map(|(at, name)| {
            view! { {(at > 0).then_some(", ")} <bdi>{name.0}</bdi> }
        });
        let names = names.collect_view();
        Some(view! { <p class="w-work-fact">"Waits for a review by " {names}</p> })
    };
    view! {
        <For
            each=move || reviews.get().into_iter().flatten().take(MOST)
            key=|review| format!("{review:?}")
            children=one
        />
        {asked}
        <Show when=is_first>
            <p class="w-work-fact">"Nobody has reviewed it yet"</p>
        </Show>
    }
}

/// Questions about single lines that nobody has settled.
#[component]
fn Unanswered(view: View) -> impl IntoView {
    let talks = view.fact(|pull| pull.unanswered.clone());
    let count = Memo::new(move |_| talks.with(|talks| talks.as_ref().map_or(0, Vec::len)));
    let says = move || match count.get() {
        1 => "1 conversation isn't settled".to_owned(),
        many => format!("{many} conversations aren't settled"),
    };
    let one =
        move |talk: PullTalk| {
            let path = talk.at.map(|at| {
            let path = at.path.0;
            let line = at.line.map(|line| view! { <small>{format!("line {line}")}</small> });
            let name = parts(&path);
            view! {
                <button class="w-work-path link" on:click=move |_| view.go_to(&path)>{name}</button>
                {line}
            }
        });
            let last = talk.comments.into_iter().next_back().map(|last| {
                view! {
                    <p><bdi>{last.by.name.0}</bdi></p>
                    <Words text=words::plain(&last.words.0) />
                }
            });
            view! {
                <li class="w-work-talk">
                    <p>{path}</p>
                    {last}
                    {outside(&talk.address, "Answer on GitHub", "link")}
                </li>
            }
        };
    view! {
        <Show when=move || { count.get() > 0 }>
            <div class="w-work-fact" data-against="">
                <p>{says}</p>
                <ul>
                    <For
                        each=move || talks.get().into_iter().flatten().take(MOST)
                        key=|talk| format!("{talk:?}")
                        children=one
                    />
                </ul>
            </div>
        </Show>
    }
}

/// What it is for, and who else has already done it.
#[component]
fn Issues(view: View) -> impl IntoView {
    let issues = view.fact(|pull| pull.issues.clone());
    let same = view.fact(|pull| pull.same_work.clone());
    let clock = move || back::clock(view.work.area.world);
    let issue = |issue: PullIssue| {
        let says = match issue.open {
            true => format!("Closes issue {}", issue.number),
            false => format!("Issue {} is closed already", issue.number),
        };
        view! {
            <div class="w-work-fact" data-against=(!issue.open).then_some("")>
                <p>{says}</p>
                <p><bdi>{issue.title.0}</bdi></p>
            </div>
        }
    };
    let other = move |other: PullForSame| {
        let says = {
            let other = other.clone();
            move || says(&other, &clock())
        };
        view! {
            <div class="w-work-fact" data-against=other.merged.then_some("")>
                <p>{says}</p>
                <p>
                    <bdi>{other.title.0}</bdi> " by " <bdi>{other.by.name.0}</bdi> " "
                    {outside(&other.address, "See it on GitHub", "link")}
                </p>
            </div>
        }
    };
    view! {
        <For
            each=move || issues.get().into_iter().flatten().take(MOST)
            key=|issue| format!("{issue:?}")
            children=issue
        />
        <For
            each=move || same.get().into_iter().flatten().take(MOST)
            key=|other| format!("{other:?}")
            children=other
        />
    }
}

fn says(other: &PullForSame, clock: &Clock) -> String {
    let number = other.number;
    format!("Pull request {number} is {}", words::same(other, clock))
}

impl View {
    /// Goes to the lines of this file, if they are there.
    fn go_to(&self, path: &str) {
        let Some(changes) = self.changes.get_untracked() else {
            return;
        };
        let at = changes.files.with_untracked(|files| match files {
            Files::Here(read) => read.files.iter().position(|file| file.path == path),
            _ => None,
        });
        if let Some(at) = at {
            self.go(at);
            self.work.go_in();
        }
    }
}

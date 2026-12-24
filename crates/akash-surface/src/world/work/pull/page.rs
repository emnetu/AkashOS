//! One pull request, with all that a decision needs. On the left what it is and what speaks
//! against it, on the right every line it changes, and below what one can do with it.
//!
//! Both halves are in one region, the only thing that scrolls, so the arrow keys and the
//! wheel do the same wherever someone is on the page.

use akash_proto::{PullRequest, PullRequests, WebAddress};
use leptos::{html, prelude::*};
use web_sys::KeyboardEvent;

use super::{Changes, FIELD, Seen, by_file::ByFile, facts::Facts, words};
use crate::world::work::{back, state::Work};

/// What the parts of the page share.
#[derive(Clone, Copy)]
pub struct View {
    pub work: Work,
    /// The commit whose lines show.
    pub open: Memo<Option<Seen>>,
    pub pull: Memo<Option<PullRequest>>,
    pub changes: Memo<Option<Changes>>,
    pub region: NodeRef<html::Div>,
    /// Which files have their lines drawn.
    pub near: StoredValue<Vec<RwSignal<bool>>>,
}

impl View {
    /// One fact about it. Whatever else is new, what shows this one stays.
    pub fn fact<T: Clone + PartialEq + Send + Sync + 'static>(
        &self,
        read: impl Fn(&PullRequest) -> T + Send + Sync + 'static,
    ) -> Memo<Option<T>> {
        let pull = self.pull;
        Memo::new(move |_| pull.with(|pull| pull.as_ref().map(&read)))
    }

    /// The same for the list it is in.
    fn told<T: Clone + PartialEq + Send + Sync + 'static>(
        &self,
        read: impl Fn(&PullRequests) -> T + Send + Sync + 'static,
    ) -> Memo<Option<T>> {
        let now = self.work.pulls.now;
        Memo::new(move |_| now.with(|now| now.as_ref().map(&read)))
    }
}

/// A page at GitHub. It opens outside, and only when a person asks for it.
pub fn outside(address: &str, words: &'static str, class: &'static str) -> Option<AnyView> {
    let address = WebAddress::parse(address).ok()?.href().to_owned();
    let link = view! {
        <a
            class=class
            href=address
            target="_blank"
            rel="noopener noreferrer"
            on:click=|event| if !event.is_trusted() { event.prevent_default() }
        >
            {words}
        </a>
    };
    Some(link.into_any())
}

#[component]
pub fn Page(work: Work, number: u64) -> impl IntoView {
    let pulls = work.pulls;
    let open = Memo::new(move |_| pulls.open.get().filter(|open| open.number == number));
    let view = View {
        work,
        open,
        pull: Memo::new(move |_| pulls.shown.get().filter(|pull| pull.number == number)),
        changes: Memo::new(move |_| open.with(|open| Some(work.changes(open.as_ref()?)))),
        region: NodeRef::new(),
        near: StoredValue::new(Vec::new()),
    };
    let press = move |key: KeyboardEvent| {
        if !key.alt_key() || key.shift_key() || key.meta_key() || key.ctrl_key() {
            return;
        }
        let by = match key.key().as_str() {
            "ArrowDown" => 1,
            "ArrowUp" => -1,
            _ => return,
        };
        key.prevent_default();
        view.turn(by);
    };
    view! {
        <div
            class="w-work"
            hidden=move || work.current.with(Option::is_some)
            on:keydown=press
        >
            <article class="w-work-file" data-current aria-label=words::named(number)>
                <Head view number />
                <div
                    node_ref=view.region
                    class="w-work-halves"
                    role="region"
                    aria-label="What it is and what it changes"
                    tabindex="0"
                    data-first
                    data-field=FIELD
                    on:scroll=move |_| view.look()
                >
                    <Facts view />
                    <ByFile view />
                </div>
            </article>
            <Acts view />
        </div>
    }
}

/// What it is called, whose it is, and how old all of this is.
#[component]
fn Head(view: View, number: u64) -> impl IntoView {
    let work = view.work;
    let clock = move || back::clock(work.area.world);
    let by = view.fact(|pull| (pull.by.clone(), pull.opened_ms));
    let trouble = view.told(|list| list.trouble.as_ref().map(|trouble| trouble.says.clone()));
    let looking = view.told(|list| list.looking);
    let read_at = move || {
        work.pulls.now.with(|now| {
            let now = now.as_ref()?;
            Some(words::read_at(now, &clock()))
        })
    };
    view! {
        <header class="line">
            <h3>{words::named(number)}</h3>
            {move || by.get().map(|(by, opened_ms)| view! {
                <small>
                    "by " <bdi>{by.name.0}</bdi> {by.program.then_some(", a program")}
                    {move || format!(", {}", words::when(opened_ms, &clock()))}
                </small>
            })}
            <span class="line tail">
                <Show when=move || work.pulls.is_older()>
                    <small>"There's a newer commit."</small>
                    <button class="link" on:click=move |_| work.show_newest()>"Show it"</button>
                </Show>
                <small>{move || trouble.get().flatten()} " " {read_at}</small>
                <button
                    class="link"
                    disabled=move || looking.get() != Some(false)
                    on:click=move |_| work.ask_github()
                >
                    "Look again"
                </button>
                <button class="link" on:click=move |_| work.area.world.escape()>
                    "Back " <kbd>"Esc"</kbd>
                </button>
            </span>
        </header>
    }
}

/// What one can do with it, and what that would do. AkashOS shows it and can't do it yet.
#[component]
fn Acts(view: View) -> impl IntoView {
    let work = view.work;
    let address = view.fact(|pull| pull.address.clone());
    let into = view.fact(|pull| pull.into.clone());
    let is_mine = Memo::new(move |_| {
        let number = view.open.with(|open| open.as_ref().map(|open| open.number));
        let is_it = |pull: &PullRequest| Some(pull.number) == number;
        work.pulls
            .now
            .with(|now| now.as_ref().is_some_and(|now| now.mine.iter().any(is_it)))
    });
    let merge = Memo::new(move |_| {
        let ways = work
            .pulls
            .now
            .with(|now| Some(now.as_ref()?.merges.clone()));
        view.pull
            .with(|pull| Some(words::merge(pull.as_ref()?, &ways?)))
    });
    let merge = move || {
        let (says, names) = merge.get()?;
        let branch = into.get().filter(|_| names);
        let branch = branch.map(|into| view! { " " <code><bdi>{into.0}</bdi></code> });
        Some(view! { {says} {branch} })
    };
    let close = move || {
        let places = work.pulls.now.with(|now| Some(now.as_ref()?.places))?;
        Some(words::close(is_mine.get(), &places))
    };
    view! {
        <footer class="w-work-acts">
            <Show when=move || !work.pulls.is_gone()>
                <Act work name="Merge" class="primary">{merge}</Act>
                <Act work name="Send back" class="secondary">
                    {move || words::send_back(is_mine.get())}
                </Act>
                <Act work name="Close" class="secondary">{close}</Act>
            </Show>
            <p class="tail">
                {move || address.get().and_then(|address| {
                    outside(&address, "Open on GitHub", "secondary")
                })}
                <small>
                    {move || (!work.pulls.is_gone()).then_some("AkashOS can't do these three yet.")}
                </small>
            </p>
        </footer>
    }
}

#[component]
fn Act(work: Work, name: &'static str, class: &'static str, children: Children) -> impl IntoView {
    let id = format!("pull-{}-{}", name.replace(' ', "-"), work.place.key);
    view! {
        <p>
            <button class=class disabled aria-describedby=id.clone()>{name}</button>
            <small id=id>{children()}</small>
        </p>
    }
}

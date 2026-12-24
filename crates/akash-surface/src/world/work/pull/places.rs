//! The pull requests of a project, at its head: how many places are left, and a row for each.
//! One of them is chosen, and stands beside the rows with what it changes.

use akash_proto::{GitHubTrouble, GitHubWayOut, GitHubWhy, PullRequests, PullTurn};
use leptos::prelude::*;
use web_sys::{KeyboardEvent, MouseEvent};

use super::{ROWS, acts::can_go_in, page::outside, rows, says, words};
use crate::world::{
    focus,
    icon::Sign,
    work::{back, state::Work},
};

/// So many rows show before the rest is counted.
const MOST: usize = 8;

/// Whether this place has something to say about pull requests. A project that isn't on
/// GitHub never has.
pub fn tells(list: Option<&PullRequests>) -> bool {
    list.is_some_and(|list| {
        let is_wanted = |trouble: &GitHubTrouble| trouble.why != GitHubWhy::NoRemote;
        let has_any = !list.mine.is_empty() || !list.to_review.is_empty();
        has_any || list.trouble.as_ref().is_some_and(is_wanted)
    })
}

#[component]
pub fn Places(work: Work) -> impl IntoView {
    let pulls = work.pulls;
    let clock = move || back::clock(work.area.world);
    let has_rows = Memo::new(move |_| pulls.rows.with(|rows| !rows.is_empty()));
    let title = move || pulls.now.with(|now| now.as_ref().map(says::title));
    let source = move || pulls.now.with(|now| Some(says::source(now.as_ref()?, &clock())));
    let numbers = Memo::new(move |_| {
        let number = |row: &rows::Row| row.pull.number;
        pulls
            .rows
            .with(|rows| rows.iter().map(number).collect::<Vec<_>>())
    });
    let all = RwSignal::new(false);
    let shown = Memo::new(move |_| {
        let mut shown = numbers.get();
        let chosen = pulls.chosen.with(|row| Some(row.as_ref()?.pull.number));
        let is_hidden = |shown: &[u64]| shown[MOST - 1..].iter().any(|one| Some(*one) == chosen);
        if shown.len() > MOST && !all.get() && !is_hidden(&shown) {
            shown.truncate(MOST - 1);
        }
        shown
    });
    let left = Memo::new(move |_| numbers.with(Vec::len) - shown.with(Vec::len));
    view! {
        <section
            class="w-work-pulls"
            aria-label="Pull requests"
            data-field=ROWS
            tabindex="-1"
            on:keydown=move |event| work.walk_pulls(&event)
        >
            <Show when=move || has_rows.get()>
                <header>
                    <small>{source}</small>
                    <h3>{title}</h3>
                </header>
                <ul>
                    <For each=move || shown.get() key=|number| *number let:number>
                        <li><One work number /></li>
                    </For>
                </ul>
                <Show when=move || { left.get() > 0 }>
                    <button class="link w-work-more" on:click=move |_| all.set(true)>
                        {move || format!("{} more", left.get())}
                    </button>
                </Show>
            </Show>
            <Trouble work />
        </section>
    }
}

/// What it is called, how it stands, and who made it. The rest is beside the rows.
#[component]
fn One(work: Work, number: u64) -> impl IntoView {
    let pulls = work.pulls;
    let clock = move || back::clock(work.area.world);
    let row = Memo::new(move |_| {
        let is_it = |row: &&rows::Row| row.pull.number == number;
        pulls.rows.with(|rows| rows.iter().find(is_it).cloned())
    });
    let did = Memo::new(move |_| pulls.did(number));
    let is_chosen = Memo::new(move |_| {
        let is_it = |row: &rows::Row| row.pull.number == number;
        pulls.chosen.with(|row| row.as_ref().is_some_and(is_it))
    });
    let is_ready = Memo::new(move |_| {
        let ways = pulls.now.with(|now| Some(now.as_ref()?.merges.clone()));
        row.with(|row| can_go_in(&row.as_ref()?.pull, &ways?).then_some(()))
            .is_some()
    });
    let title = move || row.with(|row| Some(row.as_ref()?.pull.title.0.clone()));
    let line = move || {
        let did = did.get();
        row.with(|row| {
            let row = row.as_ref()?;
            Some(says::line(row, did.as_ref(), is_ready.get(), &clock()))
        })
    };
    let sign = move || {
        let did = did.get();
        let icon = row.with(|row| Some(says::sign(&row.as_ref()?.pull, did.as_ref())));
        icon.map(|icon| view! { <Sign icon /> })
    };
    let needs = move || {
        let is_yours = row.with(|row| {
            let row = row.as_ref()?;
            Some(row.pull.standing.turn == PullTurn::Yours && !row.is_gone)
        });
        (is_yours == Some(true) && did.with(Option::is_none)).then_some("")
    };
    let made = Memo::new(move |_| {
        let made = |row: &rows::Row| (says::maker(&row.pull), row.pull.opened_ms);
        row.with(|row| row.as_ref().map(made))
    });
    let made = move || {
        made.get().map(|(maker, at_ms)| {
            let when = words::long_ago(at_ms, &clock());
            view! { <bdi>{maker}</bdi> ", " {when} }
        })
    };
    let press = move |event: MouseEvent| {
        if event.detail() < 2 {
            work.press_pull(number);
        }
    };
    let id = move |what: &str| format!("pull-{what}-{}-{number}", work.place.key);
    let about = format!("{} {}", id("title"), id("line"));
    view! {
        <button
            class="w-work-pull"
            aria-label=words::named(number)
            aria-describedby=about
            aria-current=move || is_chosen.get().then_some("true")
            data-first=move || is_chosen.get().then_some("")
            data-field=field(number)
            data-needs=needs
            on:click=press
        >
            {sign}
            <span id=id("title")>
                <data value=number.to_string()>{number}</data>
                <b><bdi>{title}</bdi></b>
            </span>
            <span id=id("line")>{line}</span>
            <small>{made}</small>
        </button>
    }
}

/// What the focus finds a row by.
fn field(number: u64) -> String {
    format!("pull-{number}")
}

impl Work {
    /// The first press shows it beside the rows, and one on what shows there goes closer.
    fn press_pull(&self, number: u64) {
        let is_it = |row: &Option<rows::Row>| {
            row.as_ref()
                .is_some_and(|row| row.pull.number == number && !row.is_gone)
        };
        if self.pulls.chosen.with_untracked(is_it) && self.has_room_beside() {
            self.open_lines(number);
        } else {
            self.show_pull(number);
        }
    }

    /// Up and down choose. The other half follows in the same moment, and nothing else does.
    fn walk_pulls(&self, key: &KeyboardEvent) {
        if key.alt_key() || key.shift_key() || key.meta_key() || key.ctrl_key() {
            return;
        }
        let by = match key.key().as_str() {
            "ArrowDown" => 1,
            "ArrowUp" => -1,
            _ => return,
        };
        key.prevent_default();
        let picked = self.pulls.picked.get_untracked();
        let next = |rows: &Vec<rows::Row>| rows::beside(rows, picked, by);
        let Some(next) = self.pulls.rows.with_untracked(next) else {
            return;
        };
        self.pick_pull(next);
        if let Some(thing) = self.thing() {
            focus::to_field(self.area.world, thing, field(next));
        }
    }
}

/// Why the list isn't newer, and what somebody can do about it.
#[component]
fn Trouble(work: Work) -> impl IntoView {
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

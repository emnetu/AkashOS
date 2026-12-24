//! The pull requests of a project, at its head: how many places are taken, a row for each, and
//! below them what waits for a place. One of the rows is chosen, and stands beside them.

use akash_proto::{GitHubTrouble, GitHubWhy, PullRequests};
use leptos::prelude::*;
use web_sys::{KeyboardEvent, MouseEvent};

use super::{
    Pulls, ROWS,
    acts_view::counts_once,
    rows::{self, Which},
    says::{self, Told},
    trouble::Trouble,
};
use crate::{
    canvas::cards::format::Clock,
    world::{
        focus,
        icon::Sign,
        work::{back, state::Work},
    },
};

/// So many rows show before the rest is counted, and so many of those that wait.
const MOST: usize = 8;
const WAITING: usize = 4;

/// Whether this place has something to say about pull requests. A project that isn't on
/// GitHub never has.
pub fn tells(list: Option<&PullRequests>) -> bool {
    list.is_some_and(|list| {
        let is_wanted = |trouble: &GitHubTrouble| trouble.why != GitHubWhy::NoRemote;
        let has_none = list.mine.is_empty() && list.to_review.is_empty() && list.next.is_empty();
        !has_none || list.trouble.as_ref().is_some_and(is_wanted)
    })
}

#[component]
pub fn Places(work: Work) -> impl IntoView {
    let pulls = work.pulls;
    let clock = move || back::clock(work.area.world);
    let told = move |says: fn(&PullRequests) -> String| {
        move || pulls.now.with(|now| now.as_ref().map(says))
    };
    let source = move || {
        let is_sample = work.area.world.sample_day.get().is_some();
        let says = |now: &PullRequests| says::source(now, is_sample, &clock());
        pulls.now.with(|now| now.as_ref().map(says))
    };
    let of = move |is_wanted: fn(&Which) -> bool| {
        Memo::new(move |_| {
            let all = pulls.choices().into_iter();
            all.filter(is_wanted).collect::<Vec<_>>()
        })
    };
    let open = of(|which| matches!(which, Which::Pull(_)));
    let waiting = of(|which| matches!(which, Which::Next(_)));
    view! {
        <section
            class="w-work-pulls"
            aria-label="Pull requests"
            data-field=ROWS
            tabindex="-1"
            on:keydown=move |key| work.walk_rows(&key)
        >
            <Show when=move || pulls.which.with(Option::is_some)>
                <header>
                    <small>{source}</small>
                    <h3>{told(says::title)}</h3>
                </header>
                <Rows work all=open most=MOST />
                <Show when=move || waiting.with(|waiting| !waiting.is_empty())>
                    <h4>{move || if work.area.world.sample_day.get().is_some() {
                        Some("Waiting for a place".to_owned())
                    } else {
                        told(|list| says::waiting(list).to_owned())()
                    }}</h4>
                    <Rows work all=waiting most=WAITING />
                </Show>
            </Show>
            <Trouble work />
        </section>
    }
}

#[component]
fn Rows(work: Work, all: Memo<Vec<Which>>, most: usize) -> impl IntoView {
    let is_whole = RwSignal::new(false);
    let shown = Memo::new(move |_| {
        let mut shown = all.get();
        let chosen = work.pulls.which.get();
        let is_it = |which: &Which| chosen.as_ref() == Some(which);
        let is_hidden = shown.iter().skip(most - 1).any(is_it);
        if shown.len() > most && !is_whole.get() && !is_hidden {
            shown.truncate(most - 1);
        }
        shown
    });
    let left = Memo::new(move |_| all.with(Vec::len) - shown.with(Vec::len));
    view! {
        <ul>
            <For each=move || shown.get() key=Which::clone let:which>
                <li><One work which /></li>
            </For>
        </ul>
        <Show when=move || { left.get() > 0 }>
            <button class="link w-work-more" on:click=move |_| is_whole.set(true)>
                {move || format!("{} more", left.get())}
            </button>
        </Show>
    }
}

/// What it is called, how it stands, and who made it. The rest is beside the rows.
#[component]
fn One(work: Work, which: Which) -> impl IntoView {
    let (pulls, world) = (work.pulls, work.area.world);
    let field = field(&which);
    let id = |what: &str| format!("w-work-{what}-{}-{field}", work.place.key);
    let (title, line) = (id("title"), id("line"));
    let about = format!("{title} {line}");
    let which = StoredValue::new(which);
    let told = Memo::new(move |_| which.with_value(|which| pulls.told(which, &back::clock(world))));
    let is_chosen = Memo::new(move |_| {
        which.with_value(|which| pulls.which.with(|chosen| chosen.as_ref() == Some(which)))
    });
    let says = move |part: fn(&Told) -> String| {
        move || told.with(|told| told.as_ref().map(part).unwrap_or_default())
    };
    let sign = Memo::new(move |_| told.with(|told| Some(told.as_ref()?.sign)));
    let number = Memo::new(move |_| told.with(|told| told.as_ref()?.number));
    let is_needed = move || told.with(|told| told.as_ref().is_some_and(Told::needs_them));
    let at = move || {
        let at = told.with(|told| told.as_ref().map(|told| told.at.clone()));
        at.filter(|at| !at.is_empty()).map(|at| format!(", {at}"))
    };
    let press = move |event: MouseEvent| {
        if event.detail() < 2 {
            work.press_row(which.get_value());
        }
    };
    view! {
        <button
            class="w-work-pull"
            aria-label=says(|told| told.name.clone())
            aria-describedby=about
            aria-current=move || is_chosen.get().then_some("true")
            data-first=move || is_chosen.get().then_some("")
            data-field=field.clone()
            data-needs=move || is_needed().then_some("")
            on:click=press
        >
            {move || sign.get().map(|icon| view! { <Sign icon /> })}
            <span id=title>
                {move || {
                    let number = number.get();
                    number.map(|number| view! { <data value=number.to_string()>{number}</data> " " })
                }}
                <b><bdi>{says(|told| told.title.clone())}</bdi></b>
            </span>
            <span id=line>{says(|told| told.line.clone())}</span>
            <small><bdi>{says(|told| told.maker.clone())}</bdi> {at}</small>
        </button>
    }
}

/// What the focus finds a row by.
pub fn field(which: &Which) -> String {
    match which {
        Which::Pull(number) => format!("pull-{number}"),
        Which::Next(run) => format!("next-{}", run.0),
    }
}

impl Pulls {
    /// Every row there is, from the top.
    pub fn choices(&self) -> Vec<Which> {
        self.now.with(|now| {
            let next = now.as_ref().map(|now| now.next.as_slice());
            self.rows
                .with(|rows| rows::all(rows, next.unwrap_or_default()))
        })
    }

    fn told(&self, which: &Which, clock: &Clock) -> Option<Told> {
        self.now.with(|now| {
            let now = now.as_ref()?;
            let number = match which {
                Which::Pull(number) => *number,
                Which::Next(run) => {
                    let next = now.next.iter().find(|next| next.run.run_id == *run)?;
                    return Some(says::told_next(next, clock));
                }
            };
            let did = self.did(number);
            self.rows.with(|rows| {
                let row = rows.iter().find(|row| row.pull.number == number)?;
                Some(says::told(row, did.as_ref(), &now.merges, clock))
            })
        })
    }
}

impl Work {
    /// The first press shows it beside the rows, and one on what shows there goes closer.
    fn press_row(&self, which: Which) {
        let is_beside = self.pulls.which.get_untracked().as_ref() == Some(&which);
        let closer = |row: &Option<rows::Row>| {
            let row = row.as_ref()?;
            (!row.is_gone && self.pulls.can_show_lines(&row.pull)).then_some(row.pull.number)
        };
        let day = self.area.world.sample_day.get_untracked().is_some();
        match self.pulls.chosen.with_untracked(closer) {
            Some(number) if !day && is_beside && self.has_room_beside() => self.open_lines(number),
            _ => self.show_pull(which),
        }
    }

    /// Up and down choose. The other half follows in the same moment, and nothing else does.
    fn walk_rows(&self, key: &KeyboardEvent) {
        counts_once(key);
        if key.alt_key() || key.shift_key() || key.meta_key() || key.ctrl_key() {
            return;
        }
        let by = match key.key().as_str() {
            "ArrowDown" => 1,
            "ArrowUp" => -1,
            _ => return,
        };
        key.prevent_default();
        let all = untrack(|| self.pulls.choices());
        let chosen = self.pulls.which.get_untracked();
        let Some(next) = chosen.and_then(|chosen| rows::beside(&all, &chosen, by)) else {
            return;
        };
        let field = field(&next);
        self.pick_pull(next);
        if let Some(thing) = self.thing() {
            focus::to_field(self.area.world, thing, field);
        }
    }
}

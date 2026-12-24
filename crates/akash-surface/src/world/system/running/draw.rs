//! How the page about the computer is drawn: a line for each, and at one of them what
//! someone can do about it.

use akash_proto::MachineOwner;
use leptos::prelude::*;
use web_sys::MouseEvent;

use super::{CALM, Page, Way, lines::Line};
use crate::{
    canvas::cards::format::Clock,
    world::{
        keys::Keys,
        system::load::{
            self, Group, Load, News,
            words::{self, Computer},
        },
    },
};

impl Page {
    pub fn list(self) -> impl IntoView {
        let lines = self.lines;
        let lead = Memo::new(move |_| load::lead(&self.machine.measured()));
        // What was above the lines when they came stays there, so that they never jump.
        let above = move || {
            let line = move || lead.get().unwrap_or_else(|| "\u{a0}".into());
            let line = move || view! { <p class="w-system-note">{line}</p> };
            lines.has_lead.get().then(line)
        };
        let group = move |group: Group| {
            view! {
                <div role="rowgroup" aria-label=group.title()>
                    <h4 aria-hidden="true">{group.title()}</h4>
                    <For
                        each=move || lines.of_group(group)
                        key=Line::id
                        children=move |line| self.line(line)
                    />
                </div>
            }
        };
        view! {
            {above}
            <div
                class="w-system-lines"
                role="grid"
                aria-label=words::TITLE
                aria-activedescendant=move || lines.at.with(|at| at.as_ref().map(Line::id))
                tabindex="0"
                data-first
                node_ref=self.list
            >
                <For each=move || lines.groups() key=|group| *group children=group />
            </div>
            <p class="w-system-note w-system-quiet">{Computer::here().outside()}</p>
        }
    }

    fn line(self, line: Line) -> impl IntoView {
        let at = self.lines.at;
        let own = line.clone();
        let is_at = Memo::new(move |_| at.with(|at| at.as_ref() == Some(&own)));
        let id = line.id();
        let inside = match line.clone() {
            Line::Of(owner) => self.one(owner, is_at).into_any(),
            Line::Little => self.little(is_at).into_any(),
        };
        view! {
            <div
                class="w-system-change w-system-load"
                id=id
                role="row"
                aria-selected=move || is_at.get().to_string()
                on:mousedown=move |event| self.take(&event)
                on:click=move |_| {
                    if !is_at.get_untracked() {
                        at.set(Some(line.clone()));
                    }
                }
            >
                {inside}
            </div>
        }
    }

    /// Those that use almost nothing, together in one line.
    fn little(self, is_at: Memo<bool>) -> impl IntoView {
        let away = self.lines.away;
        let show = move || {
            view! {
                <div class="w-system-answers">
                    <button class="primary" tabindex="-1" on:click=move |_| self.enter()>
                        "Show them "
                        <Keys of="Enter" />
                    </button>
                </div>
            }
        };
        view! {
            <span role="gridcell"></span>
            <div role="gridcell" class="w-system-rest">
                {move || format!("{} more use almost nothing.", away.get())}
                {move || is_at.get().then(show)}
            </div>
        }
    }

    fn one(self, owner: MachineOwner, is_at: Memo<bool>) -> impl IntoView {
        let owner = StoredValue::new(owner);
        let load = Memo::new(move |_| owner.with_value(|owner| self.machine.load(owner)));
        // Only a terminal that was closed has a line without a load, and it uses nothing.
        let share = move || Some(words::share(load.get()?.share));
        let size = move || Some(words::size(load.get()?.memory));
        let name = move || {
            owner.with_value(|owner| words::listed(owner, self.machine.who(self.world, owner)))
        };
        let shell = self.world.shell;
        let clock = Clock {
            now_ms: shell.now_ms.get_untracked(),
            offset_min: shell.offset_min,
        };
        let news = Memo::new(move |_| owner.with_value(|owner| self.machine.news(owner)));
        let has_more = Memo::new(move |_| is_at.get() || news.with(Option::is_some));
        let more = move || {
            let told = move || news.get().map(|news| quiet(words::news(news, &clock)));
            view! {
                <div role="gridcell" class="w-system-rest">
                    <div role="status">{told}</div>
                    {move || is_at.get().then(|| self.beside(owner, load, news))}
                </div>
            }
        };
        view! {
            <span role="gridcell">{share}</span>
            <span role="gridcell">{name}</span>
            <span role="gridcell">{size}</span>
            {move || has_more.get().then(more)}
        }
    }

    /// What someone reads and can do at the line they are at.
    fn beside(
        self,
        owner: StoredValue<MachineOwner>,
        load: Memo<Option<Load>>,
        news: Memo<Option<News>>,
    ) -> impl IntoView {
        // A share that moves around one percent must not make the button come and go.
        let calm = Memo::new(move |before: Option<&usize>| {
            let load = owner.with_value(|owner| self.machine.load(owner));
            match load.is_some_and(|load| load.is_little()) {
                true => before.map_or(CALM, |before| CALM.min(before + 1)),
                false => 0,
            }
        });
        let way = Memo::new(move |_| {
            let is_terminal = |owner: &MachineOwner| matches!(owner, MachineOwner::Terminal { .. });
            if super::super::sample_or_loading(self.world) || !owner.with_value(is_terminal) {
                return None;
            }
            match news.get() {
                None => (calm.get() < CALM).then_some(Way::Stop),
                Some(news) => news.is_ignored().then_some(Way::Close),
            }
        });
        let main = Memo::new(move |_| {
            let main = owner.with_value(|owner| self.main(owner));
            main.map(|(label, _)| label)
        });
        let is_unknown = move || {
            let load = load.get();
            load.is_some_and(|load| load.share.is_none() && load.memory.is_none())
        };
        let is_ours = owner.with_value(|owner| *owner == MachineOwner::AkashOs);
        let go = move |label| {
            view! {
                <button class="primary" tabindex="-1" on:click=move |_| self.enter()>
                    {label}
                    " "
                    <Keys of="Enter" />
                </button>
            }
        };
        let act = move |way: Way| {
            let label = match way {
                Way::Stop => "Stop it, like Ctrl C",
                Way::Close => "Close this terminal",
            };
            // The second half of a double click was meant for what stood there before.
            let act = move |event: MouseEvent| {
                if event.detail() < 2 {
                    owner.with_value(|owner| self.act(owner, way));
                }
            };
            view! {
                <button class="secondary" on:click=act>
                    {label}
                </button>
            }
        };
        let buttons = move || {
            let is_any = main.get().is_some() || way.get().is_some();
            is_any.then(|| {
                view! {
                    <div class="w-system-answers">
                        {move || main.get().map(go)} {move || way.get().map(act)}
                    </div>
                }
            })
        };
        let ours = "Everything here runs through it, so it can't be stopped from here.";
        let ends = "Everything that runs in it ends.";
        view! {
            {move || is_unknown().then(|| quiet(words::NOT_MEASURED.into()))}
            {is_ours.then(|| quiet(ours.into()))}
            {buttons}
            {move || (way.get() == Some(Way::Close)).then(|| quiet(ends.into()))}
        }
    }
}

fn quiet(text: String) -> impl IntoView {
    view! { <p class="w-system-quiet">{text}</p> }
}

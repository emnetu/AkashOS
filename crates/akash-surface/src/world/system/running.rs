//! What is using the computer, as a page beside the work: who takes how much of it, and what
//! someone can do about the one they are at.

mod asked;
mod draw;
mod lines;

use akash_proto::{Deed, MachineOwner, SettingName};
use leptos::{
    html,
    prelude::*,
    task::{spawn_local, tick},
};
use web_sys::{FocusOptions, KeyboardEvent, MouseEvent};

use super::{
    Body, ahead,
    load::{
        News,
        words::{self, Computer},
    },
    machine::{Machine, Now, PAGE},
    page,
};
use crate::world::{
    areas,
    state::{Thing, World},
};
pub use asked::offers;
use lines::{Line, Lines};

/// How many lines a page key goes.
const LEAP: isize = 10;
/// What has used almost nothing for so many readings needs no way to stop it.
const CALM: usize = 5;

/// Opens the page beside where someone is, at what is to blame.
pub fn open(world: World) {
    Lines::of(world).begin();
    page::open(world, PAGE, words::TITLE, "", Body::Running);
}

#[derive(Clone, Copy)]
struct Page {
    world: World,
    machine: Machine,
    lines: Lines,
    list: NodeRef<html::Div>,
}

/// What can be done about a terminal, beside going there.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    Stop,
    Close,
}

impl Page {
    fn press(self, event: &KeyboardEvent) {
        if event.ctrl_key() || event.alt_key() || event.meta_key() || event.shift_key() {
            return;
        }
        match event.key().as_str() {
            "ArrowUp" => self.lines.turn(-1),
            "ArrowDown" => self.lines.turn(1),
            "PageUp" => self.lines.turn(-LEAP),
            "PageDown" => self.lines.turn(LEAP),
            "Home" => self.lines.turn(isize::MIN),
            "End" => self.lines.turn(isize::MAX),
            "Enter" | " " if page::is_at_button(event) => return,
            "Enter" if !event.repeat() => self.enter(),
            // A space would begin a question.
            "Enter" | " " => {}
            _ => return,
        }
        event.prevent_default();
    }

    /// What `Enter` does at someone's line.
    fn main(self, owner: &MachineOwner) -> Option<(&'static str, Deed)> {
        if super::sample_or_loading(self.world) {
            return None;
        }
        match owner {
            MachineOwner::Terminal { session_id } => {
                if let Some(News::Closed { .. }) = self.machine.news(owner) {
                    return None;
                }
                let session = session_id.clone();
                let show = Deed::ShowTerminal { session };
                if areas::missing(&show).is_none() {
                    return Some(("Go there", show));
                }
                self.world.at.track();
                let here = self.world.here().map(|place| place.key);
                let place = self.machine.place(self.world, owner);
                let place = place.filter(|place| Some(place.key) != here)?;
                let place = place.id.get_value();
                Some(("Go there", Deed::Go { place }))
            }
            MachineOwner::Provider { .. } => {
                let about = Some(SettingName::Provider);
                Some(("Change who answers", Deed::ShowSettings { about }))
            }
            _ => None,
        }
    }

    /// Does what the button says that shows `Enter`.
    fn enter(self) {
        match self.lines.current() {
            Some(Line::Little) => self.lines.show_all(),
            Some(Line::Of(owner)) => {
                let Some((_, deed)) = untrack(|| self.main(&owner)) else {
                    return;
                };
                if let MachineOwner::Terminal { .. } = owner {
                    page::close(self.world, PAGE);
                }
                self.world.run(deed);
            }
            None => {}
        }
    }

    fn act(self, owner: &MachineOwner, way: Way) {
        match way {
            Way::Stop => self.machine.stop(self.world, owner),
            Way::Close => self.machine.close(self.world, owner),
        }
        // The button goes once the terminal has heard.
        self.hold();
    }

    /// The caret stays in the list, whatever is pressed in it.
    fn hold(self) {
        if let Some(list) = self.list.get_untracked() {
            let stay = FocusOptions::new();
            stay.set_prevent_scroll(true);
            let _ = list.focus_with_options(&stay);
        }
    }

    fn take(self, event: &MouseEvent) {
        event.prevent_default();
        self.hold();
    }
}

pub fn draw(world: World, thing: Thing) -> AnyView {
    let machine = Machine::of(world);
    let lines = Lines::of(world);
    let page = Page {
        world,
        machine,
        lines,
        list: NodeRef::new(),
    };
    Effect::new(move |_| lines.follow());
    let is_measured = Memo::new(move |_| {
        machine.now.with(|now| match now {
            Now::Unheard => None,
            Now::Blind => Some(false),
            Now::Measured(_) => Some(true),
        })
    });
    let is_late = ahead::late(move || is_measured.get().is_none());
    // There may be nothing to be at before the first reading.
    Effect::new(move |before: Option<_>| {
        let now = is_measured.get();
        if before.is_some_and(|before| before != now) {
            page::refocus(world, thing);
        }
        now
    });
    Effect::new(move |_| {
        lines.at.track();
        lines.groups();
        spawn_local(async move {
            tick().await;
            page::reveal(page.list);
            // A line that goes takes the caret with it if that was at one of its buttons.
            let at = document().active_element();
            if at.is_none_or(|at| at.tag_name() == "BODY") {
                page::refocus(world, thing);
            }
        });
    });
    view! {
        <div class="w-system-running" on:keydown=move |event| page.press(&event)>
            {move || match is_measured.get() {
                Some(true) => page.list().into_any(),
                Some(false) => note(Computer::here().blind()).into_any(),
                None => is_late.get().then(|| note("Looking…")).into_any(),
            }}
        </div>
    }
    .into_any()
}

fn note(text: &'static str) -> impl IntoView {
    view! {
        <p class="w-system-note" role="status">
            {text}
        </p>
    }
}

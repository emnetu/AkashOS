//! The settings as a page of sentences beside the work.
//!
//! One sentence is open and shows what it can be. The page covers nothing, because what is
//! chosen here shows at once in everything around it.

use akash_proto::{Deed, Setting, SettingName, WhyNot};
use leptos::{
    prelude::*,
    task::{spawn_local, tick},
};
use web_sys::KeyboardEvent;

use super::{
    Body, row,
    saving::Saving,
    sentences::{self, GROUPS, is_number, step},
};
use crate::world::{
    areas, focus,
    state::{New, Thing, World},
};

const ID: &str = "settings";
const CODE: &str = ":is(.source, .terminal, .hunk, .w-code, .w-log)";

#[derive(Clone, Copy)]
pub struct Page {
    pub world: World,
    pub saving: Saving,
    thing: Thing,
    /// The sentence that shows what it can be.
    pub at: RwSignal<SettingName>,
    /// The first digit of a number somebody is typing.
    pub digit: RwSignal<Option<u8>>,
}

/// Which sentence is open, also while the page is not.
#[derive(Clone, Copy)]
struct Open(RwSignal<SettingName>);

impl Open {
    fn of(world: World) -> Self {
        world.lasting(|| {
            use_context().unwrap_or_else(|| {
                let open = Self(RwSignal::new(SettingName::Appearance));
                provide_context(open);
                open
            })
        })
    }
}

/// Opens the page beside where someone is, at this sentence or at the one about what they
/// see there.
pub fn open(world: World, about: Option<SettingName>) {
    if let Some(what) = about.and_then(sentences::missing) {
        return world.run(Deed::NotPossible {
            what: what.into(),
            why: WhyNot::Yet,
        });
    }
    let about = about.unwrap_or_else(|| match is_at_code(world) {
        true => SettingName::CodeSize,
        false => SettingName::Appearance,
    });
    let here = world.here().map(|place| place.key);
    if let Some(elsewhere) = find(world).filter(|thing| thing.place != here) {
        world.close(elsewhere);
    }
    Saving::of(world).leave();
    Open::of(world).0.set(about);
    let new = New {
        id: ID.into(),
        title: "Settings".into(),
        line: "Everything you can change".into(),
        body: areas::Body::System(Body::Settings),
    };
    refocus(world, world.open(new, None));
}

/// The key that shows the page closes it again.
pub fn turn(world: World) {
    let at = world.at.get_untracked().thing;
    match find(world).filter(|thing| at == Some(thing.key)) {
        Some(thing) => world.close(thing),
        None => open(world, None),
    }
}

fn find(world: World) -> Option<Thing> {
    let is_it = |thing: &&Thing| thing.id.with_value(|id| id == ID);
    world
        .loose
        .with_untracked(|loose| loose.iter().find(is_it).copied())
}

/// Whether what someone is at shows code.
pub fn is_at_code(world: World) -> bool {
    world.at.get_untracked().thing.is_some_and(|key| {
        let code = document().query_selector(&format!("#thing-{key} {CODE}"));
        code.is_ok_and(|code| code.is_some())
    })
}

/// The caret goes to what is open now, once that is drawn.
fn refocus(world: World, thing: Thing) {
    spawn_local(async move {
        tick().await;
        if world.at.get_untracked().thing == Some(thing.key) && !world.asking.is_open() {
            thing.last.set_value(None);
            focus::into(world, thing);
        }
    });
}

impl Page {
    /// Opens this sentence. What is changed there is a change of its own.
    pub fn go(self, name: SettingName) {
        self.digit.set(None);
        if self.at.get_untracked() != name {
            self.saving.leave();
            self.at.set(name);
        }
        refocus(self.world, self.thing);
    }

    pub fn change(self, to: Setting) {
        self.digit.set(None);
        self.saving.change(to);
    }

    /// The same from something that is gone afterwards. The caret goes to the value.
    pub fn change_and_go(self, to: Setting) {
        self.change(to);
        refocus(self.world, self.thing);
    }

    /// One further or back.
    pub fn turn(self, by: isize) {
        let name = self.at.get_untracked();
        let settings = self.world.shell.settings;
        let now = settings.with_untracked(|settings| settings.get(name));
        self.change_and_go(step(&now, by));
    }

    fn write(self, digit: u8) {
        let Some(first) = self.digit.get_untracked() else {
            return self.digit.set(Some(digit));
        };
        let name = self.at.get_untracked();
        let size = first * 10 + digit;
        let to = match name {
            SettingName::TextSize => Setting::TextSize(size),
            _ => Setting::CodeSize(size),
        };
        if to.usable() {
            self.change(to);
        } else {
            self.digit.set(None);
            self.world.trouble(sentences::range(name));
        }
    }

    /// The keys at one sentence. What isn't taken here goes to the world.
    pub fn press(self, name: SettingName, event: &KeyboardEvent) {
        if event.ctrl_key() || event.alt_key() || event.meta_key() || event.is_composing() {
            return;
        }
        let all: Vec<_> = sentences::all().collect();
        let at = all.iter().position(|other| *other == name);
        let at = at.unwrap_or_default();
        let is_open = self.at.get_untracked() == name;
        let is_number = is_open && is_number(name);
        let key = event.key();
        match key.as_str() {
            "ArrowUp" => self.go(all[at.saturating_sub(1)]),
            "ArrowDown" => self.go(all[(at + 1).min(all.len() - 1)]),
            "Home" => self.go(all[0]),
            "End" => self.go(all[all.len() - 1]),
            "ArrowLeft" if is_open => self.turn(-1),
            "ArrowRight" if is_open => self.turn(1),
            "-" if is_number => self.turn(-1),
            "+" | "=" if is_number => self.turn(1),
            digit if is_number && digit.parse::<u8>().is_ok() => {
                self.write(digit.parse().unwrap_or_default());
            }
            // The key that opened the page may still be held down.
            "Enter" if is_value(event) => {
                if !event.repeat() {
                    self.world.close(self.thing);
                }
            }
            _ => return,
        }
        event.prevent_default();
    }
}

/// Whether the caret is at the value itself, and not at a button beside it.
fn is_value(event: &KeyboardEvent) -> bool {
    event_target::<web_sys::Element>(event)
        .matches("[role=radio], [role=spinbutton]")
        .unwrap_or_default()
}

pub fn draw(world: World, thing: Thing) -> AnyView {
    let page = Page {
        world,
        saving: Saving::of(world),
        thing,
        at: Open::of(world).0,
        digit: RwSignal::new(None),
    };
    on_cleanup(move || page.saving.leave());
    let group = |(heading, names): &(&'static str, &'static [SettingName])| {
        let sentences = names.iter().map(|name| row::draw(page, *name));
        view! {
            <section class="w-system-group" aria-label=*heading>
                <h4>{*heading}</h4>
                {sentences.collect_view()}
            </section>
        }
    };
    view! { <div class="w-system-page">{GROUPS.iter().map(group).collect_view()}</div> }.into_any()
}

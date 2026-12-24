//! AkashOS itself: settings, connections, the first start, the machine, and recovery.
//!
//! The settings are sentences. What someone asks for ([asked]) and what they choose on the
//! page ([settings]) are changed and saved in one place ([saving]).

mod ahead;
mod asked;
mod back;
mod bin;
mod changes;
pub(super) mod connect;
mod deletion;
mod earlier;
mod effect;
mod list;
mod load;
mod machine;
mod missing;
mod page;
mod past;
mod recall;
mod row;
mod running;
mod saving;
mod sentences;
mod settings;
mod undo;
mod versions;

use std::collections::HashMap;

use akash_proto::{
    Deed, ItemId, MachineQuestion, Offer, PastChange, ProviderId, RestoreProject, Setting,
    SettingName,
};
use akash_space::Size;
use leptos::prelude::*;

use super::{
    areas::{Pressed, Words},
    icon::{Icon, Sign},
    keys::{self, Keys},
    state::{Thing, World},
    stream::{StreamEvent, StreamRequest},
};
use back::Back;
use bin::Bin;
pub use deletion::Deletion;
use machine::Machine;
use saving::Saving;
pub use settings::is_at_code;
use undo::Which;
use versions::Versions;

const NO_VERSIONS: &str = "Earlier versions aren’t available in the sample day.";
const NO_CONNECTIONS: &str = "Connections are off in the sample day.";

// Until the first world arrives, a missing sample flag does not mean a live project.
// The static fixture has separate controls and never sets this flag.
fn sample_or_loading(world: World) -> bool {
    !world.ready.get() || world.sample_day.get().is_some()
}

fn sample_or_loading_now(world: World) -> bool {
    !world.ready.get_untracked() || world.sample_day.get_untracked().is_some()
}

fn unavailable(deed: &Deed) -> Option<&'static str> {
    match deed {
        Deed::ShowVersions { .. } | Deed::KeepVersion { .. } | Deed::GoBack { .. } => {
            Some(NO_VERSIONS)
        }
        Deed::Connect { .. }
        | Deed::Disconnect { .. }
        | Deed::ShowSettings {
            about: Some(SettingName::Provider),
        }
        | Deed::Set {
            to: Setting::Provider(_),
            ..
        } => Some(NO_CONNECTIONS),
        _ => None,
    }
}

#[derive(Clone)]
pub enum Body {
    Settings,
    Changes,
    Running,
    Connect(ProviderId),
}

impl Body {
    pub fn size(&self) -> Size {
        match *self {
            Self::Settings | Self::Running => Size { w: 440.0, h: 0.0 },
            Self::Changes => Size { w: 440.0, h: 560.0 },
            Self::Connect(_) => Size { w: 410.0, h: 0.0 },
        }
    }

    pub fn draw(self, world: World, thing: Thing) -> AnyView {
        match self {
            Self::Settings => settings::draw(world, thing),
            Self::Changes => changes::draw(world, thing),
            Self::Running => running::draw(world, thing),
            Self::Connect(id) => connect::draw(world, id),
        }
    }
}

/// Carries out what belongs here, and gives back what doesn't.
pub fn run(world: World, deed: Deed) -> Option<Deed> {
    // A button or the way back beside a receipt can outlast the day it came from.
    if sample_or_loading_now(world)
        && let Some(reason) = unavailable(&deed)
    {
        world.trouble(reason);
        return None;
    }
    match deed {
        Deed::Set { to, .. } => Saving::of(world).wish(to),
        Deed::ShowSettings { about } => settings::open(world, about),
        Deed::ShowHistory => changes::open(world, false),
        Deed::ShowBin => changes::open(world, true),
        Deed::ShowMachine {
            about: MachineQuestion::WhySlow | MachineQuestion::Processor | MachineQuestion::Memory,
        } => running::open(world),
        Deed::Connect { provider } => connect::open(world, provider),
        Deed::Disconnect { provider } => connect::remove(world, provider),
        // Which one is the newest is only certain once a project is back.
        Deed::Undo { change: None } if Back::of(world).is_going() => {}
        Deed::Undo { change } => {
            Saving::of(world).undo(change.map_or(Which::Newest, Which::Change));
        }
        Deed::Delete { id } => Saving::of(world).delete(id),
        Deed::BringBack { id } => Saving::of(world).undo(Which::Deletion(id)),
        Deed::ShowVersions { project, at } => changes::show(world, &project, at),
        Deed::GoBack {
            project: project_id,
            to,
            scope,
            seen,
        } => {
            let wish = RestoreProject {
                project_id,
                to,
                scope,
                seen,
            };
            Back::of(world).go(world, wish);
        }
        Deed::KeepVersion { project } => Back::of(world).keep(world, project),
        deed => return Some(deed),
    }
    None
}

/// A key press cannot pick an older target while a write is still being confirmed.
pub fn is_changing(world: World) -> bool {
    Back::of(world).is_going() || connect::is_changing(world) || Saving::of(world).is_writing()
}

/// Whether there is anything here that this could be about. The service still offers other
/// colours, and the new look has none.
pub fn knows(deed: &Deed) -> bool {
    let about = match deed {
        Deed::Set { to, .. } => Some(to.name()),
        Deed::ShowSettings { about } => *about,
        _ => None,
    };
    about.and_then(sentences::missing).is_none()
}

/// What is in the bin, each item with the change that deleted it, for whoever shows one.
/// `bin_until_ms` of the change is how long it is kept.
pub fn gone(world: World) -> ReadSignal<HashMap<ItemId, PastChange>> {
    let bin = Bin::of(world);
    if bin.is_new() {
        Saving::of(world).look_in_bin();
    }
    bin.items.read_only()
}

pub fn wants(world: World, request: &mut StreamRequest) {
    request.checkpoints = !world.sample && !sample_or_loading_now(world);
}

pub fn hears(world: World, event: &StreamEvent) {
    match event {
        StreamEvent::Checkpoints { works, trouble } if !sample_or_loading_now(world) => {
            Versions::of(world).hears(works, trouble)
        }
        StreamEvent::Machine { reading } => Machine::of(world).hears(world, reading),
        _ => {}
    }
}

/// The keys that work anywhere, for the page about keys: `("Ctrl P", "Find a file")`.
pub const KEYS: &[(&str, &str)] = &[
    ("Ctrl ,", "Settings, and back"),
    (
        "Ctrl H",
        "Earlier versions here, then what changed, and back",
    ),
    ("Ctrl Shift Z", "Bring back what was undone"),
];

/// Whether this area took the key.
pub fn press(world: World, key: &Pressed) -> bool {
    let act: fn(World) = if key.is("Ctrl ,") {
        settings::turn
    } else if key.is("Ctrl H") {
        changes::turn
    } else if !key.writing && key.is("Ctrl Shift Z") {
        |world| Saving::of(world).undo(Which::Undone)
    } else {
        return false;
    };
    // Held down, it would open and close a page, or bring back everything there is.
    if !key.event.repeat() {
        act(world);
    }
    true
}

/// What can be done here and fits the words, for the asking field.
pub fn offers(world: World, words: &Words) -> Vec<Offer> {
    let at_code = settings::is_at_code(world);
    let last = Saving::of(world).last_number();
    let now = world.shell.settings.get();
    let providers = world.shell.providers.get();
    let local = sample_or_loading(world);
    asked::asked(&words.text, &now, at_code, last)
        .into_iter()
        .map(|meant| asked::offer(meant, &now, &providers))
        .chain(recall::offers(world, words))
        .chain(missing::offers(world, words))
        .chain(running::offers(world, words))
        .chain(connect::offers(words, &providers))
        .filter(|offer| !local || unavailable(&offer.deed).is_none())
        .map(|mut offer| {
            if local && matches!(offer.deed, Deed::ShowSettings { about: None }) {
                offer.effect = "What you see, code and memory".into();
            }
            offer
        })
        .collect()
}

#[component]
pub fn Rail() -> impl IntoView {}

#[component]
pub fn Foot() -> impl IntoView {
    World::expect().sample.then(|| {
        view! {
            <a class="link" href="#next">"Leave samples"</a>
        }
    })
}

#[component]
pub fn Load() -> impl IntoView {
    let world = World::expect();
    recall::watch(world);
    missing::watch(world);
    connect::follow(world);
    // The stream reads its subscriptions untracked. Replace the subscription only
    // when crossing between ordinary projects and a sample day, not on first load.
    Effect::new(move |was: Option<Option<bool>>| {
        if !world.ready.get() {
            return None;
        }
        let sample = world.sample_day.get().is_some();
        if was.flatten().is_some_and(|before| before != sample) {
            if sample {
                Versions::of(world).leave_day();
                Saving::of(world).cancel_provider();
            }
            world.stream.listen_again();
        }
        Some(sample)
    });
    view! {
        <button
            class="w-system-open"
            aria-keyshortcuts=keys::spoken("Ctrl ,")
            on:click=move |_| settings::turn(world)
        >
            <Sign icon=Icon::Tune />
            "Settings "
            <Keys of="Ctrl ," />
        </button>
        <button
            class="w-system-open"
            aria-keyshortcuts=keys::spoken("Ctrl H")
            on:click=move |_| changes::turn(world)
        >
            <Sign icon=Icon::Clock />
            "What changed "
            <Keys of="Ctrl H" />
        </button>
    }
}

#[cfg(test)]
mod tests {
    use akash_proto::{CheckpointId, ProjectId, RestoreScope};

    use super::*;

    #[test]
    fn a_sample_day_blocks_even_a_previous_versions_way_back() {
        let project = ProjectId("orchard".into());
        let deeds = [
            Deed::ShowVersions {
                project: project.clone(),
                at: None,
            },
            Deed::KeepVersion {
                project: project.clone(),
            },
            Deed::GoBack {
                project,
                to: CheckpointId("earlier".into()),
                scope: RestoreScope::FilesAndHistory,
                seen: CheckpointId("later".into()),
            },
        ];
        for deed in deeds {
            assert_eq!(unavailable(&deed), Some(NO_VERSIONS));
        }
        assert_eq!(unavailable(&Deed::ShowHistory), None);
        assert_eq!(unavailable(&Deed::ShowBin), None);
    }

    #[test]
    fn the_sample_day_keeps_settings_except_for_connections() {
        let provider = ProviderId::Claude;
        for deed in [
            Deed::Connect { provider },
            Deed::Disconnect { provider },
            Deed::ShowSettings {
                about: Some(SettingName::Provider),
            },
            Deed::Set {
                to: Setting::Provider(Some(provider)),
                was: Setting::Provider(None),
            },
            Deed::Set {
                to: Setting::Provider(None),
                was: Setting::Provider(Some(provider)),
            },
        ] {
            assert_eq!(unavailable(&deed), Some(NO_CONNECTIONS));
        }
        assert_eq!(unavailable(&Deed::ShowSettings { about: None }), None);
        for name in sentences::all().filter(|name| *name != SettingName::Provider) {
            assert_eq!(unavailable(&Deed::ShowSettings { about: Some(name) }), None);
            let to = sentences::choices(name).remove(0);
            assert_eq!(
                unavailable(&Deed::Set {
                    was: to.clone(),
                    to
                }),
                None
            );
        }
    }
}

//! The work: files, terminals, changes and pages of a project.
//!
//! Every project has one thing that holds its code. Without an open file it shows what
//! changed and how to reach a file. [`state`] knows what is open and how to go back,
//! [`find`] searches from the asking field, and [`lines`] draws the text.

mod away;
mod back;
mod clash;
mod code;
pub(crate) mod diff;
mod draft;
mod find;
mod head;
mod hits;
mod kept;
mod last;
mod lines;
mod merge;
mod page;
mod patch;
mod query;
mod save;
mod selected;
mod service;
mod spot;
mod start;
mod state;
mod syntax;
mod text;
mod told;
mod typing;
mod unsaved;
mod wanted;

use akash_proto::{Deed, Offer, ProjectId, RunAbout};
use akash_space::Size;
use leptos::prelude::*;

use super::{
    areas::{self, Found, Pressed, Words},
    icon::{Icon, Sign},
    layout::{FRAME, Takes, table},
    state::{Key, New, Place, Thing, World},
    stream::{StreamEvent, StreamRequest},
};
use find::{FILE, FIND};
use query::Query;
use state::{Area, THING, TITLE};
use text::Target;
use unsaved::Unsaved;

#[derive(Clone)]
pub enum Body {
    /// The files of the project with this key.
    Code(Key),
    Page(page::Page),
}

impl Body {
    pub fn size(&self) -> Size {
        match self {
            Self::Code(_) => {
                let table = table(Takes::GUESS, 1);
                Size {
                    w: FRAME.w,
                    h: table.front - table.head,
                }
            }
            Self::Page(_) => page::SIZE,
        }
    }

    pub fn draw(self, world: World, thing: Thing) -> AnyView {
        match self {
            Self::Code(place) => {
                let work = world.place(place).map(|place| Area::of(world).work(place));
                work.map(|work| view! { <code::Code work /> }).into_any()
            }
            Self::Page(page) => page::draw(page, thing),
        }
    }
}

/// What stands in a project, the work itself first.
pub fn things_in(_world: World, place: Place) -> Vec<New> {
    if place.project.with_untracked(Option::is_none) {
        return Vec::new();
    }
    let code = New {
        id: THING.to_owned(),
        title: TITLE.to_owned(),
        line: "No files open".to_owned(),
        body: areas::Body::Work(Body::Code(place.key)),
    };
    vec![code]
}

/// Everything that was typed in any project and isn't saved. A file whose name looks private
/// isn't among it.
pub fn unsaved(world: World) -> Vec<Unsaved> {
    Area::of(world).unsaved()
}

/// The lines someone has selected in the code of this place, saved or not, for an agent that
/// is told about them. The error is a sentence that says why no agent can be.
pub fn selected(world: World, place: Place) -> Result<Option<RunAbout>, &'static str> {
    Area::of(world).work(place).selected()
}

/// What changed in a project and its latest commits, for the sheet with all of them.
pub fn brief(world: World, place: Place, room: Signal<usize>) -> Option<AnyView> {
    place.project.with_untracked(Option::is_some).then(|| {
        let work = Area::of(world).work(place);
        let alone = Signal::derive(move || {
            let is_project = |place: &&Place| !place.desk;
            world
                .places
                .with(|all| all.iter().filter(is_project).count() == 1)
        });
        view! { <start::Brief work room alone /> }.into_any()
    })
}

/// Whether that says all there is to say about a project nobody works in.
pub fn tells(world: World, place: Place) -> bool {
    place.project.with(Option::is_some) && Area::of(world).work(place).start.tells()
}

/// The ways to every file, in the line with the project's name. Below an open file they
/// stand with the code, and the ones here stay away.
pub fn ways(world: World, place: Place) -> Option<AnyView> {
    place.project.with(Option::is_some).then(|| {
        let work = Area::of(world).work(place);
        view! {
            <div class="w-ways" hidden=move || !work.is_empty()>
                <code::Ways work />
            </div>
        }
        .into_any()
    })
}

/// The way to any file from further away. In a project its heading says so itself.
pub fn find_file(world: World, place: Option<Place>) -> Option<AnyView> {
    let is_open = |place: &Place| place.project.with(Option::is_some);
    let any = match place {
        Some(place) => is_open(&place),
        None => world.places.with(|all| all.iter().any(is_open)),
    };
    (any && !world.sample).then(|| {
        let area = Area::of(world);
        let ask = move |_| match place {
            Some(place) => area.work(place).ask(FILE),
            None => area.ask(FILE),
        };
        view! {
            <button class="link" on:click=ask>
                <Sign icon=Icon::Folder />
                "Find a file "
                <kbd>"Ctrl P"</kbd>
            </button>
        }
        .into_any()
    })
}

/// Carries out what belongs here, and gives back what doesn't.
pub fn run(world: World, deed: Deed) -> Option<Deed> {
    let deed = page::run(world, deed)?;
    let area = Area::of(world);
    let work = |project: &ProjectId| {
        let place = world.place_of(project);
        if place.is_none() {
            world.trouble("That project isn't open in this window.");
        }
        place.map(|place| area.work(place))
    };
    match deed {
        Deed::OpenFile {
            project,
            path,
            line,
        } => {
            let target = line.map(|line| Target {
                line,
                column: None,
                length: 0,
            });
            if let Some(work) = work(&project) {
                work.open(&path, target);
            }
            None
        }
        Deed::Compare { project, path } => {
            if let Some(work) = work(&project) {
                work.compare(path);
            }
            None
        }
        Deed::Find { project, words } => {
            let words = match words.starts_with(FILE) || words.starts_with(FIND) {
                true => words,
                false => format!("{FIND}{words}"),
            };
            match project {
                Some(project) => {
                    if let Some(work) = work(&project) {
                        work.ask(&words);
                    }
                }
                None => area.ask(&words),
            }
            None
        }
        deed => Some(deed),
    }
}

pub fn wants(world: World, request: &mut StreamRequest) {
    Area::of(world).wants(request);
}

pub fn hears(world: World, event: &StreamEvent) {
    Area::of(world).hears(event);
}

/// The keys that work anywhere, for the page about keys.
pub const KEYS: &[(&str, &str)] = &[
    ("Ctrl P", "Find a file"),
    ("Ctrl Shift F", "Find in files"),
    ("Ctrl G", "Go to a line"),
    ("Ctrl S", "Save the file you are in"),
    ("F6  Shift F6", "Go through the open files"),
    ("Alt Up  Alt Down", "Go through files in a comparison"),
];

/// Whether this area took the key.
pub fn press(world: World, key: &Pressed) -> bool {
    let area = Area::of(world);
    let event = key.event;
    if key.ctrl("p") {
        area.ask(FILE);
    } else if key.ctrl_shift("f") {
        area.ask(FIND);
    } else if key.ctrl("g") {
        area.ask_line();
    } else if key.ctrl("s") {
        area.save();
    } else if event.key() == "F6" && !(event.ctrl_key() || event.alt_key() || event.meta_key()) {
        area.turn(if event.shift_key() { -1 } else { 1 });
    } else {
        return false;
    }
    true
}

/// The two searches, by the names of their lines.
const WAYS: [(&str, &str, &str); 2] = [
    ("Find a file", "Half its name is enough", FILE),
    ("Find in files", "Every line with the words", FIND),
];

/// What can be done here and fits the words, for the asking field.
pub fn offers(world: World, words: &Words) -> Vec<Offer> {
    // Whoever has said already what they look for isn't asked again. "Find a file" is no such
    // search, but the name of a line.
    let asked = world.asking.text.get();
    let asked = asked.trim_start().to_lowercase();
    let is_line = WAYS.iter().any(|(label, ..)| words.are(label));
    if !is_line && (asked.starts_with(FILE) || asked.starts_with(FIND)) {
        return Vec::new();
    }
    let Some(project) = Area::of(world).searched().and_then(|work| work.project()) else {
        return Vec::new();
    };
    let sought = match query::read(&words.text) {
        Query::Several => Some(words.text.clone()),
        Query::Words(one) if one.names => Some(one.text),
        _ => None,
    };
    let sought = sought.map(|text| Offer {
        label: format!("Find “{}” in files", shortened(&text)),
        effect: "Every line with exactly these words".into(),
        way_back: true,
        deed: Deed::Find {
            project: Some(project.clone()),
            words: format!("{FIND}{text}"),
        },
    });
    WAYS.iter()
        .filter(|(label, ..)| words.is_empty() || words.fit(label))
        .map(|&(label, effect, kind)| Offer {
            label: label.to_owned(),
            effect: effect.to_owned(),
            way_back: true,
            deed: Deed::Find {
                project: Some(project.clone()),
                words: kind.to_owned(),
            },
        })
        .chain(diff::offer(words, &project))
        .chain(page::offer(words))
        .chain(sought)
        .collect()
}

/// As much of a sentence as fits into a line.
fn shortened(text: &str) -> String {
    match text.char_indices().nth(40) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_owned(),
    }
}

/// Files and lines that match the words.
pub fn found(world: World) -> Option<Found> {
    let area = Area::of(world);
    area.find.found(area)
}

pub fn open_found(world: World, row: usize) {
    if let Some((work, goal)) = Area::of(world).find.goal(row) {
        work.open(&goal.path, goal.target);
    }
}

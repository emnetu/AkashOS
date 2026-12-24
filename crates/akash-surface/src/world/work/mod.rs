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
mod first;
mod head;
mod hits;
mod kept;
mod last;
mod lines;
mod merge;
mod moving;
mod needed;
mod page;
mod patch;
mod pull;
mod query;
mod save;
mod selected;
mod service;
mod spot;
mod start;
mod state;
mod stops;
mod syntax;
mod text;
mod told;
mod typing;
mod unsaved;
mod wanted;

pub use pull::Comment;

use akash_proto::{Deed, Offer, ProjectId, PullRequests, RunAbout};
use akash_space::Size;
use leptos::prelude::*;

use super::{
    areas::{self, Found, Pressed, Words},
    icon::{Icon, Sign},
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
    /// A project of the sample day has reviews but no working files.
    Pulls(Key),
    /// What needs someone who comes back to the code of that project.
    Needed(Key),
    Page(page::Page),
}

/// Code gets a column of its place, whatever it says here. This is only how large it is
/// drawn as a small sheet.
const SIZE: Size = Size { w: 700.0, h: 440.0 };
const NO_FILES: &str = "The sample day has no project files.";
const NO_SERVER: &str = "You can’t open a local server in the sample day.";

impl Body {
    pub fn size(&self) -> Size {
        match self {
            Self::Code(_) | Self::Needed(_) => SIZE,
            Self::Pulls(_) => Size {
                w: pull::WIDE,
                ..SIZE
            },
            Self::Page(_) => page::SIZE,
        }
    }

    pub fn draw(self, world: World, thing: Thing) -> AnyView {
        match self {
            Self::Code(place) | Self::Pulls(place) => {
                let work = world.place(place).map(|place| Area::of(world).work(place));
                work.map(|work| view! { <code::Code work /> }).into_any()
            }
            Self::Needed(place) => {
                let area = Area::of(world);
                let place = world.place(place);
                place
                    .map(|place| view! { <needed::List area place thing /> })
                    .into_any()
            }
            Self::Page(page) => page::draw(page, thing),
        }
    }
}

/// What stands in a project, the work itself first.
pub fn things_in(world: World, place: Place) -> Vec<New> {
    if place.project.with_untracked(Option::is_none) {
        return Vec::new();
    }
    if world.sample_day.get_untracked().is_some() {
        let work = Area::of(world).work(place);
        return work
            .pulls
            .which
            .get_untracked()
            .map(|_| review(place))
            .into_iter()
            .collect();
    }
    let code = New {
        id: THING.to_owned(),
        title: TITLE.to_owned(),
        line: "No files open".to_owned(),
        body: areas::Body::Work(Body::Code(place.key)),
    };
    vec![code]
}

fn review(place: Place) -> New {
    New {
        id: pull::ROWS.to_owned(),
        title: "Pull requests".into(),
        line: String::new(),
        body: areas::Body::Work(Body::Pulls(place.key)),
    }
}

/// Everything that was typed in any project and isn't saved. A file whose name looks private
/// isn't among it.
pub fn unsaved(world: World) -> Vec<Unsaved> {
    if world.sample_day.get_untracked().is_some() {
        return Vec::new();
    }
    Area::of(world).unsaved()
}

/// Since when someone is away, or was the last time, for whoever says what happened
/// meanwhile. It holds after a restart too.
pub fn away(world: World) -> Option<away::Break> {
    if let Some(day) = world.sample_day.get() {
        return day.away.map(|away| away::Break {
            left_ms: away.left_ms,
            came_ms: Some(away.came_ms),
        });
    }
    Area::of(world).away.gone.get()
}

/// The lines someone has selected in the code of this place, saved or not, for an agent that
/// is told about them. The error is a sentence that says why no agent can be.
pub fn selected(world: World, place: Place) -> Result<Option<RunAbout>, &'static str> {
    if world.sample_day.get_untracked().is_some() {
        return Ok(None);
    }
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
        // The navigator also puts Open project in this preview. Keep it even
        // when the project has neither a repository nor any open reviews.
        view! {
            <Show when=move || world.sample_day.get().is_none() fallback=move || view! {
                <p class="w-line">{move || work.pulls.now.with(|list| list.as_ref().map(|list| list.line.clone()))}</p>
            }>
                <start::Brief work room alone />
            </Show>
        }.into_any()
    })
}

/// Whether that says all there is to say about a project nobody works in.
pub fn tells(world: World, place: Place) -> bool {
    world.sample_day.get().is_none()
        && place.project.with(Option::is_some)
        && Area::of(world).work(place).start.tells()
}

/// The pull requests of a project as they were last read, without asking for them. `None`:
/// nobody has said yet.
pub fn pulls(world: World, place: Place) -> ReadSignal<Option<PullRequests>> {
    Area::of(world).work(place).pulls.now.read_only()
}

/// Goes to one of them. `Esc` leads back to where that was asked for.
pub fn open_pull(world: World, place: Place, number: u64) {
    try_open_pull(world, place, number);
}

/// A successful visit records exactly one step for Esc. On refusal the
/// caller keeps its position, even when the list arrives later.
pub fn try_open_pull(world: World, place: Place, number: u64) -> bool {
    Area::of(world).work(place).open_pull(number)
}

/// The ways to every file, in the line with the project's name. Below an open file they
/// stand with the code, and the ones here stay away.
pub fn ways(world: World, place: Place) -> Option<AnyView> {
    (world.sample_day.get().is_none() && place.project.with(Option::is_some)).then(|| {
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
    (any && !world.sample && world.sample_day.get().is_none()).then(|| {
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
    // A button can still be here from before the last refresh.
    if world.sample_day.get_untracked().is_some() {
        match deed {
            Deed::OpenFile { .. } | Deed::Compare { .. } | Deed::Find { .. } => {
                world.say(NO_FILES, None);
                return None;
            }
            Deed::OpenServer { .. } => {
                world.say(NO_SERVER, None);
                return None;
            }
            _ => {}
        }
    }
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
        Deed::ShowPulls { project, number } => {
            if world.sample_day.get_untracked().is_none() {
                world.trouble("Pull requests aren't available here.");
                return None;
            }
            // Only the shared stream's projects with a known list. Creating a Work
            // to look for one would itself start a request.
            let mut available = area.works().into_iter().filter(|work| {
                work.pulls.now.with_untracked(|list| {
                    list.as_ref()
                        .is_some_and(|list| world.place_of(&list.project_id) == Some(work.place))
                })
            });
            let Some(project) = project else {
                if available.next().is_some() {
                    world.look_out();
                    world.say("Open a project to see its pull requests.", None);
                } else {
                    world.trouble("Pull requests aren't available here.");
                }
                return None;
            };
            let Some(work) = available.find(|work| work.pull_project().as_ref() == Some(&project))
            else {
                world.trouble("Pull requests aren't available for that project.");
                return None;
            };
            if let Some(number) = number {
                work.open_pull(number);
            } else {
                world.draw_place(work.place);
                work.step();
                work.current.set(None);
                work.reading.open.set(false);
                work.pulls.open.set(None);
                work.go_in();
            }
            None
        }
        Deed::ReopenPull { project, number } => {
            if let Some(work) = work(&project) {
                work.undo_closing(number);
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
    ("F6  Shift F6", "Go through the open files and their page"),
    ("Alt Up  Alt Down", "Go through files in a comparison"),
];

/// Whether this area took the key.
pub fn press(world: World, key: &Pressed) -> bool {
    if world.sample_day.get_untracked().is_some() {
        let file_key = KEYS
            .iter()
            .any(|(keys, _)| keys.split("  ").any(|name| key.is(name)));
        if file_key && !key.event.repeat() {
            if key.is("Ctrl P") || key.is("Ctrl Shift F") {
                let prefix = if key.is("Ctrl P") { FILE } else { FIND };
                world.asking.begin_with(world, prefix);
            } else {
                world.say(NO_FILES, None);
            }
        }
        return file_key;
    }
    let area = Area::of(world);
    let act: fn(Area) = if key.is("Ctrl P") {
        |area| area.ask(FILE)
    } else if key.is("Ctrl Shift F") {
        |area| area.ask(FIND)
    } else if key.is("Ctrl G") {
        |area| area.ask_line()
    } else if key.is("Ctrl S") {
        |area| area.save()
    } else {
        let by = match (key.is("F6"), key.is("Shift F6")) {
            (true, _) => 1,
            (_, true) => -1,
            _ => return false,
        };
        area.turn(by);
        return true;
    };
    // Once per press. Held down, a key would ask or save again and again.
    if !key.event.repeat() {
        act(area);
    }
    true
}

/// The two searches, by the names of their lines.
const WAYS: [(&str, &str, &str); 2] = [
    ("Find a file", "Half its name is enough", FILE),
    ("Find in files", "Every line with the words", FIND),
];

/// Match the complete label without dropping the quotes or colon of a literal search.
fn is_search_label(asked: &str) -> bool {
    WAYS.iter()
        .any(|(label, ..)| asked.trim().eq_ignore_ascii_case(label))
}

/// What can be done here and fits the words, for the asking field.
pub fn offers(world: World, words: &Words) -> Vec<Offer> {
    if world.sample_day.get().is_some() {
        return Vec::new();
    }
    // Whoever has said already what they look for isn't asked again. "Find a file" is no such
    // search, but the name of a line.
    let asked = world.asking.text.get();
    let asked = asked.trim_start().to_lowercase();
    if !is_search_label(&asked) && (asked.starts_with(FILE) || asked.starts_with(FIND)) {
        return Vec::new();
    }
    let Some(project) = Area::of(world).searched().and_then(|work| work.project()) else {
        return Vec::new();
    };
    project_offers(words, project)
}

fn project_offers(words: &Words, project: ProjectId) -> Vec<Offer> {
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

#[test]
fn both_search_commands_offer_the_same_prefix_as_their_shortcut() {
    let project = ProjectId("crossing".into());
    for (key, label, prefix) in [
        ("Ctrl P", "Find a file", FILE),
        ("Ctrl Shift F", "Find in files", FIND),
    ] {
        assert!(KEYS.contains(&(key, label)));
        let words = Words::new(label);
        let offers = project_offers(&words, project.clone());
        assert_eq!(offers.len(), 1);
        assert_eq!(offers[0].label, label);
        assert_eq!(
            offers[0].deed,
            Deed::Find {
                project: Some(project.clone()),
                words: prefix.into(),
            }
        );
    }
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

pub fn open_found(world: World, row: usize, search: Option<String>) {
    if world.sample_day.get_untracked().is_some() {
        world.say(NO_FILES, None);
        return;
    }
    if let Some((work, goal)) = Area::of(world).find.goal(row) {
        work.open(&goal.path, goal.target);
        if let Some(words) = search
            && let Some(file) = work.current.get_untracked()
        {
            let edits = file.draft.edits;
            let before = edits.get_untracked();
            world.trail.after_step(move || {
                if edits.get_untracked() == before {
                    work.ask(&words);
                    world
                        .asking
                        .inspected
                        .set(Some((goal.path, goal.target.map(|target| target.line))));
                }
            });
        }
    }
}

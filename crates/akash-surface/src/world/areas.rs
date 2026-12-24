//! The areas that stand on the frame, and the one file that knows all of them.
//!
//! An area is a folder with a `Body` and a few functions. The frame calls them here and
//! nowhere else, so people work in different areas without touching the same file.
//!
//! **A thing.** Add a variant to your `Body`, with a `size` (a height of 0 is as tall as it
//! turns out) and a `draw`. Then stand it in the world:
//! - [`World::open`]: beside what it is about, because someone asked for it. An `id` that is
//!   already open is gone to instead. [`World::open_in`] does it in a place nobody is in.
//! - `things_in`: it always stands in a project. Asked when somebody first comes near.
//! - [`World::furnish`]: it joins them later.
//!
//! Open it at once and fill it when the service has answered, because opening takes the
//! focus. Room, movement, focus, `Esc` and the way back come by themselves. In what you
//! draw, `data-first` marks where writing starts, `data-field="name"` what may have the
//! caret and be drawn anew, and `data-drag` what moves the world. `thing.title` and
//! `thing.line` can change at any time.
//!
//! **Room for a thing.** A project fills the window: its things stand in columns below the
//! heading, and the first of them, the work, gets the most. What is opened stands beside
//! the work if it is at most [`ASIDE`](super::layout::ASIDE) wide. The work gives way to
//! it, keeps its left edge and the line someone is in, and takes the room back afterwards.
//! Anything wider goes into a free column, or else below, at the same left edge.
//! [`World::beside`] and [`World::beside_after`] add a column to the project itself. What
//! comes by itself never takes room from the work: it waits as a small sheet until someone
//! goes to it. So a thing can turn out lower than its `size`, and a column narrower or wider.
//! Let the contents scroll, and never count on a width.
//!
//! What `rests` needs nobody any more. It stands as a small sheet at the foot of the last
//! column until someone goes to it. A thing that now shows something else, in another width,
//! says so with [`World::becomes`] and is placed again without moving what it stands beside. A
//! column of the project can do that too: alone it grows up to the width of the project.
//!
//! **A key.** What has the focus gets a key first. A thing takes one in what it draws, with
//! `on:keydown` and `prevent_default()`, and then the world leaves it alone: digits, arrows,
//! `Space`, even `Esc`. `data-keys="own"` around something keeps all of them, and only `F8`,
//! `Ctrl K` and `Shift Esc` still lead out. Around a terminal, `data-terminal` keeps those too.
//! A key that works anywhere goes into your `press`, which says whether it took it, and into
//! your `KEYS`, so that people can find it. You always call it by its name on Windows, and
//! [`keys`](super::keys) knows what it is on a Mac: `key.is("Ctrl P")` asks whether it was
//! pressed, `<Keys of="Ctrl P" />` shows it, and `keys::spoken("Ctrl P")` is for
//! `aria-keyshortcuts`.
//!
//! **An entry in the asking field.** Return an [`Offer`] from your `offers` when the words
//! [`fit`](Words::fit) its label. Its deed arrives in your `run`, exactly as if a button had
//! been pressed, and one without a way back is asked about first. Which line stands first is
//! decided in `ask/meant.rs` alone. Whole sentences are understood by the service, so an
//! offer of yours only has to know its own name. `offers` runs again when a
//! signal it has read changes, so what a search finds can come later: watch
//! `world.asking.text` in an `Effect`, and keep the finds in a signal.
//! `world.asking.begin_with(world, "find ")` opens the field with the start of a sentence.
//!
//! **Hundreds of finds.** More rows than anyone reads at once, like files and lines, are a
//! [Found]: the list shows five of them at a time, below the offers.
//!
//! **A step inside a thing.** When a thing shows something else, like another file, call
//! `world.trail.step(world, leave)` before you change it. `Esc` then calls `leave`, which puts
//! back what was there, and the view, the focus and the caret follow.
//!
//! **The heading of a project.** Each part of it has its own room: the name with your `ways`
//! at the end of its line, the sentence, and the line of an agent (`ProjectLine`). Give the
//! frame what belongs there instead of moving it up from a thing, where it would lie over
//! the others. `e2e/world/room.test.mjs` finds whatever can be pressed and is covered.
//!
//! **Something that changes by itself.** Ask for it in `wants`, with the last cursor you
//! have, and take it in `hears`. Call `world.stream.listen_again()` when you want something
//! else. Never open a connection of your own that stays open.
//!
//! Routes without a function of their own: [`live::get`](crate::live::get) and
//! [`live::post`](crate::live::post). Class names begin with `w-work`, `w-agents` or
//! `w-system`, and all values come from `style/world/look.css`.

use akash_proto::{Deed, MachineQuestion, Need, Offer, RunAbout};
use akash_space::Size;
use leptos::prelude::*;

use super::{
    agents, answers, help, memory, sample,
    state::{Key, New, Place, Thing, World},
    stream::{StreamEvent, StreamRequest},
    system, work,
};
pub use super::{
    agents::{ProjectLine, StartWay, open_need},
    ask::{
        found::{Found, Row, Search, grouped},
        words::Words,
    },
    input::Pressed,
};

/// What a thing contains.
#[derive(Clone)]
pub enum Body {
    System(system::Body),
    Memory(memory::Body),
    Agents(agents::Body),
    Work(work::Body),
    Answer(answers::Body),
    Help(help::Body),
    Sample(sample::Body),
}

impl Body {
    /// How large the contents want to be. A height of 0 means as tall as they turn out.
    pub fn size(&self) -> Size {
        match self {
            Body::System(body) => body.size(),
            Body::Memory(body) => body.size(),
            Body::Agents(body) => body.size(),
            Body::Work(body) => body.size(),
            Body::Answer(body) => body.size(),
            Body::Help(body) => body.size(),
            Body::Sample(body) => body.size(),
        }
    }

    /// Whether nothing gets smaller to have all of it in sight. In the settings someone
    /// judges how large something looks, and an answer is read from its top.
    pub fn keeps_size(&self) -> bool {
        matches!(self, Body::System(_) | Body::Memory(_) | Body::Answer(_))
    }

    pub fn draw(self, world: World, thing: Thing) -> AnyView {
        match self {
            Body::System(body) => body.draw(world, thing),
            Body::Memory(body) => body.draw(world, thing),
            Body::Agents(body) => body.draw(world, thing),
            Body::Work(body) => body.draw(world, thing),
            Body::Answer(body) => body.draw(world, thing),
            Body::Help(body) => body.draw(world, thing),
            Body::Sample(body) => body.draw(world, thing),
        }
    }
}

/// What stands in a project. The first is the work itself, the next two stand beside it,
/// and the rest wait underneath. Asked once, when somebody comes near for the first time.
pub fn things_in(world: World, place: Place) -> Vec<New> {
    let mut things = work::things_in(world, place);
    things.extend(agents::things_in(world, place));
    things
}

/// The question that a thing answers, letter by letter. While somebody is at the answer, it
/// stands in the asking field, and `[data-asked]` in the answer is hidden.
pub fn asks(thing: Thing) -> Option<String> {
    match thing.body.get_value() {
        Body::Answer(body) => body.question(),
        _ => None,
    }
}

/// Whether this has done its part and needs nobody. As soon as nobody's work moves for that,
/// it gives its column away and stands small at the foot of its project, with its title and its
/// line. Whoever goes into it has it beside the work again.
pub fn rests(world: World, body: &Body) -> bool {
    match body {
        Body::Agents(body) => agents::rests(world, body),
        _ => false,
    }
}

/// What is going on in a project, for the sheet while few projects share it: what has
/// changed, the latest commits, what runs. `room` is how many rows a list may have there.
/// Without it a project has its name, its sentence and its question.
pub fn brief(world: World, place: Place, room: Signal<usize>) -> Option<AnyView> {
    match world.sample {
        true => Some(sample::brief(world, place, room)),
        false => work::brief(world, place, room),
    }
}

/// Whether that already says how a quiet project stands, so its sentence can stay away.
pub fn tells(world: World, place: Place) -> bool {
    !world.sample && work::tells(world, place)
}

/// What the sheet shows while there is no project: how to begin. Without it, one sentence
/// says where projects come from.
pub fn first_start(world: World) -> Option<AnyView> {
    (!world.sample).then(|| system::connect::first_start(world).into_any())
}

/// The ways to every file of a project, while none is open in it. They stand on the line
/// with its name and have that end of it to themselves.
pub fn ways(world: World, place: Place) -> Option<AnyView> {
    (!world.sample).then(|| work::ways(world, place)).flatten()
}

/// The way to any file, at the right end of a heading: of one project, or of all of them.
pub fn find_file(world: World, place: Option<Place>) -> Option<AnyView> {
    work::find_file(world, place)
}

/// Carries out a deed that belongs to an area. Gives it back if none of them knows it.
pub fn run(world: World, deed: Deed) -> Option<Deed> {
    system::run(world, deed)
        .and_then(|deed| memory::run(world, deed))
        .and_then(|deed| agents::run(world, deed))
        .and_then(|deed| work::run(world, deed))
        .and_then(|deed| answers::run(world, deed))
}

/// Whether this window has anything that it could be about. If not, nobody hears of it.
pub fn knows(deed: &Deed) -> bool {
    system::knows(deed)
}

/// What nobody here carries out yet. It finishes "This window can't …". The service may offer
/// it already, so take out what you add to your `run`.
pub fn missing(deed: &Deed) -> Option<&'static str> {
    Some(match deed {
        Deed::OpenTerminal { .. } | Deed::ShowTerminal { .. } => "open a terminal",
        Deed::ShowMachine {
            about: MachineQuestion::Storage | MachineQuestion::Network,
        } => "show what the computer is doing",
        _ => return None,
    })
}

/// What needs someone, besides what the places say themselves. With `history` also what was
/// answered already.
pub fn needs(world: World, all: &mut Vec<(Need, Key)>, history: bool) {
    agents::needs(world, all, history);
    answers::needs(world, all);
}

/// Whether what someone is at shows code.
pub fn is_at_code(world: World) -> bool {
    system::is_at_code(world)
}

/// A selection left in a different file or behind another thing isn't part of a task.
pub fn selected(world: World, place: Place) -> Result<Option<RunAbout>, &'static str> {
    let here = world
        .at
        .get_untracked()
        .thing
        .and_then(|key| world.thing(key));
    if here.is_some_and(|thing| {
        thing.body.with_value(
            |body| matches!(body, Body::Work(work::Body::Code(key)) if *key == place.key),
        )
    }) {
        work::selected(world, place)
    } else {
        Ok(None)
    }
}

/// Whether an area took a key that works anywhere.
pub fn press(world: World, key: &Pressed) -> bool {
    work::press(world, key) || agents::press(world, key) || system::press(world, key)
}

/// The keys of the areas, as the page about keys shows them: what to press, and what it
/// does.
pub fn keys(sample_day: bool) -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    work::KEYS
        .iter()
        .filter(move |_| !sample_day)
        .chain(
            agents::KEYS
                .iter()
                .filter(move |(key, _)| !sample_day || *key != "Ctrl Shift Enter"),
        )
        .chain(system::KEYS)
}

/// What can be done where someone is and fits the words. Without words, everything.
pub fn offers(world: World, words: &Words) -> Vec<Offer> {
    let mut offers = work::offers(world, words);
    offers.extend(agents::offers(world, words));
    offers.extend(system::offers(world, words));
    offers.extend(memory::offers(world, words));
    offers
}

/// What an area found for the words in the asking field, below the offers.
pub fn found(world: World) -> Option<Found> {
    work::found(world)
}

/// Opens a row of it, counted from the first.
pub fn open_found(world: World, row: usize, search: Option<String>) {
    work::open_found(world, row, search);
}

/// What the areas want to hear from the window's one stream.
pub fn wants(world: World, request: &mut StreamRequest) {
    system::wants(world, request);
    memory::wants(world, request);
    agents::wants(world, request);
    work::wants(world, request);
}

pub fn hears(world: World, event: &StreamEvent) {
    system::hears(world, event);
    memory::hears(world, event);
    agents::hears(world, event);
    work::hears(world, event);
}

/// The right end of the line at the top: what goes on, in a few words.
#[component]
pub fn Rail() -> impl IntoView {
    view! {
        <agents::Rail />
        <system::Rail />
    }
}

/// The two ends of the line at the bottom: what one often reaches for.
#[component]
pub fn FootLeft() -> impl IntoView {
    view! { <system::Foot /> }
}

#[component]
pub fn FootRight() -> impl IntoView {
    view! { <system::Load /> }
}

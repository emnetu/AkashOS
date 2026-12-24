//! What someone asks to be done, as something they can press.
//!
//! "Make it dark", "darker please" and "dark mode on" lead to the same [`Offer`], whatever the
//! order of the words. That works because AkashOS can do few things, and there are few words
//! for them. The other direction is what keeps it honest: a sentence is an instruction only
//! when every single word of it belongs to that instruction. "What does dark mode do in this
//! project?" has words left over, so it stays a question.
//!
//! An offer does nothing by itself. Its label says exactly what will happen.

mod files;
mod kept;
mod memory;
mod needs;
mod project;
mod said;
mod search;
mod task;

use akash_proto::{
    Appearance, Deed, MachineQuestion, MotionPreference, Offer, PastChange, Place, PlaceId,
    ProjectId, ProviderId, RunId, Setting, SettingName, Settings, Since, WhyNot,
};
pub use files::Files;
pub(crate) use files::is_name;
pub(crate) use kept::{offers as kept, reserved};
pub use project::Reader;
pub(crate) use project::offers as questions;
use said::*;
pub(crate) use task::{Told, is_software, offers as tasks};

/// Nobody reads more than this while writing.
pub(crate) const MOST_OFFERS: usize = 3;
/// How many pixels "larger" means.
const LARGER: i32 = 2;

type RunName<'a> = &'a dyn Fn(&ProjectId, &RunId) -> Option<String>;

/// What is so when someone asks.
#[derive(Clone, Default)]
pub struct Here<'a> {
    pub settings: Settings,
    pub places: Vec<Place>,
    /// Where they are.
    pub at: Option<PlaceId>,
    /// Code, differences or a terminal have their attention.
    pub in_code: bool,
    /// Look up a named pending run without loading its history.
    pub run_name: Option<RunName<'a>>,
}

/// Finds one change in the history. Only asked when somebody says so, because that can mean
/// going through a long one.
type Finds<'a> = &'a dyn Fn() -> Option<PastChange>;

/// What going back would do now.
#[derive(Clone, Copy)]
pub(crate) struct Past<'a> {
    /// What "undo that" would take back.
    pub undoable: Finds<'a>,
    /// What was undone last, for as long as nothing new was done since.
    pub undone: Finds<'a>,
}

/// What a request asks to be done. Empty when it doesn't.
pub(crate) fn offers(text: &str, here: &Here, past: Past<'_>, files: Files<'_>) -> Vec<Offer> {
    // A written path beats a setting with the same name. Otherwise a
    // complete command comes first, then a file, then a command in progress.
    let file = || files::offers(text, here, files);
    let mut found = if let Some(offers) = needs::offers(text, here) {
        offers
    } else if let Some(search) = search::search(text, here) {
        search
    } else if files::written_in(text) {
        file().unwrap_or_else(|| settled(text, here, past, || None))
    } else if here.place().is_some() {
        settled(text, here, past, file)
    } else {
        let command = settled(text, here, past, || None);
        if command.is_empty() {
            file().unwrap_or_default()
        } else {
            command
        }
    };
    found.truncate(MOST_OFFERS);
    found
}

/// What AkashOS itself can do.
fn settled(
    text: &str,
    here: &Here,
    past: Past<'_>,
    file: impl FnOnce() -> Option<Vec<Offer>>,
) -> Vec<Offer> {
    let names = here.names();
    agent(text, here).unwrap_or_else(|| {
        let words = said::words(text);
        if explains_itself(&words) {
            return vec![help()];
        }
        if let Some(memory) = memory::offers(&words) {
            return memory;
        }
        let read = |words: &[String]| {
            let (plain, asks) = said::plain(words.to_vec(), &names);
            let said = said::read(&plain, &names);
            let heard = Heard {
                said,
                asks,
                here,
                past,
            };
            heard.offers()
        };
        let whole = read(&words);
        // The last word may still go on: "turn on da".
        let typing = text.ends_with(char::is_alphanumeric);
        if !whole.is_empty() {
            return whole;
        }
        if let Some(file) = file() {
            return file;
        }
        if !typing {
            return vec![];
        }
        // "Make it dark p" is still about the same, until it can't be "please" any more.
        let Some((last, before)) = words.split_last() else {
            return vec![];
        };
        let so_far = read(before);
        // A single letter says too little, unless there is something to go on.
        let enough = match last.chars().count() {
            1 => !so_far.is_empty() || said::begun(before, &names),
            2 => !before.is_empty(),
            _ => true,
        };
        if !enough {
            return vec![];
        }
        let goes_on = said::completions(&words, &names);
        let mut goes_on: Vec<Vec<Offer>> = goes_on.iter().map(|words| read(words)).collect();
        goes_on.retain(|offers| !offers.is_empty());
        // "Make the text bi" is no longer about any size.
        let open = |offer: &Offer| matches!(offer.deed, Deed::ShowSettings { .. });
        if goes_on.contains(&so_far) && !so_far.iter().any(open) {
            return so_far;
        }
        goes_on.into_iter().next().unwrap_or_default()
    })
}

/// How a request is read, word by word.
#[cfg(test)]
pub(crate) fn explained(text: &str, here: &Here) -> String {
    let names = here.names();
    let (plain, asks) = said::plain(said::words(text), &names);
    let said = said::read(&plain, &names);
    let said = said
        .iter()
        .map(|w| format!("  {} {:?}", w.text, w.roles.names()));
    format!(
        "{text}: asks {asks}\n{}",
        said.collect::<Vec<_>>().join("\n")
    )
}

/// Whether somebody wants to see one thing, whatever it is.
pub(crate) fn opens(text: &str) -> bool {
    let (words, asks) = said::plain(said::words(text), &[]);
    let first = said::read(&words, &[]).into_iter().next();
    !asks && first.is_some_and(|word| word.roles.meets(OPEN | READ) && word.text != "edit")
}

/// The word these begin with, once everything polite is taken off.
pub(crate) fn verb_of(text: &str) -> String {
    let (words, _) = said::plain(said::words(text), &[]);
    words.into_iter().next().unwrap_or_default()
}

/// Questions that are answered by the page about keys.
fn explains_itself(words: &[String]) -> bool {
    const ASKED: &[&str] = &[
        "what can you do",
        "what can i do",
        "what can i do here",
        "what can i do with this",
        "what can i say",
        "what can i say here",
        "what can i ask",
        "what can i type",
        "how does this work",
        "how does it work",
        "how does akashos work",
        "how do i use this",
        "how do i use it",
        "how do i use akashos",
        "how do you work",
    ];
    let said = words.join(" ");
    ASKED.contains(&said.as_str())
}

/// "Have an agent fix the login": everything after it is the task, in the person's words.
fn agent(text: &str, here: &Here) -> Option<Vec<Offer>> {
    const FIRST: &str =
        "start run launch prepare get have let ask tell put send use give assign make
        set need want could can would should";
    const AROUND: &str =
        "a an the new another one more some practice my our please you i we like to let's us now
        just hey ok okay so and this that it on strat";
    const NEXT: &[&str] = &[
        "and have it",
        "and let it",
        "it should",
        "should",
        "must",
        "to",
        "on",
        "for",
        "that",
        "who",
        "which",
        "with",
        "about",
        "please",
    ];
    let has = |row: &str, word: &str| row.split_whitespace().any(|w| w == word);
    let mut verb = false;
    let mut practice = false;
    let mut rest = text.trim_start();
    let (word, after) = loop {
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let (word, after) = rest.split_at(end);
        let bare = word.trim_matches(|c: char| !c.is_alphanumeric());
        let small = bare.to_lowercase().replace('\u{2019}', "'");
        // "Start an ag"
        let begun = verb && after.is_empty() && small.len() > 1 && "agent".starts_with(&small);
        if small == "agent" || begun || said::slipped(&small, "agent") {
            break (word, after);
        }
        verb |= has(FIRST, &small);
        practice |= small == "practice";
        if !has(FIRST, &small) && !has(AROUND, &small) {
            return None;
        }
        rest = after.trim_start();
        if rest.is_empty() {
            return None;
        }
    };
    let told = !word.ends_with(char::is_alphanumeric);
    let mut task = after.trim();
    // "Agent.rs" is a file, and "agent history" is no task.
    let next = task.split_whitespace().next();
    let to = matches!(next, Some("to" | "should" | "must"));
    if !verb && !told && !to && !task.is_empty() {
        return None;
    }
    let mut place = None;
    loop {
        let before = task;
        task = task.trim_start_matches([',', ':', '-']).trim_start();
        for next in NEXT {
            if let Some(rest) = after_words(task, next) {
                task = rest;
                break;
            }
        }
        if place.is_none()
            && let Some((at, rest)) = in_place(task, here)
        {
            (place, task) = (Some(at), rest);
        }
        if task == before {
            break;
        }
    }
    let task = task.trim_matches(|c: char| c.is_whitespace() || ".,:;!?".contains(c));
    // “Fix the login” in Harbor
    let quoted = task.strip_prefix('“').and_then(|rest| rest.split_once('”'));
    let (task, after) = quoted.unwrap_or((task, ""));
    if place.is_none() {
        place = in_place(after.trim_start(), here).map(|(at, _)| at);
    }
    // "Get an agent on this"
    let points = ["this", "that", "it", "me", "us", "here", "now"];
    let points = points.iter().any(|word| task.eq_ignore_ascii_case(word));
    let task = if points { "" } else { task };
    // "Fix the tests in akash-surface"
    let named = place.or_else(|| {
        let words = said::words(task);
        let said = said::read(&words, &here.names());
        let mut around = said.windows(2);
        around.find_map(|w| {
            w[1].place
                .filter(|_| matches!(w[0].text.as_str(), "in" | "of"))
        })
    });
    if named.is_none() {
        return Some(vec![prepared(task, here.place(), false, practice)]);
    }
    // Nobody can work in a folder that isn't open.
    let places = here
        .meant(named)
        .into_iter()
        .map(|place| match place.project {
            Some(_) => {
                let known = task.to_lowercase().contains(&called(place).to_lowercase());
                prepared(task, Some(place), known, practice)
            }
            None => go_to(place),
        });
    Some(places.collect())
}

/// `known` when the task itself says where, so that it need not be said again. Whoever asked for
/// a practice agent reads that it is one.
fn prepared(task: &str, place: Option<&Place>, known: bool, practice: bool) -> Offer {
    let agent = if practice {
        "a practice agent"
    } else {
        "an agent"
    };
    let project = place.and_then(|place| place.project.clone());
    let within = place.filter(|_| project.is_some() && !known);
    let within = within.map_or(String::new(), |place| format!(" in {}", called(place)));
    let (label, effect) = if task.is_empty() {
        (
            format!("Prepare {agent}{within}"),
            "Say what it should do, and see what it may do first.",
        )
    } else {
        let short = shortened(task);
        (
            format!("Prepare {agent} for “{short}”{within}"),
            "See what it may do before it starts.",
        )
    };
    let task = task.to_owned();
    offer(
        label,
        effect,
        Deed::PrepareRun {
            project,
            task,
            practice,
        },
    )
}

fn go_to(place: &Place) -> Offer {
    let line = place.standing.line.clone();
    let place_id = place.id.clone();
    offer(
        format!("Go to {}", called(place)),
        line,
        Deed::Go { place: place_id },
    )
}

/// What follows these words, if the text starts with them.
fn after_words<'a>(text: &'a str, words: &str) -> Option<&'a str> {
    let head = text.get(..words.len())?;
    let rest = &text[words.len()..];
    let whole = rest.is_empty() || rest.starts_with(|c: char| !c.is_alphanumeric());
    (head.eq_ignore_ascii_case(words) && whole)
        .then(|| rest.trim_start_matches(|c: char| c.is_whitespace() || c == ':'))
}

/// "In Harbor to fix the login": the place, and what comes after it.
fn in_place<'a>(text: &'a str, here: &Here) -> Option<(usize, &'a str)> {
    let rest = after_words(text, "in").unwrap_or(text);
    let names = here.names();
    let found = names.iter().enumerate().filter_map(|(i, name)| {
        let rest = after_words(rest, name)?;
        // "Harbor is broken" is a task about it.
        let ends = rest.is_empty() || after_words(rest, "to").is_some();
        ends.then_some((i, rest, name.len()))
    });
    let (i, rest, _) = found.max_by_key(|(.., n)| *n)?;
    Some((i, rest))
}

/// As much of a task as fits on one line.
fn shortened(task: &str) -> String {
    const LONGEST: usize = 48;
    let task = task.split_whitespace().collect::<Vec<_>>().join(" ");
    if task.chars().count() <= LONGEST {
        return task;
    }
    let short: String = task.chars().take(LONGEST).collect();
    let end = short.rfind(' ').unwrap_or(short.len());
    format!("{}…", short[..end].trim_end())
}

fn offer(label: impl Into<String>, effect: impl Into<String>, deed: Deed) -> Offer {
    Offer {
        label: label.into(),
        effect: effect.into(),
        way_back: true,
        deed,
    }
}

fn help() -> Offer {
    offer("Help with keys", "What every key does.", Deed::Help)
}

/// One honest sentence. Taking it does nothing.
pub(crate) fn not_possible(what: &str, why: WhyNot) -> Offer {
    let (label, effect) = match why {
        WhyNot::NoMatch => (what.to_owned(), ""),
        WhyNot::Yet => (format!("AkashOS can't {what} yet"), ""),
        WhyNot::OutOfReach => (
            format!("AkashOS can't {what}"),
            "The computer around it looks after that.",
        ),
    };
    let what = what.to_owned();
    offer(label, effect, Deed::NotPossible { what, why })
}

/// Nothing is decided yet, so nothing changes yet.
fn choices(about: SettingName, label: &str) -> Offer {
    let about = Some(about);
    offer(label, "Nothing changes yet.", Deed::ShowSettings { about })
}

/// What was asked for is so already.
fn already(about: SettingName, label: impl Into<String>) -> Offer {
    let about = Some(about);
    offer(label, "Show the choices.", Deed::ShowSettings { about })
}

/// "Harbor", or "Harbor in work" while there is another one.
fn called(place: &Place) -> String {
    match &place.hint {
        Some(hint) => format!("{} in {hint}", place.name),
        None => place.name.clone(),
    }
}

impl Here<'_> {
    fn place(&self) -> Option<&Place> {
        let at = self.at.as_ref()?;
        self.places.iter().find(|place| place.id == *at)
    }

    /// The names of all places, each by its position, and then the ones that say where a
    /// place lies.
    fn names(&self) -> Vec<String> {
        let names = self.places.iter().map(|place| place.name.clone());
        let longer = self.places.iter().filter(|place| place.hint.is_some());
        names.chain(longer.map(called)).collect()
    }

    /// The places a name can mean: several, if they are called the same.
    fn named(&self, at: usize) -> Vec<&Place> {
        let Some(place) = self.places.get(at) else {
            let mut hinted = self.places.iter().filter(|place| place.hint.is_some());
            return hinted.nth(at - self.places.len()).into_iter().collect();
        };
        let all = self.places.iter().filter(|other| other.name == place.name);
        all.collect()
    }

    /// The place that was named, or else the one they are in. Of several with that name it is
    /// the one they are in.
    fn meant(&self, named: Option<usize>) -> Vec<&Place> {
        let here = self.place();
        let Some(named) = named else {
            return here.into_iter().collect();
        };
        let named = self.named(named);
        match here.filter(|here| named.iter().any(|place| place.id == here.id)) {
            Some(here) => vec![here],
            None => named,
        }
    }
}

/// One thing AkashOS can do, looked for in what was said.
type Reading<T> = fn(&T) -> Option<Vec<Offer>>;

/// A request, word by word.
struct Heard<'a> {
    said: Vec<Said>,
    asks: bool,
    here: &'a Here<'a>,
    past: Past<'a>,
}

/// Which size is meant.
#[derive(Clone, Copy, PartialEq)]
enum Sized {
    Text,
    Code,
}

impl Heard<'_> {
    fn offers(&self) -> Vec<Offer> {
        if self.said.is_empty() || self.only(SMALL | I) {
            return vec![];
        }
        let all: [Reading<Self>; 19] = [
            Self::versions,
            Self::go,
            Self::afar,
            Self::undo,
            Self::changes,
            Self::size,
            Self::light,
            Self::wrap,
            Self::motion,
            Self::theme,
            Self::settings,
            Self::help,
            Self::server,
            Self::terminal,
            Self::leave,
            Self::provider,
            Self::port,
            Self::machine,
            Self::out_of_reach,
        ];
        all.iter().find_map(|what| what(self)).unwrap_or_default()
    }

    fn has(&self, roles: Roles) -> bool {
        self.said.iter().any(|w| w.roles.meets(roles))
    }

    /// Whether every word does one of these. This is what tells an instruction from a sentence
    /// that shares words with it.
    fn only(&self, roles: Roles) -> bool {
        self.said.iter().all(|w| w.roles.meets(roles))
    }

    fn count(&self, roles: Roles) -> usize {
        self.said.iter().filter(|w| w.roles.meets(roles)).count()
    }

    fn says(&self, words: &str) -> bool {
        self.said.iter().any(|w| w.text == words)
    }

    fn number(&self) -> Option<u32> {
        // "From 15 to 17" leads to 17.
        let mut to = self.said.windows(2).filter(|w| w[0].text == "to");
        let to = to.find_map(|w| w[1].number);
        to.or_else(|| self.said.iter().find_map(|w| w.number))
    }

    /// "Don't make it dark", "never start"
    fn forbids(&self) -> bool {
        let not = self
            .said
            .iter()
            .position(|w| matches!(w.text.as_str(), "not" | "never"));
        not.is_some_and(|at| {
            let after = &self.said[at + 1..];
            after
                .iter()
                .any(|w| w.roles.meets(CHANGE | GO | SHOW | START | UNDO))
        })
    }

    fn places(&self) -> Vec<&Place> {
        self.here.meant(self.said.iter().find_map(|w| w.place))
    }

    fn projects(&self) -> Vec<(&Place, ProjectId)> {
        let open = |place: &'_ &Place| place.project.is_some();
        let open = self.places().into_iter().filter(open);
        open.filter_map(|place| Some((place, place.project.clone()?)))
            .collect()
    }

    fn go(&self) -> Option<Vec<Offer>> {
        if self.asks && !self.said[0].roles.meets(WHERE) {
            return None;
        }

        let around = SMALL | I | SHOW | GO | PROJECT | WHERE | IS;
        if self.only(around | PLACE) && self.count(PLACE) == 1 {
            let named = self.said.iter().find_map(|w| w.place)?;
            return Some(self.here.named(named).into_iter().map(go_to).collect());
        }
        // "Go to boats" is about Paper Boats.
        // "Back to work" is about no folder called work.
        let mut names = self.here.names();
        names.truncate(self.here.places.len());
        let rest: Vec<&str> = (self.said.iter())
            .filter(|w| !w.roles.meets(around) || said::names(&w.text, &names))
            .map(|w| w.text.as_str())
            .collect();
        if rest.is_empty() || !self.has(GO | PROJECT) || self.has(PLACE) {
            return None;
        }
        let named = said::partly(&rest, &names);
        let places = named
            .into_iter()
            .flat_map(|i| self.here.named(i))
            .map(go_to);
        Some(places.collect()).filter(|all: &Vec<Offer>| !all.is_empty())
    }

    fn afar(&self) -> Option<Vec<Offer>> {
        let small = SMALL | I | SHOW | GO | PROJECT;
        if self.asks || !self.only(small | ALL | AFAR) {
            return None;
        }
        let steps = self.says("zoom out") || self.says("step back");
        let projects = self.has(PROJECT) && self.has(ALL | AFAR)
            || self.says("projects") && self.has(SHOW | GO);
        let shows = self.has(SHOW | GO) && (self.says("everything") || self.says("overview"));
        let at = |word: &str| self.said.iter().position(|w| w.text == word);
        // "An overview of this project" is about what is in it.
        let inside = at("overview").is_some_and(|over| Some(over) < at("project"));
        if inside || !steps && !projects && !shows {
            return None;
        }
        let effect = "All projects from far away.";
        let mut all = vec![offer("Look at everything", effect, Deed::ShowWorld)];
        if self.says("zoom out") {
            all.extend(self.sizes(&[Sized::Text, Sized::Code], |now, _| now - LARGER));
        }
        Some(all)
    }

    /// "Go back to an earlier version of this project", "what did it look like this morning".
    /// The page has all of them with their times, and says what going back would change.
    fn versions(&self) -> Option<Vec<Offer>> {
        let around = SMALL | I | IS | HOW | WHAT | GO | SHOW | CHANGE | LATEST | OPEN;
        let around = around | PROJECT | PLACE | UNDO | BACK | WHEN | NUMBER | LOOK | RESTORE | KEEP;
        if !self.only(around | VERSION | EARLIER | TIME) || self.forbids() {
            return None;
        }
        let when = self.has(TIME | WHEN | EARLIER);
        let version = self.has(VERSION);
        // "Version 2" is one that only the person knows.
        let mut pairs = self.said.windows(2);
        if pairs.any(|w| w[0].roles.meets(VERSION) && w[1].number.is_some()) {
            return None;
        }
        let mut said = self.said.iter().flat_map(|w| w.text.split(' '));
        let back = self.has(UNDO | BACK | RESTORE) || said.any(|word| word == "back");
        let looked = self.has(LOOK) && self.says("did") && self.has(TIME | WHEN);
        // "Monday" alone could be about anything, but not in a project.
        let inside = self
            .here
            .place()
            .is_some_and(|place| place.project.is_some());
        let here = inside || self.has(PLACE | PROJECT);
        if version && self.has(KEEP) && !self.asks && !self.has(TIME | EARLIER) && !back {
            return Some(self.each_project(|place, project| {
                offer(
                    format!("Keep a version of {} as it is now", called(place)),
                    "You can go back to it.",
                    Deed::KeepVersion { project },
                )
            }));
        }
        let shows = version && (back || self.has(EARLIER | SHOW | GO) || self.says("versions"));
        let meant = !self.asks && (shows || back && when && here) || looked && here;
        meant.then(|| {
            self.each_project(|place, project| {
                offer(
                    format!("Show the earlier versions of {}", called(place)),
                    "Then choose one to go back to. What is there now is kept.",
                    Deed::ShowVersions { project, at: None },
                )
            })
        })
    }

    /// One line for the project that is meant, or for each when it could be any.
    fn each_project(&self, line: impl Fn(&Place, ProjectId) -> Offer) -> Vec<Offer> {
        let mut places = self.places();
        if places.is_empty() && !self.has(PLACE) {
            places = self.here.places.iter().collect();
        }
        let open = places.into_iter();
        open.filter_map(|place| Some(line(place, place.project.clone()?)))
            .collect()
    }

    /// "Put it back", "undo the undo". "Take it back" is an undo.
    fn returns(&self) -> bool {
        let verb = |w: &Said| matches!(w.text.split(' ').next(), Some("put" | "bring" | "get"));
        let back = |w: &Said| w.roles.meets(BACK) && verb(w);
        self.count(UNDO) > 1 || self.said.iter().any(back)
    }

    fn undo(&self) -> Option<Vec<Offer>> {
        let around = SMALL | I | LATEST | STEP | WHAT | CHANGED;
        if self.asks || self.forbids() || !self.has(UNDO) || !self.only(UNDO | around) {
            return None;
        }
        if self.returns()
            && let Some(change) = (self.past.undone)()
        {
            // Undoing one more thing would be the opposite of what they want.
            let by = match change.since {
                Some(Since::Undone { by: Some(by), .. }) => by,
                _ => change.seq,
            };
            let label = match change.removed {
                true => "Delete it again",
                false => "Bring it back",
            };
            let deed = Deed::Undo { change: Some(by) };
            return Some(vec![offer(label, change.sentence, deed)]);
        }
        Some(vec![match (self.past.undoable)() {
            Some(change) => offer(
                "Undo the last change",
                change.sentence,
                Deed::Undo {
                    change: Some(change.seq),
                },
            ),
            None => offer(
                "There is nothing to undo",
                "Show everything that changed.",
                Deed::ShowHistory,
            ),
        }])
    }

    fn changes(&self) -> Option<Vec<Offer>> {
        let around = SMALL | I | IS | WHAT | WHEN | LATEST | SHOW | CHANGE | PLACE | PROJECT | DONE;
        // Elsewhere, files are documents of theirs.
        let projects = self.projects();
        let around = if projects.is_empty() {
            around
        } else {
            around | FILES
        };
        // "The new files" changed. "A new file" is still to come.
        let one = self.says("file");
        let ways = CHANGES | CHANGED | DIFF | if one { Roles::NONE } else { OTHER };
        // "What can I change" asks for something else.
        if !self.only(around | ways) || self.forbids() || self.says("can") {
            return None;
        }
        // "What did I change", "show me what changed", "show changed files", "what is different"
        let told = self.has(WHAT | FILES | ALL) && self.has(ways);
        // "What did I just do"
        let done = self.says("did") && self.says("do") || self.says("have") && self.says("done");
        let small = SMALL | I | WHAT | LATEST | DONE;
        let done = done && self.has(WHAT) && self.has(I) && self.only(small) && !self.says("to");
        if self.has(DONE) && !done {
            return None;
        }
        // "What did Kite change", "what did you change"
        let mine = !["did", "have"].iter().any(|word| self.says(word)) || self.has(I);
        let asked = !self.asks || mine && self.said[0].roles.meets(WHAT);
        if !asked || !told && !done && !self.has(CHANGES | DIFF) || self.count(PLACE) > 1 {
            return None;
        }
        let history = offer(
            "Show everything that changed",
            "The newest first, with the way back.",
            Deed::ShowHistory,
        );
        let compared = projects.into_iter().map(|(place, project)| {
            let label = format!("Show what changed in {}", called(place));
            let line = place.standing.line.clone();
            offer(
                label,
                line,
                Deed::Compare {
                    project,
                    path: None,
                },
            )
        });
        let compared: Vec<Offer> = compared.collect();
        let dated = self
            .said
            .iter()
            .any(|w| w.roles.meets(WHEN) && w.text != "now");
        if self.has(DIFF) {
            return Some(compared).filter(|all| !all.is_empty());
        }
        // "My history" is all of it, and the comparison only the files.
        Some(if dated || self.says("history") {
            [vec![history], compared].concat()
        } else {
            [compared, vec![history]].concat()
        })
    }

    /// Offers other sizes, where that changes anything.
    fn sizes(&self, which: &[Sized], to: impl Fn(i32, i32) -> i32) -> Vec<Offer> {
        let settings = &self.here.settings;
        let usual = Settings::default();
        let offers = which.iter().map(|which| {
            let (now, usual, sizes) = match which {
                Sized::Text => (settings.text_size, usual.text_size, Settings::TEXT_SIZES),
                Sized::Code => (settings.code_size, usual.code_size, Settings::CODE_SIZES),
            };
            let least = i32::from(*sizes.start());
            let most = i32::from(*sizes.end());
            let asked = to(i32::from(now), i32::from(usual));
            let size = u8::try_from(asked.clamp(least, most)).unwrap_or(now);
            let (name, about, effect) = match which {
                Sized::Text => ("the text", SettingName::TextSize, "Everything except code."),
                Sized::Code => (
                    "code",
                    SettingName::CodeSize,
                    "Code, differences and terminals.",
                ),
            };
            if size == now {
                let ends = if asked > most {
                    "is as large as it gets"
                } else if asked < least {
                    "is as small as it gets"
                } else {
                    "already has this size"
                };
                let name = if *which == Sized::Text {
                    "The text"
                } else {
                    "Code"
                };
                return (false, already(about, format!("{name} {ends}, {now}")));
            }
            let set = |size| match which {
                Sized::Text => Setting::TextSize(size),
                Sized::Code => Setting::CodeSize(size),
            };
            let way = if size > now { "larger" } else { "smaller" };
            let effect = match i32::from(size) {
                size if size == asked => effect,
                _ if asked > most => "That's as large as it gets.",
                _ => "That's as small as it gets.",
            };
            let label = format!("Make {name} {way}, {now} to {size}");
            let deed = Deed::Set {
                to: set(size),
                was: set(now),
            };
            (true, offer(label, effect, deed))
        });
        let offers: Vec<(bool, Offer)> = offers.collect();
        let any = offers.iter().any(|(changes, _)| *changes);
        let kept = offers.into_iter().filter(|(changes, _)| *changes || !any);
        kept.map(|(_, offer)| offer).collect()
    }

    fn size(&self) -> Option<Vec<Offer>> {
        let subject = TEXT | CODE | TERMINAL | FRAME | SIZE;
        let ways = BIGGER | SMALLER | UP | DOWN | MOST | LEAST | USUAL | NUMBER;
        let around = SMALL | I | CHANGE | GO | TOO | BIT | LOTS | BY | IS | NOT | BACK;
        let too = self.has(TOO);
        let around = if too { around | READ } else { around };
        if self.asks || !self.only(subject | ways | around) || self.forbids() {
            return None;
        }
        // "The text is bigger now" only says so.
        if self.has(IS) && !too {
            return None;
        }
        let named = self.has(subject);
        let sized = self.has(SIZE);
        let grows = self.has(BIGGER) || sized && self.has(UP);
        let shrinks = self.has(SMALLER) || sized && self.has(DOWN);
        let which: &[Sized] = if self.has(CODE | TERMINAL) {
            &[Sized::Code]
        } else if self.has(FRAME) {
            &[Sized::Text]
        } else if self.here.in_code {
            &[Sized::Code, Sized::Text]
        } else {
            &[Sized::Text, Sized::Code]
        };
        let terminal = self.has(TERMINAL) && !self.has(TEXT | SIZE);
        if named && self.has(MOST | LEAST) {
            let far = if self.has(MOST) { i32::MAX } else { i32::MIN };
            return Some(self.sizes(which, |_, _| far));
        }
        if named && self.has(USUAL) {
            return Some(self.sizes(which, |_, usual| usual));
        }
        let number = self.number().map(|n| i32::try_from(n).unwrap_or(i32::MAX));
        if grows != shrinks {
            // "Small text" wishes for it, and "the small text" names something.
            let plain = self.said.iter().any(|w| w.roles.meets(BIG));
            let wished = too || self.has(CHANGE) || self.wishes();
            if plain && !wished && (!named || self.says("the")) {
                return None;
            }
            if !named && !self.only(BIGGER | SMALLER | around) || terminal && !too {
                return None;
            }
            // "Too small" wants it larger.
            let grows = grows != (too || self.has(NOT));
            let absolute = number.filter(|n| *n >= 8 && !self.has(BY));
            if let Some(size) = absolute {
                return Some(self.sizes(which, |_, _| size));
            }
            let step = match number {
                Some(n) => n,
                None if self.has(BIT) => 1,
                None if self.has(LOTS) => 2 * LARGER,
                None => LARGER,
            };
            let step = if grows { step } else { -step };
            return Some(self.sizes(which, |now, _| now.saturating_add(step)));
        }
        if grows || too || self.has(NOT | UP | DOWN) {
            return None;
        }
        // "Terminal 2" is none of ours, and neither is "size 42".
        let readable = |n: &i32| sized || (6..=72).contains(n);
        if let Some(size) = number.filter(readable) {
            let known = self.has(TEXT | CODE) || terminal && sized;
            return known.then(|| self.sizes(which, |_, _| size));
        }
        // "Text size", "make the text": what it could become.
        let begun = sized || self.has(CHANGE);
        if number.is_some() || !begun || terminal || !self.has(TEXT | CODE | FRAME) {
            return None;
        }
        let which = &which[..1];
        let mut all = self.sizes(which, |now, _| now + LARGER);
        all.extend(self.sizes(which, |now, _| now - LARGER));
        all.retain(|offer| matches!(offer.deed, Deed::Set { .. }));
        all.push(match which {
            [Sized::Code] => choices(SettingName::CodeSize, "Choose a size for code"),
            _ => choices(SettingName::TextSize, "Choose a size for the text"),
        });
        Some(all)
    }

    /// "Which themes are there", "what keys can I use": wants to see what there is. Any other
    /// question is about something else.
    fn asks_for_choices(&self) -> bool {
        // "Which colours do we use" is about their work.
        let there = ["there", "can", "you"];
        let all = self.said[0].roles.meets(WHAT) && there.iter().any(|word| self.says(word));
        !self.asks || all && !self.has(NAMED_THEME)
    }

    /// "I want", "I'd like", "can I have"
    fn wishes(&self) -> bool {
        ["want", "need", "like", "prefer", "give"]
            .iter()
            .any(|word| self.says(word))
    }

    fn light(&self) -> Option<Vec<Offer>> {
        let flips = OFF | NOT | STOP | TOO;
        let around = SMALL | I | CHANGE | SHOW | GO | ON | START | BIT | LOTS | IS | COLOURS | BACK;
        let around = if self.has(TOO) { around | READ } else { around };
        let modes = DARK | LIGHT | HOUR | AUTO | LIKE_COMPUTER | MODE | TOGGLE;
        if self.asks || !self.only(modes | around | flips) || self.forbids() {
            return None;
        }
        if self.has(IS) && !self.has(TOO) {
            return None;
        }
        if self.has(TOO) && self.has(OFF | NOT | STOP) {
            return None;
        }
        // "The dark mode toggle" is a thing.
        let toggles = self.said.iter().position(|w| w.roles.meets(TOGGLE));
        if toggles.is_some_and(|at| at > 0 && self.said[at - 1].roles.meets(MODE | DARK | LIGHT)) {
            return None;
        }
        let at_night = |w: &Said| matches!(w.text.as_str(), "night" | "black");
        let hour = self.said.iter().find(|w| w.roles.meets(HOUR));
        // "Night" and "white" by themselves are about something else.
        if hour.is_some() && !self.has(MODE) {
            return None;
        }
        let dark = self.has(DARK) || hour.is_some_and(at_night);
        let light = self.has(LIGHT) || hour.is_some_and(|w| !at_night(w));
        // "Turn on the light"
        let thing = self.said.windows(2).any(|w| {
            let noun = matches!(w[1].text.as_str(), "light" | "dark");
            noun && matches!(w[0].text.as_str(), "the" | "a" | "my" | "that")
        });
        if thing && !self.has(MODE | COLOURS) {
            return None;
        }
        let now = self.here.settings.appearance;
        let set = |to: Appearance| {
            let (label, is_so) = match to {
                Appearance::Dark => ("Make it dark", "It's already dark"),
                Appearance::Light => ("Make it light", "It's already light"),
                Appearance::Auto => (
                    "Make it light or dark like your computer",
                    "It already follows your computer",
                ),
            };
            if to == now {
                return already(SettingName::Appearance, is_so);
            }
            let effect = match now {
                Appearance::Dark => "It's dark now.",
                Appearance::Light => "It's light now.",
                Appearance::Auto => "It follows your computer now.",
            };
            let deed = Deed::Set {
                to: Setting::Appearance(to),
                was: Setting::Appearance(now),
            };
            offer(label, effect, deed)
        };
        if self.has(LIKE_COMPUTER) || self.has(AUTO) && (dark || light || self.has(MODE)) {
            return Some(vec![set(Appearance::Auto)]);
        }
        if self.has(TOGGLE) && (dark || light || self.has(MODE)) {
            return Some(match now {
                Appearance::Light => vec![set(Appearance::Dark)],
                Appearance::Dark => vec![set(Appearance::Light)],
                Appearance::Auto => vec![set(Appearance::Dark), set(Appearance::Light)],
            });
        }
        if dark && light {
            let either = "Choose light or dark";
            return Some(vec![choices(SettingName::Appearance, either)]);
        }
        if !dark && !light {
            return None;
        }
        // "Turn off dark mode", "too bright", "less dark"
        let dark = dark != (self.count(flips) % 2 == 1);
        Some(vec![set(if dark {
            Appearance::Dark
        } else {
            Appearance::Light
        })])
    }

    fn wrap(&self) -> Option<Vec<Offer>> {
        let around = SMALL | I | CHANGE | LINE | LONG | CODE | TEXT;
        let flips = OFF | NOT | STOP;
        let ways = WRAP | RUN_ON | ON | START | TOGGLE;
        if self.asks || !self.only(around | flips | ways) || !self.has(WRAP | RUN_ON) {
            return None;
        }
        // "Wrap up the launch" starts nothing.
        let wraps = self.said.iter().position(|w| w.roles.meets(WRAP | RUN_ON));
        let after = &self.said[wraps?..];
        let starts = |w: &Said| w.roles.meets(START | STOP) && !w.roles.meets(ON | OFF);
        if after.iter().any(|w| starts(w) || w.text == "up") {
            return None;
        }
        let lines = self.has(LINE | CODE | TEXT) || self.said.iter().any(|w| w.text.contains(' '));
        // "Wrap it" is about a present, or a piece of code.
        let thing = ["it", "this", "that", "them"]
            .iter()
            .any(|word| self.says(word));
        if self.has(RUN_ON) && !self.has(LINE) || thing && !lines {
            return None;
        }
        let now = self.here.settings.wrap_lines;
        let wrap = if self.has(TOGGLE) {
            !now
        } else {
            !self.has(RUN_ON) && !self.has(flips)
        };
        if wrap == now {
            let is_so = match now {
                true => "Long lines wrap already",
                false => "Long lines already run on",
            };
            return Some(vec![already(SettingName::WrapLines, is_so)]);
        }
        let (label, effect) = match wrap {
            true => ("Wrap long lines of code", "They run on now."),
            false => ("Let long lines of code run on", "They wrap now."),
        };
        let deed = Deed::Set {
            to: Setting::WrapLines(wrap),
            was: Setting::WrapLines(now),
        };
        Some(vec![offer(label, effect, deed)])
    }

    fn motion(&self) -> Option<Vec<Offer>> {
        let around = SMALL | I | CHANGE | BIT | LOTS | MODE | SHOW;
        let less = OFF | NOT | STOP | CALM | DOWN | TOO;
        // "Show all movement"
        let all = if self.has(SHOW) { ALL } else { Roles::NONE };
        let more = ON | START | FULL | UP | all;
        if self.asks || !self.only(around | less | more | MOTION) || !self.has(MOTION) {
            return None;
        }
        let now = self.here.settings.motion;
        let to = match (self.has(less), self.has(more)) {
            (true, _) => MotionPreference::Calm,
            (false, true) => MotionPreference::Full,
            _ => return Some(vec![choices(SettingName::Motion, "Choose how things move")]),
        };
        let (label, is_so) = match to {
            MotionPreference::Full => ("Show all movement", "All movement is shown already"),
            _ => ("Calm the movement down", "Movement is already calm"),
        };
        if to == now {
            return Some(vec![already(SettingName::Motion, is_so)]);
        }
        let effect = match now {
            MotionPreference::Auto => "It follows your computer now.",
            MotionPreference::Full => "All of it is shown now.",
            MotionPreference::Calm => "It's calm now.",
        };
        let deed = Deed::Set {
            to: Setting::Motion(to),
            was: Setting::Motion(now),
        };
        Some(vec![offer(label, effect, deed)])
    }

    fn theme(&self) -> Option<Vec<Offer>> {
        let around = SMALL | I | CHANGE | GO | SHOW | OTHER | ON | SETTINGS | WHAT | IS;
        let themes = THEME | COLOURS | MODE | NAMED_THEME;
        if !self.asks_for_choices() || !self.only(around | themes) || self.forbids() {
            return None;
        }
        let now = self.here.settings.theme.as_str();
        let name = |id: &str| {
            let (first, rest) = id.split_at(1.min(id.len()));
            format!("{}{rest}", first.to_uppercase())
        };
        if let Some(named) = self.said.iter().find(|w| w.roles.meets(NAMED_THEME)) {
            let id = said::theme(&named.text)?;
            if id == now {
                let is_so = format!("The colours are already {}", name(id));
                return Some(vec![already(SettingName::Theme, is_so)]);
            }
            let label = format!("Change the colours to {}", name(id));
            let effect = format!("They're {} now.", name(now));
            let deed = Deed::Set {
                to: Setting::Theme(id.into()),
                was: Setting::Theme(now.into()),
            };
            return Some(vec![offer(label, effect, deed)]);
        }
        let wished =
            self.has(CHANGE | SHOW | OTHER | SETTINGS) || self.asks || self.said.len() == 1;
        (self.has(THEME | COLOURS) && wished)
            .then(|| vec![choices(SettingName::Theme, "Choose other colours")])
    }

    fn settings(&self) -> Option<Vec<Offer>> {
        let around = SMALL | I | CHANGE | GO | SHOW | ALL | IS | WHERE;
        let abouts = TEXT | SIZE | CODE | WRAP | LINE | MOTION | MODE;
        // "What can I change", "show me what I can change"
        let what = self.has(WHAT) && self.says("can") && self.says("change");
        if what && self.only(SMALL | I | SHOW | WHAT | CHANGE) {
            return Some(vec![all_settings()]);
        }
        let asked = !self.asks || self.said[0].roles.meets(WHERE);
        if !asked || !self.only(around | abouts | SETTINGS) || self.forbids() {
            return None;
        }
        let about = [
            (WRAP, SettingName::WrapLines, "Choose how long lines go on"),
            (CODE, SettingName::CodeSize, "Choose a size for code"),
            (
                TEXT | SIZE,
                SettingName::TextSize,
                "Choose a size for the text",
            ),
            (MOTION, SettingName::Motion, "Choose how things move"),
            (THEME, SettingName::Theme, "Choose other colours"),
            (MODE, SettingName::Appearance, "Choose light or dark"),
        ];
        let about = about.into_iter().find(|(roles, ..)| self.has(*roles));
        if !self.has(SETTINGS) {
            // "Change the appearance"
            let begun = self.has(CHANGE | SHOW) && !self.has(abouts_but_mode());
            let (_, about, label) =
                about.filter(|(_, about, _)| begun && *about == SettingName::Appearance)?;
            return Some(vec![choices(about, label)]);
        }
        Some(vec![match about {
            Some((_, about, label)) => choices(about, label),
            None => all_settings(),
        }])
    }

    fn help(&self) -> Option<Vec<Offer>> {
        let around = SMALL | I | SHOW | WHAT | CHANGE;
        // "What are the shortcuts", but not "help is on the way"
        let around = if self.asks { around | IS } else { around };
        let asked = !self.asks || self.said[0].roles.meets(WHAT);
        (asked && self.has(HELP) && self.only(around | HELP)).then(|| vec![help()])
    }

    fn server(&self) -> Option<Vec<Offer>> {
        let ways = START | STOP | RESTART | ON | OFF | UP | DOWN;
        let around = SMALL | I | PLACE | PROJECT | GO | CHANGE;
        let server = self.has(SERVER) || self.has(DEV) && self.has(START);
        if self.asks || !server || !self.only(ways | around | SERVER | DEV) || self.forbids() {
            return None;
        }
        let what = if self.has(RESTART) {
            "restart a dev server"
        } else if self.has(STOP | OFF | DOWN) {
            "stop a dev server"
        } else if self.has(START | ON | UP) {
            "start a dev server"
        } else {
            return None;
        };
        let mut all = vec![not_possible(what, WhyNot::Yet)];
        all.extend(self.projects().into_iter().map(|(place, project)| {
            let label = format!("Open a terminal in {}", called(place));
            offer(
                label,
                "You can do it there.",
                Deed::OpenTerminal { project },
            )
        }));
        Some(all)
    }

    fn terminal(&self) -> Option<Vec<Offer>> {
        let around = SMALL | I | SHOW | GO | START | OTHER | PLACE | PROJECT;
        if self.asks || !self.has(TERMINAL) || !self.only(around | TERMINAL) {
            return None;
        }
        // Without a project there is one in each of them.
        let mut places = self.places();
        if places.is_empty() {
            places = self.here.places.iter().collect();
        }
        let all = places.into_iter().filter_map(|place| {
            let Some(project) = place.project.clone() else {
                return self.has(PLACE).then(|| go_to(place));
            };
            let label = format!("Open a terminal in {}", called(place));
            Some(offer(label, "", Deed::OpenTerminal { project }))
        });
        Some(all.collect())
    }

    /// Nothing is closed by asking for it, and there is a key for that.
    fn leave(&self) -> Option<Vec<Offer>> {
        if self.asks || !self.has(CLOSE) || !self.only(SMALL | CLOSE | ALL) {
            return None;
        }
        let effect = "Esc goes back, and closes what you opened.";
        Some(vec![offer("Help with keys", effect, Deed::Help)])
    }

    /// Who answers. The person still signs in themselves.
    fn provider(&self) -> Option<Vec<Offer>> {
        let known = [
            (CLAUDE, ProviderId::Claude, "Claude"),
            (GPT, ProviderId::Gpt, "GPT"),
            (COPILOT, ProviderId::Copilot, "Copilot"),
        ];
        let around = SMALL | I | CHANGE | GO | SHOW | START | USED | ANSWER | CONNECT | OFF;
        let named = CLAUDE | GPT | COPILOT;
        let choices = |label| vec![choices(SettingName::Provider, label)];
        if self.says("who answers") && self.only(around) && !self.asks {
            return Some(choices("Choose who answers"));
        }
        if self.asks || self.count(named) != 1 || !self.only(around | named) || self.forbids() {
            return None;
        }
        let (_, provider, name) = known.into_iter().find(|(role, ..)| self.has(*role))?;
        if !self.has(CONNECT) {
            let wished = self.has(CHANGE | GO | START | USED | ANSWER);
            return wished.then(|| choices("Choose who answers"));
        }
        Some(vec![if self.has(OFF) {
            Offer {
                way_back: false,
                ..offer(
                    format!("Disconnect {name}"),
                    "AkashOS forgets your sign-in there.",
                    Deed::Disconnect { provider },
                )
            }
        } else {
            let label = format!("Connect {name}");
            offer(
                label,
                "You sign in there yourself.",
                Deed::Connect { provider },
            )
        }])
    }

    fn port(&self) -> Option<Vec<Offer>> {
        if self.asks || !self.has(PORT) || !self.only(SMALL | I | SHOW | GO | PORT | NUMBER) {
            return None;
        }
        let port = u16::try_from(self.number()?)
            .ok()
            .filter(|port| *port > 0)?;
        let label = format!("Open localhost:{port}");
        let effect = "A server on this computer.";
        Some(vec![offer(label, effect, Deed::OpenServer { port })])
    }

    fn machine(&self) -> Option<Vec<Offer>> {
        let around = SMALL | I | IS | WHAT | HOW | WHY | WHEN | LOTS | USED | COMPUTER | CHANGE;
        let around = around | SHOW | GO;
        // "How much space is left" is about the disk.
        let space = self.has(STORAGE) || self.has(SPACE) && self.has(HOW) && self.has(USED);
        let storage = if space { STORAGE | SPACE } else { STORAGE };
        let parts = SLOW | MEMORY | PROCESSOR | NETWORK | storage;
        if !self.has(parts) || !self.only(around | parts | FULL | ALL) {
            return None;
        }
        let asked = self.has(USED | HOW) || self.has(WHAT) && self.has(GO);
        let (about, label) = if self.has(SLOW) && self.has(IS | WHY | WHAT) {
            (MachineQuestion::WhySlow, "Why it's slow")
        } else if space {
            (MachineQuestion::Storage, "Show how much space is left")
        } else if self.has(MEMORY) && asked {
            (MachineQuestion::Memory, "Show how much memory is in use")
        } else if self.has(PROCESSOR) {
            (
                MachineQuestion::Processor,
                "Show what keeps the processor busy",
            )
        } else if self.has(NETWORK) && asked {
            (MachineQuestion::Network, "Show what goes over the network")
        } else {
            return None;
        };
        let effect = "What AkashOS can measure.";
        Some(vec![offer(label, effect, Deed::ShowMachine { about })])
    }

    fn out_of_reach(&self) -> Option<Vec<Offer>> {
        let around = SMALL
            | I
            | CHANGE
            | ON
            | OFF
            | UP
            | DOWN
            | NUMBER
            | BY
            | BIT
            | LOTS
            | CONNECT
            | COMPUTER
            | IS
            | TOO
            | NOT;
        let parts = SOUND | BRIGHTNESS | WIFI | BLUETOOTH | SLEEP | LOCK | RESTART | STOP;
        if self.asks || !self.has(parts) || !self.only(around | parts) || self.forbids() {
            return None;
        }
        // "Sound", "sleep" and "stop" can be about anything.
        let alone = self.said.len() == 1;
        let computer = self.has(COMPUTER);
        let powers = ["shut down", "power off"]
            .iter()
            .any(|word| self.says(word));
        let what = if self.has(SOUND) && !(alone && self.says("sound")) {
            "change the volume"
        } else if self.has(BRIGHTNESS) {
            "change the brightness"
        } else if self.has(WIFI) {
            "manage Wi-Fi"
        } else if self.has(BLUETOOTH) {
            "manage Bluetooth"
        } else if self.has(SLEEP) && computer {
            "put the computer to sleep"
        } else if self.has(LOCK) {
            "lock the screen"
        } else if self.has(RESTART) {
            "restart the computer"
        } else if powers || self.has(STOP | OFF) && computer {
            "shut down the computer"
        } else {
            return None;
        };
        Some(vec![not_possible(what, WhyNot::OutOfReach)])
    }
}

fn all_settings() -> Offer {
    let deed = Deed::ShowSettings { about: None };
    offer("Show all settings", "Everything you can change.", deed)
}

fn abouts_but_mode() -> Roles {
    TEXT | SIZE | CODE | WRAP | LINE | MOTION
}

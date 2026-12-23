//! Tells an instruction from a question.
//!
//! AkashOS finds things and shows them. When the first verb asks for anything else, that has to
//! be said. English then tells whether something that is already here was meant: "print the
//! floor plan" names one thing, "book a table" and "order more brass" ask for something new. A
//! word in common is never enough.

use akash_proto::ItemKind::{self, Email, Event, File, Media, Note, Todo};

use super::{
    lexicon::{Sense, lexicon},
    when::{could_name, number},
    words::{Gap, Word, slip, stem},
};
use crate::gather::world::World;

/// What may be shown beside the answer that something can't be done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum About {
    /// One of these, if it was named.
    These(&'static [ItemKind]),
    /// One of these, or else what that person is waiting for.
    Somebody(&'static [ItemKind]),
    /// Something new. Only a title said in full means something that is here.
    New,
    /// The screen, the house or the world outside.
    Nothing,
}
use About::{New, Nothing, Somebody, These};

/// Something AkashOS was told to do, and doesn't do.
#[derive(Debug, Clone)]
pub(crate) struct Deed {
    /// "AkashOS can't ... yet"
    pub what: &'static str,
    /// The verb, by its stem.
    pub verb: String,
    pub about: About,
    /// What it was to be done to, as it was named. The most words come first.
    pub objects: Vec<Vec<Word>>,
    /// "Print it": whatever is on the wall.
    pub this: bool,
    /// Who it was for.
    pub to: Option<usize>,
    /// The stems of everything that was said, to compare with whole titles.
    pub said: Vec<String>,
}

/// What each verb would take, what it is done to, and the verbs. Two words are joined by `_`.
const DEEDS: &[(&str, About, &str)] = &[
    (
        "make calls",
        Somebody(&[Event, Todo, Email]),
        "call ring phone dial facetime",
    ),
    (
        "send messages",
        Somebody(&[]),
        "text message whatsapp dm ping thank congratulate notify inform warn greet invite",
    ),
    (
        "reply for you",
        Somebody(&[Email]),
        "reply respond answer accept decline rsvp",
    ),
    (
        "send things",
        Somebody(&[File, Email, Note, Media]),
        "send forward email mail fax ship deliver",
    ),
    (
        "write for you",
        Somebody(&[]),
        "write draft compose dictate",
    ),
    (
        "share things",
        These(&[File, Media, Note, Email, Event]),
        "share",
    ),
    (
        "make payments",
        These(&[Todo, Email]),
        "pay transfer wire donate refund reimburse",
    ),
    ("translate", These(&[File, Note, Email]), "translate"),
    (
        "delete things",
        These(&[File, Media, Note, Email, Todo, Event]),
        "delete remove erase trash discard get_rid_of throw_away throw_out",
    ),
    (
        "tidy up for you",
        These(&[Email, File, Todo]),
        "archive organise organize tidy tidy_up clean_up clear_up declutter sort sort_out empty",
    ),
    (
        "change things for you",
        These(&[File, Note, Event, Todo, Media]),
        "edit change update replace correct modify adjust amend revise crop rewrite rephrase
         reword proofread shorten fix",
    ),
    (
        "move things",
        These(&[Event, File, Todo, Note, Media]),
        "move reschedule postpone shift push_back bring_forward",
    ),
    ("rename things", These(&[File, Note, Media]), "rename"),
    (
        "cancel things",
        These(&[Event, Email, Todo]),
        "cancel call_off",
    ),
    (
        "print",
        These(&[File, Note, Media, Email]),
        "print scan photocopy",
    ),
    ("sign things", These(&[File, Todo]), "sign"),
    (
        "tick things off for you",
        These(&[Todo]),
        "tick tick_off check_off cross_off complete finish",
    ),
    (
        "mark things for you",
        These(&[Email, Todo]),
        "mark star flag snooze label tag",
    ),
    (
        "download or install things",
        These(&[File, Media]),
        "download upload install uninstall upgrade import export sync attach back_up",
    ),
    (
        "manage subscriptions",
        These(&[Email]),
        "unsubscribe subscribe",
    ),
    ("play anything", These(&[Media]), "play listen"),
    ("order things", New, "order buy purchase"),
    ("book things", New, "book reserve hire rent"),
    ("add to your calendar", New, "schedule arrange"),
    ("plan things for you", New, "plan"),
    (
        "make things for you",
        New,
        "create generate build produce invent design paint sketch draw",
    ),
    (
        "add things for you",
        New,
        "add append insert save store bookmark log",
    ),
    (
        "take notes for you",
        New,
        "jot write_down note_down put_down",
    ),
    ("record things", New, "record"),
    ("post things", New, "post tweet publish"),
    (
        "come up with things for you",
        New,
        "suggest recommend brainstorm think_of think_up come_up_with",
    ),
    ("choose for you", New, "choose pick decide"),
    (
        "do sums",
        These(&[File, Note]),
        "calculate compute multiply divide subtract add_up",
    ),
    ("convert things", New, "convert"),
    ("search the web", Nothing, "google bing browse"),
    ("sing", Nothing, "sing hum"),
    ("set alarms or timers", Nothing, "wake wake_up"),
    (
        "control this computer",
        Nothing,
        "restart reboot mute unmute shut_down power_off power_down",
    ),
    ("work on code", Nothing, "commit deploy compile debug"),
    (
        "turn things on or off",
        Nothing,
        "turn switch dim brighten lock unlock",
    ),
    (
        "close things from here",
        Nothing,
        "close quit exit hide dismiss minimise minimize clear",
    ),
    (
        "change the view from here",
        Nothing,
        "zoom_in zoom_out scroll pin unpin maximise maximize enlarge shrink resize rotate swap align",
    ),
    ("undo things", Nothing, "undo redo revert"),
    (
        "do that",
        New,
        "cook bake wash feed water iron drive walk clean hoover vacuum mow boil warm pour mend
         stop pause resume rewind pick_up drop_off",
    ),
];

/// Verbs that are as often a thing. They need something they are done to: "order more brass",
/// and not "order history".
const LOOSE: &str = "call ring phone text order book print play pay scan forward invite";

/// Verbs that are more often a thing, or describe one. A noun after them is not enough:
/// "launch party", "water bill", "complete list".
const STRICT: &str = "post plan design paint water clean mark change update share fix lock save store
    sort clear close complete finish answer message mail email reply draft label tag star flag wash
    iron drive walk warm sign move ship schedule log wire hire rent build sketch draw empty tick swap
    mute stop pause note correct switch listen wake import export transfer decline pin record pick
    boil exit";

/// What a thing is called when it comes after another: "order form", "call sheet".
const HEADS: &str = "recommendation recommendations suggestion suggestions confirmations
    recording recordings settings tracking list club shop store sheet form number numbers confirmation history status total
    value log time times date dates quality run proof proofs size results report office code bill
    messages price prices details centre center cover review summary count schedule button options
    plans ideas brief system language player sales day week night party order test tests card cards
    chart request requests title titles author name names page pages link back up off out down rate by
    of for from with about at on in to is are was were and or as than into";

const OBJECTS: &str =
    "a an the some any this that these those it my our his her their your him them me
    us everything everyone everybody all every both another more several two three four five six
    seven eight nine ten something someone somebody anyone anything one";

/// What people say before they get to the point.
const MANNERS: &[&str] = &[
    "do me a favour and",
    "do me a favor and",
    "be so kind as to",
    "i would love you to",
    "i would like you to",
    "i want you to",
    "i need you to",
    "i would love to",
    "i would like to",
    "we would like to",
    "i want to",
    "we want to",
    "i wanna",
    "would you mind",
    "go ahead and",
    "feel free to",
    "make sure to",
    "make sure you",
    "help me to",
    "help me",
    "can you",
    "could you",
    "would you",
    "will you",
    "can we",
    "could we",
    "you can",
    "you should",
    "time to",
    "try to",
    "try and",
    "let us",
    "hey",
    "hi",
    "hello",
    "so",
    "ok",
    "okay",
    "please",
    "sorry",
    "now",
    "just",
    "then",
    "and",
    "also",
    "quickly",
    "kindly",
    "maybe",
    "akash",
    "akashos",
    "computer",
];

/// Programs and places on the web, by the names people open them by.
const APPS: &str =
    "terminal shell console browser chrome firefox safari edge spotify netflix youtube
    slack discord zoom teams skype whatsapp signal telegram word excel powerpoint photoshop figma
    notion obsidian vscode editor calculator finder explorer settings preferences github gmail
    outlook instagram facebook twitter tiktok linkedin google amazon steam app apps website internet
    wifi bluetooth tab window vs code";

/// Things made of what is already here, which AkashOS does show.
const SHOWN: &str =
    "chart graph plot list table summary overview comparison timeline curve line bar
    bars briefing digest recap rundown breakdown histogram";

/// Asks for an answer, whatever the verb before it: "sort out which emails are important".
const ASKING: &str = "which what who whose how when where why whether";

fn has(row: &str, word: &str) -> bool {
    row.split_whitespace().any(|w| w == word)
}

/// Whether this could be an instruction with a slip in it. Most requests start with a word that
/// rules it out, and correcting the rest takes time.
pub(crate) fn could_slip(words: &[Word]) -> bool {
    let first = plain(words).first();
    first.is_some_and(|w| {
        let known = lexicon().knows(&w.text) || lexicon().english(&w.text);
        has("open launch start close go", &w.text) || !known && verb_meant(&w.text).is_some()
    })
}

/// The verb somebody meant when they mistyped one.
pub(crate) fn verb_meant(typed: &str) -> Option<&'static str> {
    let verbs = DEEDS
        .iter()
        .flat_map(|(.., verbs)| verbs.split_whitespace());
    let near = verbs.filter(|verb| verb.len() > 3 && !verb.contains('_'));
    let near = near.filter_map(|verb| Some((slip(typed, verb)?, verb)));
    let best = near.min_by_key(|(mistakes, _)| *mistakes);
    best.filter(|(mistakes, _)| *mistakes < 2)
        .map(|(_, verb)| verb)
}

/// Whether this is the name of a program: a whole word, whatever else begins like it.
pub(crate) fn is_app(word: &str) -> bool {
    has(APPS, word)
}

/// What a word in progress could still become after a verb: "close everyt".
pub(crate) fn object_begun(typed: &str) -> Option<&'static str> {
    let mut objects = OBJECTS.split_whitespace();
    objects.find(|word| typed.len() > 2 && word.starts_with(typed))
}

fn text(words: &[Word], at: usize) -> &str {
    words.get(at).map_or("", |w| w.text.as_str())
}

/// Whether these words come first, one after the other.
fn begins(words: &[Word], said: &str) -> bool {
    let mut at = 0;
    said.split(' ').all(|word| {
        at += 1;
        text(words, at - 1) == word
    })
}

fn plain(mut words: &[Word]) -> &[Word] {
    while let Some(said) = MANNERS.iter().find(|said| begins(words, said)) {
        words = &words[said.split(' ').count()..];
    }
    words
}

/// What AkashOS was told to do, if it doesn't do that. `None` for whatever it can look for.
pub(crate) fn read(request: &str, words: &[Word], world: &World) -> Option<Deed> {
    let said = words.iter().map(|w| w.stem.clone()).collect();
    let polite = plain(words);
    let found = if is_sum(request) {
        Some(("do sums", Nothing, &polite[..0]))
    } else {
        order(polite, world).or_else(|| Some((elsewhere(polite, world)?, Nothing, &polite[..0])))
    };
    let (what, about, rest) = found?;
    let mut whom = rest.iter().take(6).filter(|w| !w.owner);
    let to = whom.find_map(|w| world.person(w).or_else(|| world.role_of(w)));
    Some(Deed {
        what,
        verb: polite.first().map_or_else(String::new, |w| w.stem.clone()),
        about,
        this: rest.len() < 3 && matches!(text(rest, 0), "it" | "this" | "that" | "them"),
        objects: objects(rest, world),
        to,
        said,
    })
}

/// The verb these words begin with, what it is done to, and the words after it.
fn order<'a>(words: &'a [Word], world: &World) -> Option<(&'static str, About, &'a [Word])> {
    let first = words.first().filter(|w| !w.owner)?;
    if let Some(found) = special(words, world) {
        return found;
    }
    let row = |verb: &str| DEEDS.iter().find(|(.., verbs)| has(verbs, verb));
    let joined = |n: usize| -> Option<String> {
        let words: Vec<&str> = words.get(..n)?.iter().map(|w| w.text.as_str()).collect();
        Some(words.join("_"))
    };
    let long = [3, 2]
        .into_iter()
        .find_map(|n| Some((n, row(&joined(n)?)?)));
    let base = || {
        // "Would you mind sending"
        let base = first.text.strip_suffix("ing")?;
        row(base).or_else(|| row(&format!("{base}e")))
    };
    let (n, (what, about, _)) = match long {
        Some(long) => long,
        None => (1, row(&first.text).or_else(base)?),
    };
    let rest = &words[n..];
    if n == 1 && !is_verb(&first.text, rest, world) || answers(what, rest, world) {
        return None;
    }
    Some((what, *about, rest))
}

/// Whether doing this comes down to showing something: "draw me the revenue", "order my tasks
/// by date", "plan my week", "sort out which emails are important".
fn answers(what: &str, rest: &[Word], world: &World) -> bool {
    let next = rest.iter().find(|w| !has("me us out up off", &w.text));
    let next = next.map_or("", |w| w.text.as_str());
    if has(ASKING, next) {
        return true;
    }
    let lexicon = lexicon();
    let sort = |w: &Word| {
        let kind = |s: &Sense| matches!(s, Sense::Kind(_) | Sense::Format);
        lexicon
            .senses(std::slice::from_ref(w))
            .is_some_and(|(_, s)| s.iter().any(kind))
    };
    let says = |row: &str| rest.iter().any(|w| has(row, &w.text));
    let number = |w: &Word| {
        let counted = [(w.stem.clone(), 1.0)];
        world.metrics.iter().any(|&m| world.counts(m, &counted))
    };
    match what {
        "make things for you" | "write for you" => shows(rest) || rest.iter().take(4).any(number),
        "order things" | "tidy up for you" | "add to your calendar" => {
            says("by") && rest.iter().any(sort)
        }
        "plan things for you" => {
            let days = "day week weekend morning afternoon evening today tomorrow";
            says(days) && rest.len() < 4
        }
        // "Share the photos with me"
        "share things" | "send things" => rest
            .windows(2)
            .any(|w| matches!(w[0].text.as_str(), "with" | "to") && has("me us", &w[1].text)),
        "reply for you" => has("me this", next) && rest.len() > 1 && !says("email mail message"),
        // "Pick the strongest day" has an answer. "Pick a photo for the cover" has not.
        "choose for you" => !has("a an one some something between", next),
        _ => false,
    }
}

/// Whether a word that could be a thing is something to do here, going by what follows.
fn is_verb(verb: &str, rest: &[Word], world: &World) -> bool {
    let (loose, strict) = (has(LOOSE, verb), has(STRICT, verb));
    if !loose && !strict {
        return true;
    }
    let Some(next) = rest.first().filter(|w| w.gap == Gap::Space) else {
        return false;
    };
    let person = world.person(next).is_some();
    // "Mail marcus sent", "orders people placed"
    if has("sent wrote said made placed got asked", text(rest, 1)) {
        return false;
    }
    // "Email kenji" and "mail theo sent" look for mail. "Email Kenji the budget" does not.
    if person && matches!(verb, "email" | "mail" | "message") {
        let more = text(rest, 1);
        return !next.owner && (has(OBJECTS, more) || has("that to saying about and i we", more));
    }
    if person || has(OBJECTS, &next.text) || number(&next.text).is_some() {
        return true;
    }
    // "Print out the budget", "send over the contract"
    if has("out over off through along", &next.text) && has(OBJECTS, text(rest, 1)) {
        return true;
    }
    // "Reply to Kenji", "write to the hotel"
    if next.text == "to" {
        return matches!(verb, "reply" | "listen") && rest.len() > 1;
    }
    let lexicon = lexicon();
    let kind = |s: &Sense| matches!(s, Sense::Kind(_) | Sense::Format | Sense::Shape(_));
    let senses = lexicon.senses(rest).map_or(&[][..], |(_, senses)| senses);
    if has(HEADS, &next.text) || could_name(&next.text) || senses.iter().any(kind) {
        return false;
    }
    let days = lexicon.days().any(|day| day == next.text);
    let known = world.knows(&next.stem) || lexicon.knows(&next.text);
    !days && (loose || !known) && !world.compound(&[&stem(verb), &next.stem])
}

/// "Make a chart of visits", "write me a summary": made of what is already here.
fn shows(rest: &[Word]) -> bool {
    let telling = |w: &&Word| !has(OBJECTS, &w.text) && w.text != "new" && w.text != "quick";
    let mut telling = rest.iter().take(5).filter(telling);
    telling.next().is_some_and(|w| has(SHOWN, &w.text))
        || telling.next().is_some_and(|w| has(SHOWN, &w.text))
}

type Order<'a> = Option<(&'static str, About, &'a [Word])>;

/// Verbs that mean something different with each thing they are said of. `Some(None)` for what
/// AkashOS does do.
fn special<'a>(words: &'a [Word], world: &World) -> Option<Order<'a>> {
    let at = |i: usize| text(words, i);
    let (verb, next) = (at(0), at(1));
    let rest = &words[1..];
    let any = |row: &str| rest.iter().any(|w| has(row, &w.text));
    let person = |i: usize| words.get(i).is_some_and(|w| world.person(w).is_some());
    let others = |i: usize| {
        person(i)
            || matches!(
                at(i),
                "him" | "her" | "them" | "everyone" | "everybody" | "people"
            )
    };
    let me = matches!(next, "me" | "us");
    // After "me": "get me a coffee", "make me a logo"
    let object = &words[(1 + usize::from(me)).min(words.len())..];
    let some = matches!(
        text(object, 0),
        "a" | "an" | "some" | "another" | "more" | "two" | "three"
    );
    let does = |what, about| Some(Some((what, about, rest)));
    let finds = Some(None);
    if any("claude gpt chatgpt copilot gemini siri alexa")
        && has("use ask switch connect try start open", verb)
    {
        return does("change which AI answers from here", Nothing);
    }
    if any("web internet online google wikipedia") && has("search look find check browse", verb) {
        return does("search the web", Nothing);
    }
    if any("volume brightness wifi bluetooth fullscreen") && has("turn set switch make put", verb)
        || rest.windows(2).any(|w| {
            matches!(w[0].text.as_str(), "dark" | "light" | "night") && w[1].text == "mode"
        })
    {
        return does("control this computer", Nothing);
    }
    if has("git npm cargo pip ssh sudo cd docker", verb) && words.len() > 1 {
        return does("run programs", Nothing);
    }
    if has("increase decrease raise lower reduce", verb) {
        let settings = "font text size zoom contrast speed volume brightness";
        return if any(settings) {
            does("change the view from here", Nothing)
        } else {
            finds
        };
    }
    // "Louder", "bigger": by itself this is about the screen or the sound.
    if words.len() == 1 && has("louder quieter bigger smaller larger brighter darker", verb) {
        return does("do that", Nothing);
    }
    if has(
        "open launch start run go switch quit show pull bring take jump",
        verb,
    ) && app(rest)
    {
        return does("open apps", Nothing);
    }
    if has("open close shut lock unlock", verb)
        && any("door doors window windows garage gate blinds curtains shutters")
        && rest.len() < 4
    {
        return does("control things at home", Nothing);
    }
    match verb {
        "walk" | "run" | "take" | "talk" if me && at(2) == "through" => finds,
        "play" if next == "back" => finds,
        "update" | "brief" if me => finds,
        "send" | "forward" | "email" | "mail" | "text" if me && !some => finds,
        "turn" | "change" | "switch" | "convert" if any("into to") && any(SHOWN) => finds,
        "make" | "change" | "switch" if this_or_to(next) && timed(rest) => finds,
        "pick" if next == "out" => finds,
        "boil" if any("down") => finds,
        "watch" | "stream" => {
            if any("video videos film movie clip episode series tv this it") {
                does("play anything", These(&[Media]))
            } else {
                finds
            }
        }
        "push" | "pull" | "merge" => {
            if any("changes change commit commits branch code repo request main") {
                does("work on code", Nothing)
            } else if verb == "push" && next != "back" {
                does("move things", These(&[Event, Todo]))
            } else {
                None
            }
        }
        "tell" if others(1) => does("send messages", Somebody(&[])),
        "tell"
            if me
                && has(
                    "joke story riddle secret fact poem fairytale",
                    text(object, 1),
                ) =>
        {
            does("make things up", Nothing)
        }
        "tell" => finds,
        "ask" if others(1) || next == "the" => does("send messages", Somebody(&[])),
        "ask" => finds,
        "let" if others(1) && at(2) == "know" => does("send messages", Somebody(&[])),
        // "Let's order pizza", "let me see"
        "let" => Some(order(object, world)),
        "say" if any("hi hello thanks sorry yes no goodbye congratulations something") => {
            does("send messages", Somebody(&[]))
        }
        "give" if me => finds,
        "give" if others(1) => does("send things", Somebody(&[File, Email, Note, Media])),
        "get" | "bring" | "fetch" | "grab" if me && some => {
            let named = |w: &Word| {
                let senses = lexicon().exact(&w.text).unwrap_or_default();
                let kind = |s: &Sense| matches!(s, Sense::Kind(_) | Sense::Format);
                senses.iter().any(kind) || has("quote idea number figure sense word", &w.text)
            };
            let known = object.iter().take(5).any(named) || shows(object);
            if known {
                finds
            } else {
                does("fetch things for you", New)
            }
        }
        "remind" if me => {
            let recalls = "of what who when where why how which";
            if has(recalls, at(2)) || words.len() < 3 {
                finds
            } else {
                does("set reminders", These(&[Todo, Event]))
            }
        }
        "remind" if others(1) => does("send messages", Somebody(&[])),
        "do" if next == "not" && any("forget") => does("set reminders", These(&[Todo, Event])),
        "remember" if matches!(next, "to" | "that" | "this") => {
            does("take notes for you", These(&[Todo, Event]))
        }
        "note" if next == "that" => does("take notes for you", New),
        "read" if any("aloud loud") => does("read aloud", These(&[Email, Note, File])),
        "make" => Some(make(words, object, some, world)),
        "take" => {
            let object = text(object, 1);
            if has("photo picture screenshot selfie screengrab video", object) && some {
                does("take pictures", Nothing)
            } else if has("note memo message", object) && some {
                does("take notes for you", Nothing)
            } else if me && matches!(at(2), "home" | "there") {
                does("give directions", Nothing)
            } else if has("the my this it", next) {
                does("do that", New)
            } else {
                finds
            }
        }
        "put" => {
            let beside = "next beside side together against over chart graph versus";
            let lists = "list calendar diary agenda notes basket cart";
            let bare = has("this that it them these those", next);
            // "Put the photos on screen", "put today's tasks in front of me"
            let shown = any("screen wall display front view") || next == "up";
            if any(beside) && !bare || shown {
                finds
            } else if any(beside) {
                does("move things around from here", Nothing)
            } else if any(lists) {
                does("add things for you", New)
            } else {
                does("do that", New)
            }
        }
        // "Set my focus hours against my sleep"
        "set" if any("against beside next") => finds,
        "start" | "stop" | "pause" | "resume" | "set" | "skip" => {
            if any("alarm alarms timer timers stopwatch countdown clock") {
                does("set alarms or timers", Nothing)
            } else if any("reminder reminders") {
                does("set reminders", New)
            } else if any("music song songs playlist video film podcast radio track") {
                does("play anything", Nothing)
            } else if verb == "start" && has(OBJECTS, next) && !timed(rest) && !shows(rest) {
                does("do that", New)
            } else if matches!(verb, "start" | "skip") {
                finds
            } else if verb == "set" && next == "up" && has(OBJECTS, at(2)) {
                does("add to your calendar", New)
            } else if verb == "set" {
                has(OBJECTS, next).then_some(Some(("do that", New, rest)))
            } else {
                None
            }
        }
        "run" => {
            let programs = "tests test script command commands program server code build job query
                pipeline workflow backup update scan npm cargo python docker";
            if any(programs) && rest.len() < 6 {
                does("run programs", Nothing)
            } else {
                finds
            }
        }
        "go" if has("back forward home up down away", next) && words.len() == 2
            || next == "back" && any("screen page view last previous") =>
        {
            does("go back", Nothing)
        }
        "go" => finds,
        "sign" if next == "off" => finds,
        "log" | "sign" if has("in out up off", next) || me && has("in out up off", at(2)) => {
            does("manage accounts from here", Nothing)
        }
        "connect" | "disconnect" | "register" if words.len() > 1 => {
            does("manage accounts from here", Nothing)
        }
        "back" | "refresh" | "reload" if words.len() == 1 => does("do that", Nothing),
        _ => None,
    }
}

fn this_or_to(word: &str) -> bool {
    has("it this that them these those to", word)
}

/// "Make it the last 90 days", "change that to weekly": the same numbers over other days.
fn timed(rest: &[Word]) -> bool {
    let time = |w: &Word| {
        let days = "day days week weeks month months year years daily weekly monthly nightly";
        has(days, &w.text) || could_name(&w.text)
    };
    rest.iter().any(time)
}

/// "Make a call", "make it bigger", "make me a logo", and "make a chart", which can be done.
fn make<'a>(words: &'a [Word], object: &'a [Word], some: bool, world: &World) -> Order<'a> {
    let rest = &words[1..];
    let said = |row: &str| object.iter().take(4).any(|w| has(row, &w.text));
    if answers("make things for you", object, world) || !some && text(rest, 0) == "sense" {
        return None;
    }
    let what = if has("it this that them everything", text(rest, 0)) {
        return Some(("change the view from here", Nothing, rest));
    } else if text(rest, 0) == "sure" {
        return Some(("set reminders", These(&[Todo, Event]), rest));
    } else if said("call calls") {
        "make calls"
    } else if said("payment transfer donation") {
        "make payments"
    } else if said("reservation booking appointment") {
        "book things"
    } else if said("reminder") {
        "set reminders"
    } else if said("note notes") {
        "take notes for you"
    } else {
        "make things for you"
    };
    Some((what, New, rest))
}

/// Whether nothing but a program or a site is named: "the terminal", "a new browser tab". A
/// "Word document" and "terminal 2" are something else.
fn app(rest: &[Word]) -> bool {
    let little = "up to the a an my new please now for me again back com org net io";
    let named = |w: &Word| {
        APPS.split_whitespace()
            .any(|app| app == w.text || stem(app) == w.stem)
    };
    let mut telling = rest.iter().filter(|w| !has(little, &w.text));
    telling.next().is_some_and(named) && telling.all(named)
}

/// What the words name that this is to be done to: everything after the verb, and the same
/// without whom it is for or when.
fn objects(rest: &[Word], world: &World) -> Vec<Vec<Word>> {
    const NEW: &str =
        "a an some any another more several two three four five six seven eight nine ten
        one new all every everything both anything something";
    const ENDS: &str =
        "saying that and because so if when until before after as into tomorrow today
        tonight now at by";
    let small = |w: &Word| {
        has(
            "me us him them out off up down from to on about of over please",
            &w.text,
        )
    };
    let start = rest.iter().position(|w| !small(w)).unwrap_or(rest.len());
    let rest = &rest[start..];
    // "Theo the contract": the contract is what goes to him.
    let person = |w: &Word| world.person(w).is_some() && !w.owner;
    let rest = match rest {
        [who, next, ..] if person(who) && !has("and with from", &next.text) => &rest[1..],
        _ => rest,
    };
    let Some(first) = rest.first() else {
        return vec![];
    };
    if has(NEW, &first.text) || has("it this that them", &first.text) && rest.len() < 2 {
        return vec![];
    }
    let ends = |i: &usize| {
        let next = rest.get(i + 1);
        let whom = next.is_some_and(|w| person(w) || has("me us him her them", &w.text));
        let when = next.is_some_and(|w| number(&w.text).is_some() || could_name(&w.text));
        let to = matches!(rest[*i].text.as_str(), "to" | "for") && (whom || when);
        to || rest[*i].gap != Gap::Space || has(ENDS, &rest[*i].text)
    };
    let end = (1..rest.len()).find(ends).unwrap_or(rest.len());
    let whole = &rest[..end];
    let joins = |w: &Word| {
        matches!(
            w.text.as_str(),
            "to" | "with" | "for" | "from" | "on" | "in"
        )
    };
    let short = whole.iter().skip(1).position(joins).map(|i| &whole[..=i]);
    let mut objects = vec![whole.to_vec()];
    objects.extend(short.map(<[Word]>::to_vec));
    objects
}

/// Asks after the world outside, which is not here: the weather, the news, a recipe.
fn elsewhere(words: &[Word], world: &World) -> Option<&'static str> {
    let lexicon = lexicon();
    let senses = |w: &Word| lexicon.exact(&w.text).unwrap_or_default();
    let own = |s: &Sense| matches!(s, Sense::Kind(_) | Sense::Format);
    if (words.iter()).any(|w| senses(w).iter().any(own) || world.person(w).is_some()) {
        return None;
    }
    let says = |row: &str| words.iter().any(|w| has(row, &w.text));
    // "Will it rain", "how cold is it outside"
    let sky = "rain raining snow snowing sunny windy cold hot warm freezing humid";
    let it = words.windows(2).any(|w| {
        matches!(
            (w[0].text.as_str(), w[1].text.as_str()),
            ("will" | "is" | "does", "it") | ("it", "be" | "going" | "rain" | "snow")
        )
    });
    if it && says(sky) || says("umbrella") && says("need take") {
        return Some("check the weather");
    }
    let known = |w: &&Word| senses(w).contains(&Sense::Elsewhere) && !world.labelled(&w.stem);
    let word = words.iter().find(known)?;
    Some(match word.text.as_str() {
        "weather" | "forecast" | "temperature" => "check the weather",
        // "Any news on the hinges" asks what is new here.
        "news" if says("any on about from of") => return None,
        "news" => "bring you the news",
        "directions" => "give directions",
        _ if has(APPS, &word.text) => "use other apps",
        _ => "look things up outside your own things",
    })
}

/// "17 times 23", "what's 15% of 240?", "2+2". Not "10-12 December", and not "6x4 prints".
fn is_sum(request: &str) -> bool {
    const OPENING: &[&str] = &[
        "what is",
        "what's",
        "whats",
        "how much is",
        "calculate",
        "compute",
        "work out",
    ];
    const WORDS: &str = "times plus minus divided multiplied by percent of over squared cubed and x
        square root the";
    let text = request.to_lowercase();
    let text = text.trim().trim_end_matches(['?', '=', ' ']);
    let asked = OPENING.iter().find_map(|o| text.strip_prefix(o));
    let sum = asked.unwrap_or(text);
    let pieces: Vec<&str> = sum
        .split(|c: char| c.is_whitespace() || matches!(c, '+' | '*' | '/' | '×' | '÷' | '^' | '%'))
        .flat_map(|w| w.split(['(', ')', '-', '−']))
        .filter(|w| !w.is_empty())
        .collect();
    let is_number = |w: &str| {
        w.starts_with(|c: char| c.is_ascii_digit())
            && w.chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '.' | ','))
            || number(w).is_some()
    };
    // "17x23"
    let product = |w: &str| {
        let mut sides = w.split('x');
        sides.clone().count() == 2 && sides.all(is_number)
    };
    let numbers = pieces.iter().filter(|w| is_number(w)).count();
    let only = |w: &&str| is_number(w) || has(WORDS, w) || asked.is_some() && product(w);
    let words = "times plus minus divided multiplied squared cubed root percent x";
    let said = pieces.iter().any(|w| has(words, w) || product(w));
    let signs = sum.contains(['+', '*', '×', '÷', '^', '%']);
    // "22/12" and "10-12" are dates, unless somebody asks what they come to.
    let bare = asked.is_some() && sum.contains(['/', '-', '−']);
    let enough = numbers > 1
        || pieces
            .iter()
            .any(|w| product(w) || has("squared cubed root", w));
    enough && pieces.iter().all(only) && (said || signs || bare)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::intent::words;

    fn what(request: &str) -> Option<&'static str> {
        let world = World::new(vec![]);
        read(request, &words::read(request), &world).map(|deed| deed.what)
    }

    #[test]
    fn a_sum_is_only_a_sum_when_there_is_nothing_else() {
        for sum in [
            "what is 17 times 23",
            "17*23",
            "17 x 23",
            "How much is 15% of 240?",
            "2+2=",
            "what's 10 - 3",
            "seven times eight",
            "square root of 81",
        ] {
            assert_eq!(what(sum), Some("do sums"), "{sum}");
        }
        for other in [
            "10-12 december",
            "22/12",
            "6x4 prints",
            "slides 3-5",
            "x",
            "240",
            "two lamps and three boxes",
            "50% off",
        ] {
            assert_eq!(what(other), None, "{other}");
        }
    }

    #[test]
    fn a_verb_can_also_be_a_thing() {
        for deed in [
            "call mum",
            "order pizza",
            "please book us a table",
            "could you text my sister",
            "would you mind printing the invoice",
            "I'd like you to close everything",
            "let's play chess",
            "change the title",
            "sign me out",
            "get rid of the old files",
            "put the kettle on",
            "pick a photo for the cover",
            "push my changes",
            "zoom out",
        ] {
            assert!(what(deed).is_some(), "{deed}");
        }
        for thing in [
            "call sheet",
            "calls today",
            "order history",
            "orders",
            "book list",
            "print quality",
            "play dates",
            "close-ups",
            "complete list of guests",
            "launch party",
            "change of address",
            "email about the boat",
            "make a chart of visits",
            "remind me what we said",
            "can I cancel the hotel",
            "how do I print this",
            "order my tasks by date",
            "sort out which emails matter",
            "put the photos on screen",
            "set sleep against focus",
            "turn that into a bar chart",
            "make it the last 90 days",
            "plan my week",
            "pick the best day",
            "share the photos with me",
            "zoom call with the hotel",
            "decline in visits",
            "mail theo sent",
        ] {
            assert_eq!(what(thing), None, "{thing}");
        }
    }
}

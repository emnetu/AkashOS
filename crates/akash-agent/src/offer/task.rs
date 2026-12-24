//! Something to be done in a project. AkashOS doesn't do it itself, but an agent may.
//!
//! "Fix the typo in the readme" is a verb with an object, like "call Kenji". Three things tell
//! them apart: what the verb needs (files, or the world outside), whether the words are about
//! software or name something in the project, and whether something of theirs was meant.

use akash_proto::{Deed, Offer, Place};

use crate::intent::deeds::DELETE;

use super::{
    Files, Here, MOST_OFFERS, called, files, go_to, offer,
    said::{self, *},
};

/// What was understood of the same words by looking at what the person has.
#[derive(Debug, Clone, Default)]
pub(crate) struct Told {
    /// What AkashOS can't do yet, if it was that.
    pub refused: Option<&'static str>,
    /// It is about something of theirs, like an appointment.
    pub item: bool,
    /// The main item is itself called this, rather than just mentioning it.
    pub subject: bool,
    /// A day or a time is said.
    pub time: bool,
    /// How much of what weighs something their things explain, from 0 to 1. `None` when nothing
    /// in it does.
    pub explained: Option<f32>,
    /// It asks for a number that is counted for them, and nothing about it is unknown.
    pub counted: bool,
    /// It asks what needs them, or what they missed.
    pub day: bool,
    /// Somebody is named.
    pub person: bool,
    /// The words for things they keep in AkashOS, like "calendar" and "note".
    pub kinds: Vec<String>,
    /// "Overdue", "important", "needs a reply".
    pub state: bool,
    /// Every word is about one thing they have, or about a few.
    pub exact: bool,
}

/// Verbs that nearly always mean software.
const SOFTWARE: &str = "refactor implement debug lint compile inline optimise optimize migrate";
/// Verbs that change something. The object still has to fit the project.
const DOES: &str =
    "fix repair add rename remove delete create replace upgrade move split merge extract
    port improve simplify speed_up clean_up tidy_up set_up hook_up wire handle support validate
    generate correct adjust reorder rework introduce extend drop strip disable enable update change
    document bump";
/// Verbs that are said of much else, too. The rest has to be about software.
const ASKS: &str = "run test check review sort analyse analyze measure profile trace
    investigate look_into find_out figure_out build format get make write draft rewrite reword
    shorten translate convert clean tidy design";
/// Nouns as often as verbs: "test results", "update log". They need more than a noun after them.
const NOUNS: &str = "run test check review build format support handle document update change move
    split merge draft drop strip trace profile measure port sort bump wire";
/// What only AkashOS or the world outside can do, whatever it is done to.
const NEVER: &str = "show tell give list find search look see read open go come take bring pull compare
    chart plot graph count summarise summarize recap explain describe rank plan call ring text phone email mail message
    send reply forward book order buy pay reserve schedule remind cancel subscribe unsubscribe print
    play wake commit deploy push publish release sign share invite post turn switch close undo let ask
    start stop use thank wait keep leave say help think want need put clear throw";
/// These can stand in front of "the" as well, and are no verbs.
const LITTLE: &str = "if while because although after before until once unless though whether than as
    like per via above across against along among around behind below beside between beyond despite
    during except near onto out outside over past through under upon within without but nor yet um uh
    hmm well oh no yes perhaps both not only even also then when";
/// Refusals that are about files, and not about the world outside.
const FILES_DO: &[&str] = &[
    "write for you",
    "translate",
    DELETE,
    "change things for you",
    "move things",
    "rename things",
    "make things for you",
    "add things for you",
    "convert things",
    "download or install things",
    "work on code",
    "run programs from here",
];
/// What software is made of, and what goes wrong with it.
const PARTS: &str = "code test typo bug function method class module package crate library dependency
    import type api endpoint route query schema migration database cache log config script build rebuild
    linter formatter warning error crash exception parser compiler server client frontend backend readme docs changelog
    comment branch version widget button header footer menu page form field input modal dialog sidebar navbar
    component toggle tooltip spinner animation scroll login logout signup dashboard settings layout
    style styling stylesheet css font theme icon state variable constant file folder syntax regex string loop leak async
    callback argument parameter interface feature app website site screen timeout token session selector
    struct enum trait macro handler middleware dependencies worker queue ci editor jquery rust";

/// Whether software is made of this, or it goes wrong with it.
pub(crate) fn is_software(word: &str) -> bool {
    let ends = |end: &str| word.strip_suffix(end).is_some_and(|word| has(PARTS, word));
    has(PARTS, word) || ends("s") || ends("es")
}

fn has(row: &str, word: &str) -> bool {
    row.split_whitespace().any(|w| w == word)
}

/// What AkashOS keeps for somebody. Every other project has files that are called like that.
const KEPT: &str = "note memo mail email message task todo reminder event appointment meeting
    photo picture memory memorie";

fn is_kept(word: &str) -> bool {
    has(KEPT, word) || word.strip_suffix('s').is_some_and(|one| has(KEPT, one))
}

/// The verb, and where its object begins. After "would you mind" it is "fixing".
pub(super) fn verb(words: &[String], polite: bool, places: &[String]) -> Option<(String, usize)> {
    let first = words.first()?;
    let next = words.get(1).map_or("", String::as_str);
    // "A fix for the checkout"
    if has("for of from since in at by about", next) {
        return None;
    }
    // "Find and fix"
    if next == "and" {
        let (verb, from) = verb(&words[2..], polite, places)?;
        return Some((verb, from + 2));
    }
    let all = [SOFTWARE, DOES, ASKS, NOUNS].join(" ");
    if let Some(second) = words.get(1) {
        let both = format!("{first}_{second}");
        if has(&all, &both) {
            return Some((both, 2));
        }
    }
    let points = has(
        "the a an this that these those my our its all every each",
        next,
    );
    let points = points || files::is_name(next);
    // "Turn the callbacks into promises"
    if first == "turn" && points && words.iter().any(|word| word == "into") {
        return Some((first.clone(), 1));
    }
    if has(&all, first) {
        // "Test results" are a thing, "test the checkout" and "test checkout.rs" are not.
        return (points || !has(NOUNS, first)).then(|| (first.clone(), 1));
    }
    // A failed lookup of "Project path" doesn't make the project a verb.
    // Explicit verbs above still work even when a project shares their name.
    if points
        && words[1..].iter().any(|word| files::is_name(word))
        && said::read(words, places)[0].place.is_some()
    {
        return None;
    }
    // Any other word in front of "the" is a verb, unless it is a small one or tells what was.
    let told = first.ends_with("ed") && !has("embed speed feed seed shed", first)
        || first.ends_with("ing") && !polite;
    let roles = said::read(std::slice::from_ref(first), &[])[0].roles;
    let small = roles.meets(SMALL | I | IS | WHAT | WHERE | HOW | WHY | WHEN | NOT | TOO | LATEST);
    // "Orders this month"
    let many = first.ends_with('s') && !first.ends_with("ss");
    let other = small || many || has(LITTLE, first) || has(NEVER, first);
    (points && !told && !other).then(|| (first.clone(), 1))
}

/// `told` is only asked when the words are an instruction, because it means reading them once
/// more.
pub(crate) fn offers(
    text: &str,
    here: &Here,
    files: Files<'_>,
    told: &dyn Fn() -> Told,
) -> Vec<Offer> {
    asked(text, here, files, told).unwrap_or_default()
}

fn asked(text: &str, here: &Here, files: Files<'_>, told: &dyn Fn() -> Told) -> Option<Vec<Offer>> {
    let names = here.names();
    let raw: Vec<&str> = text.split_whitespace().collect();
    let words = files::pieces(text);
    // "How do I fix" wants to know something. "Can you fix" doesn't.
    let asks = "how what why when where who whom whose which is are was were did does has should";
    if words.first().is_none_or(|word| has(asks, word)) {
        return None;
    }
    let all = words.len();
    let (words, _) = said::plain(words, &names);
    let polite = words.len() < all;
    let words = match words.first().map(String::as_str) {
        Some("we" | "you") if words.get(1).is_some_and(|word| word == "should") => &words[2..],
        // "Let's add", "go fix", "TODO: write"
        Some("let" | "go" | "todo") => &words[1..],
        _ => &words[..],
    };
    let (verb, from) = verb(words, polite, &names)?;
    let rest = &words[from..];
    let object = |word: &&String| {
        let said = &said::read(std::slice::from_ref(*word), &[])[0];
        let all = has("everything anything something nothing", word);
        !all && !said.roles.meets(TINY | I) || files::is_name(word)
    };
    // "Fix it", "translate this into French", "update me on the launch"
    let points = has("it this that these those them", rest.first()?);
    let points =
        points && (rest.get(1)).is_none_or(|next| !object(&next) || has("over up down away", next));
    if points || !rest.iter().any(|word| object(&word)) || has("me us", rest.first()?) {
        return None;
    }
    if verb == "get" && !rest.iter().any(|word| word == "to") {
        return None;
    }
    let about = |word: &&String| is_software(word);
    let telling: Vec<&String> = rest
        .iter()
        .filter(object)
        .filter(|word| !about(word))
        .collect();
    let named = said::read(rest, &names).iter().find_map(|word| word.place);
    let here_is = here.place().filter(|place| place.project.is_some());
    let told = told();
    // In a project, one shared word is not enough to be about a thing of theirs.
    let fits = here_is.is_none() || told.explained.is_none_or(|all| all > 0.5);
    let item = told.exact || told.time || told.item && fits;
    // "The email" is theirs, so it proves nothing about software.
    let kind = |word: &str| {
        let said = |kind: &String| kind.split(' ').next() == Some(word);
        is_kept(word) || told.kinds.iter().any(said)
    };
    // What it is done to: "tests" in "write tests for the inbox".
    let starts = rest.iter().position(|word| object(&word))?;
    let done_to = rest[starts..].iter().take_while(object).count();
    let done_to = starts..starts + done_to;
    // "The meeting" is theirs, and so are "a note about" and "my list". "A photo gallery" is
    // still to be made, "the event handler" is no event, and "to jobs" is only a new name.
    let mine = rest.iter().enumerate().any(|(at, word)| {
        let before = at.checked_sub(1).map_or("", |at| rest[at].as_str());
        let points = has("the our this that these those all", before);
        let last = rest
            .get(at + 1)
            .is_none_or(|next| !object(&next) || next == "about");
        let last = last && (points || done_to.contains(&at));
        word == "my" || kind(word) && (last || item && points)
    });
    // The projects that have something called like that. One word of nearly everything is the
    // name of some file, so that counts for nothing where a kind of thing is named. Where one of
    // their things explains the words, one file has to do that as well.
    let holds = |place: &&Place| {
        let Some(files) = place.project.as_ref().and_then(files) else {
            return false;
        };
        let mut words = telling.iter().filter(|word| !kind(word));
        match item {
            _ if mine => false,
            true => files::holds_all(&files, &telling),
            false => words.any(|word| files::holds(&files, word)),
        }
    };
    let holding: Vec<&Place> = match here_is {
        Some(place) => Some(place).filter(holds).into_iter().collect(),
        None => here.places.iter().filter(holds).collect(),
    };
    let proves = |word: &&String| about(word) && !kind(word) || files::is_name(word);
    // What AkashOS itself can be told about is software as well: "darker", "shortcuts", "undo".
    let screen = DARK
        | LIGHT
        | MODE
        | THEME
        | COLOURS
        | TEXT
        | CODE
        | FRAME
        | BIGGER
        | SMALLER
        | WRAP
        | MOTION
        | UNDO
        | HELP
        | SETTINGS;
    let shown = said::read(rest, &[])
        .iter()
        .any(|word| word.roles.meets(screen));
    let software = has(SOFTWARE, &verb)
        || about(&&verb)
        || here_is.is_some() && shown && !item
        || rest.iter().any(|word| proves(&word))
        || !holding.is_empty()
        || named.is_some();
    let outside = !software && told.refused.is_some_and(|what| !FILES_DO.contains(&what));
    let theirs = item || told.person || mine;
    let part = rest[done_to].last();
    let part = part.is_some_and(|word| about(&word) && !kind(word));
    let meant = !outside
        && match here_is {
            Some(_) if has(DOES, &verb) => {
                // A project can gain a feature it doesn't have a file for yet.
                let feature = rest
                    .iter()
                    .any(|word| has("support translations license gallery cart", word));
                software || !theirs && feature
            }
            Some(_) => software && (part || !(mine && has(ASKS, &verb))),
            None => software && !item,
        };
    if !meant {
        return None;
    }
    let first = words[0].as_str();
    let at = raw
        .iter()
        .position(|word| word.to_lowercase().trim_matches(',') == first)?;
    let task = raw[at..].join(" ");
    let task = said::unasked(&task);
    if let Some(named) = named {
        let places = here.meant(Some(named)).into_iter().take(MOST_OFFERS);
        return Some(places.map(|place| one(place, task)).collect());
    }
    let open: Vec<&Place> = here.places.iter().filter(|p| p.project.is_some()).collect();
    let place = here_is.or(match (holding.as_slice(), open.as_slice()) {
        ([only], _) | (_, [only]) => Some(only),
        _ => None,
    });
    Some(vec![match place {
        Some(place) => one(place, task),
        None => offer(
            "Have an agent do this",
            "Choose the project, and see what it may do before it starts.",
            Deed::PrepareRun {
                project: None,
                task: task.to_owned(),
                practice: false,
            },
        ),
    }])
}

fn one(place: &Place, task: &str) -> Offer {
    let Some(project) = place.project.clone() else {
        return go_to(place);
    };
    offer(
        format!("Have an agent do this in {}", called(place)),
        "You see what it may do before it starts.",
        Deed::PrepareRun {
            project: Some(project),
            task: task.to_owned(),
            practice: false,
        },
    )
}

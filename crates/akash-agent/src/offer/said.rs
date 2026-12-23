//! The words of an instruction, and what each of them can do in it.
//!
//! What AkashOS can do is little, and so are the words for it. Nothing here knows a sentence.

use std::{
    collections::HashMap,
    ops::{BitOr, BitOrAssign},
    sync::OnceLock,
};

use crate::intent::{
    lexicon::lexicon,
    when::number,
    words::{self, slip, stem},
};

/// Things a word can do. Many words can do several.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Roles(u128);

impl BitOr for Roles {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl BitOrAssign for Roles {
    fn bitor_assign(&mut self, other: Self) {
        self.0 |= other.0;
    }
}

impl Roles {
    pub const NONE: Self = Self(0);

    /// Whether they have one in common.
    pub fn meets(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}

macro_rules! roles {
    ($($name:ident)*) => {
        #[allow(clippy::upper_case_acronyms, non_camel_case_types)]
        enum At { $($name),* }
        $(pub(super) const $name: Roles = Roles(1 << At::$name as u128);)*

        #[cfg(test)]
        impl Roles {
            pub fn names(self) -> Vec<&'static str> {
                let all = [$(($name, stringify!($name))),*];
                all.iter().filter(|(role, _)| self.meets(*role)).map(|(_, name)| *name).collect()
            }
        }
    };
}

roles! {
    SMALL I IS WHAT WHERE HOW WHY WHEN NUMBER BIT LOTS BY
    CHANGE SHOW GO START STOP RESTART ON OFF NOT TOO TOGGLE OTHER ALL
    DARK LIGHT HOUR LIKE_COMPUTER AUTO MODE THEME COLOURS NAMED_THEME
    TEXT CODE FRAME SIZE BIGGER SMALLER BIG UP DOWN MOST LEAST USUAL
    WRAP LINE LONG RUN_ON MOTION CALM FULL
    PROJECT PLACE SERVER DEV TERMINAL PORT AFAR
    UNDO BACK STEP LATEST CHANGES CHANGED DIFF HELP SETTINGS
    SLOW MEMORY STORAGE PROCESSOR NETWORK USED COMPUTER
    SOUND BRIGHTNESS WIFI BLUETOOTH CONNECT SLEEP LOCK
    OPEN READ FILES FOLDER SPACE DONE TINY
    CLOSE CLAUDE GPT COPILOT ANSWER
    VERSION EARLIER TIME LOOK RESTORE KEEP
}

/// Words that belong together are joined with `_`. The likeliest rows come first: a word in
/// progress becomes whatever fits first.
const WORDS: &[(Roles, &str)] = &[
    (DARK, "dark darker"),
    (LIGHT, "light lighter bright brighter"),
    (BIGGER, "bigger larger big large huge enlarge increase zoom_in"),
    (SMALLER, "smaller small tiny tinier shrink"),
    (BIG, "big large huge small tiny"),
    (TEXT, "text font fonts letters lettering writing"),
    (SIZE, "size sizes font px pt pixel pixels"),
    (CODE, "code editor diff"),
    (
        WRAP,
        "wrap wrapping line_wrap line_wrapping word_wrap word_wrapping soft_wrap text_wrap unwrap
         nowrap",
    ),
    (LINE, "line lines"),
    (LONG, "long"),
    (RUN_ON, "run_on on_one_line in_one_line"),
    (
        UNDO,
        "undo revert rollback roll_back take_back put_back change_back
            as_it_was the_way_it_was how_it_was as_before like_before",
    ),
    (SETTINGS, "settings setting preferences options"),
    (HELP, "help shortcuts shortcut keys hotkeys keyboard manual"),
    (START, "start run launch boot spin_up fire_up bring_up"),
    (SERVER, "server"),
    (TERMINAL, "terminal shell console"),
    (DEV, "dev development"),
    (CHANGES, "changes history edits"),
    (DIFF, "diff differences compare"),
    (CHANGED, "changed change edited edit"),
    (DONE, "done"),
    (STEP, "change edit step"),
    (STOP, "stop kill end shut shut_down turn_off switch_off turn_of switch_of",
    ),
    (RESTART, "restart reboot"),
    (MODE, "mode theme appearance scheme background style"),
    (THEME, "theme themes palette"),
    (COLOURS, "colours colour colors color"),
    (NAMED_THEME, "akasha tidal persimmon lichen selenium"),
    (OTHER, "another other different new"),
    (
        LIKE_COMPUTER,
        "like_my_computer like_your_computer like_the_computer same_as_my_computer same_as_the_computer
         like_my_system like_the_system follow_my_computer follow_the_computer follow_my_system
         follow_the_system match_my_computer match_the_computer match_my_system match_the_system
         system_theme system_appearance system_colours",
    ),
    (AUTO, "auto automatic automatically"),
    (MOTION, "motion movement animation animations transitions"),
    (CALM, "calm calmer fewer"),
    (FULL, "full"),
    (HOUR, "night day black white"),
    (TOGGLE, "toggle switch_between"),
    (ON, "on enable activate turn_on switch_on"),
    (
        OFF,
        "off disable deactivate without no no_more turn_off switch_off turn_of switch_of unwrap nowrap
         leave exit get_rid_of",
    ),
    (NOT, "not never less"),
    (TOO, "too"),
    (UP, "up increase raise bump more higher"),
    (DOWN, "down decrease reduce lower less fewer"),
    (
        MOST,
        "largest biggest maximum max as_big_as_possible as_large_as_possible",
    ),
    (LEAST, "smallest minimum min tiniest as_small_as_possible"),
    (USUAL, "normal default usual original standard reset"),
    (FRAME, "interface menu menus labels"),
    (PORT, "localhost port"),
    (PROJECT, "project projects repo repository folder directory dir place"),
    (ALL, "everything all"),
    (AFAR, "zoom_out step_back overview"),
    (
        GO,
        "go go_to goto go_back take bring jump jump_to switch switch_to back_to get_to move_to
         work_on continue_with",
    ),
    (SHOW, "open open_up reopen show see view visit enter give list load find return over_to bring_up pull_up look_at"),
    (
        CHANGE,
        "make set turn switch change put use set_up adjust choose select pick apply try go get
         have keep turn_on switch_on",
    ),
    (LATEST, "last latest recent just newest"),
    (
        WHEN,
        "today yesterday now since recently lately before this_week this_morning so_far",
    ),
    (BY, "by"),
    (BIT, "bit little slightly tad touch somewhat"),
    (LOTS, "much lot far"),
    (IS, "is are am was were being looks seems gets getting got"),
    (I, "i we me us my our"),
    (WHAT, "what which"),
    (WHERE, "where"),
    (HOW, "how"),
    (WHY, "why"),
    (SLOW, "slow slower"),
    (MEMORY, "memory ram"),
    (STORAGE, "storage disk disk_space"),
    (PROCESSOR, "processor cpu"),
    (NETWORK, "network"),
    (USED, "used using uses use usage left free busy full available taken eating takes enough"),
    (SPACE, "space"),
    (READ, "read see"),
    (OPEN, "open open_up reopen edit"),
    (FILES, "file files"),
    (FOLDER, "folder folders directory dir"),
    (COMPUTER, "computer machine laptop pc mac"),
    (SOUND, "volume sound louder quieter mute unmute"),
    (BRIGHTNESS, "brightness dim dimmer"),
    (WIFI, "wifi wi_fi wireless"),
    (BLUETOOTH, "bluetooth"),
    (CONNECT, "connect disconnect sign_in log_in sign_out log_out"),
    (OFF, "disconnect sign_out log_out"),
    (CLAUDE, "claude"),
    (GPT, "gpt chatgpt openai"),
    (COPILOT, "copilot"),
    (ANSWER, "answer answers ask who_answers"),
    (CLOSE, "close dismiss hide go_back"),
    (SLEEP, "sleep"),
    (LOCK, "lock"),
    (VERSION, "version versions checkpoint checkpoints snapshot snapshots"),
    (EARLIER, "earlier previous older old past former"),
    (RESTORE, "restore reset recover roll"),
    (KEEP, "keep save make create take"),
    (LOOK, "look looked"),
    (
        TIME,
        "ago hour hours minute minutes day days week weeks morning afternoon evening night noon midnight
         lunch last_night last_week monday tuesday wednesday thursday friday saturday sunday",
    ),
    (STOP, "power_off"),
    // Never a word of a name that somebody gave to something.
    (
        TINY,
        "a an the it its this that these those to in inside into on of for with at from and or as so
         please pls plz thanks thank thx ok okay kindly quickly again back now then would could can
         will want wanna need let get got there here called named",
    ),
    (
        SMALL,
        "a an the it its this that these those to in into on over of for with at from and or as so please
         pls plz thanks thank thx ok okay maybe kindly quickly again back still even
         would could can will should want wanna need like love let get got give have has there
         here one some any bit little slightly tad touch somewhat much lot far way really very
         quite everything all whole screen window display akash akashos right always instead
         rather do did does just now up both only own they them then prefer between be been nice good better think thing already needs you your before",
    ),
];

/// Said before getting to the point, also where it sounds like a question.
const OPENINGS: &[&str] = &[
    "is it possible to",
    "is there any way to",
    "is there a way to",
    "is there a",
    "is there an",
    "is there",
    "do you have a",
    "do you have",
    "would you mind",
    "do you mind",
    "how do i",
    "how do we",
    "how do you",
    "how can i",
    "how can we",
    "how could i",
    "how would i",
    "how to",
    "what about",
    "how about",
    "why not",
    "can you please",
    "can you",
    "could you",
    "would you",
    "will you",
    "can i",
    "can we",
    "can someone",
    "could someone",
    "could i",
    "could we",
    "may i",
    "should we",
    "i would like you to",
    "i would like to",
    "i would like",
    "i want you to",
    "i need you to",
    "let us",
    "please",
    "hey",
    "hi",
    "hello",
    "ok",
    "okay",
    "so",
    "now",
    "just",
    "maybe",
    "and",
    "then",
    "akash",
    "akashos",
    "i think",
    "oh no",
    "oh",
    "oops",
    "next",
    "time for",
    "time to",
];

const QUESTIONS: &str = "what why who whom whose when where which how does did is are was were has
    had will would should shall might am do have";

/// "Take that back" is one verb with something in the middle.
const PARTED: &str = "take put change roll set turn get bring go";

/// One word, and what it can do.
#[derive(Debug, Clone)]
pub(super) struct Said {
    pub text: String,
    pub roles: Roles,
    pub number: Option<u32>,
    /// The place it names, by its position in the list.
    pub place: Option<usize>,
}

struct Known {
    single: HashMap<&'static str, Roles>,
    stems: HashMap<String, Roles>,
    /// Several words, longest first.
    joined: Vec<(Vec<&'static str>, Roles)>,
}

fn known() -> &'static Known {
    static KNOWN: OnceLock<Known> = OnceLock::new();
    KNOWN.get_or_init(|| {
        let mut single: HashMap<&str, Roles> = HashMap::new();
        let mut joined: Vec<(Vec<&str>, Roles)> = vec![];
        for (roles, row) in WORDS {
            for word in row.split_whitespace() {
                let parts: Vec<&str> = word.split('_').collect();
                if let [one] = parts.as_slice() {
                    *single.entry(one).or_default() |= *roles;
                } else if let Some((_, known)) = joined.iter_mut().find(|(j, _)| *j == parts) {
                    *known |= *roles;
                } else {
                    joined.push((parts, *roles));
                }
            }
        }
        joined.sort_by_key(|(parts, _)| std::cmp::Reverse(parts.len()));
        // "Making" and "turned", but only of what is done: "lights" are not light.
        let verbs = CHANGE | SHOW | GO | START | STOP | RESTART | UNDO | WRAP | ON | OFF | TOGGLE;
        let mut stems: HashMap<String, Roles> = HashMap::new();
        for (word, roles) in &single {
            if roles.meets(verbs) {
                *stems.entry(stem(word)).or_default() |= *roles;
            }
        }
        Known {
            single,
            stems,
            joined,
        }
    })
}

pub(super) fn words(text: &str) -> Vec<String> {
    words::read(text).into_iter().map(|w| w.text).collect()
}

/// The words without what comes before the point, and whether they are a question.
pub(super) fn plain(mut words: Vec<String>, places: &[String]) -> (Vec<String>, bool) {
    let names: Vec<Vec<String>> = places.iter().map(|name| self::words(name)).collect();
    let mut wish = false;
    while let Some(n) = OPENINGS.iter().find_map(|opening| {
        let n = opening.split(' ').count();
        let same = words.len() > n && opening.split(' ').zip(&words).all(|(a, b)| a == b);
        // "Akash notes" can be a project.
        (same && place(&words, &names).is_none()).then_some(n)
    }) {
        wish |= n > 1;
        words.drain(..n);
    }
    let first = words.first().map_or("", String::as_str);
    let second = words.get(1).map_or("", String::as_str);
    let asks = QUESTIONS.split_whitespace().any(|word| word == first)
        // "Do not wrap lines", "have it dark"
        && !(first == "do" && second == "not")
        && !(first == "have" && matches!(second, "it" | "this" | "everything" | "an" | "a"))
        && !wish;
    (words, asks)
}

/// What each word can do. A word nobody knows can do nothing, unless it is a slip.
pub(super) fn read(words: &[String], places: &[String]) -> Vec<Said> {
    let names: Vec<Vec<String>> = places.iter().map(|name| self::words(name)).collect();
    let mut said = vec![];
    let mut at = 0;
    while at < words.len() {
        let rest = &words[at..];
        if let Some((place, n)) = place(rest, &names) {
            // A project can be called like something that AkashOS knows.
            let known = if n == 1 { roles(&rest[0]) } else { Roles::NONE };
            said.push(Said {
                text: rest[..n].join(" "),
                roles: PLACE | known,
                number: None,
                place: Some(place),
            });
            at += n;
            continue;
        }
        if let [verb, what, back, ..] = rest
            && PARTED.split(' ').any(|word| word == verb)
            && matches!(
                what.as_str(),
                "it" | "that" | "this" | "them" | "everything"
            )
            && back == "back"
        {
            said.push(Said {
                text: format!("{verb} {what} back"),
                roles: UNDO | BACK,
                number: None,
                place: None,
            });
            at += 3;
            continue;
        }
        let joined = known().joined.iter().find(|(parts, _)| {
            rest.len() >= parts.len() && parts.iter().zip(rest).all(|(a, b)| same(a, b))
        });
        if let Some((parts, roles)) = joined {
            said.push(Said {
                text: parts.join(" "),
                roles: *roles,
                number: None,
                place: None,
            });
            at += parts.len();
            continue;
        }
        let word = &rest[0];
        let digits = word.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        let unit = &word[digits.len()..];
        let count = number(word).or_else(|| {
            let known = matches!(unit, "px" | "pt");
            known.then(|| digits.parse().ok()).flatten()
        });
        let mut roles = roles(word);
        if count.is_some() {
            roles |= NUMBER;
        }
        said.push(Said {
            text: word.clone(),
            roles,
            number: count.and_then(|n| u32::try_from(n).ok()),
            place: None,
        });
        at += 1;
    }
    said
}

/// Whether two words are the same but for a slip.
pub(super) fn same(word: &str, typed: &str) -> bool {
    // "Kites" are not Kite.
    let many = typed.strip_suffix('s') == Some(word);
    word == typed || word.len() > 3 && !many && slipped(typed, word)
}

/// Whether this is a slip for that word. A word that means something itself is none.
pub(super) fn slipped(typed: &str, word: &str) -> bool {
    !lexicon().english(typed) && slip(typed, word).is_some()
}

/// The place whose whole name comes first, and how many words that takes.
fn place(words: &[String], names: &[Vec<String>]) -> Option<(usize, usize)> {
    let whole = |name: &Vec<String>| {
        let n = name.len();
        let apart = n > 0 && words.len() >= n;
        if apart && name.iter().zip(words).all(|(a, b)| same(a, b)) {
            return Some(n);
        }
        // "Paperboats"
        let one = name.concat();
        (n > 1 && same(&one, &words[0])).then_some(1)
    };
    let found = names.iter().enumerate();
    let found = found.filter_map(|(i, name)| Some((i, whole(name)?)));
    found.max_by_key(|(i, n)| (*n, std::cmp::Reverse(*i)))
}

/// Whether a word is part of a place's name.
pub(super) fn names(word: &str, places: &[String]) -> bool {
    word.len() > 3
        && places
            .iter()
            .any(|name| words(name).iter().any(|part| part == word))
}

/// The places with all of these words in their name, by position.
pub(super) fn partly(said: &[&str], names: &[String]) -> Vec<usize> {
    // "Go to harbour" can only mean Harbor, though it is a word of its own.
    let close = |word: &str, said: &str| word == said || slip(said, word).is_some();
    let all = |name: &str| {
        let name = words(name);
        said.iter()
            .all(|said| name.iter().any(|word| close(word, said)))
    };
    let found = names.iter().enumerate().filter(|(_, name)| all(name));
    found.map(|(i, _)| i).collect()
}

/// The same without a "please" at the end.
pub(super) fn unasked(text: &str) -> &str {
    let ends = |c: char| c.is_whitespace() || ".,;!?".contains(c);
    let text = text.trim_end_matches(ends);
    let (before, last) = text.rsplit_once(' ').unwrap_or(("", text));
    let polite = ["please", "pls", "plz", "thanks"];
    if polite.contains(&last.to_lowercase().as_str()) {
        before.trim_end_matches(ends)
    } else {
        text
    }
}

/// The words that never name anything.
pub(super) fn tiny() -> impl Iterator<Item = &'static str> {
    let rows = WORDS.iter().filter(|(roles, _)| *roles == TINY);
    rows.flat_map(|(_, row)| row.split_whitespace())
}

/// The theme a word names, by its id.
pub(super) fn theme(word: &str) -> Option<&'static str> {
    let named = WORDS.iter().find(|(roles, _)| *roles == NAMED_THEME);
    let mut themes = named.into_iter().flat_map(|(_, row)| row.split(' '));
    themes.find(|theme| same(theme, word))
}

/// What a word can do by itself.
fn roles(word: &str) -> Roles {
    let known = known();
    if let Some(roles) = known.single.get(word) {
        return *roles;
    }
    if let Some(roles) = known.stems.get(&stem(word)) {
        return *roles;
    }
    if word.len() < 3 || lexicon().english(word) || word.bytes().any(|b| b.is_ascii_digit()) {
        return Roles::NONE;
    }
    let near = known.single.iter().filter(|(target, _)| target.len() > 2);
    let near = near.filter_map(|(target, roles)| Some((slip(word, target)?, *target, *roles)));
    let near = near.min_by_key(|(slips, target, _)| (*slips, *target));
    near.map_or(Roles::NONE, |(_, _, roles)| roles)
}

/// Whether these are the beginning of an instruction, "make it", or of a name, "akash".
pub(super) fn begun(words: &[String], places: &[String]) -> bool {
    let name = |name: &String| {
        let parts = self::words(name);
        parts.len() > 1 && parts.first() == words.last()
    };
    words.iter().any(|word| roles(word).meets(CHANGE)) || places.iter().any(name)
}

/// What words could become whose last one is still in progress, the likeliest first.
pub(super) fn completions(words: &[String], places: &[String]) -> Vec<Vec<String>> {
    let Some((typed, before)) = words.split_last() else {
        return vec![];
    };
    // "Light" is all there.
    if known().single.contains_key(typed.as_str()) {
        return vec![];
    }
    // Nobody who writes "the option" is on the way to "options".
    let whole = !before.is_empty() && typed.len() > 2 && lexicon().english(typed);
    let goes_on = |word: &str| word.len() > typed.len() && word.starts_with(typed.as_str());
    let (mut found, mut begun) = (vec![], vec![]);
    // "Follow my comp", "akash-s"
    let names = places.iter().map(|name| self::words(name));
    let joined = known().joined.iter();
    let joined = joined.map(|(parts, _)| parts.iter().map(|p| (*p).to_owned()).collect());
    for parts in names.chain(joined).collect::<Vec<Vec<String>>>() {
        for n in 1..=parts.len().min(words.len()) {
            let (start, end) = before.split_at(before.len() + 1 - n);
            if end == &parts[..n - 1] && goes_on(&parts[n - 1]) {
                let list = if n > 1 { &mut found } else { &mut begun };
                list.push([start, &parts].concat());
            }
        }
    }
    let rows = WORDS.iter().flat_map(|(_, row)| row.split_whitespace());
    for word in rows.filter(|word| !whole && !word.contains('_') && goes_on(word)) {
        found.push([before, &[word.to_owned()]].concat());
    }
    if !whole {
        found.extend(begun);
    }
    found
}

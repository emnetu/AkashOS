//! What a question is about when AkashOS keeps the answer itself: this computer, where somebody
//! stopped, the agents, the code.
//!
//! AkashOS records few things, so there are few words for them, and a question is about one of
//! them only when no other word is left in it. "What did the agents do last night?" is, and "What
//! did the travel agents say?" isn't. Everything else is about what the person has.

use akash_answers::{Day, Question, Subject};
use akash_proto::Beside;

use crate::{
    intent::{
        lexicon::lexicon,
        words::{read, slip},
    },
    offer::is_name,
};

/// Words that change nothing about what a question is about.
const AROUND: &str = "a an the my our your this that these those it its i we me us you please can
    could would will tell show remind know do does did is am are was were be been being have has had to
    of on in at for from with by so and or if just right now then again still ever exactly actually
    really currently all everything any anything what which who why how when where there here
    moment make makes making hey ok okay";

const DEVICE: &str = "computer laptop pc mac macbook machine notebook system windows linux macos";
const INSIDE: &str = "memory ram swap cpu processor";
/// What AkashOS measures.
const MEASURED: &str = "slow slower slowing slows sluggish lag lagging laggy busy full free used
    using use uses usage eat eats eating eaten take takes taking hog hogging run running runs left
    much many most space out program programs process processes app apps doing load down up enough";
/// What it doesn't.
const UNMEASURED: &str = "disk drive ssd storage gpu network hot warm loud noisy temperature fan fans battery charge charged long last
    restart restarted reboot rebooted boot booted version freeze froze frozen
    crash crashed safe secure virus update updated updates old bluetooth wifi";

const STOPPED: &str = "stop stopped stopping leave left off pause paused quit";
const WORKING: &str = "working work worked doing";
const TOUCHED: &str = "changed edited touched opened saved open";
const AT_WORK: &str = "file files thing code project pick up carry continue go back take closed
    close before last place";

const AGENT: &str = "agent agents";
const AGENTS_DO: &str = "done doing finish finished finishing run running ran work working worked
    happen happened wait waiting waits need needs stop stopped fail failed change changed file files
    get got getting come came going go went news status busy idle ready blocked stuck start started
    write written say said ask asked last";
const AGENTS_NOW: &str =
    "doing running working wait waiting waits need needs busy idle ready blocked
    stuck still status";
const AGENTS_UNSEEN: &str =
    "cost costs much many best better good price expensive once limit allowed
    spend spent token tokens fast tests";

/// What agents do and people say of them without a name: "What did they make?"
const MADE: &str = "made built build create created creating draw drew drawn design designed
    produce produced deliver delivered finish finished done doing working worked got";
const NEEDS: &str = "need needs needing require requires want wants wait waits waiting blocked
    attention answer decision input holding hold hang hanging pending urgent up";

const RESULT: &str = "test tests build builds ci pipeline deploy deployment deployed commit commits
    committed push pushed lint";
const ENDED: &str = "fail failed fails failing pass passed passes passing green red go goes went
    through break breaks broke broken succeed succeeded work works long take takes many much made last
    latest run ran running error errors result results week month";

const CODE: &str =
    "code function functions method methods class classes module modules crate crates
    package packages repo repository dependency dependencies branch branches commit commits";
const ABOUT_CODE: &str = "work works use uses used left written tested test tests wrote write lines
    line many much bug bugs latest last depend depends project handled handles called current todo todos";

/// Words of a request, without the day that was said.
struct Said {
    words: Vec<String>,
    day: Option<Day>,
}

impl Said {
    fn new(request: &str) -> Self {
        let mut words: Vec<String> = read(request).into_iter().map(|word| word.text).collect();
        const DAYS: &[(&str, Day)] = &[
            ("yesterday evening", Day::Yesterday),
            ("yesterday afternoon", Day::Yesterday),
            ("yesterday morning", Day::Yesterday),
            ("yesterday", Day::Yesterday),
            ("last night", Day::LastNight),
            ("overnight", Day::LastNight),
            ("during the night", Day::LastNight),
            ("in the night", Day::LastNight),
            ("this morning", Day::Today),
            ("this afternoon", Day::Today),
            ("today", Day::Today),
            ("last time", Day::Last),
        ];
        let mut day = None;
        for (said, meant) in DAYS {
            let said: Vec<&str> = said.split(' ').collect();
            let at = words.windows(said.len()).position(|part| part == said);
            if let Some(at) = at {
                words.drain(at..at + said.len());
                day = Some(*meant);
                break;
            }
        }
        Self { words, day }
    }

    fn has(&self, row: &str) -> bool {
        self.words.iter().any(|word| is(row, word))
    }

    /// Whether nothing is left but these words and those that say nothing.
    fn only(&self, rows: &[&str]) -> bool {
        let known = |word: &String| is(AROUND, word) || rows.iter().any(|row| is(row, word));
        self.words.iter().all(known)
    }

    /// Whether these stand side by side.
    fn says(&self, phrases: &[&str]) -> bool {
        let said = format!(" {} ", self.words.join(" "));
        phrases
            .iter()
            .any(|phrase| said.contains(&format!(" {phrase} ")))
    }
}

/// Whether a word is in this row, or a slip for one of them.
fn is(row: &str, word: &str) -> bool {
    let mut all = row.split_whitespace();
    let typo = |known: &str| known.len() > 4 && slip(word, known).is_some();
    all.clone().any(|known| known == word) || !lexicon().english(word) && all.any(typo)
}

/// What a question is about, or `None` when it is about something the person has. `beside` is what
/// they were at, so that "where is this used" has a name.
pub fn about(request: &str, beside: Option<&Beside>) -> Option<Question> {
    let said = Said::new(request);
    // "Run the tests" and "restart the computer" want something done.
    const DONE: &str = "run restart reboot start stop open close update make take go fix charge
        build test deploy commit push save";
    let first = said.words.first()?;
    if DONE.split_whitespace().any(|verb| verb == first) {
        return None;
    }
    uses(request, beside)
        .or_else(|| needs(&said))
        .or_else(|| stopped(&said))
        .or_else(|| computer(&said))
        .or_else(|| agents(&said))
        .or_else(|| work(&said))
        .or_else(|| project(request, &said))
}

fn computer(said: &Said) -> Option<Question> {
    let known = said.only(&[DEVICE, INSIDE, MEASURED, UNMEASURED]);
    // "Why is it so slow?" is about what stands in front of them. "Machine" alone says nothing.
    let slow = said.has("slow slower sluggish lagging laggy");
    let space = said.has("space") && said.has("much enough") && said.has("left free used");
    let part = said.has("fan fans battery disk drive ssd storage gpu network") || space;
    let asked = said.has(MEASURED) || said.has(UNMEASURED);
    if !known || !asked || !(said.has(DEVICE) || said.has(INSIDE) || slow || part) {
        return None;
    }
    Some(if said.has(UNMEASURED) || space {
        Question::Unseen(Subject::Computer)
    } else {
        Question::Computer
    })
}

fn stopped(said: &Said) -> Option<Question> {
    let known = said.only(&[STOPPED, WORKING, TOUCHED, AT_WORK]);
    if !known || !said.has("i we") || said.has("why how when who") {
        return None;
    }
    let where_ = said.has("where") && (said.has(STOPPED) || said.says(&["was i", "were we"]));
    let what = said.has("what which") && said.has(WORKING);
    // "The last file I edited" is one of their documents.
    let last = said.has("last") && said.has(TOUCHED) && said.has("thing");
    let file = said.has("file files") && (said.has("open") || said.says(&["was i in", "i was in"]));
    (where_ || what || last || file).then_some(Question::Stopped(said.day.unwrap_or(Day::Last)))
}

const PEOPLE: &str = "anyone anybody something next who's";
const ASKING: &str = "what who which anything anyone anybody something does is are show tell";

/// Is this still the beginning of a question about what needs the person?
/// A named subject, as in "what needs a reply", takes the usual route again.
pub(crate) fn needs_in_progress(text: &str) -> bool {
    let mut said = Said::new(text);
    let Some(last) = said.words.pop() else {
        return text.trim().is_empty();
    };
    let starts = |row: &str| row.split_whitespace().any(|w| w.starts_with(&last));
    if said.words.is_empty() {
        return starts(ASKING) || starts("needs");
    }
    let allowed = [NEEDS, PEOPLE, AROUND, "today"];
    let subject = said.has(NEEDS) || starts(NEEDS) || starts("is are for me my anyone anything");
    subject
        && (said.has(ASKING) || said.has("needs"))
        && said.only(&allowed)
        && allowed.into_iter().any(starts)
}

/// "What needs me?", "anything waiting for me?" Whoever names mail or a person means only that.
fn needs(said: &Said) -> Option<Question> {
    let me = said.has("me") || said.has("my") && said.has("attention answer decision input");
    let asks = said.has(ASKING) || said.words.first().is_some_and(|word| word == "needs");
    let needs =
        said.has("need needs wait waits waiting requires want wants blocked holding pending");
    let now = matches!(said.day, None | Some(Day::Today));
    let known = said.only(&[NEEDS, PEOPLE]);
    let who = said.has("who anyone anybody somebody");
    (known && me && asks && needs && now).then_some(Question::Needs { who })
}

/// "What did they make today?" Somebody who directs agents doesn't have to say who "they" are.
fn they(said: &Said) -> Option<Question> {
    let they = said.has("they") && said.has("what which show tell are have");
    let does = said.has(MADE) || said.has("make making do does did");
    if !they || !does || !said.only(&["they", MADE]) || said.words.len() < 3 {
        return None;
    }
    let was = said.has("did have had made built drew done finished created");
    let now = said.day.is_none() && !was;
    Some(Question::Agents(
        (!now).then_some(said.day.unwrap_or(Day::Last)),
    ))
}

fn agents(said: &Said) -> Option<Question> {
    if let Some(question) = they(said) {
        return Some(question);
    }
    let at = said.words.iter().position(|word| is(AGENT, word))?;
    // What an agent was busy with can be anything: "get on with the checkout".
    let tail = said.words[at..].iter().position(|word| word == "with");
    let head = Said {
        words: said.words[..tail.map_or(said.words.len(), |tail| at + tail)].to_vec(),
        day: said.day,
    };
    let status = head.has(AGENTS_NOW);
    if head.words.len() < 3 && !status || !head.only(&[AGENT, AGENTS_DO, AGENTS_UNSEEN, MADE]) {
        return None;
    }
    if head.has(AGENTS_UNSEEN) {
        return Some(Question::Unseen(Subject::Agents));
    }
    let was =
        head.has("did have has had was were happened finished failed changed news made built");
    let now = head.day.is_none() && !was && status;
    Some(Question::Agents(
        (!now).then_some(head.day.unwrap_or(Day::Last)),
    ))
}

/// What builds, tests and commits said. Nothing records it.
fn work(said: &Said) -> Option<Question> {
    let ended = said.has(ENDED) || said.has("i we") && said.has("commit commits push pushed");
    let commit = said.has("commit commits") && !said.has("i we");
    let known = said.only(&[RESULT, ENDED]) && said.words.len() > 2;
    (known && said.has(RESULT) && ended && !commit).then_some(Question::Unseen(Subject::Work))
}

fn project(request: &str, said: &Said) -> Option<Question> {
    let written = request.split_whitespace().any(|word| {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric());
        // "3 a.m." is no file.
        word.len() > 3 && !word.contains('@') && is_name(word)
    });
    // "The login code": one word may say which.
    let strange = |at: &usize| !is(AROUND, &said.words[*at]) && !is(ABOUT_CODE, &said.words[*at]);
    let left: Vec<usize> = (0..said.words.len()).filter(strange).collect();
    let code = |at: usize| said.words.get(at).is_some_and(|word| is(CODE, word));
    let named = match left.as_slice() {
        [] => false,
        [first, rest @ ..] => {
            let rest_known = rest.iter().all(|at| code(*at));
            rest_known && (code(*first) || code(first + 1))
        }
    };
    (written || named && said.words.len() > 2).then_some(Question::Unseen(Subject::Project))
}

/// "Where is pay_now used?", "who calls run()", "all uses of `Offer`". The name has to look like
/// one: "who uses the big table" is about a table.
fn uses(request: &str, beside: Option<&Beside>) -> Option<Question> {
    const BEFORE: &[&str] = &[
        "where is",
        "where are",
        "who calls",
        "what calls",
        "who uses",
        "what uses",
        "uses of",
        "usages of",
        "usage of",
        "references to",
        "callers of",
        "where do we use",
        "where do i use",
        "where do we call",
        "calls to",
    ];
    const AFTER: &[&str] = &[
        "used",
        "called",
        "referenced",
        "imported",
        "needed",
        "defined",
        "declared",
        "implemented",
    ];
    let request = request.trim().trim_end_matches(['?', '.', '!', ' ']);
    let lower = request.to_lowercase();
    let (at, phrase) = BEFORE
        .iter()
        .filter_map(|phrase| Some((lower.find(phrase)?, *phrase)))
        .max_by_key(|(_, phrase)| phrase.len())?;
    let rest = request.get(at + phrase.len()..)?.trim();
    let (rest, last) = match rest.rsplit_once(' ') {
        Some((rest, last)) if AFTER.contains(&last.to_lowercase().as_str()) => (rest, true),
        _ => (rest, false),
    };
    if matches!(phrase, "where is" | "where are") && !last {
        return None;
    }
    let mut words = rest.split_whitespace().peekable();
    let points = words
        .next_if(|word| matches!(*word, "this" | "that" | "it"))
        .is_some();
    let kind =
        "function method type struct class name constant variable trait module component hook";
    let of_a_kind = words.next_if(|word| is(kind, word)).is_some() || points;
    let name = words.next();
    if words.next().is_some() {
        return None;
    }
    let Some(name) = name else {
        let Some(Beside::Line { name, .. }) = beside.filter(|_| points) else {
            return points.then_some(Question::Uses(None));
        };
        return Some(Question::Uses(name.clone()));
    };
    let bare = name.trim_matches('`').trim_end_matches("()");
    let hump = bare.chars().skip(1).any(char::is_uppercase) && !bare.contains(char::is_whitespace);
    let code = bare != name || hump || bare.contains("::") || bare.contains('_') || of_a_kind;
    code.then(|| Question::Uses(Some(bare.to_owned())))
}

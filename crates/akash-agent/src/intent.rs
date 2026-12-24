//! Turns what someone typed into what they want to know, and about what.
//!
//! A request becomes clauses, and a clause becomes parts. Each part is something an item
//! can satisfy: a kind, a state, a time, a person or a subject. Nothing here decides
//! which items are right. That is `gather`, which looks for the items that explain the
//! most of what was said.

pub(crate) mod deeds;
pub(crate) mod lexicon;
pub(crate) mod when;
pub(crate) mod words;

use std::ops::Range;

use akash_proto::ItemKind;

use deeds::Deed;
pub(crate) use lexicon::{Asks, Order, Points, Shape, State};
use lexicon::{Sense, lexicon};
pub(crate) use when::{Day, When};
use when::{number, ordinal, unit};
use words::{Gap, Word, stem};

use crate::gather::{
    facts::names_a_quantity,
    world::{Tie, World, halves, little},
};

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Need {
    Kind(ItemKind),
    State(State),
    When(When),
    Who(usize, Tie),
    /// What it should be about, in the person's own words.
    Topic,
}

#[derive(Debug, Clone)]
pub(crate) struct Part {
    pub need: Need,
    pub said: String,
    /// The words in the person's things that would explain it, and how surely.
    pub echoes: Vec<(String, f32)>,
    /// What finding it is worth, and what missing it costs.
    pub gain: f32,
    pub cost: f32,
    pub not: bool,
    /// Nothing else will do: an unknown name, or whatever follows "from".
    pub must: bool,
    /// Said by a word that already hints at a kind, as "planned" does at events.
    pub spare: bool,
    /// Said after "from" or "by".
    pub from: bool,
    /// Something being done rather than a thing: "the tasks that fall on Friday".
    pub doing: bool,
}

impl Part {
    /// Whether missing it matters.
    pub fn weighs(&self) -> bool {
        self.cost > WEAK
    }

    /// A kind nobody said out loud, but that follows from what was said.
    pub fn kind(kind: ItemKind) -> Self {
        Self {
            need: Need::Kind(kind),
            said: String::new(),
            echoes: vec![],
            gain: 0.5,
            cost: 0.5,
            not: false,
            must: false,
            spare: false,
            from: false,
            doing: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Count {
    #[default]
    Unsaid,
    One,
    Many,
    Exactly(usize),
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Clause {
    pub parts: Vec<Part>,
    /// Kinds this could well be, going by the verbs and question words, and how likely.
    pub leans: Vec<(ItemKind, f32)>,
    pub count: Count,
    pub order: Option<Order>,
    /// "the second one"
    pub nth: Option<usize>,
    /// What is asked about these things, and not about the others in the same request.
    pub asks: Vec<Asks>,
    /// "The flight": one event, the next of its kind.
    pub definite: bool,
    /// Points back at something earlier in the same request: "the photos from it".
    pub points: Option<Points>,
    /// How these numbers should be drawn, and whether that was said after naming them:
    /// "sleep and focus on one chart".
    pub shape: Option<Shape>,
    pub shaped: bool,
    /// Said with the one before it: "the email with the loading times".
    pub with: bool,
    /// "Tomorrow's meetings and anything due then": on the same days as the one before it.
    pub then: bool,
}

/// What sort of answer a request gets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Scope {
    /// Just what was asked for.
    #[default]
    Search,
    /// What matters over some days.
    Briefing,
    /// What came in or lapsed while away.
    Missed,
    /// Everything around a person or a subject.
    Overview,
    /// One item, opened.
    Item,
    Related,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Intent {
    pub scope: Scope,
    /// How many days of numbers to look at when nothing says otherwise.
    pub days: u16,
    pub clauses: Vec<Clause>,
    pub asks: Vec<Asks>,
    pub shape: Option<Shape>,
    pub pressing: bool,
    pub missed: bool,
    /// One sentence asks for what matters most, whatever the others mention.
    pub overall: bool,
    /// Wants what is connected as well.
    pub around: bool,
    /// Wants what is connected, and not the thing itself.
    pub company: bool,
    /// Wants a yes or a no.
    pub yes_no: bool,
    /// Asks whether something is over and done with: "have I replied".
    pub settled: bool,
    /// "Am I busy" rather than "am I free".
    pub busy: bool,
    /// Asks whether something is going up, or down.
    pub rising: Option<bool>,
    /// Asks whether something is getting better, or worse, whichever way that points.
    pub better: Option<bool>,
    /// "More than 7": above or below, and how much.
    pub bound: Option<(bool, f64)>,
    /// What "how many" counts, by the words that would name it.
    pub counted: Option<Vec<(String, f32)>>,
    /// Asked for everything there is, not for the point.
    pub everything: bool,
    pub points: Option<Points>,
    /// Starts the way people carry on: "and", "what about", "just the".
    pub carries: bool,
    /// "What did", "was there": plans are looked for behind us too.
    pub past: bool,
    /// "Did I", "have we": about something the person was going to do.
    pub own: bool,
    /// Asks for something to be done that AkashOS doesn't do.
    pub deed: Option<Deed>,
    /// "After that", "before that".
    pub then: Option<bool>,
    /// "How are we doing?"
    pub faring: bool,
    /// "How does the board decide": a question about how something is, and not about anything
    /// that happened or that the person has to do with.
    pub general: bool,
    /// "Which books", "what goes in the bag": after a thing, not after something to do.
    pub thing: bool,
    /// The first word that is not only polite.
    pub opening: String,
    /// Words said side by side, by stem.
    pub pairs: Vec<(String, String)>,
}

/// Below this, missing a part costs so little that it says nothing by itself.
const WEAK: f32 = 0.3;

impl Clause {
    pub fn kinds(&self) -> impl Iterator<Item = ItemKind> {
        self.parts.iter().filter_map(|p| match p.need {
            Need::Kind(kind) if !p.not => Some(kind),
            _ => None,
        })
    }

    pub fn states(&self) -> impl Iterator<Item = State> {
        self.parts.iter().filter_map(|p| match p.need {
            Need::State(state) if !p.not => Some(state),
            _ => None,
        })
    }

    pub fn asks(&self, what: Asks) -> bool {
        self.asks.contains(&what)
    }

    pub fn has(&self, state: State) -> bool {
        self.states().any(|s| s == state)
    }

    pub fn when(&self) -> Option<&When> {
        self.parts.iter().find_map(|p| match &p.need {
            Need::When(when) if !p.not => Some(when),
            _ => None,
        })
    }

    /// Names its days as whatever has already happened would.
    pub fn look_back(&mut self) {
        for part in &mut self.parts {
            if let Need::When(when) = &mut part.need {
                when.look_back();
            }
        }
    }

    pub fn who(&self) -> Option<usize> {
        self.parts.iter().find_map(|p| match p.need {
            Need::Who(who, _) if !p.not => Some(who),
            _ => None,
        })
    }

    /// Every word it was said in, by the ways that would be written.
    pub fn stems(&self) -> impl Iterator<Item = String> {
        let echoes = self.parts.iter().flat_map(|p| &p.echoes);
        echoes
            .filter(|(_, sure)| *sure > 0.75)
            .map(|(w, _)| w.clone())
    }

    /// Subjects that carry weight, not the small words around them.
    pub fn topics(&self) -> impl Iterator<Item = &Part> {
        self.parts
            .iter()
            .filter(|p| p.need == Need::Topic && !p.not && p.weighs())
    }

    /// "What did I write last week": no kind and no subject, but a verb and a time.
    pub fn hinted(&self) -> bool {
        let strong = self.leans.iter().any(|(_, weight)| *weight >= 1.0);
        strong && (self.when().is_some() || self.order.is_some())
    }

    /// Names something of its own, rather than leaning on what was said before.
    pub fn anchored(&self) -> bool {
        self.kinds().next().is_some() || self.who().is_some() || self.topics().next().is_some()
    }

    /// Nothing but a time: "After the launch, ..."
    fn only_time(&self) -> bool {
        let costly = |p: &&Part| p.weighs();
        self.order.is_none()
            && self.nth.is_none()
            && !self.written()
            && self.when().is_some()
            && self
                .parts
                .iter()
                .filter(costly)
                .all(|p| matches!(p.need, Need::When(_)))
    }

    /// "What did I write", "what am I saying": in the person's own notes.
    pub fn written(&self) -> bool {
        self.leans.contains(&(ItemKind::Note, 1.5))
    }

    /// Only small words, or only what to leave out.
    fn dependent(&self) -> bool {
        self.order.is_none()
            && self.nth.is_none()
            && self.points.is_none()
            && !self.written()
            && self.parts.iter().all(|p| !p.weighs() || p.not)
    }
}

impl Intent {
    pub fn asks(&self, what: Asks) -> bool {
        self.asks.contains(&what)
    }

    /// Reads a request without knowing what the person has.
    #[cfg(test)]
    pub fn parse(request: &str, _partial: bool) -> Self {
        let day = Day { now: 0, offset: 0 };
        Self::read(request, &World::new(vec![]), day)
    }

    pub fn read(request: &str, world: &World, day: Day) -> Self {
        let typed = words::request(request);
        let deed = deeds::read(request, &typed, world).or_else(|| {
            let slips = deeds::could_slip(&typed);
            slips.then(|| deeds::read(request, &spelled(&typed, world), world))?
        });
        let words = repair(typed, world);
        let mut intent = Reading::new(&words, world, day).finish();
        intent.deed = deed;
        // "What can wait until Friday" is whatever is due from then on.
        for clause in &mut intent.clauses {
            let until = clause.when().is_some_and(|w| w.said.starts_with("until "));
            if until && clause.has(State::Minor) {
                clause.parts.retain(|p| p.need != Need::State(State::Minor));
                clause.parts.push(Part::kind(ItemKind::Todo));
                for part in &mut clause.parts {
                    if let Need::When(when) = &mut part.need {
                        when.onwards();
                    }
                }
            }
        }
        // "That thing we talked about": what it was is exactly what nobody said.
        const SPOKEN: &[&str] = &["talk", "discuss", "mention", "say", "tell", "speak", "mean"];
        if words
            .iter()
            .any(|w| matches!(w.text.as_str(), "thing" | "things" | "stuff"))
        {
            for clause in &mut intent.clauses {
                let spoken = |p: &Part| SPOKEN.contains(&stem(&p.said).as_str());
                let bare = clause.kinds().next().is_none() && clause.who().is_none();
                if bare && clause.topics().all(spoken) {
                    for part in clause.parts.iter_mut().filter(|p| p.need == Need::Topic) {
                        part.cost = 0.0;
                    }
                }
            }
        }
        const OPEN: &[&str] = &["what", "which", "who", "when", "where", "how", "why"];
        const PERSONAL: &[&str] = &[
            "i", "we", "me", "us", "my", "our", "did", "was", "were", "has", "have", "had", "many",
            "much",
        ];
        let first = words.first().map_or("", |word| word.text.as_str());
        let asks = OPEN.contains(&first) || matches!(first, "is" | "are" | "does" | "do" | "can");
        intent.general = asks && !words.iter().any(|w| PERSONAL.contains(&w.text.as_str()));
        // "Care cards printed?" asks whether they are.
        if request.trim_end().ends_with('?')
            && !OPEN.contains(&intent.opening.as_str())
            && !intent.yes_no
            && intent.asks.is_empty()
            && words.last().is_some_and(|w| w.text.ends_with("ed"))
        {
            intent.yes_no = true;
            intent.settled = true;
            for clause in &mut intent.clauses {
                clause.leans.push((ItemKind::Todo, 2.0));
            }
        }
        intent
    }
}

impl Intent {
    /// Reads a few words out of a request by themselves.
    pub fn of(words: &[Word], world: &World, day: Day) -> Self {
        let words = repair(words.to_vec(), world);
        Reading::new(&words, world, day).finish()
    }
}

/// Undoes slips and shorthand, and splits or joins words the way this person writes them.
fn repair(typed: Vec<Word>, world: &World) -> Vec<Word> {
    let lexicon = lexicon();
    let typed = figures(plainly(typed), world);
    let known = |text: &str| {
        lexicon.knows(text)
            || world.knows(&stem(text))
            || text.bytes().any(|b| b.is_ascii_digit() || b == b'@')
            || number(text).is_some()
            || ordinal(text).is_some()
    };
    let english = |text: &str| lexicon.english(text) || !lexicon.alike(&stem(text)).is_empty();
    let mut words: Vec<Word> = vec![];
    for (at, word) in typed.iter().enumerate() {
        let same = |text: &str| Word {
            text: text.into(),
            stem: stem(text),
            ..word.clone()
        };
        if let Some(long) = lexicon.short(&word.text) {
            words.extend(long.split(' ').map(same));
            continue;
        }
        // "Slide seventeen" is slide 17, if that is how it is written here.
        if let Some(n) = number(&word.text).filter(|_| word.text.len() > 2)
            && world.knows(&n.to_string())
            && !world.knows(&word.stem)
        {
            words.push(same(&n.to_string()));
            continue;
        }
        // The one common slip that leaves a real word behind.
        if word.text == "form" && typed.get(at + 1).is_some_and(|w| world.person(w).is_some()) {
            words.push(same("from"));
            continue;
        }
        // "What do I want the hinge to do" is no to-do.
        let wanted = word.text == "do"
            && typed[..at]
                .iter()
                .any(|w| matches!(w.stem.as_str(), "want" | "expect" | "lik"))
            && at > 1
            && world.knows(&typed[at - 2].stem);
        if let Some(before) = words.last_mut()
            && !wanted
            && word.gap == Gap::Space
            && !little(&word.text)
            && world.person(word).is_none()
        {
            let joined = format!("{}{}", before.text, word.text);
            let stem = stem(&joined);
            // "Set up" is a setup, if that is what things here are called.
            let apart = world.knows(&before.stem)
                && world.knows(&word.stem)
                && (!world.labelled(&stem) || world.phrase(&[&before.stem, &word.stem]));
            if (world.knows(&stem) || lexicon.exact(&joined).is_some()) && !apart {
                *before = Word {
                    text: joined,
                    stem,
                    owner: word.owner,
                    ..before.clone()
                };
                continue;
            }
        }
        if known(&word.text) {
            words.push(word.clone());
            continue;
        }
        // "kenjis" is an owner in a hurry.
        if let Some(owner) = word.text.strip_suffix('s')
            && world.person(&Word::new(owner)).is_some()
        {
            let owner = same(owner);
            words.push(Word {
                owner: true,
                ..owner
            });
            continue;
        }
        if !english(&word.text)
            && let Some((a, b)) = halves(world, &word.text)
        {
            words.push(same(&a));
            words.push(Word {
                gap: Gap::Space,
                ..same(&b)
            });
            continue;
        }
        match world.correct(&word.text) {
            Some(meant) if !english(&word.text) => words.push(same(&meant)),
            _ => words.push(word.clone()),
        }
    }
    words
}

/// The same words without slips. "Cancle the dentist" is an instruction too.
fn spelled(typed: &[Word], world: &World) -> Vec<Word> {
    let right = |text: &str| {
        lexicon().knows(text)
            || lexicon().english(text)
            || world.knows(&stem(text))
            || text.bytes().any(|b| b.is_ascii_digit() || b == b'@')
    };
    let spell = |(at, word): (usize, &Word)| {
        if right(&word.text) {
            return word.clone();
        }
        let verb = deeds::verb_meant(&word.text).filter(|_| at == 0);
        let meant = verb
            .map(str::to_owned)
            .or_else(|| world.correct(&word.text));
        meant.map_or_else(
            || word.clone(),
            |text| Word {
                stem: stem(&text),
                text,
                ..word.clone()
            },
        )
    };
    typed.iter().enumerate().map(spell).collect()
}

/// "Two thousand" is 2000 and "twenty four" is 24, if that is how they are written here.
fn figures(typed: Vec<Word>, world: &World) -> Vec<Word> {
    let value = |words: &[Word]| -> Option<i64> {
        let mut all = 0;
        let mut now = 0;
        for word in words {
            match word.text.as_str() {
                "hundred" if now > 0 => now *= 100,
                "thousand" if now > 0 => {
                    all += now * 1000;
                    now = 0;
                }
                text => {
                    let n =
                        number(text).filter(|_| text.bytes().all(|b| b.is_ascii_lowercase()))?;
                    let fits =
                        now == 0 || now % 100 == 0 || (20..100).contains(&(now % 100)) && n < 10;
                    now = if fits { now + n } else { return None };
                }
            }
        }
        Some(all + now)
    };
    let mut words: Vec<Word> = vec![];
    let mut i = 0;
    while i < typed.len() {
        let run = (2..=4).rev().find_map(|n| {
            let run = typed.get(i..i + n)?;
            let whole = run[1..].iter().all(|w| w.gap == Gap::Space);
            let digits = value(run).filter(|_| whole)?.to_string();
            world.knows(&digits).then_some((n, digits))
        });
        let Some((n, digits)) = run else {
            words.push(typed[i].clone());
            i += 1;
            continue;
        };
        words.push(Word {
            gap: typed[i].gap,
            ..Word::new(&digits)
        });
        i += n;
    }
    words
}

/// Swaps words that mean something else together for one word that says it: "look after"
/// for "care", "people like" for "rating".
fn plainly(typed: Vec<Word>) -> Vec<Word> {
    const CROWD: &[&str] = &[
        "people",
        "customers",
        "owners",
        "buyers",
        "users",
        "everyone",
    ];
    const JUDGE: &[&str] = &[
        "like", "love", "enjoy", "think", "feel", "rate", "hate", "happy",
    ];
    let mut words: Vec<Word> = vec![];
    let mut i = 0;
    while i < typed.len() {
        let next = typed.get(i + 1).map_or("", |w| w.text.as_str());
        let crowd = CROWD.contains(&typed[i].text.as_str()) && JUDGE.contains(&next);
        // "What do people who own one think of it?"
        let owners = CROWD.contains(&typed[i].text.as_str())
            && matches!(next, "who" | "that" | "with")
            && typed[i + 1..]
                .iter()
                .take(8)
                .any(|w| JUDGE.contains(&w.text.as_str()));
        // "Hear back from" someone is about a reply, not a return.
        let hearing = typed[..i].iter().any(|w| w.stem == "hear");
        // "How many people are coming" asks for guests, and so does "how many people".
        const COMING: &[&str] = &[
            "come",
            "coming",
            "attend",
            "attending",
            "invited",
            "joining",
            "expecting",
            "expected",
            "there",
            "going",
            "yes",
        ];
        let many = i > 0 && typed[i - 1].text == "many" && i + 1 == typed.len();
        // "Which people are expecting an answer" is not about guests that are expected.
        let coming = |at: usize| {
            let word = typed[at].text.as_str();
            let between = &typed[i + 1..at];
            let us = |w: &Word| matches!(w.text.as_str(), "we" | "i" | "you");
            COMING.contains(&word) && (!word.starts_with("expect") || between.iter().any(us))
        };
        let guests = CROWD.contains(&typed[i].text.as_str())
            && (many && typed[i].text == "people" || (i + 1..typed.len()).take(3).any(coming));
        let up = typed[i].text == "picked" && next == "up" && i + 2 == typed.len();
        // "What to give him" is a present.
        let gift = typed[i].text == "what"
            && next == "to"
            && typed
                .get(i + 2)
                .is_some_and(|w| matches!(w.text.as_str(), "give" | "get" | "buy"))
            && typed.get(i + 3).is_some_and(|w| {
                w.proper || matches!(w.text.as_str(), "him" | "her" | "them" | "dad" | "mum")
            });
        // "What I have to bring" is what to pack.
        let bring = matches!(typed[i].text.as_str(), "bring" | "bringing")
            && i > 0
            && matches!(
                typed[i - 1].text.as_str(),
                "to" | "should" | "must" | "i" | "we" | "am"
            )
            && typed[..i].iter().any(|w| w.text == "what")
            && (next.is_empty() || matches!(next, "with" | "along" | "to" | "on" | "and"));
        // "Answers I still owe"
        let owed = matches!(typed[i].text.as_str(), "answers" | "answer")
            && typed[i + 1..]
                .iter()
                .any(|w| matches!(w.text.as_str(), "owe" | "owed" | "owing"));
        let (n, plain) = if crowd {
            (2, "rating")
        } else if owners {
            (1, "rating")
        } else if up {
            // "Has traffic picked up?" That is not about a parcel.
            (2, "risen")
        } else if gift {
            (3, "gift")
        } else if bring {
            (1, "pack")
        } else if owed {
            (1, "unanswered")
        } else if guests {
            (1, "guests")
        } else if hearing {
            (1, "")
        } else {
            // "How the rating has held up" is no delay.
            let how = typed[..i].iter().any(|w| w.text == "how");
            let plain = lexicon().plain(&typed[i..]);
            plain
                .filter(|(_, plain)| !how || *plain != "delay")
                .unwrap_or((1, ""))
        };
        if plain.is_empty() {
            words.push(typed[i].clone());
        }
        for (at, word) in plain.split_whitespace().enumerate() {
            let gap = if at == 0 { typed[i].gap } else { Gap::Space };
            words.push(Word {
                gap,
                ..Word::new(word)
            });
        }
        i += n;
    }
    words
}

/// What a run of words is, before deciding what it does here.
enum Mark {
    Time(When),
    Person(usize),
    Known(&'static [Sense]),
    Plain,
}

struct Token {
    at: Range<usize>,
    mark: Mark,
}

struct Reading<'a> {
    words: &'a [Word],
    world: &'a World,
    day: Day,
    tokens: Vec<Token>,
    intent: Intent,
    clause: Clause,
    /// Everything until the next joint is unwanted.
    negating: bool,
    /// This clause asks for what matters most.
    pressed: bool,
    /// Something is held against an earlier time.
    compared: bool,
    /// Whoever "did Marcus call" is about, when that is nobody here.
    stranger: Option<usize>,
    /// Asks how long there is before something happens.
    left: bool,
    /// What follows says which of the things named so far: "just the urgent ones".
    narrowing: bool,
}

/// Words that open a question answered with yes or no.
const ASKING: &[&str] = &[
    "is", "are", "am", "was", "were", "do", "does", "did", "have", "has", "had", "will", "any",
    "anything", "anyone", "anybody",
];

/// What people do when they get in touch, by stem.
pub(crate) const SAYING: &[&str] = &[
    "say", "write", "writ", "send", "ask", "tell", "email", "mail", "want", "need", "offer",
    "mention", "reply", "respond", "answer", "promis", "think", "messag", "contact", "touch",
    "pick", "suggest", "propos", "agre", "confirm",
];

impl<'a> Reading<'a> {
    fn new(words: &'a [Word], world: &'a World, day: Day) -> Self {
        let mut times = when::find(words, day);
        let mut beside = beside_events(words, world, day, &times);
        // "How long do I have before the flight" is about the flight.
        let length = |w: &[Word]| match (w[0].text.as_str(), w[1].text.as_str()) {
            ("how", "long") | ("much", "time" | "longer") => true,
            ("many", _) => matches!(
                w[1].stem.as_str(),
                "day" | "week" | "hour" | "minute" | "month" | "night" | "sleep"
            ),
            _ => false,
        };
        let ahead = |i: usize| matches!(words[i].text.as_str(), "before" | "until" | "till");
        let left = words.windows(2).any(length) && beside.iter().any(|(at, _)| ahead(at.start));
        if left {
            beside.retain(|(at, _)| !ahead(at.start));
        }
        times.retain(|(at, _)| {
            !beside
                .iter()
                .any(|(b, _)| at.start < b.end && b.start < at.end)
        });
        times.extend(beside);
        times.sort_by_key(|(at, _)| at.start);
        let mut tokens = vec![];
        let mut i = 0;
        while i < words.len() {
            if let Some((at, when)) = times.iter().find(|(at, _)| at.start == i) {
                tokens.push(Token {
                    at: at.clone(),
                    mark: Mark::Time(when.clone()),
                });
                i = at.end;
                continue;
            }
            let next_time = times.iter().map(|(at, _)| at.start).find(|at| *at > i);
            let until = next_time.unwrap_or(words.len());
            let word = &words[i];
            let (end, mark) = if let Some((end, who)) =
                exactly(words, world, i).filter(|(end, _)| *end <= until)
            {
                (end, Mark::Person(who))
            } else if let Some(who) = world.person(word)
                && (word.proper || !lexicon().knows(&word.text))
            {
                let mut end = i + 1;
                while end < until && !words[end - 1].owner && world.person(&words[end]) == Some(who)
                {
                    end += 1;
                }
                (end, Mark::Person(who))
            } else if let Some(who) = world.role_of(word)
                && acts(words, i)
            {
                (i + 1, Mark::Person(who))
            } else if word.text == "co"
                && let Some(who) = words.get(i + 1).and_then(|w| world.role_of(w))
                && acts(words, i)
            {
                (i + 2, Mark::Person(who))
            } else if let Some((end, who)) =
                writer(words, world, i).filter(|(end, _)| *end <= until)
            {
                (end, Mark::Person(who))
            } else {
                match lexicon().senses(&words[i..until]) {
                    Some((n, senses)) => (i + n, Mark::Known(senses)),
                    None => (i + 1, Mark::Plain),
                }
            };
            tokens.push(Token { at: i..end, mark });
            i = end;
        }
        let past =
            |w: &Word| matches!(w.text.as_str(), "did" | "was" | "were" | "had" | "happened");
        Self {
            words,
            world,
            day,
            tokens,
            intent: Intent {
                past: words.iter().any(past),
                ..Intent::default()
            },
            clause: Clause::default(),
            negating: false,
            pressed: false,
            compared: false,
            stranger: None,
            left,
            narrowing: false,
        }
    }

    fn text(&self, i: usize) -> &'a str {
        self.words.get(i).map_or("", |w| w.text.as_str())
    }

    fn before(&self, i: usize) -> &'a str {
        i.checked_sub(1).map_or("", |i| self.text(i))
    }

    fn does(token: Option<&Token>, test: impl Fn(&Sense) -> bool) -> bool {
        match token.map(|t| &t.mark) {
            Some(Mark::Known(senses)) => senses.iter().any(test),
            _ => false,
        }
    }

    fn any(&self, test: impl Fn(&Sense) -> bool) -> bool {
        self.tokens.iter().any(|t| Self::does(Some(t), &test))
    }

    fn is_kind(sense: &Sense) -> bool {
        matches!(sense, Sense::Kind(_) | Sense::Format)
    }

    fn names_kind(&self) -> bool {
        self.any(Self::is_kind)
    }

    fn says(&self, words: &[&str]) -> bool {
        self.words.iter().any(|w| words.contains(&w.text.as_str()))
    }

    /// Whether the nearest one doing something before word `i` is the person asking.
    fn mine(&self, i: usize) -> bool {
        let own = |t: &Token| match t.mark {
            Mark::Person(_) => Some(false),
            _ => match self.text(t.at.start) {
                "i" | "we" => Some(true),
                "he" | "she" | "they" => Some(false),
                _ => None,
            },
        };
        let before = self.tokens.iter().rev().filter(|t| t.at.start < i);
        before.filter_map(own).next().unwrap_or(false)
    }

    fn finish(mut self) -> Intent {
        let polite = ["hey", "hi", "hello", "so", "ok", "okay", "please", "sorry"];
        let first = (self.tokens.iter())
            .position(|t| !polite.contains(&self.text(t.at.start)))
            .unwrap_or(0);
        if let Some(token) = self.tokens.get(first) {
            let i = token.at.start;
            let (word, next) = (self.text(i), self.text(i + 1));
            // "Has the magazine written?" is about mail.
            let wrote = self.words.iter().skip(i + 2).any(|w| {
                matches!(
                    w.stem.as_str(),
                    "writ" | "repli" | "respond" | "email" | "mail" | "answer"
                )
            });
            let theirs = !matches!(next, "i" | "we" | "you" | "it");
            if matches!(word, "has" | "have" | "did") && wrote && theirs && !self.names_kind() {
                self.clause.parts.push(Part::kind(ItemKind::Email));
            }
            let intent = &mut self.intent;
            intent.opening = word.into();
            intent.yes_no = ASKING.contains(&word) && next != "you";
            intent.settled = intent.yes_no && matches!(word, "have" | "has" | "did");
            // "Did we get the invoice" is about what arrived, not about what was done.
            let got = matches!(
                self.words.get(i + 2).map_or("", |w| w.stem.as_str()),
                "get" | "hear" | "receiv" | "have"
            );
            intent.own = intent.settled && matches!(next, "i" | "we") && !got;
            // "Is my bag packed?"
            let last = self.words.last().map_or("", |w| w.text.as_str());
            let done = last.ends_with("ed")
                || matches!(last, "done" | "paid" | "sent" | "sorted" | "ready");
            intent.own |= matches!(word, "is" | "are" | "was" | "were") && done;
            intent.carries = matches!(
                word,
                "and"
                    | "also"
                    | "just"
                    | "only"
                    | "now"
                    | "same"
                    | "instead"
                    | "or"
                    | "but"
                    | "without"
                    | "except"
                    | "not"
            ) || matches!(word, "what" | "how") && next == "about";

            let after = self.words.get(i + 2).map_or("", |w| w.stem.as_str());
            let does = SAYING.contains(&after) || matches!(after, "call" | "com" | "come" | "pay");
            let unknown = matches!(
                self.tokens.get(first + 1).map(|t| &t.mark),
                Some(Mark::Plain)
            ) && !self.world.knows(&stem(next));
            if matches!(word, "did" | "has" | "does" | "is" | "was") && does && unknown {
                self.stranger = Some(i + 1);
            }
            let doing = |w: &[Word]| {
                matches!(w[0].text.as_str(), "i" | "we" | "business")
                    && matches!(w[1].text.as_str(), "do" | "doing" | "going")
            };
            intent.faring = word == "how" && self.words.windows(2).any(doing);
            let less = matches!(next, "less" | "fewer");
            if matches!(word, "is" | "are" | "am") && (less || next == "more") {
                intent.asks.push(Asks::Trend);
                self.clause.asks.push(Asks::Trend);
                intent.rising = Some(!less);
            }
            // "What did we make last month?"
            let made = matches!(self.text(i + 3), "make" | "earn" | "take")
                && matches!(self.text(i + 2), "we" | "i")
                && self
                    .tokens
                    .iter()
                    .find(|t| t.at.start == i + 4)
                    .is_none_or(|t| matches!(t.mark, Mark::Time(_)) || self.text(i + 4) == "in");
            if word == "what" && next == "did" && made {
                self.intent.asks.push(Asks::HowMuch);
                self.clause.asks.push(Asks::HowMuch);
            }
            // "What does the hotel cost", "what did we pay for the coffee"
            let costs = |w: &Word| matches!(w.stem.as_str(), "cost" | "charg" | "pay");
            if word == "what"
                && matches!(next, "do" | "does" | "did" | "would" | "will")
                && self.words.iter().any(costs)
            {
                self.intent.asks.push(Asks::HowMuch);
                self.clause.asks.push(Asks::HowMuch);
            }
            // "Am I sleeping less than I should?"
            if self.intent.yes_no && self.says(&["less", "fewer"]) {
                self.intent.rising = Some(false);
            }
        }
        // "What goes in the bag", and not "what do I have to do" or "what about the bag"
        let second = self.text(self.tokens.get(first).map_or(0, |t| t.at.start) + 1);
        self.intent.thing = matches!(self.intent.opening.as_str(), "what" | "which")
            && !matches!(
                second,
                "about" | "do" | "should" | "must" | "needs" | "need" | "else" | "next" | "if"
            )
            && !self.any(|s| *s == Sense::Ought);
        // "Let me see how the shop has been doing"
        let faring = |at: usize| {
            const ENDS: &[&str] = &["doing", "going", "performing", "faring", "selling"];
            const SIZES: &[&str] = &["long", "many", "much", "far", "often", "old", "big", "soon"];
            let run = self.words[at + 1..].iter().take(6);
            let run: Vec<&Word> = run.take_while(|w| w.gap == Gap::Space).collect();
            self.words[at].text == "how"
                && run
                    .first()
                    .is_some_and(|w| !SIZES.contains(&w.text.as_str()))
                && run.iter().any(|w| ENDS.contains(&w.text.as_str()))
        };
        // "How the rating has held up", "how revenue has developed"
        let moved = |at: usize| {
            const PAST: &[&str] = &["held", "been", "gone", "done", "moved", "come", "looked"];
            let run = self.words[at + 1..].iter().take(7);
            let run: Vec<&Word> = run.take_while(|w| w.gap == Gap::Space).collect();
            let has = run
                .iter()
                .position(|w| matches!(w.text.as_str(), "has" | "have"));
            let then = has
                .and_then(|n| run.get(n + 1))
                .map_or("", |w| w.text.as_str());
            let sized = run.first().is_none_or(|w| {
                matches!(
                    w.text.as_str(),
                    "many" | "much" | "long" | "often" | "far" | "big"
                )
            });
            self.words[at].text == "how"
                && !sized
                && has.is_some_and(|n| n > 0)
                && (then.ends_with("ed") || PAST.contains(&then))
        };
        if (0..self.words.len()).any(moved) && !self.any(|s| *s == Sense::Asks(Asks::Trend)) {
            self.intent.asks.push(Asks::Trend);
            self.clause.asks.push(Asks::Trend);
        }
        let status = !self.any(|s| *s == Sense::Asks(Asks::Doing));
        if status && (0..self.words.len()).any(faring) {
            self.intent.asks.push(Asks::Doing);
            self.clause.asks.push(Asks::Doing);
        }
        self.open(first);
        for t in 0..self.tokens.len() {
            self.token(t, t == first);
        }
        // "What am I bringing", "what gifts am I considering" are thoughts, not duties.
        let doing = |w: &[Word]| {
            matches!(w[0].text.as_str(), "am" | "are")
                && matches!(w[1].text.as_str(), "i" | "we")
                && w[2].text.ends_with("ing")
                && !matches!(
                    w[2].text.as_str(),
                    "doing" | "missing" | "waiting" | "going" | "meeting"
                )
        };
        if self.text(0) == "what" && self.words.windows(3).any(doing) {
            self.clause.leans.push((ItemKind::Note, 1.2));
        }
        // "Which present did I think of for Dad?"
        let thought = |w: &[Word]| {
            matches!(w[0].text.as_str(), "i" | "we")
                && matches!(w[1].text.as_str(), "think" | "thought" | "considered")
                && matches!(w[2].text.as_str(), "of" | "about" | "for")
        };
        if self.words.windows(3).any(thought) && !self.names_kind() {
            self.clause.leans.push((ItemKind::Note, 1.5));
        }
        self.close(false);
        self.follow();
        // "Before I go to bed: is anything due tomorrow?" is not about sleep.
        let aside = matches!(
            self.text(0),
            "before" | "after" | "while" | "since" | "as" | "if" | "now" | "once"
        ) && matches!(self.text(1), "i" | "we" | "im" | "ive");
        // "I'm tired, what can wait until tomorrow?" is not about sleep either.
        const ASKS: &[&str] = &[
            "what", "which", "who", "where", "when", "how", "why", "is", "are", "do", "does",
            "did", "can", "could", "show", "find", "give", "open", "anything", "any", "tell",
            "bring",
        ];
        let then = self.words.iter().skip(2).find(|w| w.gap != Gap::Space);
        let feels = matches!(
            (self.text(0), self.text(1)),
            ("i" | "we", "am" | "are" | "feel")
        ) && then.is_some_and(|w| ASKS.contains(&w.text.as_str()));
        let feels = feels
            && self
                .intent
                .clauses
                .first()
                .is_some_and(|c| c.kinds().next().is_none());
        let aside = aside || feels;
        if let [first, rest @ ..] = self.intent.clauses.as_slice()
            && aside
            && first.when().is_none()
            && first.who().is_none()
            // "Before I answer the magazine, bring up their request"
            && rest.iter().all(|c| c.points.is_none())
            && (rest.iter())
                .any(|c| c.anchored() || c.when().is_some() || c.states().next().is_some())
        {
            self.intent.clauses.remove(0);
        }
        let single = self.single(first);
        // What is drawn is what came before "on one chart", and what follows "chart".
        for i in 0..self.intent.clauses.len() {
            let clause = &self.intent.clauses[i];
            let shape = clause.shape;
            if shape.is_none() {
                continue;
            }
            let reach = if clause.shaped {
                0..i
            } else {
                i + 1..self.intent.clauses.len()
            };
            let whole = clause.shaped || i == 0;
            for other in self.intent.clauses[reach].iter_mut().filter(|_| whole) {
                let together = shape == Some(Shape::Compare);
                if other.shape.is_none() && (together || other.when().is_none()) {
                    other.shape = shape;
                }
            }
        }
        // "Who is pressing me for the count": whoever wrote.
        let me = |w: &[Word]| {
            matches!(w[1].text.as_str(), "me" | "us")
                && !matches!(
                    w[0].text.as_str(),
                    "show" | "tell" | "give" | "with" | "for" | "of" | "remind"
                )
        };
        if self.intent.opening == "who" && self.words.windows(2).any(me) {
            for clause in &mut self.intent.clauses {
                if clause.kinds().next().is_none() {
                    clause.leans.push((ItemKind::Email, 1.0));
                }
            }
        }
        let mut intent = self.intent;
        if self.compared && !intent.asks.contains(&Asks::Trend) {
            intent.shape.get_or_insert(Shape::Compare);
        }
        if intent.clauses.is_empty() {
            intent.clauses.push(self.clause);
        }
        // "Everyone who" says nothing. "Window seat" does.
        let small = |w: &Word| {
            let senses = lexicon().exact(&w.text).unwrap_or_default();
            // Nobody writes "photo" on a photo, so "dusk photo" would only find what is about one.
            let light = |s: &Sense| {
                matches!(
                    s,
                    Sense::Quiet
                        | Sense::Vague
                        | Sense::Asks(_)
                        | Sense::All
                        | Sense::Kind(_)
                        | Sense::Format
                )
            };
            little(&w.text) || senses.iter().any(light)
        };
        intent.pairs = (self.words.windows(2))
            .filter(|w| w[1].gap == Gap::Space && !small(&w[0]) && !small(&w[1]))
            .map(|w| (w[0].stem.clone(), w[1].stem.clone()))
            .collect();
        if self.left {
            intent.asks.push(Asks::Until);
            if let Some(clause) = intent.clauses.first_mut() {
                clause.asks.push(Asks::Until);
            }
        }
        for clause in &mut intent.clauses {
            if single && clause.count == Count::Unsaid {
                clause.count = Count::One;
            }

            // "Noor's latest" is what she wrote last.
            let bare = clause.kinds().next().is_none() && clause.topics().next().is_none();
            if clause.order == Some(Order::Newest) && clause.who().is_some() && bare {
                clause.parts.push(Part::kind(ItemKind::Email));
            }
            if clause.asks(Asks::Who) && clause.who().is_none() {
                self.world.name_the_role(clause);
            }
            let vague = |p: &Part| matches!(&p.need, Need::When(w) if w.vague);
            let times = clause
                .parts
                .iter()
                .filter(|p| matches!(p.need, Need::When(_)));
            if times.count() > 1 {
                clause.parts.retain(|p| !vague(p));
            }
        }
        intent.imply();
        intent
    }

    /// "What comes after my call?" is the one thing that comes next.
    fn follow(&mut self) {
        const NEXT: &[&str] = &[
            "come",
            "comes",
            "is",
            "next",
            "follows",
            "right",
            "straight",
            "directly",
            "immediately",
            "just",
        ];
        let after = |t: &&Token| match &t.mark {
            Mark::Time(when) => when.beside && self.text(t.at.start) == "after",
            _ => false,
        };
        let Some(at) = self.tokens.iter().find(after).map(|t| t.at.start) else {
            return;
        };
        let words = &self.words[..at];
        let small = |w: &Word| {
            NEXT.contains(&w.text.as_str())
                || matches!(
                    w.text.as_str(),
                    "what" | "do" | "i" | "have" | "we" | "and" | "up"
                )
        };
        let one = words.iter().any(|w| NEXT.contains(&w.text.as_str()));
        let clause = match self.intent.clauses.as_mut_slice() {
            [] => &mut self.clause,
            [clause] => clause,
            _ => return,
        };
        if one && words.iter().all(small) && clause.only_time() {
            clause.parts.push(Part::kind(ItemKind::Event));
            clause.order = Some(Order::Soonest);
            clause.count = Count::One;
        }
    }

    /// "Pair the photos with…", "could you locate our…": a request may open with any verb
    /// for showing things, and none of them is a subject.
    fn open(&mut self, first: usize) {
        const LEADING: &[&str] = &[
            "can", "could", "would", "will", "you", "i", "we", "want", "need", "like", "love",
            "to", "let", "me", "us", "help", "go", "ahead", "and", "just", "now",
        ];
        const SHOWING: &[&str] = &[
            "pair", "match", "combine", "line", "lay", "set", "place", "arrange", "group", "stack",
            "locate", "retrieve", "surface", "present", "gather", "collect", "assemble", "round",
            "dredge", "unearth", "track", "hunt", "fish", "summon", "produce", "reveal", "pop",
            "drop", "throw", "stick", "hand", "pass", "point", "walk", "run", "jump", "load",
            "join", "bundle", "include", "flip", "leaf", "spread", "review", "revisit", "examine",
            "inspect", "browse", "study", "scan", "skim",
        ];
        const TELLING: &[&str] = &[
            "summarise",
            "summarize",
            "explain",
            "describe",
            "outline",
            "recap",
            "condense",
            "simplify",
            "analyse",
            "analyze",
            "interpret",
            "clarify",
            "discuss",
            "draft",
        ];
        const OBJECT: &[&str] = &[
            "the",
            "our",
            "my",
            "me",
            "us",
            "a",
            "an",
            "that",
            "this",
            "those",
            "these",
            "all",
            "both",
            "any",
            "every",
            "some",
            "up",
            "out",
            "together",
            "through",
            "over",
            "down",
            "back",
            "his",
            "her",
            "their",
            "its",
            "whatever",
            "everything",
        ];
        let mut t = first;
        while t < self.tokens.len() && LEADING.contains(&self.text(self.tokens[t].at.start)) {
            t += 1;
        }
        let Some(token) = self.tokens.get(t) else {
            return;
        };
        let i = token.at.start;
        let next = self.tokens.get(t + 1);
        let object = OBJECT.contains(&self.text(token.at.end));
        // "Match Kenji's mail with …", but "Paris photos" are photos of Paris.
        let named = next.is_some_and(|t| matches!(t.mark, Mark::Person(_)))
            || Self::does(next, Self::is_kind);
        let unknown = matches!(token.mark, Mark::Plain) && !self.world.knows(&self.words[i].stem);
        let word = self.text(i);
        // "Summarise what needs a reply" is about that, and not about summaries. Saying it is
        // up to a model.
        let asks = matches!(
            self.text(token.at.end),
            "what" | "why" | "how" | "who" | "which" | "where" | "when" | "whether"
        );
        if object && token.at.len() == 1 && matches!(word, "draw" | "sketch" | "trace") {
            self.tokens[t].mark = Mark::Known(&[Sense::Shape(Shape::Chart)]);
        } else if token.at.len() == 1
            && (object && unknown
                || (object || named || asks) && SHOWING.contains(&word)
                || asks && TELLING.contains(&word))
        {
            self.tokens[t].mark = Mark::Known(&[Sense::Quiet]);
        }
    }

    /// "What pin does the hinge use", "what's the reserve": one thing is wanted, whether it
    /// is a word or a number.
    fn single(&self, first: usize) -> bool {
        let Some(i) = self.tokens.get(first).map(|t| t.at.start) else {
            return false;
        };
        const AIDS: &[&str] = &[
            "does", "do", "did", "is", "are", "has", "have", "was", "will",
        ];
        let subject = match (self.text(i), self.text(i + 1), self.text(i + 2)) {
            ("what", "is", "the" | "my" | "our") => i + 3,
            ("what" | "which", _, aid) if AIDS.contains(&aid) => i + 1,
            _ => return false,
        };
        let Some(token) = self.tokens.iter().find(|t| t.at.start == subject) else {
            return false;
        };
        let word = &self.words[token.at.end - 1];
        let which = self.text(i) == "which" && !matches!(word.text.as_str(), "mail" | "people");
        (which || matches!(token.mark, Mark::Plain)) && !word.text.ends_with('s')
    }

    /// Ends a clause. `joined` when a word like "and" follows it.
    fn close(&mut self, joined: bool) {
        // "After the launch, when do we fly home?" and "focus, last 14 days" are one thing.
        if self.clause.only_time() && !joined {
            match self.intent.clauses.last_mut() {
                Some(last) if last.when().is_none() => {
                    last.parts.append(&mut self.clause.parts);
                    last.asks.append(&mut self.clause.asks);
                    last.shape = last.shape.or(self.clause.shape);
                }
                None => return,
                _ => {}
            }
        }
        let clause = std::mem::take(&mut self.clause);
        self.negating = false;
        self.narrowing = false;
        let pressed = std::mem::take(&mut self.pressed);
        self.intent.overall |= pressed && clause.dependent();
        if !clause.dependent() {
            self.intent.clauses.push(clause);
            return;
        }
        // Nothing of its own, so it belongs to what came before, or to what comes next.
        let target = self.intent.clauses.last_mut().unwrap_or(&mut self.clause);
        target.parts.extend(clause.parts);
        target.leans.extend(clause.leans);
        target.asks.extend(clause.asks);
        target.definite |= clause.definite;
        target.shape = target.shape.or(clause.shape);
    }

    fn part(&mut self, need: Need, at: Range<usize>, gain: f32, cost: f32) -> &mut Part {
        let words = &self.words[at];
        // "Three" and "days" say nothing about a thing's name, but "weekend" might.
        let timed = matches!(need, Need::When(_));
        let names = |w: &Word| !timed || when::could_name(&w.text);
        let echoes = (words.iter())
            .filter(|w| !little(&w.text) && names(w))
            .flat_map(|w| self.world.echoes(&w.stem))
            .collect();
        let said: Vec<_> = words.iter().map(|w| w.text.as_str()).collect();
        // "What's due this week, just the tasks for today": the last word on it counts.
        if self.narrowing && !self.negating {
            let again = std::mem::discriminant(&need);
            let single = matches!(need, Need::When(_) | Need::Kind(_));
            let parts = &mut self.clause.parts;
            parts.retain(|p| !single || p.not || std::mem::discriminant(&p.need) != again);
        }
        self.clause.parts.push(Part {
            need,
            said: said.join(" "),
            echoes,
            gain,
            cost,
            not: self.negating,
            must: false,
            spare: false,
            from: false,
            doing: false,
        });
        self.clause.parts.last_mut().unwrap()
    }

    /// A subject. Rare words say a little more than common ones.
    fn topic(&mut self, at: Range<usize>, gain: f32, cost: f32) {
        for i in at {
            let word = &self.words[i];
            if little(&word.text) {
                continue;
            }
            let rarity = self.world.rarity(&word.stem);
            let proper = word.proper;
            // "How did visits change after the newsletter": the visits did.
            let since =
                self.before(i) == "the" && i > 1 && matches!(self.text(i - 2), "after" | "since");
            let counted = |p: &Part| {
                self.world
                    .metrics
                    .iter()
                    .any(|&m| self.world.counts(m, &p.echoes))
            };
            let aside = since
                && (self.clause.asks(Asks::Trend) && self.clause.topics().next().is_some()
                    || self.clause.topics().any(counted));
            let cost = if aside { 0.2 } else { cost };
            let from = match self.before(i) {
                "from" | "called" | "named" => true,
                // "Photos by marcus", but not "fooled by cars".
                "by" => {
                    let who = i.checked_sub(2).map_or("", |b| self.words[b].stem.as_str());
                    let kind = |t: &Token| t.at.end + 1 == i && Self::does(Some(t), Self::is_kind);
                    let made = matches!(
                        who,
                        "writ"
                            | "write"
                            | "mak"
                            | "make"
                            | "draw"
                            | "tak"
                            | "take"
                            | "send"
                            | "shot"
                            | "shoot"
                    );
                    proper || !by_way_of(&word.text) && (made || self.tokens.iter().any(kind))
                }
                _ => false,
            };
            let stranger = self.stranger == Some(i);
            let verb = self.verbal(i);
            let part = self.part(Need::Topic, i..i + 1, gain * rarity, cost * rarity);
            let unheard = part.echoes.is_empty();
            part.must = cost > WEAK && unheard && (proper || from || stranger);
            part.from = from;
            part.doing = verb && !part.must;
            // "The tasks that fall on Friday": what happens to things can be put in many
            // ways, so a verb that nothing here uses rules nothing out.
            if unheard && verb && !part.must {
                part.gain *= 0.25;
                part.cost *= 0.25;
            }
        }
    }

    /// Whether nothing but small words come after word `i`.
    fn ends_soon(&self, i: usize) -> bool {
        self.words[i + 1..].iter().all(|w| {
            little(&w.text)
                || matches!(w.text.as_str(), "then" | "back" | "there")
                || when::could_name(&w.text)
                || matches!(
                    w.text.as_str(),
                    "morning" | "afternoon" | "evening" | "night"
                )
        })
    }

    /// Whether the word at `i` is something being done, going by the words around it.
    fn verbal(&self, i: usize) -> bool {
        const DOERS: &[&str] = &[
            "i", "we", "you", "he", "she", "they", "did", "does", "do", "will", "would", "can",
            "could", "should", "must", "might", "never", "already", "ever", "still", "not", "been",
            "being", "be",
        ];
        const TO: &[&str] = &[
            "need", "have", "want", "how", "supposed", "going", "ought", "like", "got", "able",
            "trying", "what", "where", "when", "are", "am", "remember", "forget", "had", "about",
        ];
        if i == 0 || self.words[i].gap != Gap::Space {
            return false;
        }
        // "What arrived today", "whoever wrote this"
        if matches!(self.before(i), "what" | "who") && self.text(i).ends_with("ed")
            || matches!(
                self.before(i),
                "whatever" | "whoever" | "anything" | "something"
            ) && (self.text(i).ends_with('s') || self.text(i).ends_with("ing"))
        {
            return true;
        }
        if self.before(i) == "to" {
            return TO.contains(&self.text(i.wrapping_sub(2)));
        }
        if DOERS.contains(&self.before(i)) {
            return true;
        }
        let ends = |end: &str| self.text(i).ends_with(end);
        // "Who is expecting", "the names we were weighing"
        if matches!(self.before(i), "am" | "is" | "are" | "was" | "were") {
            return ends("ing") || ends("ed");
        }
        let before = self.tokens.iter().find(|t| t.at.end == i);
        match before.map(|t| &t.mark) {
            // "Kenji requested"
            Some(Mark::Person(_)) => !self.words[i - 1].owner,
            // "Chores land on", "the message asking for". "Photo frame" is a thing.
            Some(Mark::Known(senses)) if senses.iter().any(Self::is_kind) => {
                // "The task that covers it", "the email explains why"
                let tells = ends("s")
                    && matches!(
                        self.text(i + 1),
                        "it" | "this" | "that" | "the" | "my" | "our" | "why" | "how" | "what"
                    );
                self.before(i).ends_with('s') || ends("ing") || ends("ed") || tells
            }
            _ => false,
        }
    }

    /// A word that is a subject only if the person's own things use it.
    fn maybe_topic(&mut self, at: Range<usize>, gain: f32, cost: f32) {
        let several = at.len() > 1;
        for i in at {
            // The small words in "set up" and "how do I" are no subject.
            let quiet = |senses: &[Sense]| senses.contains(&Sense::Quiet);
            let word = &self.words[i];
            let senses = lexicon().exact(&word.text);
            let senses = senses.or_else(|| lexicon().exact(&word.stem));
            if several && senses.is_some_and(quiet) {
                continue;
            }
            let echoes = self.world.echoes(&self.words[i].stem);
            let used = echoes
                .iter()
                .any(|(w, sure)| *sure >= 0.5 && self.world.titled(w));
            let cost = if used { cost } else { 0.0 };
            self.topic(i..i + 1, gain, cost);
        }
    }

    fn state(&mut self, state: State, at: Range<usize>) {
        self.part(Need::State(state), at, 1.0, 1.0);
        let implied = match state {
            State::Reply | State::Unread => ItemKind::Email,
            State::Overdue | State::Done | State::Open => ItemKind::Todo,
            State::Due => return self.clause.leans.push((ItemKind::Todo, 1.0)),
            State::Important | State::Minor => return,
        };
        if !self.names_kind() && !self.negating {
            self.clause.parts.push(Part::kind(implied));
        }
    }

    fn token(&mut self, t: usize, first: bool) {
        let at = self.tokens[t].at.clone();
        let i = at.start;
        if self.words[i].gap != Gap::Space && i > 0 {
            self.joint(t, None);
        }
        match &self.tokens[t].mark {
            // "The note about 3am" is about that hour, not from it.
            Mark::Time(_)
                if self.before(i) == "about"
                    && self.words[at.clone()]
                        .iter()
                        .any(|w| when::could_name(&w.text) && self.world.knows(&w.stem)) =>
            {
                self.topic(at, 1.0, 1.0);
            }
            Mark::Time(when) => {
                let mut when = when.clone();
                // "Better than last week" is about this week, held against the last.
                let since = self.text(i) == "since" && self.intent.asks(Asks::Trend);
                // "Up on last month"
                let up_on = self.before(i) == "on"
                    && i > 1
                    && matches!(self.text(i - 2), "up" | "down" | "ahead" | "behind");
                let held = matches!(self.before(i), "than" | "against" | "to" | "vs" | "versus");
                let held = held || up_on;
                if held || since {
                    self.compared = true;
                    let timed = self.clause.when().is_some();
                    match when.as_baseline(self.day) {
                        Some(_) if timed => return,
                        Some(now) => when = now,
                        None => {}
                    }
                }
                // What was written after a visit is usually about the visit.
                let about = when.beside && when.back.0 < 0 && self.text(i) != "before";
                self.part(Need::When(when), at.clone(), 1.0, 1.0);
                if about {
                    let from = self.clause.parts.len();
                    self.topic(at.start + 1..at.end, 1.0, 0.8);
                    for part in &mut self.clause.parts[from..] {
                        part.spare = true;
                    }
                }
            }
            Mark::Person(who) => {
                let who = *who;
                self.person(who, at);
            }
            Mark::Plain => {
                let next = self.tokens.get(t + 1);
                let counts = |s: &Sense| Self::is_kind(s) || matches!(s, Sense::Points(_));
                if let Some(n) = number(self.text(i)) {
                    self.number(t, n);
                } else if let Some(n) = ordinal(self.text(i)).filter(|_| Self::does(next, counts)) {
                    self.clause.nth = Some(n as usize - 1);
                } else if self.text(i).ends_with("ly") && !self.world.knows(&self.words[i].stem) {
                    // "Absolutely", "honestly"
                    self.topic(at, 0.15, 0.0);
                } else if matches!(self.text(i), "night" | "evening")
                    && t > 0
                    && matches!(self.tokens[t - 1].mark, Mark::Plain)
                    && [Asks::When, Asks::Where, Asks::Who]
                        .iter()
                        .any(|a| self.clause.asks(*a))
                {
                    // "When do doors open on launch night" is about the launch.
                    self.clause.leans.push((ItemKind::Event, 1.5));
                    self.topic(at, 0.15, 0.0);
                } else {
                    self.topic(at, 1.0, 1.0);
                }
            }
            Mark::Known(senses) => {
                let senses = *senses;
                self.known(t, first, senses);
            }
        }
    }

    /// "And", a comma or a new sentence before token `t`. `and` is where the joining word
    /// is. Splits only when both sides stand on their own.
    fn joint(&mut self, t: usize, and: Option<usize>) {
        let right = self.tokens[t].at.start;
        let left = and.unwrap_or(right);
        // "When do Noor and I meet?"
        if and.is_some() && matches!(self.text(right), "i" | "me" | "us" | "we") {
            return;
        }
        // "Where Ines and Noor discuss the photos" is one conversation.
        let person = |t: Option<&Token>| t.is_some_and(|t| matches!(t.mark, Mark::Person(_)));
        if and.is_some() && t > 2 && person(self.tokens.get(t)) && person(self.tokens.get(t - 2)) {
            let before = self.before(self.tokens[t - 2].at.start);
            if matches!(before, "between" | "where" | "when") {
                return;
            }
        }
        if let Some(near) = left.checked_sub(1) {
            let stems = |at: &[usize]| -> Vec<&str> {
                at.iter().map(|&i| self.words[i].stem.as_str()).collect()
            };
            // "Paper and light" is one name.
            let name = match and {
                Some(and) => stems(&[near, and, right]),
                None => stems(&[near, right]),
            };
            if self.world.phrase(&name) {
                return;
            }
        }
        // "The finished lamp, the final ones" is still about one thing.
        let rest = &self.tokens[t..];
        let ends = |token: &Token| {
            self.words[token.at.start].gap != Gap::Space
                || Self::does(Some(token), |s| *s == Sense::And)
        };
        let until = rest
            .iter()
            .skip(1)
            .position(ends)
            .map_or(rest.len(), |n| n + 1);
        let rest = &rest[..until];
        let ones = |t: &Token| matches!(self.text(t.at.start), "one" | "ones");
        let kind = |t: &Token| Self::does(Some(t), Self::is_kind);
        // "The email, not the task, about the headcount" is all about the email.
        let goes_on = matches!(
            self.text(right),
            "about" | "from" | "for" | "of" | "regarding" | "with" | "to" | "in" | "as"
        );
        if and.is_none() && goes_on {
            self.close(false);
            if let Some(last) = self.intent.clauses.pop() {
                self.clause = last;
            }
            return;
        }
        // "My tasks this week, just the urgent ones": some of those, not something more.
        let only = |t: &Token| Self::does(Some(t), |s| *s == Sense::Only);
        let same_kind = |t: &Token| match &t.mark {
            Mark::Known(senses) => senses.iter().all(|s| match s {
                Sense::Kind(kind) => self.clause.kinds().all(|k| k == *kind),
                _ => true,
            }),
            _ => true,
        };
        if rest.iter().take(2).any(only)
            && !self.clause.dependent()
            && (self.clause.parts.iter().all(|p| p.said.is_empty()) || rest.iter().all(same_kind))
        {
            self.narrowing = true;
            return;
        }
        // "Better or worse", "up or down lately": the right side says nothing of its own.
        let stands = |t: &Token| match &t.mark {
            Mark::Plain => number(self.text(t.at.start)).is_none(),
            Mark::Person(_) | Mark::Time(_) => true,
            Mark::Known(senses) => senses.iter().any(|s| {
                !matches!(
                    s,
                    Sense::Quiet | Sense::Vague | Sense::Order(_) | Sense::Asks(Asks::Trend)
                )
            }),
        };
        if and.is_some() && !rest.iter().any(stands) {
            return;
        }
        let named = rest.iter().any(kind);
        let same = rest.iter().any(ones) && !named;
        // "Where is the paper? Has it shipped?" is all about the paper.
        let back = |t: &Token| match self.text(t.at.start) {
            "it" | "they" | "them" => self.clause.anchored(),
            "he" | "she" | "him" | "her" => self.clause.who().is_some(),
            _ => false,
        };
        let more = and.is_none() && !named && rest.iter().any(back);
        if !(more || same && self.clause.kinds().next().is_some()) {
            self.close(and.is_some());
        }
    }

    fn person(&mut self, who: usize, at: Range<usize>) {
        let after = self.words.get(at.end).map_or("", |w| w.stem.as_str());
        let owner = self.words[at.end - 1].owner;
        // "From the photographer"
        let own = matches!(self.before(at.start), "the" | "our" | "my");
        let start = at.start - usize::from(own);
        let asked = matches!(self.before(start), "did" | "has" | "does" | "had" | "is");
        let speaks = SAYING.contains(&after)
            || asked
                && self.words[at.end..]
                    .iter()
                    .any(|w| SAYING.contains(&w.stem.as_str()));
        // "Saoirse's request", "Theo's offer": she wrote it.
        let next = self.tokens.iter().find(|t| t.at.start == at.end);
        let letter = owner
            && matches!(
                after,
                "request"
                    | "enquiry"
                    | "inquiry"
                    | "offer"
                    | "question"
                    | "letter"
                    | "reply"
                    | "answer"
            )
            && !Self::does(next, |s| *s == Sense::Kind(ItemKind::Email));
        if letter && !self.words[at.end].text.ends_with('s') && self.clause.count == Count::Unsaid {
            self.clause.count = Count::One;
        }
        let tie = match self.before(start) {
            _ if letter => Tie::From,
            "from" | "by" => Tie::From,
            "about" | "regarding" | "mentioning" => Tie::About,
            _ if !owner && speaks => Tie::From,
            _ => Tie::Any,
        };
        self.part(Need::Who(who, tie), at.clone(), 1.2, 1.2);
        // "The reminder from the library", "a note from Kenji": they wrote it, so it is mail.
        if tie == Tie::From {
            for part in &mut self.clause.parts {
                if part.need != Need::Kind(ItemKind::Email)
                    && matches!(
                        part.said.as_str(),
                        "reminder" | "note" | "memo" | "reminders"
                    )
                {
                    part.need = Need::Kind(ItemKind::Email);
                }
            }
        }
        // What someone sends or says is mail, unless something else is named.
        if tie == Tie::From && (letter || !self.names_kind()) && !self.says(&["everything"]) {
            self.clause.parts.push(Part::kind(ItemKind::Email));
            // "What does Kenji want?" has one answer.
            let what = self.text(0) == "what" && speaks;
            if what && self.clause.count == Count::Unsaid {
                self.clause.count = Count::One;
            }
        }
    }

    fn number(&mut self, t: usize, n: i64) {
        let i = self.tokens[t].at.start;
        let far = i.checked_sub(2).map_or("", |i| self.text(i));
        let above = match (far, self.before(i)) {
            ("more" | "over" | "above" | "longer" | "better" | "bigger", "than")
            | (_, "over" | "above")
            | ("at", "least") => Some(true),
            ("less" | "fewer" | "under" | "worse" | "smaller", "than")
            | (_, "under" | "below")
            | ("at", "most") => Some(false),
            _ => None,
        };
        if let Some(above) = above {
            self.intent.bound = Some((above, n as f64));
            return;
        }
        let ordered = |s: &Sense| matches!(s, Sense::Order(_));
        let before = t.checked_sub(1).and_then(|t| self.tokens.get(t));
        let counted = (self.tokens.iter().skip(t + 1).take(2))
            .any(|t| Self::does(Some(t), |s| Self::is_kind(s) || ordered(s)));
        // "The older of the two decks"
        let of = |w: &str| self.before(i) == w || self.before(i) == "the" && far == w;
        let ordered_before =
            (self.tokens[..t].iter().rev().take(3)).any(|t| Self::does(Some(t), ordered));
        if n == 2 && of("of") && ordered_before {
            self.clause.nth = Some(0);
            return;
        }
        // "Slide 17", "number four", "clause 6": the number is its name.
        let noun = |t: &Token| match &t.mark {
            Mark::Plain => number(self.text(t.at.start)).is_none(),
            Mark::Known(senses) => senses
                .iter()
                .any(|s| Self::is_kind(s) || *s == Sense::Vague),
            _ => false,
        };
        let after = self.tokens.get(t + 1);
        let last = after.is_none_or(|t| !noun(t) || self.words[t.at.start].gap != Gap::Space);
        let named = before.is_some_and(noun) && last && self.words[i].gap == Gap::Space;
        // "Calendar 4 tomorrow"
        let short = matches!(self.text(i), "4" | "2");
        if short && after.is_some_and(|t| matches!(t.mark, Mark::Time(_) | Mark::Person(_))) {
            return;
        }
        let digits = n.to_string();
        if named && (self.world.knows(&digits) || self.world.knows(&self.words[i].stem)) {
            self.topic(i..i + 1, 1.0, 1.0);
            // "Number four" is number 4, and not four of anything.
            if let Some(part) = self
                .clause
                .parts
                .last_mut()
                .filter(|_| self.world.knows(&digits))
            {
                part.echoes = vec![(digits, 1.0)];
            }
        } else if counted
            && self.clause.kinds().next().is_some()
            && matches!(self.before(i), "has" | "have" | "with" | "had" | "of")
        {
            // "Which file has 31 slides"
            self.topic(i..i + 1, 1.0, 1.0);
        } else if (Self::does(before, ordered) || counted) && n > 0 {
            self.clause.count = Count::Exactly(n as usize);
            // "The last six" may be what something is called.
            self.topic(i..i + 1, 0.3, 0.0);
        } else {
            // "The note where I settled on 240"
            // A bare number may identify a port or a record. Don't silently discard it
            // when nothing has that number. Counts, bounds and dates were read above.
            let said = last && n > 12 && (self.world.knows(&digits) || self.text(i) == digits);
            self.topic(i..i + 1, 0.6, if said { 0.6 } else { 0.0 });
        }
    }

    fn known(&mut self, t: usize, first: bool, senses: &'static [Sense]) {
        let at = self.tokens[t].at.clone();
        let i = at.start;
        let word = self.text(i);
        let has = |sense: Sense| senses.contains(&sense);
        // "The tasks due today, nothing overdue"
        let nothing = matches!(word, "nothing" | "none")
            && t > 0
            && self.words[i].gap != Gap::Space
            && t + 1 < self.tokens.len();
        if has(Sense::Not) || nothing {
            return self.negate(t);
        }
        if has(Sense::And) {
            let ends =
                |t: Option<&Token>| t.is_none_or(|t| self.words[t.at.start].gap != Gap::Space);
            if word == "then" && ends(self.tokens.get(t + 1)) {
                self.clause.then = true;
                return;
            }
            if !self.clause.dependent() && t + 1 < self.tokens.len() {
                self.joint(t + 1, Some(i));
            }
            return;
        }
        // "The email with the matching task" is two things. "Lunch with Priya" is one.
        let theirs = self.words.get(i + 1).is_some_and(|w| w.owner)
            || matches!(self.text(i + 1), "its" | "their" | "his" | "her" | "our");
        if word == "with" && (theirs || matches!(self.text(i + 1), "the" | "my" | "a")) {
            let ahead = self.tokens.iter().skip(t + 2).take(3);
            let file = |s: &Sense| Self::is_kind(s) || *s == Sense::Leans(ItemKind::File);
            let kind = ahead.into_iter().any(|t| Self::does(Some(t), file));
            // "The press email with the press kit"
            let pair = self.words.get(i + 2..i + 4).map_or(&[][..], |pair| pair);
            let named = pair.len() == 2
                && pair[1].gap == Gap::Space
                && self.world.phrase(&[&pair[0].stem, &pair[1].stem]);
            if (kind || named) && (self.clause.kinds().next().is_some() || theirs && kind) {
                self.close(true);
                self.clause.with = true;
                return;
            }
        }
        // "How many days are left until the launch"
        if self.left && matches!(word, "left" | "remaining" | "remain") {
            return self.topic(at, 0.15, 0.0);
        }
        // "How did the hall look": the same, without "like".
        let looks = self.words[i].stem == "look"
            && self.text(self.tokens[0].at.start) == "how"
            && self.world.labelled(&stem(self.before(i)))
            && self.ends_soon(i);
        if looks {
            self.clause.leans.push((ItemKind::Media, 1.5));
            return;
        }
        // "In the afternoon", "at night": without a day that is no subject.
        let hours = matches!(word, "morning" | "afternoon" | "evening" | "night");
        let of_day = i > 1 && self.before(i) == "the" && self.text(i - 2) == "in";
        if hours && (of_day || self.before(i) == "at") {
            return self.topic(at, 0.15, 0.0);
        }
        // "What do I want the hinge to do" is not after a list of things to do.
        if word == "to" && self.text(at.end - 1) == "do" && at.len() == 2 && i > 0 {
            const MINE: &[&str] = &[
                "things",
                "thing",
                "left",
                "have",
                "need",
                "needs",
                "got",
                "what",
                "stuff",
                "work",
                "much",
                "lot",
                "more",
                "anything",
                "something",
                "nothing",
                "still",
                "my",
                "the",
                "a",
                "open",
                "other",
                "else",
                "supposed",
                "ought",
                "want",
                "going",
                "jobs",
                "due",
                "overdue",
                "our",
                "today",
                "tomorrow",
                "next",
                "first",
                "and",
                "of",
            ];
            if !MINE.contains(&self.before(i)) && self.world.knows(&self.words[i - 1].stem) {
                return;
            }
        }
        // "What does the second room look like": there may be a picture.
        if self.words[i].stem == "look" && self.text(at.end - 1) == "like" {
            self.clause.leans.push((ItemKind::Media, 1.5));
            return;
        }
        // Whether the word has done its work, or could still be a subject.
        let mut spent = false;
        for sense in senses {
            match *sense {
                Sense::Asks(what) => {
                    self.intent.busy |= word == "busy";
                    if what == Asks::Trend {
                        let stem = self.words[at.end - 1].stem.as_str();
                        // "Up or down?" is not answered with a yes.
                        let other = self.intent.rising.is_some() || self.intent.better.is_some();
                        if other && self.says(&["or"]) || self.words[at.clone()].len() > 2 {
                            self.intent.yes_no = false;
                        }
                        self.intent.rising = rising(stem);
                        self.intent.better = match stem {
                            "improv" | "better" => Some(true),
                            "worse" => Some(false),
                            _ => None,
                        };
                    }
                    if self.asked(t, what) {
                        spent = true;
                        if matches!(what, Asks::HowMany | Asks::HowMuch) {
                            self.intent.counted = self.counted(t, what);
                        }
                        if !self.intent.asks.contains(&what) {
                            self.intent.asks.push(what);
                        }
                        if !self.clause.asks.contains(&what) {
                            self.clause.asks.push(what);
                        }
                    }
                }
                // "Our average daily order count" is a figure.
                Sense::Shape(Shape::Bars)
                    if self.says(&["average", "typical", "typically", "usual", "usually"]) =>
                {
                    spent = true;
                }
                // "Which line did we pick": a sentence, not a graph.
                Sense::Shape(Shape::Chart) if word == "line" && at.len() == 1 && !self.drawn(i) => {
                }
                Sense::Shape(shape) => {
                    if self.clause.shape.is_none() {
                        self.clause.shape = Some(shape);
                        self.clause.shaped = self.clause.anchored();
                    }
                    if self.intent.shape != Some(Shape::Compare) {
                        self.intent.shape = Some(shape);
                    }
                    spent = true;
                    let between = ["vs", "versus", "against", "affect", "influence", "impact"];
                    if between.contains(&word) {
                        return self.close(true);
                    }
                }
                // "List the files" is an order.
                Sense::Leans(ItemKind::Note)
                    if first && word == "list" && self.text(i + 1) != "of" => {}
                // "What's on my list for Sunday?"
                Sense::Leans(ItemKind::Note)
                    if word == "list"
                        && self.before(i) == "my"
                        && i > 1
                        && self.text(i - 2) == "on" =>
                {
                    self.part(Need::Kind(ItemKind::Todo), at, 1.0, 1.0);
                    self.clause.count = Count::Many;
                    return;
                }
                // "The list behind them", and not only what is on it.
                Sense::Leans(ItemKind::Note)
                    if word == "list"
                        && matches!(self.before(i), "the" | "a" | "that" | "full") =>
                {
                    self.clause.leans.push((ItemKind::Note, 1.5));
                    self.clause.leans.push((ItemKind::File, 1.5));
                }
                // "The talk" is what will be said, unless the question is when.
                Sense::Leans(ItemKind::Event)
                    if word == "talk"
                        && matches!(self.before(i), "the" | "my" | "our")
                        && !self.any(|s| {
                            matches!(
                                s,
                                Sense::Asks(Asks::When | Asks::Where | Asks::Until | Asks::HowLong)
                            )
                        }) =>
                {
                    self.clause.leans.push((ItemKind::Note, 1.0));
                }
                // "What did I finish this week?"
                Sense::Leans(ItemKind::Todo)
                    if matches!(self.words[i].stem.as_str(), "finish" | "complet")
                        && self.intent.past
                        && self.mine(i) =>
                {
                    return self.state(State::Done, at);
                }
                // "Which books", "the book" are there to be read, and not something to book.
                Sense::Leans(ItemKind::Todo)
                    if word == "books"
                        || word == "book"
                            && matches!(self.before(i), "the" | "a" | "my" | "which" | "that") => {}
                Sense::Leans(kind) => {
                    if word == "list" && self.text(i + 1) == "of" {
                        self.clause.count = Count::One;
                    }
                    let pointed = matches!(self.before(i), "the" | "my" | "our" | "that");
                    let one = !self.words[at.end - 1].text.ends_with('s');
                    let stay = !matches!(word, "trip" | "visit" | "party" | "talk" | "session");
                    self.clause.definite |= kind == ItemKind::Event && pointed && one && stay;
                    // What I said is in my notes. What others said is in my mail.
                    let theirs = matches!(self.before(i), "their" | "his" | "her" | "its");
                    let got = self.words[i].stem == "receiv";
                    let own = kind == ItemKind::Email && !theirs && !got && self.mine(i);
                    if theirs && one && self.clause.count == Count::Unsaid {
                        self.clause.count = Count::One;
                    }
                    let stem = self.words[i].stem.as_str();
                    let jots = matches!(stem, "jot" | "scribbl");
                    let lean = if jots || own && matches!(stem, "writ" | "say") {
                        (ItemKind::Note, 1.5)
                    } else if own {
                        (ItemKind::Note, 1.0)
                    } else {
                        (kind, 1.0)
                    };
                    self.clause.leans.push(lean);
                }
                // "The quote I prepared"
                Sense::Around if word == "prepared" && matches!(self.before(i), "i" | "we") => {
                    self.clause.leans.push((ItemKind::Note, 1.5));
                    self.clause.leans.push((ItemKind::File, 1.5));
                    spent = true;
                }
                // "What should I have finished by now?"
                Sense::Ought if self.lapsed(at.end) => {
                    // What should have been done to it says nothing more.
                    for token in self.tokens[t + 1..].iter_mut().take(3) {
                        let last = &self.words[token.at.end - 1].text;
                        if last.ends_with("ed") || matches!(last.as_str(), "done" | "have") {
                            token.mark = Mark::Known(&[Sense::Quiet]);
                        }
                    }
                    return self.state(State::Overdue, at);
                }
                // "Where do I need to be at eleven?"
                Sense::Ought if self.text(at.end) == "be" => {
                    self.clause.leans.push((ItemKind::Event, 1.5));
                    spent = true;
                }
                // "Should I fly the lamps?" is still to be decided. No task says so, but whoever
                // waits for it does.
                Sense::Ought if t == 0 && matches!(self.text(at.end), "i" | "we") => {
                    self.clause.leans.push((ItemKind::Email, 1.0));
                    self.clause.leans.push((ItemKind::Note, 0.5));
                    spent = true;
                }
                Sense::Ought => {
                    self.clause.leans.push((ItemKind::Todo, 2.0));
                    spent = true;
                }
                // "When should my suitcase be ready?"
                Sense::Around if word == "ready" && !matches!(self.text(i + 1), "for" | "to") => {
                    spent = true;
                }
                Sense::Around => {
                    self.intent.around = true;
                    spent = true;
                }
                // "The task that goes with it" is about the task.
                Sense::Company => {
                    let next = self.tokens.get(t + 1);
                    self.intent.company |= !Self::does(next, |s| matches!(s, Sense::Points(_)));
                    spent = true;
                }
                // Only if something here goes by that name.
                // "What news did Priya have" is about her, and not about the world.
                Sense::Elsewhere
                    if word == "news"
                        && self
                            .tokens
                            .iter()
                            .any(|t| matches!(t.mark, Mark::Person(_))) =>
                {
                    return self.topic(at, 0.15, 0.0);
                }
                Sense::Elsewhere => {
                    let known = self.world.labelled(&self.words[i].stem);
                    let from = self.clause.parts.len();
                    self.topic(at, 1.0, 1.0);
                    for part in &mut self.clause.parts[from..] {
                        part.must = !known;
                        if !known {
                            part.echoes.clear();
                        }
                    }
                    return;
                }
                Sense::Points(points) => return self.point(t, points),
                Sense::Missed => {
                    // A missed deadline is an overdue task, not a gap in the news.
                    if self.any(|s| *s == Sense::Kind(ItemKind::Todo)) {
                        return self.state(State::Overdue, at);
                    }
                    self.intent.missed = true;
                    self.pressed = true;
                    return;
                }
                // "What's on the packing list" is not about the calendar.
                Sense::Kind(ItemKind::Event)
                    if self.text(at.end - 1) == "on"
                        && matches!(self.text(at.end), "the" | "my" | "our" | "that")
                        && !self.tokens[t + 1..].iter().any(|t| {
                            Self::does(Some(t), |s| *s == Sense::Kind(ItemKind::Event))
                        }) =>
                {
                    return;
                }
                // "When did we photograph the lamp" is about the day it was done.
                Sense::Kind(ItemKind::Media)
                    if matches!(word, "photograph" | "shoot" | "picture") && self.verbal(i) =>
                {
                    self.clause.leans.push((ItemKind::Event, 1.0));
                    return self.topic(at, 1.0, 1.0);
                }
                // "My checklist for the trip" is a list like any other.
                Sense::Kind(ItemKind::Todo) if word == "checklist" => {
                    self.clause.leans.push((ItemKind::Note, 1.5));
                    self.clause.leans.push((ItemKind::File, 1.5));
                    self.clause.leans.push((ItemKind::Todo, 1.4));
                    return self.topic(at, 0.3, 0.0);
                }
                // "The package of images" is a package.
                Sense::Kind(ItemKind::Media)
                    if self.before(i) == "of"
                        && i > 1
                        && matches!(
                            self.text(i - 2),
                            "package" | "kit" | "bundle" | "pack" | "zip" | "archive" | "folder"
                        ) =>
                {
                    self.clause.leans.push((ItemKind::File, 1.5));
                    return self.topic(at, 1.0, 0.5);
                }
                // "How many orders came in" is about the orders.
                Sense::Kind(ItemKind::Email)
                    if self.text(at.end - 1) == "in" && self.clause.topics().next().is_some() =>
                {
                    return self.topic(at, 0.15, 0.0);
                }
                Sense::Kind(kind) => {
                    self.kind(t, kind);
                    if has(Sense::State(State::Due)) {
                        self.part(Need::State(State::Due), at, 0.5, 0.5);
                    }
                    return;
                }
                Sense::Format => {
                    if self.before(i) == "many" {
                        self.clause.leans.push((ItemKind::File, 2.0));
                    } else {
                        self.kind(t, ItemKind::File);
                    }
                    return self.topic(at, 1.0, 1.0);
                }
                // "Which jobs are waiting" are the ones that are open.
                Sense::State(State::Reply)
                    if word == "waiting" && self.clause.kinds().any(|k| k == ItemKind::Todo) =>
                {
                    return self.state(State::Open, at);
                }
                Sense::State(state) if self.stated(t, first, state) => {
                    return self.state(state, at);
                }
                // "From the top" is where somebody stood.
                Sense::Order(_)
                    if word == "top"
                        && (self.text(at.end) == "of"
                            || self.before(i) == "the"
                                && i > 1
                                && matches!(self.text(i - 2), "from" | "on" | "at" | "near")) =>
                {
                    return self.topic(at, 1.0, 1.0);
                }
                Sense::Order(order) => {
                    self.clause.order.get_or_insert(order);
                    spent = true;
                    // "The latest from Ines" is one message.
                    let one = matches!(word, "latest" | "newest" | "last" | "oldest" | "first");
                    if one && self.clause.count == Count::Unsaid {
                        self.clause.count = Count::One;
                    }
                }
                // "What am I worried about" may be written down somewhere.
                Sense::Pressing
                    if matches!(self.words[i].stem.as_str(), "worry" | "concern")
                        && self.world.labelled(&self.words[i].stem)
                        && !self.any(|s| *s == Sense::Ought) => {}
                // "The first thing on my calendar"
                Sense::Pressing if word == "first" && matches!(self.text(at.end), "on" | "in") => {
                    self.clause.leans.push((ItemKind::Event, 1.5));
                    self.clause.order = Some(Order::First);
                    self.clause.count = Count::One;
                    return;
                }
                // "Sleep and focus on one graph" is no question about what to focus on.
                Sense::Pressing
                    if word == "focus"
                        && !matches!(self.before(i), "to" | "i" | "we" | "should") =>
                {
                    return self.topic(at.start..at.start + 1, 1.0, 1.0);
                }
                // A greeting opens a request. It is not one in the middle.
                Sense::Pressing if t > 0 && matches!(word, "hi" | "hello" | "good") => {}
                Sense::Pressing => {
                    self.intent.pressing = true;
                    self.pressed = true;
                    spent = true;
                }
                // "The thing Kenji sent" is one thing.
                Sense::Vague if matches!(word, "thing" | "bit") && self.before(i) == "the" => {
                    self.clause.count = Count::One;
                }
                Sense::All => {
                    self.intent.everything |= word == "everything";
                    if !matches!(word, "any" | "anything") {
                        self.clause.count = Count::Many;
                    }
                    return;
                }
                Sense::Only => return,
                _ => {}
            }
        }
        // "The packing list" is one, "launch day" is when it happens.
        let after = t.checked_sub(1).and_then(|t| self.tokens.get(t));
        let named = after.is_some_and(|t| match &t.mark {
            Mark::Plain => true,
            Mark::Known(senses) => {
                (senses.iter()).any(|s| matches!(s, Sense::Leans(_) | Sense::Command))
            }
            _ => false,
        });
        if named && self.words[i].gap == Gap::Space {
            match word {
                "list" => {
                    self.clause.leans.push((ItemKind::Note, 1.5));
                    self.clause.leans.push((ItemKind::File, 1.5));
                    return self.topic(at, 0.5, 0.0);
                }
                "day" | "date" | "night" => {
                    self.clause.leans.push((ItemKind::Event, 1.5));
                    self.clause.definite = true;
                    return;
                }
                _ => {}
            }
        }
        // Small words still count a little when an item uses them too. Several of them make
        // a thing: "the name" is part of something, "names" may be what a list is called.
        let last = &self.words[at.end - 1];
        let several = has(Sense::Vague)
            && last.text.ends_with('s')
            && !matches!(last.stem.as_str(), "thing" | "bit" | "item")
            && last.text != last.stem;
        let title = several && self.world.labelled(&last.stem);
        let leans = title || senses.iter().any(|s| matches!(s, Sense::Leans(_)));
        let small = has(Sense::Quiet) || has(Sense::Vague) && !title;
        // "Small" says little, but "Small Hours" is a name.
        let beside = |a: usize| {
            let pair = self.words.get(a..a + 2)?;
            // Looking through every name comes last, as this is asked of every small word.
            let proper = pair.iter().all(|w| w.proper || self.world.proper(&w.text));
            let together = pair[1].gap == Gap::Space && proper;
            Some(together && self.world.phrase(&[&pair[0].stem, &pair[1].stem]))
        };
        let name = || beside(i) == Some(true) || i > 0 && beside(i - 1) == Some(true);
        if small && at.len() == 1 && name() {
            return self.topic(at, 1.0, 1.0);
        }
        if spent || at.len() > 1 && !leans || small {
            self.topic(at, 0.15, 0.0);
        } else {
            let from = self.clause.parts.len();
            // "The visit to the dentist" is about the dentist.
            let sort = matches!(word, "visit" | "trip" | "session") && self.text(at.end) == "to";
            let cost = if sort { 0.3 } else { 0.8 };
            self.maybe_topic(at, if sort { 0.6 } else { 1.0 }, cost);
            for part in &mut self.clause.parts[from..] {
                part.spare = leans;
            }
        }
    }

    /// Whether "should" is followed by "I have finished": it is not, then.
    fn lapsed(&self, i: usize) -> bool {
        let i = i + usize::from(matches!(self.text(i), "i" | "we"));
        let done = self.text(i + 1);
        self.text(i) == "have"
            && (done.ends_with("ed")
                || matches!(done, "done" | "sent" | "paid" | "been" | "written"))
    }

    /// Whether the "line" at word `i` is one to draw: "a line for my sleep".
    fn drawn(&self, i: usize) -> bool {
        let shown = matches!(
            self.text(i + 1),
            "for" | "of" | "showing" | "chart" | "graph" | "with" | "over" | "plot"
        );
        let as_a = self.before(i) == "a" && i > 1 && self.text(i - 2) == "as";
        as_a || shown && matches!(self.before(i), "a" | "as" | "one" | "single")
            || self.says(&["draw", "plot", "sketch", "trace", "graph", "chart"])
    }

    /// "How many people", "how much paper": the noun that follows, unless it is a kind of
    /// item or an amount of money.
    fn counted(&self, t: usize, what: Asks) -> Option<Vec<(String, f32)>> {
        let next = self.tokens.get(t + 1)?;
        let word = self.words.get(next.at.start)?;
        let much = what == Asks::HowMuch;
        if much && (!matches!(next.mark, Mark::Plain) || names_a_quantity(&word.text)) {
            return None;
        }
        // "How many slides" is a question about a file, and not one for files.
        let kind = Self::does(Some(next), Self::is_kind) && word.stem != stem("slides");
        (!kind && !little(&word.text)).then(|| self.world.echoes(&word.stem))
    }

    /// Whether a question word is really asking here.
    fn asked(&self, t: usize, what: Asks) -> bool {
        let i = self.tokens[t].at.start;
        match what {
            Asks::HowLong | Asks::HowMany if self.left => false,
            // "When the hinges come" is not a question.
            Asks::When if self.text(i) == "when" => {
                let verbs = [
                    "is", "are", "do", "does", "did", "am", "was", "will", "and", "where",
                ];
                i == 0
                    || verbs.contains(&self.text(i + 1))
                    || matches!(self.before(i), "and" | "know" | "me" | "remember")
            }
            Asks::Else => self.text(i + 1) != "than" && self.before(i) != "how",
            // "Where did I put the contract" is after the contract, not after a place.
            Asks::Where
                if t > 0
                    && self.words[i].gap == Gap::Space
                    && Self::does(self.tokens.get(t - 1), Self::is_kind) =>
            {
                false
            }
            Asks::Where => {
                const KEEPING: &[&str] = &[
                    "put", "sav", "save", "keep", "leav", "leave", "stor", "store", "file", "writ",
                    "write", "jot", "note", "scribbl", "see", "read", "stash", "say", "record",
                    "mention", "list", "find", "get", "open", "look", "check",
                ];
                let own = matches!(
                    self.text(i + 1),
                    "did" | "do" | "have" | "had" | "can" | "could" | "would" | "should"
                ) && matches!(self.text(i + 2), "i" | "we");
                let verb = self.words.get(i + 3).map_or("", |w| w.stem.as_str());
                !(own && KEEPING.contains(&verb))
            }
            // "Visitors who order" are some of the visitors. Nobody asks who they are.
            Asks::Who if t > 0 && self.words[i].gap == Gap::Space => {
                const ANYONE: &[&str] = &[
                    "person", "people", "guy", "man", "woman", "lady", "one", "someone", "anyone",
                    "everyone", "those", "folks",
                ];
                let before = &self.tokens[t - 1];
                let thing = |s: &Sense| Self::is_kind(s) || matches!(s, Sense::Leans(_));
                let named = matches!(before.mark, Mark::Plain | Mark::Person(_))
                    || Self::does(Some(before), thing);
                // "The deck for people who haven't met us" is about the deck.
                let head = !self.clause.anchored() && self.intent.clauses.is_empty();
                !named && head || ANYONE.contains(&self.before(i)) && head || t == 0
            }
            // "How do I look after it" wants instructions, not a status.
            Asks::Doing => !matches!(self.text(i + 2), "i" | "we" | "you" | "to"),
            _ => true,
        }
    }

    /// Whether a word that can describe a state does so here, rather than just being
    /// part of a sentence.
    fn stated(&self, t: usize, first: bool, state: State) -> bool {
        let i = self.tokens[t].at.start;
        let after = self.text(self.tokens[t].at.end);
        let word = self.text(i);
        let next = self.tokens.get(t + 1);
        let subject = matches!(next.map(|t| &t.mark), Some(Mark::Plain | Mark::Person(_)));
        // "What Theo sent about late parts" is mail, and mail is not late.
        let elsewhere = |kind: ItemKind| {
            self.names_kind() && !self.any(|s| *s == Sense::Kind(kind))
                || self.clause.kinds().any(|k| k != kind)
        };
        match state {
            // "Theo's reply" and "a reply from Theo" are messages.
            State::Reply => {
                let theirs = i > 0 && self.words[i - 1].owner;
                let noun = matches!(word, "reply" | "response" | "answer" | "rsvp");
                // "An answer from me" is still to be written.
                let end = self.tokens[t].at.end;
                let sent = after == "from" && !matches!(self.text(end + 1), "me" | "us");
                !(theirs || noun && sent || elsewhere(ItemKind::Email))
            }
            // "How many new newsletter readers" is about how many came on top.
            State::Unread if word == "new" && self.intent.asks(Asks::HowMany) => {
                let named = |w: &Word| {
                    let counted = [(w.stem.clone(), 1.0)];
                    self.world
                        .metrics
                        .iter()
                        .any(|&m| self.world.counts(m, &counted))
                };
                !self.words[i + 1..].iter().take(3).any(named)
            }
            State::Unread => word != "new" || !(subject || elsewhere(ItemKind::Email)),
            // "The list behind them"
            State::Overdue if word == "behind" => {
                matches!(after, "" | "on" | "with") && self.before(i) != "from"
            }
            State::Overdue => {
                matches!(word, "overdue" | "past" | "let" | "lapsed")
                    || !(subject || elsewhere(ItemKind::Todo))
            }
            // "Open the deck" is an order and doors open, but tasks are open.
            State::Open if word == "open" => {
                let task = Self::does(next, |s| *s == Sense::Kind(ItemKind::Todo));
                let is = matches!(self.before(i), "is" | "are" | "still" | "s");
                // "Every open item", "open points"
                let things = Self::does(next, |s| *s == Sense::Vague) && !first;
                (task || things || is && !subject) && !(first && !task)
            }
            // "How much is left in the budget"
            // "How many days are left until the launch"
            State::Open if self.left || self.intent.asks(Asks::HowMuch) => {
                matches!(after, "to" | "todo")
            }
            // "Two left gloves"
            State::Open => !elsewhere(ItemKind::Todo) && !(word == "left" && subject),
            // "What do I need to get done" is still to come.
            State::Done => {
                !(subject || elsewhere(ItemKind::Todo) || self.any(|s| *s == Sense::Ought))
            }
            State::Due | State::Important | State::Minor => true,
        }
    }

    fn kind(&mut self, t: usize, mut kind: ItemKind) {
        // "The dentist and their reminder": what someone else sent is mail.
        let i = self.tokens[t].at.start;
        let theirs = t > 0 && matches!(self.tokens[t - 1].mark, Mark::Person(_)) && {
            // "Priya's note" is one she sent.
            self.words[i - 1].owner
        };
        // "The reminder they sent"
        let sent = self.words[i + 1..].iter().take(3).any(|w| {
            matches!(
                w.text.as_str(),
                "sent" | "send" | "sends" | "wrote" | "emailed" | "mailed"
            )
        });
        let sent = sent && !matches!(self.text(i + 1), "i" | "we" | "to");
        if matches!(self.text(i), "reminder" | "reminders" | "note" | "memo")
            && (theirs || sent || matches!(self.before(i), "their" | "his" | "her"))
        {
            kind = ItemKind::Email;
        }
        const HEAPS: &[&str] = &[
            "mail",
            "inbox",
            "calendar",
            "schedule",
            "agenda",
            "correspondence",
            "album",
            "gallery",
            "mailbox",
            "itinerary",
            "diary",
            "list",
            "analytics",
            "dashboard",
            "cal",
            "on",
            "thread",
            "exchange",
        ];
        // "What did Ines send about the photos" is after what she wrote.
        let about = (i.saturating_sub(3)..i).any(|b| matches!(self.text(b), "about" | "regarding"));
        let mail = self.clause.kinds().any(|k| k == ItemKind::Email);
        let wrote = |p: &Part| matches!(p.need, Need::Who(_, Tie::From));
        let wrote = self.clause.parts.iter().any(wrote);
        // "Who wants three images" is whoever asked for them.
        let asker = self.intent.opening == "who"
            && self.words[..i].iter().any(|w| {
                matches!(
                    w.stem.as_str(),
                    "want" | "need" | "ask" | "request" | "expect"
                )
            });
        if (about && (mail || wrote) || asker) && kind != ItemKind::Email {
            if !mail {
                self.clause.parts.push(Part::kind(ItemKind::Email));
            }
            return self.topic(self.tokens[t].at.clone(), 1.0, 1.0);
        }
        let at = self.tokens[t].at.clone();
        let last = &self.words[at.end - 1];
        let many = last.text != last.stem && last.text.ends_with('s')
            || last.text == "dos"
            || HEAPS.contains(&last.text.as_str());
        let pointed = (at.start.saturating_sub(4)..at.start).any(|i| {
            matches!(
                self.text(i),
                "the" | "that" | "this" | "a" | "an" | "my" | "our"
            ) || self.words[i].owner
        });
        // "What's next on my calendar" is one thing, however full it is.
        let calendar = matches!(
            last.text.as_str(),
            "calendar" | "schedule" | "agenda" | "diary"
        );
        let next = matches!(
            self.clause.order,
            Some(Order::Soonest | Order::First | Order::Newest | Order::Oldest)
        );
        // "The calendar entry for the launch"
        let entry = matches!(self.text(at.end), "entry" | "event" | "item" | "slot");
        let many = many && !(calendar && (next || entry));
        // "The launch in my calendar"
        let within = at.start > 1 && matches!(self.text(at.start - 2), "in" | "on");
        let many = many && !(calendar && within && self.clause.topics().next().is_some());
        // "Which PDF shows the hall" expects one.
        let pointed = pointed || self.before(at.start) == "which";
        // "Photo of the lamp" is one photo. "Kenji email" could be many.
        let next = self.text(at.end);
        let opens = !self.clause.parts.iter().any(Part::weighs)
            && matches!(next, "of" | "about" | "from" | "on" | "for" | "with");
        // "What do I have to do for it" wants all of it.
        let duty = kind == ItemKind::Todo
            && matches!(
                self.before(at.start),
                "have" | "need" | "got" | "left" | "still" | "supposed" | "meant" | "much" | "lot"
            );
        self.part(Need::Kind(kind), at, 1.0, 1.0);
        self.clause.count = match self.clause.count {
            Count::Exactly(n) => Count::Exactly(n),
            Count::Unsaid if duty => Count::Many,
            // "Theo's last mail" is one message, though "mail" is usually many.
            Count::One if !last.text.ends_with('s') => Count::One,
            _ if many => Count::Many,
            Count::Unsaid if pointed || opens || self.clause.order.is_some() => Count::One,
            said => said,
        };
    }

    fn negate(&mut self, t: usize) {
        let end = self.tokens[t].at.end;
        // "Skip the newsletters", but not "things I can skip".
        let word = self.text(self.tokens[t].at.start);
        if word == "skip" && !matches!(self.text(end), "the" | "any" | "all" | "my") {
            return;
        }
        // "The lamp no longer believes headlights" denies nothing.
        if word == "no" && matches!(self.text(end), "longer" | "doubt" | "problem" | "rush") {
            return;
        }
        // "Didn't we book the flights?" expects a yes. "I can't find" is about finding.
        let asking = t == 1 && ASKING.contains(&self.text(0));
        let excused = matches!(
            self.text(end),
            "find" | "know" | "remember" | "sure" | "want" | "think" | "mind" | "forget"
        );
        if asking || excused {
            return;
        }
        // "For people who haven't met us" says who they are, and leaves nothing out.
        let described = (self.tokens[..t].iter().rev().take(3))
            .any(|r| self.text(r.at.start) == "who" && r.at.start > 0)
            && !self.clause.asks(Asks::Who);
        if described {
            return;
        }
        // "Haven't answered" is still waiting. "Doesn't need an answer" is not.
        let undone = matches!(
            self.before(self.tokens[t].at.start),
            "have" | "has" | "did" | "is" | "are" | "had"
        );
        let next = (t + 1..self.tokens.len()).find(|n| {
            let i = self.tokens[*n].at.start;
            let small = |s: &Sense| matches!(s, Sense::Quiet | Sense::Points(_));
            !Self::does(self.tokens.get(*n), small)
                || matches!(
                    self.words[i].stem.as_str(),
                    "read" | "open" | "see" | "seen"
                )
        });
        if undone && let Some(n) = next {
            let at = self.tokens[n].at.clone();
            let replies = |s: &Sense| *s == Sense::State(State::Reply);
            let state = match self.words[at.start].stem.as_str() {
                "read" | "open" | "see" | "seen" => Some(State::Unread),
                "done" | "finish" | "complet" => Some(State::Open),
                _ if Self::does(self.tokens.get(n), replies) => Some(State::Reply),
                _ => None,
            };
            if let Some(state) = state {
                self.state(state, at);
                // The word has done its work.
                self.tokens[n].mark = Mark::Known(&[Sense::Quiet]);
                return;
            }
        }
        self.negating = true;
    }

    fn point(&mut self, t: usize, points: Points) {
        let i = self.tokens[t].at.start;
        let word = self.text(i);
        let next = self.tokens.get(t + 1);
        // Something this request has already named.
        let clauses = || self.intent.clauses.iter().chain([&self.clause]);
        // "How many pages is it" has only named the pages.
        let counting = self.clause.asks(Asks::HowMany) && self.clause.topics().count() < 2;
        // "Kenji's mail and what I owe him". "That" is more often "that I should know".
        let last = next.is_none() || self.tokens[t + 1..].len() == 1;
        let clear = !matches!(word, "that" | "this" | "those" | "these" | "one" | "ones");
        if self.intent.clauses.iter().any(Clause::anchored) {
            if clear || last && matches!(self.before(i), "for" | "about" | "with" | "of" | "to") {
                self.clause.points.get_or_insert(points);
            }
            return;
        }
        // "What do I still have to do for it?"
        let given = matches!(
            self.before(i),
            "for" | "about" | "with" | "of" | "to" | "from"
        );
        let given = given && next.is_none();
        let within = match word {
            "it" | "they" | "them" if given => false,
            "it" | "they" | "them" if counting && self.intent.clauses.is_empty() => false,
            "it" | "they" | "them" => clauses().any(Clause::anchored),
            "he" | "she" | "him" => clauses().any(|c| c.who().is_some()),
            _ => false,
        };
        // "How much is it to fly there": nothing in particular.
        let nothing = word == "it"
            && matches!(
                self.before(i),
                "is" | "was" | "does" | "did" | "will" | "would"
            )
            && (1..=2).any(|n| self.text(i + n) == "to");
        if within || nothing {
            return;
        }
        let owns = matches!(word, "its" | "his" | "her" | "their");
        // "That email", "those photos": the thing is right there.
        let plain = matches!(next.map(|t| &t.mark), Some(Mark::Plain | Mark::Person(_)));
        let named = Self::does(next, |s| Self::is_kind(s) || *s == Sense::Vague);
        let here = !owns && (plain || named);
        // "Is there a task for that?"
        let object = matches!(
            self.before(i),
            "for" | "about" | "with" | "of" | "to" | "from"
        );
        let object = object && next.is_none();
        if !here && (points == Points::Person || object || !self.names_kind()) {
            self.intent.points.get_or_insert(points);
            match self.before(self.tokens[t].at.start) {
                "after" => self.intent.then = Some(true),
                "before" => self.intent.then = Some(false),
                _ => {}
            }
        }
    }
}

impl Intent {
    /// Fills in what goes without saying.
    fn imply(&mut self) {
        let coming = |c: &Clause| {
            let words = ["coming", "going", "attending", "invited", "joining", "come"];
            c.parts.iter().any(|p| words.contains(&p.said.as_str()))
        };
        if self.asks(Asks::Who) {
            for clause in self.clauses.iter_mut().filter(|c| coming(c)) {
                clause.leans.push((ItemKind::Event, 2.0));
            }
        }
        if self.settled {
            for clause in &mut self.clauses {
                clause.leans.push((ItemKind::Todo, 0.8));
            }
        }
        if self.clauses.iter().any(Clause::anchored) {
            return;
        }
        let ought = |c: &Clause| c.leans.contains(&(ItemKind::Todo, 2.0));
        let minor = |c: &Clause| c.states().any(|s| s == State::Minor);
        let free = self.asks(Asks::Free);
        for clause in &mut self.clauses {
            let due = clause.states().any(|s| s == State::Due);
            let kind = if free {
                ItemKind::Event
            } else if due || minor(clause) {
                ItemKind::Todo
            } else if clause.order == Some(Order::Soonest) && !ought(clause) {
                clause.count = Count::One;
                ItemKind::Event
            } else {
                // "What did I edit yesterday" is about anything that can be edited.
                if clause.leans.contains(&(ItemKind::File, 1.0)) {
                    clause.leans.push((ItemKind::Note, 1.0));
                }
                continue;
            };
            clause.parts.push(Part::kind(kind));
        }
    }
}

/// Whether the role at word `i` stands for whoever has it: "from the engineer", "our
/// investor's email", "did the editor write".
fn acts(words: &[Word], i: usize) -> bool {
    let text = |i: usize| words.get(i).map_or("", |w| w.text.as_str());
    let own = matches!(text(i.wrapping_sub(1)), "the" | "our" | "my");
    let before = text(if own {
        i.wrapping_sub(2)
    } else {
        i.wrapping_sub(1)
    });
    let after = words.get(i + 1).map_or("", |w| w.stem.as_str());
    words[i].owner
        || matches!(before, "from" | "by" | "did" | "does" | "has")
        || own && SAYING.contains(&after)
}

/// "By plane", "by post": how, and not by whom.
fn by_way_of(word: &str) -> bool {
    const WAYS: &[&str] = &[
        "plane",
        "airplane",
        "air",
        "train",
        "rail",
        "car",
        "taxi",
        "bus",
        "boat",
        "ferry",
        "ship",
        "sea",
        "foot",
        "bike",
        "road",
        "truck",
        "van",
        "post",
        "mail",
        "email",
        "phone",
        "courier",
        "hand",
        "heart",
        "accident",
        "mistake",
        "far",
        "chance",
        "urgency",
        "importance",
        "priority",
        "date",
        "size",
        "name",
        "age",
        "deadline",
        "sender",
        "kind",
    ];
    WAYS.contains(&word)
}

/// Somebody named at word `i` beyond doubt, and where that ends: by their address, or as "the
/// other Theo" when somebody else uses the name.
fn exactly(words: &[Word], world: &World, i: usize) -> Option<(usize, usize)> {
    if !matches!(words[i].text.as_str(), "other" | "second" | "fake") {
        return Some((i + 1, world.addressed(&words[i].text)?));
    }
    let known = world.person(words.get(i + 1)?)?;
    let other = world.posing_as(known).last()?;
    let more = words[i + 2..].iter();
    let more = more.take_while(|w| w.gap == Gap::Space && world.person(w) == Some(known));
    Some((i + 2 + more.count(), other))
}

/// The company or service named at word `i` as the one who wrote, and where its name ends:
/// "from the library", "what did the airline say", "the dentist's office telling me".
fn writer(words: &[Word], world: &World, i: usize) -> Option<(usize, usize)> {
    const PEOPLE: &[&str] = &[
        "office", "company", "people", "team", "guys", "folks", "shop", "website", "service",
        "staff", "firm", "clinic",
    ];
    let text = |i: usize| words.get(i).map_or("", |w| w.text.as_str());
    let own = matches!(text(i.wrapping_sub(1)), "the" | "our" | "my");
    let before = text(i.wrapping_sub(1 + usize::from(own)));
    let from = before == "from" || before == "by" && own;
    if !own && !from || little(&words[i].text) {
        return None;
    }
    let who = world.sender(&words[i])?;
    let mut end = i + 1;
    // "The paper mill", "the dentist's office"
    while end < words.len()
        && words[end].gap == Gap::Space
        && (world.sender(&words[end]) == Some(who) || PEOPLE.contains(&text(end)))
    {
        end += 1;
    }
    // "From the paper studies" is not from the mill.
    let small = |w: &Word| {
        let quiet = |s: &Sense| matches!(s, Sense::Quiet | Sense::And | Sense::Points(_));
        let senses = lexicon().exact(&w.text).unwrap_or_default();
        little(&w.text) || senses.iter().any(quiet) || SAYING.contains(&w.stem.as_str())
    };
    let whole = end == words.len() || words[end].gap != Gap::Space || small(&words[end]);
    let says = words[end..].iter().take(3).any(|w| {
        SAYING.contains(&w.stem.as_str())
            || matches!(
                w.stem.as_str(),
                "know" | "remind" | "charg" | "quot" | "bill" | "invoic"
            )
    });
    let asked = matches!(
        before,
        "did" | "has" | "is" | "does" | "was" | "had" | "have"
    );
    (whole && (from || own && says && (asked || !words[end - 1].owner))).then_some((end, who))
}

/// Times measured from the person's own plans: "before the trip", "after the launch".
fn beside_events(
    words: &[Word],
    world: &World,
    day: Day,
    times: &[(Range<usize>, When)],
) -> Vec<(Range<usize>, When)> {
    let text = |i: usize| words.get(i).map_or("", |w| w.text.as_str());
    let mut found = vec![];
    for i in 0..words.len() {
        let word = text(i);
        let relates = matches!(word, "before" | "after" | "until" | "till" | "since");
        let taken = times.iter().any(|(at, _)| at.contains(&i));
        // "Look after" is care, and "The lamp after Moth" is a title.
        let phrase = i + 1 < words.len()
            && world.phrase(&[words[i].stem.as_str(), words[i + 1].stem.as_str()]);
        // "I'm after the hinge blueprint" wants it.
        let wants =
            word == "after" && matches!(text(i.wrapping_sub(1)), "am" | "are" | "is" | "look");
        if !relates || taken || phrase || wants {
            continue;
        }
        // "The day before the launch", "two weeks after the trip"
        let days = unit(text(i.wrapping_sub(1))).or(match text(i.wrapping_sub(1)) {
            "evening" | "morning" => Some(1),
            _ => None,
        });
        let many = number(text(i.wrapping_sub(2)));
        let article = matches!(text(i.wrapping_sub(2)), "the" | "a" | "one");
        if let Some(days) = days.filter(|_| many.is_some() || article)
            && matches!(word, "before" | "after")
            && let Some((end, event)) = named_event(words, world, day, i + 1)
            && let akash_proto::ItemBody::Event(e) = &world.items[event].body
        {
            let title = &world.items[event].title;
            let start = i - 2;
            let run: Vec<&str> = words[start..=i].iter().map(|w| w.text.as_str()).collect();
            let said = format!("{} “{title}”", run.join(" "));
            let days = days * many.unwrap_or(1);
            let n = day.distance(e.start_ms);
            found.push((start..end, When::counted(n, days, word == "after", said)));
            continue;
        }
        if matches!(
            text(i.wrapping_sub(1)),
            "long"
                | "day"
                | "days"
                | "week"
                | "weeks"
                | "soon"
                | "sleep"
                | "sleeps"
                | "night"
                | "nights"
        ) {
            continue;
        }
        if let Some((end, event)) = named_event(words, world, day, i + 1)
            && let akash_proto::ItemBody::Event(e) = &world.items[event].body
        {
            let title = &world.items[event].title;
            let when = When::beside(word, day.distance(e.start_ms), title);
            let edge = match word {
                "after" => Some((true, e.end_ms)),
                "since" => None,
                _ => Some((false, e.start_ms)),
            };
            let when = When { edge, ..when };
            found.push((i..end, when));
        }
    }
    found
}

/// The event named from word `from` on, and where its name ends.
fn named_event(words: &[Word], world: &World, day: Day, from: usize) -> Option<(usize, usize)> {
    (1..=4).rev().find_map(|n| {
        let run = words.get(from..from + n)?;
        let whole = run.iter().all(|w| w.gap == Gap::Space) && !little(&run[n - 1].text);
        let run: Vec<Word> = run.iter().filter(|w| !little(&w.text)).cloned().collect();
        let event = world.event(&run, day.now).filter(|_| whole)?;
        // "After the check-in with Noor"
        let end = from + n;
        let joined = words.get(end).is_some_and(|w| {
            matches!(w.text.as_str(), "in" | "up" | "off")
                && w.gap == Gap::Space
                && world.phrase(&[&words[end - 1].stem, &w.stem])
        });
        let end = end + usize::from(joined);
        let with = words.get(end).is_some_and(|w| w.text == "with");
        let who = words.get(end + 1).and_then(|w| world.person(w));
        let theirs = with && who.is_some_and(|who| world.involves(event, who));
        Some((end + if theirs { 2 } else { 0 }, event))
    })
}

fn rising(stem: &str) -> Option<bool> {
    match stem {
        "grow" | "growth" | "rise" | "climb" | "increas" | "up" | "jump" | "spike" => Some(true),
        "fall" | "drop" | "decreas" | "declin" | "down" | "dip" => Some(false),
        _ => None,
    }
}

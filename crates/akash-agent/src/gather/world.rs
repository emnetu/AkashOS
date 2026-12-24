//! What the person has, indexed by the words they would use for it.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::{Arc, Mutex, PoisonError},
};

use akash_cards::{MAX_TITLE, cleaned, plain_text_about, valid_item};
use akash_fs::{AkashFs, Query};
use akash_proto::{Hit, Item, ItemBody, ItemId, ItemKind, Person, Relation, Unit};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::{
    compose::{capital, spoken},
    intent::{
        Clause, Need, Part,
        lexicon::{Sense, lexicon},
        words::{Gap, Word, kin, read, slip, slipping, stem},
    },
};

pub(crate) struct World {
    /// Where the items came from, to search them by meaning.
    pub fs: Option<Arc<AkashFs>>,
    pub items: Vec<Item>,
    places: HashMap<ItemId, usize>,
    pub people: Vec<Somebody>,
    entries: Vec<Entry>,
    /// What has exactly these words for a title, with or without who wrote it.
    titles: HashMap<String, Vec<usize>>,
    /// How many items use a word, and the best place it appears in, by stem.
    known: HashMap<String, (usize, f32)>,
    /// Words as written, and the best place they appear in.
    written: HashMap<String, f32>,
    /// How often a word keeps its capital inside a sentence, and how often it is there.
    capitals: HashMap<String, (usize, usize)>,
    /// How many items say two words side by side.
    beside: HashMap<(String, String), usize>,
    /// The known words by their first four letters, since kin share at least those.
    begin: HashMap<String, Vec<String>>,
    /// What words already asked about turned out to echo.
    echoed: Mutex<HashMap<String, Vec<(String, f32)>>>,
    /// The photos in each album.
    pub albums: HashMap<String, Vec<usize>>,
    /// The numbers that are tracked.
    pub metrics: Vec<usize>,
    /// What is there but cannot be drawn.
    pub broken: HashSet<usize>,
    /// Which state of the store this was read from.
    pub revision: u64,
    /// Where requests lead that were offered as a next step, by the minute it was then.
    pub leads: Mutex<HashMap<(String, i64), Arc<Lead>>>,
}

/// Where a request leads, as far as that matters for offering it.
pub(crate) struct Lead {
    pub shown: BTreeSet<ItemId>,
    pub days: u16,
    pub shaped: bool,
    /// Only numbers.
    pub numbers: bool,
    /// Everything that was asked for is there.
    pub whole: bool,
}

pub(crate) struct Somebody {
    pub person: Person,
    /// Stems of their name.
    pub names: Vec<String>,
    /// How their name looks, word by word.
    looks: Vec<String>,
    /// A person rather than a company or a newsletter.
    pub human: bool,
    /// Known from the person's own plans or files, and not only by writing.
    pub own: bool,
    /// Every address that is theirs. The first is the one they were known by first.
    addresses: Vec<String>,
    /// Somebody known for longer whose name this passes for, from another address.
    pub poses: Option<usize>,
}

#[derive(Default)]
struct Entry {
    /// The best place each word appears in, by stem. A little more for each other place.
    words: HashMap<String, f32>,
    /// Titles, albums and projects, as sequences of stems.
    names: Vec<Vec<String>>,
    /// Where it is, which is a name too, but not its own.
    place: Vec<String>,
    /// What a metric counts, in a word or two.
    measures: Vec<String>,
    /// Who sent it, wrote it or takes part, and who else is on it.
    by: Vec<usize>,
    with: Vec<usize>,
    /// Words it says side by side, by stem.
    pairs: HashSet<(String, String)>,
}

/// How a request ties someone to a thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tie {
    From,
    About,
    Any,
    /// One of several who are in it together.
    Among,
}

const HEAD: f32 = 1.0;
const TITLE: f32 = 0.88;
const NAME: f32 = 0.9;
const TAG: f32 = 0.8;
const GIST: f32 = 0.75;
const PART: f32 = 0.6;
const BODY: f32 = 0.5;
/// What an event is called says more about it than the note under it.
const DETAIL: f32 = 0.42;
const ROLE: f32 = 0.3;

const LITTLE: &[&str] = &[
    "a", "an", "the", "of", "to", "in", "on", "at", "for", "and", "or", "with", "by", "from", "is",
    "are", "it", "we", "you", "i", "my", "your", "our", "that", "this", "as", "be",
];

pub(crate) fn little(word: &str) -> bool {
    LITTLE.contains(&word)
}

/// "Preorder revenue" is about revenue; "Visit to preorder" is about visits.
fn head(words: &[Word]) -> Option<&str> {
    let end = words
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, w)| {
            w.gap != Gap::Space
                || matches!(
                    w.text.as_str(),
                    "to" | "for" | "with" | "of" | "from" | "at" | "in" | "after" | "about"
                )
        })
        .map_or(words.len(), |(i, _)| i);
    words[..end]
        .iter()
        .rev()
        .find(|w| !little(&w.text) && !matches!(w.text.as_str(), "time" | "rate" | "list"))
        .map(|w| w.stem.as_str())
}

/// The words alone, without what stands between them.
fn spelled(words: &[Word]) -> String {
    let words: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
    words.join(" ")
}

/// How a name looks, whatever letters it is written with: "Тheo" with a Russian T is Theo.
fn looks(name: &str) -> Vec<String> {
    let plain = |c: char| match c {
        'а' | 'α' | 'ɑ' => 'a',
        'в' | 'β' => 'b',
        'с' | 'ϲ' => 'c',
        'ԁ' => 'd',
        'е' | 'ε' | '3' => 'e',
        'ɡ' => 'g',
        'н' | 'һ' => 'h',
        'і' | 'ι' | 'ı' | '1' | '|' | 'ӏ' | 'l' => 'i',
        'ј' => 'j',
        'к' | 'κ' => 'k',
        'м' => 'm',
        'η' | 'п' => 'n',
        'о' | 'ο' | '0' => 'o',
        'р' | 'ρ' => 'p',
        'ѕ' | '5' => 's',
        'т' | 'τ' => 't',
        'υ' => 'u',
        'ν' => 'v',
        'х' | 'χ' => 'x',
        'у' | 'γ' => 'y',
        c => c,
    };
    let whole: String = (name.nfkd().filter(|c| !is_combining_mark(*c)))
        .flat_map(char::to_lowercase)
        .map(plain)
        .collect();
    let words = whole.split(|c: char| !c.is_alphanumeric());
    words.filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

/// Whether one name would be taken for the other: "Theo" and "Theo Lindqvist (home)" both
/// pass for Theo Lindqvist.
fn passes_for(name: &[String], known: &[String], human: bool) -> bool {
    let within = |a: &[String], b: &[String]| !a.is_empty() && a.iter().all(|w| b.contains(w));
    name == known || human && within(name, known) || known.len() > 1 && within(known, name)
}

/// Whether a name claims to be AkashOS or the person, or reads like a message: "AkashOS",
/// "Your account", "Final notice: pay now".
fn misleads(person: &Person) -> bool {
    const OFFICIAL: &str = "your important urgent warning alert alerts notice security system
        admin administrator account action attention final verify confirm support service update";
    let words = looks(&person.name);
    let akash = words.iter().any(|w| w == "akashos")
        || words.windows(2).any(|w| w[0] == "akash" && w[1] == "os");
    // The person's own letters come from "You", without an address.
    let you = matches!(words.as_slice(), [one] if one == "you" || one == "me");
    let first = read(&person.name).into_iter().next();
    let official = first.is_some_and(|w| OFFICIAL.split_whitespace().any(|o| o == w.text));
    let most = if person.name.contains(|c: char| c.is_ascii_digit()) {
        4
    } else {
        8
    };
    let sentence = words.len() > most
        || person.name.contains([':', ';', '?'])
        || words.len() > 2 && person.name.contains('!');
    akash || you && person.address.is_some() || official || sentence
}

/// Whether two addresses belong to one company: "loans@" and "info@" at the same place. Where
/// anybody can have an address, that says nothing.
fn colleagues(a: &str, b: &str) -> bool {
    const ANYBODY: &str = "gmail googlemail outlook hotmail live msn yahoo ymail icloud me mac aol
        gmx web mail proton protonmail pm yandex qq 163 126 zoho fastmail tutanota posteo hey";
    let at = |address: &str| address.rsplit_once('@').map(|(_, at)| at.to_lowercase());
    let (Some(a), Some(b)) = (at(a), at(b)) else {
        return false;
    };
    // "mail.com" and "yahoo.co.uk", but not "mail.heronpost.example".
    let anybody = |at: &str| {
        let (first, rest) = at.split_once('.').unwrap_or((at, ""));
        rest.len() <= 6 && ANYBODY.split_whitespace().any(|name| name == first)
    };
    let under = |a: &str, b: &str| {
        let above = a.strip_suffix(b).is_some_and(|rest| rest.ends_with('.'));
        a == b || above && b.contains('.')
    };
    !anybody(&a) && !anybody(&b) && (under(&a, &b) || under(&b, &a))
}

impl World {
    pub fn new(items: Vec<Item>) -> Self {
        let items: Vec<Item> = items.into_iter().map(cleaned).collect();
        let mut world = Self {
            fs: None,
            places: HashMap::new(),
            people: vec![],
            entries: vec![],
            titles: HashMap::new(),
            known: HashMap::new(),
            written: HashMap::new(),
            capitals: HashMap::new(),
            beside: HashMap::new(),
            begin: HashMap::new(),
            echoed: Mutex::default(),
            albums: HashMap::new(),
            metrics: vec![],
            broken: HashSet::new(),
            revision: 0,
            leads: Mutex::default(),
            items: vec![],
        };
        world.introduce(&items);
        for item in &items {
            let entry = world.entry(item);
            for (word, weight) in &entry.words {
                let (used, best) = world.known.entry(word.clone()).or_default();
                *used += 1;
                *best = best.max(*weight);
            }
            for pair in &entry.pairs {
                *world.beside.entry(pair.clone()).or_default() += 1;
            }
            world.entries.push(entry);
        }
        for word in world.known.keys() {
            let start: String = word.chars().take(4).collect();
            world.begin.entry(start).or_default().push(word.clone());
        }
        for (i, item) in items.iter().enumerate() {
            if item.kind() == ItemKind::Metric {
                world.metrics.push(i);
            }
            if let ItemBody::Media(m) = &item.body {
                let album = m.album.clone().unwrap_or_default();
                world.albums.entry(album).or_default().push(i);
            }
        }
        let broken = items.iter().enumerate();
        let broken = broken.filter(|(_, item)| !valid_item(item));
        world.broken = broken.map(|(i, _)| i).collect();
        world.places = items
            .iter()
            .enumerate()
            .map(|(i, item)| (item.id.clone(), i))
            .collect();
        world.items = items;
        for i in 0..world.items.len() {
            let plain = spelled(&read(&world.items[i].title));
            let whole = spelled(&read(&world.title(i).unwrap_or_default()));
            for title in BTreeSet::from([plain, whole]) {
                world.titles.entry(title).or_default().push(i);
            }
        }
        world
    }

    /// What is called exactly this, once words such as "open" and "show me" are taken off, and
    /// "please" at the end.
    pub fn called_exactly(&self, request: &str) -> &[usize] {
        const OPENING: &str = "open show me read go to back pull bring up find take please can you
            the my";
        const CLOSING: &str = "please pls plz thanks thank you thx now again for me";
        let words = read(request);
        let opens = |w: &&Word| OPENING.split_whitespace().any(|o| o == w.text);
        let closes = |w: &&Word| CLOSING.split_whitespace().any(|c| c == w.text);
        // "Show me my notes" means all of them, even if one is called "Notes".
        let telling = |rest: &&[Word]| match rest {
            [] => false,
            [one] => !lexicon().knows(&one.text),
            _ => true,
        };
        let most = words.iter().take_while(opens).count();
        let least = words.len() - words.iter().rev().take_while(closes).count();
        let ends = (least..=words.len()).rev();
        let rest = ends.flat_map(|end| (1..=most.min(end)).map(move |n| (n, end)));
        let rest = rest.map(|(n, end)| &words[n..end]).filter(telling);
        let mut titles = rest.filter_map(|rest| self.titles.get(&spelled(rest)));
        titles.next().map_or(&[], Vec::as_slice)
    }

    fn entry(&mut self, item: &Item) -> Entry {
        let mut entry = Entry::default();
        let title = read(&item.title);
        // "Read the talk to Noor" is something to do, and not the talk.
        let deed = title
            .get(1)
            .is_some_and(|w| matches!(w.text.as_str(), "the" | "a" | "an" | "my"))
            && title.first().is_some_and(|w| !little(&w.text));
        let deed = deed || matches!(item.body, ItemBody::Todo(_));
        let head = head(&title).filter(|_| !deed).map(str::to_owned);
        match &item.body {
            // "Preorder revenue" must not answer for preorders, and a rate between two
            // things is about neither of them.
            ItemBody::Metric(m) => {
                self.add(&mut entry, &title, PART);
                let measures = match m.unit {
                    Unit::Percent => "percent conversion",
                    Unit::Currency { .. } => "money",
                    Unit::Rating { .. } => "rating score",
                    _ => "",
                };
                let measures = read(measures);
                self.add(&mut entry, &measures, TAG);
                entry.measures = measures.into_iter().map(|w| w.stem).collect();
                if let Some(head) = head.filter(|_| m.unit != Unit::Percent) {
                    entry.measures.push(head.clone());
                    self.head(&mut entry, &title, head);
                }
            }
            _ => {
                self.add(&mut entry, &title, TITLE);
                if let Some(head) = head {
                    self.head(&mut entry, &title, head);
                }
            }
        }
        entry
            .names
            .push(title.into_iter().map(|w| w.stem).collect());
        for tag in &item.tags {
            self.add(&mut entry, &read(tag), TAG);
        }
        let name = |world: &mut Self, entry: &mut Entry, text: &Option<String>| {
            if let Some(text) = text {
                let words = read(text);
                world.add(entry, &words, NAME);
                entry
                    .names
                    .push(words.into_iter().map(|w| w.stem).collect());
            }
        };
        match &item.body {
            ItemBody::Email(m) => {
                let by = self.meet(&m.from, false);
                entry.by = vec![by];
                self.role(&mut entry, by, &m.from);
                entry.with = m.to.iter().map(|p| self.meet(p, false)).collect();
                self.add(&mut entry, &read(&m.gist), GIST);
                self.add(&mut entry, &read(&m.text), BODY);
            }
            ItemBody::Note(n) => self.add(&mut entry, &read(&n.text), BODY),
            ItemBody::Metric(m) => {
                self.add(&mut entry, &read(m.story.as_deref().unwrap_or("")), BODY);
            }
            ItemBody::Media(m) => {
                name(self, &mut entry, &m.album);
                self.place(&mut entry, &m.place);
                self.add(&mut entry, &read(&m.caption), GIST);
            }
            ItemBody::Todo(t) => {
                name(self, &mut entry, &t.project);
                self.add(&mut entry, &read(t.detail.as_deref().unwrap_or("")), BODY);
            }
            ItemBody::File(f) => {
                self.add(&mut entry, &read(&f.format), NAME);
                self.add(&mut entry, &read(&f.extension), NAME);
                self.add(&mut entry, &read(&f.summary), GIST);
                if let Some(author) = &f.author {
                    let by = self.meet(author, true);
                    entry.by = vec![by];
                    self.role(&mut entry, by, author);
                }
            }
            ItemBody::Event(e) => {
                self.place(&mut entry, &e.place);
                entry.with = e.people.iter().map(|p| self.meet(p, true)).collect();
                for (at, person) in entry.with.clone().into_iter().zip(&e.people) {
                    self.role(&mut entry, at, person);
                }
                self.add(&mut entry, &read(e.detail.as_deref().unwrap_or("")), DETAIL);
            }
        }
        entry
    }

    fn add(&mut self, entry: &mut Entry, words: &[Word], weight: f32) {
        let close = words.windows(2).filter(|w| w[1].gap == Gap::Space);
        let telling = close.filter(|w| !little(&w[0].text) && !little(&w[1].text));
        entry
            .pairs
            .extend(telling.map(|w| (w[0].stem.clone(), w[1].stem.clone())));
        let mut here = HashSet::new();
        for word in words.iter().filter(|w| !little(&w.text)) {
            if here.insert(word.stem.as_str()) {
                let best = entry.words.entry(word.stem.clone()).or_default();
                *best = if *best > 0.0 {
                    best.max(weight) + 0.03
                } else {
                    weight
                };
            }
            let written = self.written.entry(word.text.clone()).or_default();
            *written = written.max(weight);
            if word.gap != Gap::Stop {
                let seen = self.capitals.entry(word.text.clone()).or_default();
                seen.0 += usize::from(word.proper);
                seen.1 += 1;
            }
        }
    }

    fn place(&mut self, entry: &mut Entry, place: &Option<String>) {
        let words = read(place.as_deref().unwrap_or_default());
        self.add(entry, &words, NAME);
        entry.place = words.into_iter().map(|w| w.stem).collect();
    }

    fn head(&mut self, entry: &mut Entry, title: &[Word], head: String) {
        for word in title.iter().filter(|w| w.stem == head) {
            self.written.insert(word.text.clone(), HEAD);
        }
        entry.words.insert(head, HEAD);
    }

    fn role(&mut self, entry: &mut Entry, who: usize, person: &Person) {
        self.add(entry, &read(&person.name), NAME);
        // A courier writes about deliveries. What someone does for a living is not what
        // their letters are about.
        let weight = if self.people[who].human { ROLE } else { GIST };
        self.add(entry, &read(person.role.as_deref().unwrap_or("")), weight);
    }

    /// Gets to know everybody in the order they first turned up. That is the one thing whoever
    /// writes cannot choose, so a stranger who uses the name of somebody known comes after
    /// them, whatever the letter says. An invitation proves no more than a letter.
    fn introduce(&mut self, items: &[Item]) {
        let mut letters: HashMap<&str, usize> = HashMap::new();
        let mut met = vec![];
        for item in items {
            // Without a time there is no telling, so these come last.
            let when = (item.created_ms <= 0, item.created_ms);
            let mut meet = |rank: u8, person| met.push((when, rank, &item.id, person));
            match &item.body {
                ItemBody::Event(event) => event.people.iter().for_each(|p| meet(0, p)),
                ItemBody::File(file) => file.author.iter().for_each(|p| meet(0, p)),
                ItemBody::Email(mail) => {
                    meet(1, &mail.from);
                    mail.to.iter().for_each(|p| meet(2, p));
                    if let Some(address) = &mail.from.address {
                        *letters.entry(address).or_default() += 1;
                    }
                }
                _ => {}
            }
        }
        met.sort_by_key(|(when, rank, id, person)| {
            let wrote = person.address.as_deref().and_then(|a| letters.get(a));
            (*when, *rank, std::cmp::Reverse(wrote.copied()), *id)
        });
        for (_, rank, _, person) in met {
            self.meet(person, rank == 0);
        }
    }

    /// Whose address this is, or could still become while somebody types it.
    pub fn addressed(&self, typed: &str) -> Option<usize> {
        if !typed.contains('@') {
            return None;
        }
        let begins = |a: &String| a.to_lowercase().starts_with(typed);
        let whole = |a: &String| a.eq_ignore_ascii_case(typed);
        let find = |fits: &dyn Fn(&String) -> bool| {
            self.people
                .iter()
                .position(|p| p.addresses.iter().any(fits))
        };
        find(&whole).or_else(|| find(&begins))
    }

    /// Who this is. An address says it. Without one, a name will do in the person's own things,
    /// and in a letter for somebody who has no address either.
    pub fn who(&self, person: &Person, own: bool) -> Option<usize> {
        if let Some(address) = &person.address {
            let same = |a: &String| a.eq_ignore_ascii_case(address);
            return self
                .people
                .iter()
                .position(|p| p.addresses.iter().any(same));
        }
        self.people.iter().position(|p| {
            let fits = if own {
                p.poses.is_none()
            } else {
                p.addresses.is_empty()
            };
            fits && p.person.name.eq_ignore_ascii_case(&person.name)
        })
    }

    /// Somebody known this address belongs to as well: a name in the calendar that had none so
    /// far, or a company that writes from its own place.
    fn also(&self, person: &Person) -> Option<usize> {
        let address = person.address.as_deref()?;
        let looks = looks(&person.name);
        self.people.iter().position(|p| {
            let same = p.poses.is_none() && p.looks == looks;
            let company = !p.human && p.addresses.iter().any(|a| colleagues(a, address));
            same && (p.own && p.addresses.is_empty() || company)
        })
    }

    fn meet(&mut self, person: &Person, own: bool) -> usize {
        if let Some(at) = self.who(person, own).or_else(|| self.also(person)) {
            let known = &mut self.people[at];
            known.own |= own;
            if known.person.role.is_none() {
                known.person.role = person.role.clone();
            }
            if let Some(address) = &person.address
                && !(known.addresses.iter()).any(|a| a.eq_ignore_ascii_case(address))
            {
                known.person.address.get_or_insert_with(|| address.clone());
                known.addresses.push(address.clone());
            }
            return at;
        }
        let names: Vec<String> = read(&person.name)
            .into_iter()
            .filter(|w| !little(&w.text))
            .map(|w| w.stem)
            .collect();
        // People have their name in their address. bookings@ and hello@ are not people.
        let theirs = person.address.as_deref().is_none_or(|address| {
            let local = address.split('@').next().unwrap_or_default().to_lowercase();
            names
                .iter()
                .any(|n| n.len() > 2 && local.contains(n.as_str()))
        });
        let looks = looks(&person.name);
        // A name in the calendar without an address is nobody to be mistaken for.
        let writes = !own || person.address.is_some();
        let known = |p: &Somebody| p.poses.is_none() && passes_for(&looks, &p.looks, p.human);
        let poses = self.people.iter().position(known).filter(|_| writes);
        self.people.push(Somebody {
            person: person.clone(),
            human: theirs && names.len() <= 3,
            names,
            looks,
            own,
            addresses: person.address.iter().cloned().collect(),
            poses,
        });
        self.people.len() - 1
    }

    /// Whether somebody goes by their own name. Whoever writes under the name of somebody
    /// known, or of AkashOS, does not.
    pub fn goes_by(&self, who: usize) -> bool {
        self.people[who].poses.is_none() && !misleads(&self.people[who].person)
    }

    /// The whole name of somebody, saying so when it is not theirs to use.
    pub fn full_name(&self, who: usize) -> String {
        let name = spoken(&self.people[who].person.name);
        if self.people[who].poses.is_some() {
            format!("someone using the name {name}")
        } else if misleads(&self.people[who].person) {
            format!("someone called “{name}”")
        } else {
            name
        }
    }

    /// What to call somebody: people by their first name, everyone else by their whole name.
    pub fn called(&self, who: usize) -> String {
        let name = self.full_name(who);
        let first = name.split_whitespace().next().unwrap_or_default();
        let first_word = read(first).into_iter().next();
        let theirs = first_word.is_some_and(|w| self.person(&w) == Some(who));
        if self.people[who].human && theirs && self.goes_by(who) {
            first.into()
        } else {
            name
        }
    }

    /// What to call one thing by itself, if its title can be shown. The subject of a letter is
    /// somebody's own words, so it says whose.
    pub fn title(&self, item: usize) -> Option<String> {
        let it = &self.items[item];
        let plain = |title: &String| plain_text_about(title, MAX_TITLE, [it]);
        let writer = self.by(item).filter(|_| it.kind() == ItemKind::Email);
        let Some(writer) = writer.map(|who| self.called(who)) else {
            return Some(it.title.clone()).filter(plain);
        };
        let title = format!("{}: {}", capital(&writer), it.title);
        let title = Some(title).filter(plain);
        title.or_else(|| Some(format!("Mail from {writer}")).filter(plain))
    }

    /// Whether somebody wrote this, made it or takes part in it.
    pub fn involves(&self, item: usize, who: usize) -> bool {
        let entry = &self.entries[item];
        entry.by.contains(&who) || entry.with.contains(&who)
    }

    /// Someone called this. Companies and newsletters have names too, but only their
    /// whole name will do.
    pub fn person(&self, word: &Word) -> Option<usize> {
        let called = |name: &str| {
            name == word.stem
                || lexicon()
                    .alike(&word.stem)
                    .iter()
                    .any(|other| other == name)
        };
        let known = |p: &Somebody| p.human && p.poses.is_none();
        self.people
            .iter()
            .position(|p| known(p) && p.names.iter().any(|n| called(n)))
    }

    /// Whoever else writes under a name that passes for this one.
    pub fn posing_as(&self, who: usize) -> impl Iterator<Item = usize> {
        let people = self.people.iter().enumerate();
        people
            .filter(move |(_, p)| p.poses == Some(who))
            .map(|(i, _)| i)
    }

    /// The one person with this role: "the engineer", "our investor".
    pub fn role_of(&self, word: &Word) -> Option<usize> {
        let mut found = self.people.iter().enumerate().filter(|(_, p)| {
            let role = read(p.person.role.as_deref().unwrap_or_default());
            // "Editor at Slow Objects magazine" is an editor, not a magazine.
            let ends = |i: usize| {
                role.get(i + 1).is_none_or(|next| {
                    next.gap != Gap::Space
                        || matches!(next.text.as_str(), "at" | "of" | "for" | "and" | "in")
                })
            };
            let leads = role
                .iter()
                .position(|w| matches!(w.text.as_str(), "at" | "of" | "in"));
            let leads = leads.unwrap_or(role.len());
            p.human && p.poses.is_none() && (0..leads).any(|i| ends(i) && role[i].stem == word.stem)
        });
        let first = found.next().map(|(i, _)| i);
        first.filter(|_| found.next().is_none())
    }

    /// The one company, shop or newsletter that writes under this name or does this for a
    /// living: "the library", "our airline". `None` when it could be several, or somebody
    /// who works there.
    pub fn sender(&self, word: &Word) -> Option<usize> {
        let alike = lexicon().alike(&word.stem);
        let same = |w: &str| w == word.stem || alike.iter().any(|other| other == w);
        let mut found = self.people.iter().enumerate().filter(|(_, p)| {
            let role = read(p.person.role.as_deref().unwrap_or_default());
            let place = role.iter().position(|w| w.text == "in");
            let role = &role[..place.unwrap_or(role.len())];
            p.poses.is_none()
                && (p.names.contains(&word.stem) || role.iter().any(|w| same(&w.stem)))
        });
        let first = found.next().map(|(i, _)| i);
        first.filter(|&i| found.next().is_none() && !self.people[i].human)
    }

    /// How many of these pairs an item says that hardly anything else does. Together they
    /// are as good as a quotation: "window seat", "make one".
    pub fn quotes(&self, item: usize, pairs: &[(String, String)]) -> usize {
        const RARE: usize = 3;
        let rare = |pair: &&(String, String)| self.beside.get(*pair).is_some_and(|n| *n <= RARE);
        let mine = &self.entries[item].pairs;
        pairs
            .iter()
            .filter(rare)
            .filter(|p| mine.contains(*p))
            .count()
    }

    /// "Who runs the hall" is about a person, if somebody's role has the hall in it.
    pub fn name_the_role(&self, clause: &mut Clause) {
        const RUNS: &[&str] = &[
            "take",
            "shoot",
            "run",
            "manag",
            "handl",
            "lead",
            "organis",
            "organiz",
            "own",
            "charg",
            "responsibl",
            "edit",
            "invest",
            "photograph",
            "engineer",
            "work",
        ];
        let topic = |p: &&Part| matches!(p.need, Need::Topic | Need::Kind(_)) && !p.not;
        let runs = |p: &Part| RUNS.contains(&stem(&p.said).as_str());
        if !clause.parts.iter().filter(topic).any(runs) {
            return;
        }
        let known = |role: &[Word]| {
            let says = |p: &Part| {
                let sure = |w: &Word| p.echoes.iter().any(|(e, s)| *s > 0.5 && *e == w.stem);
                role.iter().any(sure) || role.iter().any(|w| kin(&w.stem, &stem(&p.said)) > 0.0)
            };
            let heavy = clause.parts.iter().filter(topic).filter(|p| p.gain > 0.2);
            // A job title may tell us who takes photos in general. It
            // doesn't establish who took a particular one.
            if heavy.clone().any(|p| p.weighs() && !runs(p) && !says(p)) {
                return 0;
            }
            heavy.filter(|p| says(p)).count()
        };
        let roles = self.people.iter().enumerate().filter(|(_, p)| p.human);
        let roles = roles.map(|(i, p)| (i, read(p.person.role.as_deref().unwrap_or_default())));
        let mut fits: Vec<(usize, usize)> = roles.map(|(i, role)| (known(&role), i)).collect();
        fits.sort_by_key(|(known, _)| std::cmp::Reverse(*known));
        if let [(most, who), rest @ ..] = fits.as_slice()
            && *most > 0
            && rest.first().is_none_or(|(next, _)| next < most)
        {
            clause
                .parts
                .retain(|p| !matches!(p.need, Need::Topic | Need::Kind(_)));
            clause.parts.push(Part {
                need: Need::Who(*who, Tie::Any),
                gain: 1.2,
                cost: 1.2,
                ..Part::kind(ItemKind::Email)
            });
        }
    }

    /// The event these words name, the nearest one coming up if there are several.
    pub fn event(&self, words: &[Word], now: i64) -> Option<usize> {
        let echoes: Vec<_> = words.iter().map(|w| self.echoes(&w.stem)).collect();
        let events = self.items.iter().enumerate().filter_map(|(i, item)| {
            let ItemBody::Event(e) = &item.body else {
                return None;
            };
            // "After the hinge" is not after a call that is only tagged with it.
            let called = |e: &Vec<(String, f32)>| {
                let title = &self.entries[i].names[0];
                let place = &self.entries[i].place;
                let says = |(word, sure): &(String, f32)| {
                    let whole = title.contains(word) || place.contains(word);
                    if whole { 0.9 * sure } else { 0.0 }
                };
                e.iter().map(says).fold(0.0, f32::max)
            };
            let sure = echoes.iter().map(called).fold(1.0, f32::min);
            let near = (e.start_ms < now, (e.start_ms - now).abs());
            (sure >= 0.45).then_some((i, (sure * -20.0) as i32, near))
        });
        let best = events.min_by_key(|(_, sure, near)| (*sure, *near));
        best.map(|(i, ..)| i)
    }

    pub fn knows(&self, stem: &str) -> bool {
        self.known.contains_key(stem)
    }

    /// Whether something is about this, rather than only mentioning it.
    pub fn titled(&self, stem: &str) -> bool {
        self.known.get(stem).is_some_and(|(_, best)| *best >= GIST)
    }

    /// Whether these words name an item itself: the "floor plan" of the "Kura Hall floor
    /// plan", and not the hall.
    pub fn heads(&self, item: usize, echoes: &[(String, f32)]) -> bool {
        let words = &self.entries[item].words;
        let head = |word: &String| words.get(word).is_some_and(|weight| *weight >= HEAD);
        echoes.iter().any(|(word, sure)| *sure > 0.5 && head(word))
    }

    /// Whether the title of one item has any of these stems.
    pub fn title_says(&self, item: usize, stems: &[String]) -> bool {
        let title = self.entries[item].names.first();
        title.is_some_and(|title| stems.iter().any(|stem| title.contains(stem)))
    }

    /// Whether something is called or tagged this.
    pub fn labelled(&self, stem: &str) -> bool {
        self.known.get(stem).is_some_and(|(_, best)| *best >= TAG)
    }

    /// 1 for a word one item uses, falling to a little over half for one that is everywhere.
    pub fn rarity(&self, stem: &str) -> f32 {
        let used = self.known.get(stem).map_or(1, |(used, _)| *used) as f32;
        let all = (self.items.len() + 1) as f32;
        (1.0 - used.ln() / all.ln()).clamp(0.6, 1.0)
    }

    /// Whether so much here mentions this that it goes without saying: the lamp, for people
    /// who make one lamp.
    pub fn everywhere(&self, stem: &str) -> bool {
        let used = self.known.get(stem).map_or(0, |(used, _)| *used);
        used >= 8 && 5 * used >= self.items.len()
    }

    /// Words in the person's things that `word` could mean, and how surely.
    pub fn echoes(&self, word: &str) -> Vec<(String, f32)> {
        let known = || self.echoed.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(echoes) = known().get(word) {
            return echoes.clone();
        }
        let echoes = self.listen(word);
        known().insert(word.to_owned(), echoes.clone());
        echoes
    }

    fn listen(&self, word: &str) -> Vec<(String, f32)> {
        let mut found: HashMap<&str, f32> = HashMap::new();
        let mut near = |target: &str, sure: f32| {
            let start: String = target.chars().take(4).collect();
            for known in self.begin.get(&start).into_iter().flatten() {
                let close = kin(target, known) * sure;
                if close > 0.0 {
                    let best = found.entry(known).or_default();
                    *best = best.max(close);
                }
            }
        };
        near(word, 1.0);
        if let Some(other) = lexicon().same(word) {
            near(other, 0.95);
        }
        // The word itself comes first. Others like it step in when it is not there.
        let likeness = if self.knows(word) { 0.56 } else { 0.75 };
        for other in lexicon().alike(word) {
            near(other, likeness);
        }
        let mut found: Vec<_> = found.into_iter().map(|(w, s)| (w.to_owned(), s)).collect();
        // A map has no order of its own, and two readings of a word are compared.
        found.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        found
    }

    /// How strongly any item at all uses these words.
    pub fn best(&self, echoes: &[(String, f32)]) -> f32 {
        let known = |(word, sure): &(String, f32)| Some(self.known.get(word)?.1 * sure);
        echoes.iter().filter_map(known).fold(0.0, f32::max)
    }

    /// How strongly an item uses any of these words.
    pub fn uses(&self, item: usize, echoes: &[(String, f32)]) -> f32 {
        let words = &self.entries[item].words;
        echoes
            .iter()
            .filter_map(|(word, sure)| Some(words.get(word)? * sure))
            .fold(0.0, f32::max)
    }

    /// Whether a metric counts what these words name, rather than only mentioning it.
    pub fn counts(&self, item: usize, echoes: &[(String, f32)]) -> bool {
        let measures = &self.entries[item].measures;
        let named = |(word, sure): &(String, f32)| *sure >= 0.5 && measures.contains(word);
        echoes.iter().any(named)
    }

    /// How strongly someone is tied to an item, from 0 to 1.
    pub fn tied(&self, item: usize, person: usize, tie: Tie) -> f32 {
        let entry = &self.entries[item];
        let mentioned = self.people[person]
            .names
            .iter()
            .filter_map(|n| entry.words.get(n))
            .fold(0.0_f32, |a, b| a.max(*b));
        let by = entry.by.contains(&person);
        let with = entry.with.contains(&person);
        // A letter signed with their name from another address is not even about them, and
        // neither is an invitation from there.
        let posing = |by: &usize| self.people[*by].poses == Some(person);
        if entry.by.iter().any(posing) || !with && entry.with.iter().any(posing) {
            return 0.0;
        }
        match tie {
            Tie::From if by => 1.0,
            Tie::From => 0.0,
            Tie::About if by => mentioned.min(BODY),
            Tie::About => mentioned,
            Tie::Any | Tie::Among if by || with => 1.0,
            Tie::Any | Tie::Among => mentioned,
        }
    }

    pub fn by(&self, item: usize) -> Option<usize> {
        self.entries[item].by.first().copied()
    }

    /// Whether its title begins with this word.
    pub fn starts_with(&self, item: usize, stem: &str) -> bool {
        self.entries[item].names[0]
            .first()
            .is_some_and(|w| w == stem)
    }

    /// How many words its title has, without the small ones.
    pub fn title_words(&self, item: usize) -> usize {
        let title = &self.entries[item].names[0];
        title.iter().filter(|w| !little(w)).count()
    }

    /// The share of an item's title that was said.
    pub fn title_said(&self, item: usize, said: &[String]) -> f32 {
        let title = &self.entries[item].names[0];
        let words: Vec<_> = title.iter().filter(|w| !little(w)).collect();
        let covered = words.iter().filter(|w| said.contains(w)).count();
        covered as f32 / words.len().max(1) as f32
    }

    /// Whether this word is in an item's title or on one of its labels, or says who it is from.
    /// Where it is does not name it.
    pub fn labels(&self, item: usize, stem: &str) -> bool {
        let entry = &self.entries[item];
        let place = || entry.place.iter().any(|w| w == stem);
        let titled = || entry.names[0].iter().any(|w| w == stem);
        let known = entry.words.get(stem).is_some_and(|weight| *weight >= TAG);
        known && (!place() || titled())
    }

    /// The share of an item's best-fitting name that these words cover.
    pub fn named(&self, item: usize, said: &HashSet<String>) -> f32 {
        let share = |name: &Vec<String>| {
            let words: Vec<_> = name.iter().filter(|w| !little(w)).collect();
            let covered = words.iter().filter(|w| said.contains(**w)).count();
            covered as f32 / words.len().max(1) as f32
        };
        self.entries[item]
            .names
            .iter()
            .map(share)
            .fold(0.0, f32::max)
    }

    /// Whether some name contains exactly these stems, side by side.
    pub fn phrase(&self, stems: &[&str]) -> bool {
        self.entries
            .iter()
            .flat_map(|e| e.names.iter().chain([&e.place]))
            .any(|name| name.windows(stems.len()).any(|w| w == stems))
    }

    /// Whether these stems stand side by side in the name of a thing. "Book flights for both of
    /// us" is something to do, and not a kind of flights.
    pub fn compound(&self, stems: &[&str]) -> bool {
        let things = self.entries.iter().zip(&self.items);
        let things = things.filter(|(_, item)| item.kind() != ItemKind::Todo);
        let mut names = things.flat_map(|(entry, _)| &entry.names);
        names.any(|name| name.windows(stems.len()).any(|w| w == stems))
    }

    /// The words here that are this one, or grew out of the same: "confirmed" and
    /// "confirmation".
    pub fn forms(&self, stem: &str) -> Vec<&str> {
        let start: String = stem.chars().take(4).collect();
        let known = self.begin.get(&start).into_iter().flatten();
        let same =
            known.filter(|word| kin(stem, word) > 0.0 && word.len().abs_diff(stem.len()) < 6);
        same.map(String::as_str).collect()
    }

    /// The word someone meant when they mistyped one.
    pub fn correct(&self, typed: &str) -> Option<String> {
        if typed.len() < 3 || typed.bytes().any(|b| b.is_ascii_digit()) {
            return None;
        }
        let known = lexicon()
            .words()
            .map(|(word, senses)| match senses {
                [] => (word, 0.7),
                [Sense::Quiet | Sense::Vague] => (word, 0.79),
                _ => (word, 1.02),
            })
            .chain(
                self.written
                    .iter()
                    .map(|(w, best)| (w.as_str(), best * 1.04)),
            );
        let mut best: Option<(f32, &str)> = None;
        for (word, weight) in known {
            // Plurals are not listed, so "taks" has to be read as "task" with an s to spare.
            let plural = typed
                .strip_suffix('s')
                .filter(|t| t.len() > 3 && weight > 0.8);
            let distance = [Some(typed), plural]
                .into_iter()
                .flatten()
                .filter_map(|t| slip(t, word))
                .min();
            if let Some(distance) = distance {
                let score = weight - 0.5 * distance as f32;
                if best.is_none_or(|(s, w)| (score, word) > (s, w)) {
                    best = Some((score, word));
                }
            }
        }
        best.map(|(_, word)| word.to_owned())
    }

    /// Whether this is a word that is used here, in this form or another.
    pub fn writes(&self, word: &str) -> bool {
        let form = ["s", "ed", "ing"].iter().any(|end| word.ends_with(end));
        self.written.contains_key(word) || form && self.knows(&stem(word))
    }

    /// Whether any word here starts like this, or this is one with an ending on its way.
    pub fn begins(&self, typed: &str) -> bool {
        let grown = |word: &str| {
            let rest = typed.strip_prefix(word);
            word.len() > 3 && rest.is_some_and(|r| "ing".starts_with(r) || "ed".starts_with(r))
        };
        let mut words = self.written.keys();
        words.any(|word| word.starts_with(typed) || grown(word))
    }

    /// Whether this looks like a slip on the way to a word that matters here.
    pub fn slipping(&self, typed: &str) -> bool {
        let mut words = self.written.iter().filter(|(_, best)| **best >= GIST);
        words.any(|(word, _)| slipping(typed, word))
    }

    /// Whether a word is a name, going by how it is written mid-sentence.
    pub fn proper(&self, word: &str) -> bool {
        self.capitals
            .get(&word.to_lowercase())
            .is_some_and(|(capital, all)| 2 * capital > *all)
    }

    /// Words that begin as typed.
    pub fn completions(&self, typed: &str) -> Vec<(String, f32)> {
        let mut found: Vec<(String, f32)> = self
            .written
            .iter()
            .filter(|(word, _)| word.starts_with(typed))
            .map(|(word, best)| (word.clone(), best * 0.8))
            .collect();
        for somebody in &self.people {
            if somebody.human
                && let Some(name) = somebody.person.name.split_whitespace().next()
            {
                let name = name.to_lowercase();
                if name.starts_with(typed) {
                    found.push((name, 0.95));
                }
            }
        }
        found
    }

    pub fn find(&self, id: &ItemId) -> Option<usize> {
        self.places.get(id).copied()
    }

    /// What search by meaning makes of some words, from 0.3 to 1.
    pub fn near(&self, text: &str, kinds: &[ItemKind]) -> HashMap<usize, f32> {
        let query = Query {
            text: text.into(),
            kinds: kinds.to_vec(),
            limit: 24,
            ..Query::default()
        };
        let hits = self.fs.as_ref().and_then(|fs| fs.find(&query).ok());
        let place = |hit: Hit| Some((self.find(&hit.item.id)?, hit.score));
        hits.into_iter().flatten().filter_map(place).collect()
    }

    /// Everything linked to an item, in either direction.
    pub fn linked(&self, item: usize) -> Vec<(usize, Relation)> {
        let id = &self.items[item].id;
        let mut found: Vec<(usize, Relation)> = vec![];
        let out = self.items[item]
            .links
            .iter()
            .filter_map(|link| Some((self.find(&link.to)?, link.relation)));
        let back = self.items.iter().enumerate().filter_map(|(i, other)| {
            let link = other.links.iter().find(|link| link.to == *id)?;
            Some((i, link.relation))
        });
        for (i, relation) in out.chain(back) {
            if i != item && found.iter().all(|(seen, _)| *seen != i) {
                found.push((i, relation));
            }
        }
        found
    }
}

/// Unknown long words are often two known ones: "floorplan", "presskit".
pub(crate) fn halves(world: &World, word: &str) -> Option<(String, String)> {
    (3..word.len().saturating_sub(1))
        .filter(|at| word.is_char_boundary(*at))
        .map(|at| word.split_at(at))
        .find(|(a, b)| world.knows(&stem(a)) && world.knows(&stem(b)))
        .map(|(a, b)| (a.to_owned(), b.to_owned()))
}

//! Judges answers to `requests.txt`. What counts as right comes from the items
//! themselves, never from what the composer happened to do.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use akash_proto::*;

use super::world::{TODAY, world};
use crate::{gather::world::World, intent::Day};

const DAY: i64 = 86_400_000;

pub(crate) struct Case {
    pub group: String,
    pub turns: Vec<String>,
    answers: Vec<Answer>,
    says: Vec<String>,
    source: String,
    known_gap: bool,
}

impl Case {
    /// Whether the answer is that AkashOS doesn't do that.
    pub fn refused(&self) -> bool {
        self.says.iter().any(|needle| needle.contains("can't"))
    }
}

struct Answer {
    /// Anything else may be there too, in at most four cards.
    loose: bool,
    cards: Vec<(CardKind, String)>,
}

fn card_kind(name: &str) -> CardKind {
    serde_json::from_value(name.into()).unwrap_or_else(|_| panic!("no card called {name}"))
}

fn item_kind(card: CardKind) -> ItemKind {
    match card {
        CardKind::Email => ItemKind::Email,
        CardKind::Metric | CardKind::Chart => ItemKind::Metric,
        CardKind::Media => ItemKind::Media,
        CardKind::Todo => ItemKind::Todo,
        CardKind::Note => ItemKind::Note,
        CardKind::File => ItemKind::File,
        CardKind::Agenda => ItemKind::Event,
        CardKind::Answer => panic!("an answer has no items"),
    }
}

/// `day+2` becomes the name of that weekday, `date+7` a date such as "29 December".
fn dated(text: &str, day: Day) -> String {
    const WEEKDAYS: [&str; 7] = [
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
    ];
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let today = (day.now + i64::from(day.offset) * 60_000).div_euclid(DAY);
    text.split(' ')
        .map(|word| {
            if let Some(n) = word.strip_prefix("day+") {
                return WEEKDAYS[(today + n.parse::<i64>().unwrap()).rem_euclid(7) as usize].into();
            }
            if let Some(n) = word.strip_prefix("date+") {
                let mut left = today + n.parse::<i64>().unwrap();
                let mut year = 1970;
                loop {
                    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
                    let mut lengths = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
                    lengths[1] += i64::from(leap);
                    for (month, length) in lengths.into_iter().enumerate() {
                        if left < length {
                            return format!("{} {}", left + 1, MONTHS[month]);
                        }
                        left -= length;
                    }
                    year += 1;
                }
            }
            word.to_owned()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn cases(text: &str, day: Day) -> Vec<Case> {
    let mut group = String::new();
    let mut cases = vec![];
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix("## ") {
            group = name.into();
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (known_gap, line) = match line.strip_prefix("? ") {
            Some(rest) => (true, rest),
            None => (false, line),
        };
        let (asked, wanted) = line.split_once(" => ").unwrap_or_else(|| panic!("{line}"));
        let (wanted, says) = match wanted.rsplit_once(" | ") {
            Some((wanted, says)) => (wanted, says),
            None => (wanted, ""),
        };
        let answers = wanted
            .split("||")
            .map(|answer| {
                let answer = answer.trim();
                let (loose, answer) = match answer.strip_prefix('~') {
                    Some(rest) => (true, rest.trim()),
                    None => (false, answer),
                };
                let cards = answer
                    .split(" + ")
                    .filter(|card| *card != "nothing")
                    .map(|card| {
                        let (kind, which) =
                            card.split_once(':').unwrap_or_else(|| panic!("{line}"));
                        (card_kind(kind.trim()), which.trim().to_owned())
                    })
                    .collect();
                Answer { loose, cards }
            })
            .collect();
        cases.push(Case {
            group: group.clone(),
            turns: asked.split(" >> ").map(|t| dated(t.trim(), day)).collect(),
            answers,
            says: says
                .split(';')
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty())
                .collect(),
            source: line.into(),
            known_gap,
        });
    }
    cases
}

fn passes(item: &Item, tests: &str, items: &[Item], day: Day) -> bool {
    let midnight = |ms: i64| (ms + i64::from(day.offset) * 60_000).div_euclid(DAY);
    let when = match &item.body {
        ItemBody::Email(m) => Some(m.sent_ms),
        ItemBody::Todo(t) if !t.done => t.due_ms,
        ItemBody::Event(e) => Some(e.start_ms),
        _ => Some(item.updated_ms),
    }
    .map(|ms| midnight(ms) - midnight(day.now));
    let done = matches!(&item.body, ItemBody::Todo(t) if t.done);
    let contains = |text: Option<&str>, part: &str| {
        text.is_some_and(|t| {
            let mut words = t.split(|c: char| !c.is_alphanumeric());
            words.any(|w| w.eq_ignore_ascii_case(part))
        })
    };
    tests.split('&').all(|test| {
        let test = test.trim();
        let (no, test) = match test.strip_prefix('!') {
            Some(rest) => (true, rest),
            None => (false, test),
        };
        let holds = if let Some(id) = test.strip_prefix('#') {
            item.id
                .as_str()
                .split_once('-')
                .is_some_and(|(_, rest)| rest == id)
        } else if let Some(span) = test.strip_prefix("day=") {
            let (from, to) = span.split_once("..").unwrap_or((span, span));
            let range = from.parse::<i64>().unwrap()..=to.parse::<i64>().unwrap();
            when.is_some_and(|d| range.contains(&d)) && (!done || tests.contains("done"))
        } else if let Some(name) = test.strip_prefix("from=") {
            matches!(&item.body, ItemBody::Email(m) if contains(Some(&m.from.name), name))
        } else if let Some(name) = test.strip_prefix("album=") {
            matches!(&item.body, ItemBody::Media(m) if contains(m.album.as_deref(), name))
        } else if let Some(name) = test.strip_prefix("project=") {
            matches!(&item.body, ItemBody::Todo(t) if contains(t.project.as_deref(), name))
        } else {
            match (test, &item.body) {
                ("all", _) => true,
                ("reply", ItemBody::Email(m)) => m.needs_reply,
                ("unread", ItemBody::Email(m)) => m.unread,
                ("high", ItemBody::Email(m)) => m.importance == Importance::High,
                ("high", ItemBody::Todo(t)) => t.priority == Importance::High,
                ("open", _) => !done,
                ("done", _) => done,
                ("today", ItemBody::Todo(_)) => !done && when == Some(0),
                ("overdue", ItemBody::Todo(_)) => !done && when.is_some_and(|d| d < 0),
                ("upcoming", ItemBody::Event(e)) => e.end_ms > day.now,
                ("next", ItemBody::Event(e)) => {
                    let start = |i: &Item| match &i.body {
                        ItemBody::Event(e) if e.start_ms > day.now => Some(e.start_ms),
                        _ => None,
                    };
                    items.iter().filter_map(start).min() == Some(e.start_ms)
                }
                _ => panic!("no test called {test}"),
            }
        };
        holds != no
    })
}

type Shown = BTreeMap<&'static str, BTreeSet<String>>;

fn name(kind: CardKind) -> &'static str {
    match kind {
        CardKind::Answer => "answer",
        CardKind::Email => "email",
        CardKind::Metric => "metric",
        CardKind::Chart => "chart",
        CardKind::Media => "media",
        CardKind::Todo => "todo",
        CardKind::Note => "note",
        CardKind::File => "file",
        CardKind::Agenda => "agenda",
    }
}

fn wanted(answer: &Answer, items: &[Item], day: Day, source: &str) -> Shown {
    let mut shown = Shown::new();
    for (kind, which) in &answer.cards {
        let ids: BTreeSet<_> = items
            .iter()
            .filter(|item| {
                item.kind() == item_kind(*kind)
                    && which
                        .split(',')
                        .any(|tests| passes(item, tests, items, day))
            })
            .map(|item| item.id.0.clone())
            .collect();
        assert!(!ids.is_empty(), "nothing in the world is {which}: {source}");
        shown.entry(name(*kind)).or_default().extend(ids);
    }
    shown
}

/// What came back: the view when there was one, and every word the person would read.
pub(crate) struct Reply {
    pub view: Option<ViewSpec>,
    pub said: String,
}

impl Reply {
    fn shown(&self) -> Shown {
        let mut shown = Shown::new();
        for card in self.view.iter().flat_map(|v| &v.cards) {
            if card.kind != CardKind::Answer {
                shown
                    .entry(name(card.kind))
                    .or_default()
                    .extend(card.items.iter().map(|i| i.id.0.clone()));
            }
        }
        shown
    }
}

fn judge(case: &Case, reply: &Reply, items: &[Item], day: Day) -> Option<&'static str> {
    let shown = reply.shown();
    // A few pictures may come along with an answer that is about something else.
    let along = |card: &Card| card.kind == CardKind::Media && card.emphasis == Emphasis::Quiet;
    let cards = reply.view.as_ref().map_or(0, |view| {
        let last = view.cards.last().is_some_and(along);
        view.cards.len() - usize::from(last)
    });
    let mut worst = None;
    let right = case.answers.iter().any(|answer| {
        let wanted = wanted(answer, items, day, &case.source);
        // "Everything about" asks for more than the point.
        let most = if case.source.contains("verything") {
            8
        } else {
            4
        };
        let fits = if answer.loose {
            cards <= most
                && wanted
                    .iter()
                    .all(|(kind, ids)| shown.get(kind).is_some_and(|got| got.is_superset(ids)))
        } else {
            wanted == shown
        };
        if !fits {
            worst.get_or_insert(if wanted.keys().ne(shown.keys()) && !answer.loose {
                "wrong cards"
            } else if wanted.iter().any(|(kind, ids)| {
                shown
                    .get(kind)
                    .is_none_or(|got| ids.difference(got).next().is_some())
            }) {
                "missing items"
            } else {
                "extra items"
            });
        }
        fits
    });
    if !right {
        return worst;
    }
    let said = reply.said.to_lowercase();
    let digits = in_digits(&said);
    case.says
        .iter()
        .any(|needle| !said.contains(needle) && !digits.contains(needle))
        .then_some("summary")
}

/// "three emails" as "3 emails".
fn in_digits(said: &str) -> String {
    const WORDS: [&str; 11] = [
        "no", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    let digit = |word: &str| match WORDS.iter().position(|w| *w == word) {
        Some(n) => n.to_string(),
        None => word.to_owned(),
    };
    said.split(' ').map(digit).collect::<Vec<_>>().join(" ")
}

pub(crate) struct Score {
    pub passed: usize,
    pub total: usize,
    pub known_gaps: usize,
    pub report: String,
}

/// Asks everything in `text` and describes what went wrong, grouped by kind of request.
pub(crate) fn score(
    text: &str,
    day: Day,
    ask: impl Fn(&Arc<World>, &[String], Day) -> Reply,
) -> Score {
    let world = world(day);
    let items = &world.items;
    let cases = cases(text, day);
    let known_gaps = cases.iter().filter(|c| c.known_gap).count();
    let mut groups: Vec<(String, usize, usize)> = vec![];
    let mut misses = String::new();
    for case in cases {
        if groups.last().is_none_or(|g| g.0 != case.group) {
            groups.push((case.group.clone(), 0, 0));
        }
        let group = groups.last_mut().unwrap();
        group.2 += 1;
        let reply = ask(&world, &case.turns, day);
        match judge(&case, &reply, items, day) {
            None => group.1 += 1,
            Some(reason) => {
                misses.push_str(&format!(
                    "\n[{}] {reason}\n  {}\n  got  {:?}\n  said {}\n",
                    case.group,
                    case.source,
                    reply.shown(),
                    reply.said
                ));
            }
        }
    }
    let passed = groups.iter().map(|g| g.1).sum();
    let total = groups.iter().map(|g| g.2).sum();
    let mut report = misses;
    report.push('\n');
    for (name, passed, total) in groups {
        report.push_str(&format!("{passed:>4} /{total:>4}  {name}\n"));
    }
    report.push_str(&format!("{passed:>4} /{total:>4}  all\n"));
    Score {
        passed,
        total,
        known_gaps,
        report,
    }
}

#[test]
fn everyday_requests_find_the_right_things() {
    let score = score(include_str!("requests.txt"), TODAY, super::reply);
    println!("{}", score.report);
    assert_eq!(score.passed + score.known_gaps, score.total);
}

/// Today, at the time in `AKASH_CLOCK` if there is one: "22:00".
fn clock() -> Day {
    let Ok(time) = std::env::var("AKASH_CLOCK") else {
        return TODAY;
    };
    let (hours, minutes) = time.split_once(':').unwrap();
    let minutes = 60 * hours.parse::<i64>().unwrap() + minutes.parse::<i64>().unwrap();
    Day {
        now: TODAY.now + (minutes - TODAY.minute(TODAY.now)) * 60_000,
        ..TODAY
    }
}

/// Shows how requests are read: `AKASH_ASK="one / two" cargo test -p akash-agent trace -- --ignored --nocapture`.
#[test]
#[ignore = "prints how the requests in AKASH_ASK are read"]
fn trace() {
    let day = clock();
    let fs = super::world::planted(day);
    let world = world(day);
    for ask in std::env::var("AKASH_ASK").unwrap().split(" / ") {
        let turns: Vec<String> = ask.split(" >> ").map(|t| dated(t, day)).collect();
        println!("\n{ask}");
        super::describe(&world, turns.last().unwrap(), day);
        let query = akash_fs::Query {
            text: turns.last().unwrap().clone(),
            limit: 6,
            ..Default::default()
        };
        for hit in fs.find(&query).unwrap() {
            let why = hit.why.unwrap_or_default();
            println!("    near {:.2} {} ({why})", hit.score, hit.item.id);
        }
        let reply = super::reply(&world, &turns, day);
        println!("  got  {:?}\n  said {}", reply.shown(), reply.said);
        if let Some(view) = &reply.view {
            println!("  next {}", view.followups.join(" / "));
        }
    }
}

/// Everything a person would read, for the requests in a file or in `requests.txt`:
/// `AKASH_REQUESTS=path cargo test -p akash-agent aloud -- --ignored --nocapture`.
#[test]
#[ignore = "prints every answer to be read by a person"]
fn aloud() {
    let text = match std::env::var("AKASH_REQUESTS") {
        Ok(path) => std::fs::read_to_string(path).unwrap(),
        Err(_) => include_str!("requests.txt").into(),
    };
    let day = clock();
    let world = world(day);
    for case in cases(&text, day) {
        let reply = super::reply(&world, &case.turns, day);
        println!("\n{}", case.turns.join(" >> "));
        if let Some(view) = &reply.view {
            let cards: Vec<String> = (view.cards.iter())
                .map(|c| format!("{} {} {}", name(c.kind), c.variant, c.items.len()))
                .collect();
            println!("  [{}] {:?}: {}", view.title, view.layout, cards.join(", "));
        }
        println!("  {}", reply.said);
        if let [ask] = case.turns.as_slice() {
            let glance = crate::gather::Answer::glance(&world, ask, day, None, 0);
            println!(
                "  ## {}\n  -- {}",
                glance.headline.unwrap_or_default(),
                glance.detail.unwrap_or_default()
            );
        }
    }
}

/// For trying another set: `AKASH_REQUESTS=path cargo test -p akash-agent another -- --ignored --nocapture`.
#[test]
#[ignore = "reads the file named by AKASH_REQUESTS"]
fn another_set_of_requests() {
    let path = std::env::var("AKASH_REQUESTS").expect("AKASH_REQUESTS names a file");
    let text = std::fs::read_to_string(path).unwrap();
    println!("{}", score(&text, TODAY, super::reply).report);
}

#[test]
#[ignore = "study"]
fn study_facts() {
    use crate::intent::{Need, words};
    let day = super::world::TODAY;
    let world = super::world::world(day);
    let text = std::fs::read_to_string(std::env::var("AKASH_REQUESTS").unwrap()).unwrap();
    let mut seen = std::collections::BTreeSet::new();
    for case in cases(&text, day) {
        let [asked] = case.turns.as_slice() else { continue };
        if !seen.insert(asked.to_lowercase()) {
            continue;
        }
        let said: Vec<String> = words::read(asked).into_iter().map(|w| w.text).collect();
        let word = |i: usize| said.get(i).map_or("", String::as_str);
        let aux = "do does did is are was were has have had can will should would could be am still get got needs need";
        let aux = |w: &str| aux.split(' ').any(|a| a == w);
        let small = |w: &str| ["the", "my", "our", "your", "a", "an", "all", "this", "that"].contains(&w);
        let preps = ["at", "of", "for", "in", "on", "from", "to", "with", "about", "that", "between", "per", "we", "i", "you", "there"];
        let head = match word(0) {
            "which" | "whose" | "what" if !aux(word(1)) => said.get(1..).unwrap_or_default().iter().take_while(|w| !aux(w) && !preps.contains(&w.as_str())).last().cloned(),
            "what" if matches!(word(1), "is" | "are" | "was" | "were") => said.get(2..).unwrap_or_default().iter().filter(|w| !small(w)).take_while(|w| !aux(w) && !preps.contains(&w.as_str())).last().cloned(),
            "who" if !aux(word(1)) => Some(word(1).to_owned()),
            "who" | "where" | "when" => Some(String::new()),
            "how" if matches!(word(1), "much" | "many" | "long" | "far" | "big" | "tall" | "often" | "old") => Some(String::new()),
            _ => None,
        };
        let Some(head) = head else { continue };
        let reply = super::reply(&world, &case.turns, day);
        let right = judge(&case, &reply, &world.items, day).is_none();
        let read = crate::gather::Answer::read(&world, asked, day, None);
        let first = read.groups.first().map(|g| g.items[0]);
        let topics: Vec<_> = read.intent.clauses.iter().flat_map(|c| c.topics()).collect();
        let unmatched: Vec<&str> = topics.iter().filter(|p| world.best(&p.echoes) < 0.3).map(|p| p.said.as_str()).collect();
        let used = |p: &crate::intent::Part| read.groups.iter().any(|g| g.items.iter().any(|&i| world.uses(i, &p.echoes) >= 0.35));
        let part = read.intent.clauses.iter().flat_map(|c| &c.parts).find(|p| p.said == head);
        let c2 = !head.is_empty() && first.is_some() && part.is_some_and(|p| p.need == Need::Topic && !used(p));
        let none = case.answers.iter().any(|a| a.cards.is_empty());
        // The rule as it could be: the noun asked for has to be in it by its own name.
        let noun = matches!(word(0), "which" | "whose" | "what") && !head.is_empty();
        let own = |p: &crate::intent::Part| read.groups.iter().flat_map(|g| &g.items).any(|&i| {
            let sure: Vec<_> = p.echoes.iter().filter(|(_, sure)| *sure > 0.9).cloned().collect();
            world.uses(i, &sure) > 0.0
        });
        let c2 = noun && first.is_some() && part.is_some_and(|p| p.need == Need::Topic && p.weighs() && !own(p));
        // Heavy words that the first thing explains by nearly its own word, and those it doesn't.
        let near = |p: &&crate::intent::Part| first.is_some_and(|i| {
            let sure: Vec<_> = p.echoes.iter().filter(|(_, sure)| *sure > 0.7).cloned().collect();
            world.uses(i, &sure) > 0.0 || matches!(p.need, Need::Who(who, tie) if world.tied(i, who, tie) > 0.3)
        });
        let heavy: Vec<_> = read.intent.clauses.iter().flat_map(|c| &c.parts)
            .filter(|p| p.weighs() && !p.not && matches!(p.need, Need::Topic | Need::Who(..)) && !p.said.is_empty()).collect();
        let any = |p: &&&crate::intent::Part| read.groups.iter().flat_map(|g| &g.items).any(|&i| world.uses(i, &p.echoes) > 0.0)
            || p.echoes.iter().any(|(w, _)| world.everywhere(w)) || near(p);
        let yes = heavy.iter().filter(|p| near(p)).count();
        let no: Vec<&str> = heavy.iter().filter(|p| !any(p)).map(|p| p.said.as_str()).collect();
        let typed = matches!(word(0), "which" | "what" | "who" | "whose" | "where") && !(word(0) == "what" && matches!(word(1), "time" | "day" | "date"));
        let metric = first.is_some_and(|i| world.items[i].kind() == ItemKind::Metric);
        let s = typed && first.is_some() && !metric && yes < 2 && !no.is_empty() && read.intent.clauses.iter().flat_map(|c| c.kinds()).next().is_none();
        let kind = first.map(|i| world.items[i].id.0.clone()).unwrap_or_default();
        println!("{}{}|{}|{}| {asked} | {yes} no {no:?} | {kind} | {head}", if s { "S" } else { "-" }, if c2 { "2" } else { "-" },
            if right { "right" } else { "WRONG" }, if none { "none" } else { "some" });
    }
}

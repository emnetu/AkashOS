//! Quantities people write down in passing: "80 people standing in the main hall",
//! "about 40 hours", "would cost $1,870".

use akash_proto::{Item, ItemBody, Unit};

use crate::intent::{
    Clause, Day, when,
    words::{Gap, Word, read, stem},
};

/// The date of a document and a date mentioned in it are different facts.
pub(crate) enum DocumentDate<'a> {
    Created,
    Edited,
    Passage(&'a str),
}

pub(crate) fn document_date<'a>(
    clause: &Clause,
    item: &'a Item,
    day: Day,
) -> Option<DocumentDate<'a>> {
    for part in &clause.parts {
        if part.not {
            continue;
        }
        match stem(&part.said).as_str() {
            "creat" | "writ" | "write" | "author" => return Some(DocumentDate::Created),
            "edit" | "chang" | "updat" | "modify" | "sav" | "touch" => {
                return Some(DocumentDate::Edited);
            }
            _ => {}
        }
    }
    // The event in question has to be dated in the same sentence.
    let title = read(&item.title);
    let subjects: Vec<_> = clause
        .topics()
        .map(|p| stem(&p.said))
        .filter(|subject| !title.iter().any(|w| w.stem == *subject))
        .collect();
    if subjects.is_empty() {
        return None;
    }
    let says_when = |sentence: &&str| {
        let words = read(sentence);
        subjects
            .iter()
            .all(|subject| words.iter().any(|w| w.stem == *subject))
            && !when::find(&words, day).is_empty()
    };
    passages(item)
        .into_iter()
        .flat_map(split)
        .find(says_when)
        .map(DocumentDate::Passage)
}

/// What kind of quantity a question is after.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Quantity {
    /// "How many people": a number of these, by the ways the word may be written.
    Of(Vec<(String, f32)>),
    Money,
    Time,
}

/// Everything an item says in sentences, the most telling text first.
pub(crate) fn passages(item: &Item) -> Vec<&str> {
    let optional = |text: &'_ Option<String>| text.is_some();
    match &item.body {
        ItemBody::Email(m) => vec![&m.gist, &m.text],
        ItemBody::Note(n) => vec![&n.text],
        ItemBody::File(f) => vec![&f.summary],
        ItemBody::Media(m) => vec![&m.caption],
        ItemBody::Todo(t) if optional(&t.detail) => vec![t.detail.as_deref().unwrap_or_default()],
        ItemBody::Event(e) if optional(&e.detail) => vec![e.detail.as_deref().unwrap_or_default()],
        ItemBody::Metric(m) if optional(&m.story) => vec![m.story.as_deref().unwrap_or_default()],
        _ => vec![],
    }
}

/// Lines and sentences. A line of short sentences stays whole: "240. Done. Stop changing it."
pub(crate) fn sentences(text: &str) -> Vec<&str> {
    let mut found = vec![];
    for line in text.split('\n') {
        let line = line.trim().trim_start_matches("- ");
        if line.chars().count() <= 90 {
            found.push(line);
        } else {
            found.extend(split(line));
        }
    }
    found.retain(|s| s.chars().count() > 3);
    found
}

/// The sentences of a paragraph.
pub(crate) fn split(text: &str) -> Vec<&str> {
    let mut found = vec![];
    let mut from = 0;
    for (at, end) in text.match_indices(['.', '?', '!']) {
        let next = text[at + end.len()..].chars().next();
        let before = &text[..at];
        // The point in "2.5 mm" ends nothing, and nor do those in "3 a.m. on Monday".
        let word = before
            .rsplit(char::is_whitespace)
            .next()
            .unwrap_or_default();
        let initial = end == "." && word.chars().count() <= 3 && word.contains('.');
        if next.is_none_or(char::is_whitespace) && !(initial && next.is_some()) {
            found.push(text[from..at + end.len()].trim());
            from = at + end.len();
        }
    }
    found.push(text[from..].trim());
    found.retain(|s| !s.is_empty());
    found
}

/// What some things are given in, by the stems of the words that ask for it.
const UNITS: &[(&str, &str)] = &[
    (
        "weigh weight heavi heavy",
        "kg kilo kilogram gram g lb pound tonne",
    ),
    (
        "power electricity electric energi energy wattage watt consum consumption",
        "watt w kw kwh",
    ),
    (
        "tall height wide width high deep depth dimension thick",
        "cm mm metre meter m centimetre centimeter inch",
    ),
    ("warm hot temperature degree cold", "degree celsius"),
    ("bright brightness lumen", "lumen lux"),
];

/// Words for an amount of money, by stem. They say what is asked, not what about.
const AMOUNTS: &str = "price pric cost charg charge pay paid fee worth spend spent money sum
    left remain leftover";

/// Whether a word only names the quantity that is asked for: "cost", "weigh".
pub(crate) fn names_a_quantity(word: &str) -> bool {
    let stem = stem(word);
    let among = |list: &str| list.split_whitespace().any(|w| w == stem || w == word);
    among(AMOUNTS) || UNITS.iter().any(|(asked, _)| among(asked))
}

/// What a number is given in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Given {
    Money,
    Share,
    Time,
    Score,
    /// What is left after costs, which is nothing that is counted here.
    Profit,
}

impl Given {
    /// "How much money" is answered in money, "what percentage" with a share.
    pub fn asked(word: &str) -> Option<Self> {
        Some(match stem(word).as_str() {
            "money" | "cash" | "incom" | "earn" | "dollar" | "buck" | "turnover" | "taking"
            | "revenu" | "worth" | "valu" => Self::Money,
            "percent" | "percentag" | "proportion" | "fraction" | "shar" => Self::Share,
            "hour" | "minut" => Self::Time,
            "star" | "scor" | "rating" => Self::Score,
            "profit" | "margin" => Self::Profit,
            _ => return None,
        })
    }

    pub fn fits(self, unit: &Unit) -> bool {
        match unit {
            Unit::Currency { .. } => self == Self::Money,
            Unit::Percent => self == Self::Share,
            Unit::Hours | Unit::Minutes => self == Self::Time,
            Unit::Rating { .. } => self == Self::Score,
            _ => false,
        }
    }
}

/// Whether something is called a price, so that a plain number in it is one.
fn priced(item: &Item) -> bool {
    let labels = std::iter::once(&item.title).chain(&item.tags);
    labels
        .flat_map(|label| read(label))
        .any(|w| matches!(w.stem.as_str(), "price" | "pric"))
}

/// A file's extent, in its own words.
fn extent(word: &str) -> bool {
    matches!(word, "page" | "slid" | "slide")
}

fn numeric(word: &Word) -> bool {
    const NUMBERS: &str = "one two three four five six seven eight nine ten eleven twelve fifteen
        twenty thirty forty fifty sixty seventy eighty ninety hundred thousand half both";
    word.text.bytes().any(|b| b.is_ascii_digit())
        || NUMBERS.split_whitespace().any(|n| n == word.text)
}

impl Quantity {
    /// What the answer to "how heavy" or "how much power" would be given in.
    pub fn measured(word: &str) -> Option<Self> {
        let stem = stem(word);
        let asked = |list: &str| list.split_whitespace().any(|w| w == stem || w == word);
        let (_, units) = UNITS.iter().find(|(words, _)| asked(words))?;
        let units = units.split_whitespace().map(|unit| (self::stem(unit), 1.0));
        Some(Self::Of(units.collect()))
    }

    /// How surely an item gives such a quantity. A length of time has to be said of the
    /// subject itself, going by `says`, and so does a price in the middle of a letter.
    pub fn given_by(&self, item: &Item, says: &dyn Fn(&str) -> bool) -> f32 {
        match (self, &item.body) {
            (Self::Time, ItemBody::Event(_)) => 0.6,
            // How long something written is, in pages or words.
            (Self::Time, ItemBody::File(f)) if f.pages.is_some() => 0.3,
            (Self::Of(named), ItemBody::File(f))
                if f.pages.is_some() && named.iter().any(|(w, _)| extent(w)) =>
            {
                0.6
            }
            (Self::Time, ItemBody::Note(_)) => 0.2,
            (Self::Of(named), ItemBody::Note(_))
                if named.iter().any(|(w, s)| *s > 0.9 && w == "word") =>
            {
                0.6
            }
            _ => {
                let all = self.statements(item).into_iter();
                let about = all.filter(|(worth, line)| match self {
                    Self::Of(_) => true,
                    Self::Money => *worth > 0.5 || says(line),
                    Self::Time => says(line),
                });
                let best = about.map(|(worth, _)| worth).fold(0.0, f32::max);
                if best > 0.0 && *self == Self::Money && priced(item) {
                    1.0
                } else {
                    best
                }
            }
        }
    }

    /// What an item says that gives such a quantity, and how much of the point of the item
    /// that is. Its title says things too: "Write to the 34 people".
    pub fn statements<'a>(&self, item: &'a Item) -> Vec<(f32, &'a str)> {
        let bare = *self == Self::Money && priced(item);
        let title = std::iter::once((0.6, item.title.as_str()));
        let texts = passages(item).into_iter().zip([0.6, 0.35]);
        // Lines in a note belong together. The gist of a letter is made of sentences.
        let note = matches!(item.body, ItemBody::Note(_));
        let lines = texts.flat_map(move |(text, worth)| {
            let lines = text.split('\n').flat_map(move |line| {
                // "- To make one: 97", "1. guest list is 96 yes"
                let line = line.trim().trim_start_matches("- ");
                let line = match line.split_once(". ") {
                    Some((n, rest)) if n.len() < 3 && n.parse::<u8>().is_ok() => rest,
                    _ => line,
                };
                if note && line.chars().count() <= 90 {
                    vec![line]
                } else {
                    split(line)
                }
            });
            lines.map(move |line| (worth, line))
        });
        title
            .chain(lines)
            .filter(|(_, line)| !line.ends_with('?'))
            .filter(|(_, line)| {
                self.in_sentence(line)
                    || bare
                        && read(line)
                            .iter()
                            .any(|w| w.text.starts_with(|c: char| c.is_ascii_digit()))
            })
            .collect()
    }

    fn in_sentence(&self, sentence: &str) -> bool {
        const UNITS: &str = "minute minutes hour hours day days week weeks month months year years
            night nights";
        if *self == Self::Money {
            let mut signs = sentence.match_indices(['$', '€', '£', '¥']);
            return signs.any(|(at, sign)| {
                let after = sentence[at + sign.len()..].chars().next();
                after.is_some_and(|c| c.is_ascii_digit())
            });
        }
        let words = read(sentence);
        // "Read it out loud, twice" says how many times.
        let times = |w: &Word| matches!(w.text.as_str(), "twice" | "once" | "thrice");
        if let Self::Of(named) = self
            && named.iter().any(|(w, sure)| *sure > 0.9 && w == "time")
            && words.iter().any(times)
        {
            return true;
        }
        let close = |i: usize| {
            let mut near = words[i + 1..].iter().take(3);
            near.any(|w| {
                w.gap == Gap::Space
                    && match self {
                        Self::Of(named) => {
                            named.iter().any(|(n, sure)| *sure > 0.5 && *n == w.stem)
                        }
                        _ => UNITS.split_whitespace().any(|unit| unit == w.text),
                    }
            })
        };
        // "One of us said" counts nothing.
        let one =
            |i: usize| words[i].text == "one" && words.get(i + 1).is_some_and(|w| w.text == "of");
        (0..words.len()).any(|i| numeric(&words[i]) && !one(i) && close(i))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quantity_is_a_number_next_to_what_it_counts() {
        let people = Quantity::Of(vec![("person".into(), 1.0)]);
        assert!(people.in_sentence("80 people standing in the main hall."));
        assert!(!people.in_sentence("People sat at 4 tables."));
        assert!(Quantity::Time.in_sentence("Checkout was down for about 40 hours."));
        assert!(!Quantity::Time.in_sentence("Hours of work on number 4."));
        assert!(Quantity::Money.in_sentence("It would cost $1,870."));
        assert!(!Quantity::Money.in_sentence("Priced in $, not in 240."));
    }

    #[test]
    fn short_lines_stay_whole_and_decimals_do_not_end_a_sentence() {
        assert_eq!(
            sentences("240. Done. Stop changing it.\n\n- To make one: 97"),
            ["240. Done. Stop changing it.", "To make one: 97"]
        );
        let long = "The brass hinge at four times life size, with a 2.5 mm pin that stays where you leave it. Rev F, and the last one we will draw.";
        assert_eq!(sentences(long).len(), 2);
        assert_eq!(
            split("Worse at 3 a.m. on Monday. Fine by 7."),
            ["Worse at 3 a.m. on Monday.", "Fine by 7."]
        );
    }
}

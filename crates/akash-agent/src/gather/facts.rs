//! Quantities people write down in passing: "80 people standing in the main hall",
//! "about 40 hours", "would cost $1,870".

use akash_proto::{Item, ItemBody};

use crate::intent::words::{Gap, Word, read};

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

fn numeric(word: &Word) -> bool {
    const NUMBERS: &str = "one two three four five six seven eight nine ten eleven twelve fifteen
        twenty thirty forty fifty sixty seventy eighty ninety hundred thousand half both";
    word.text.bytes().any(|b| b.is_ascii_digit())
        || NUMBERS.split_whitespace().any(|n| n == word.text)
}

impl Quantity {
    /// How surely an item gives such a quantity.
    pub fn given_by(&self, item: &Item) -> f32 {
        match (self, &item.body) {
            (Self::Time, ItemBody::Event(_)) => 0.6,
            _ => self.in_item(item).map_or(0.0, |(worth, _)| worth),
        }
    }

    /// The first sentence of an item that gives such a quantity, and how much of the point
    /// of the item that is.
    pub fn in_item<'a>(&self, item: &'a Item) -> Option<(f32, &'a str)> {
        let worth = [0.6, 0.35];
        passages(item)
            .into_iter()
            .zip(worth)
            .find_map(|(text, worth)| {
                let mut all = text.split('\n').flat_map(split);
                Some((worth, all.find(|sentence| self.in_sentence(sentence))?))
            })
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
        let close = |i: usize| {
            let mut near = words[i + 1..].iter().take(3);
            near.any(|w| {
                w.gap == Gap::Space
                    && match self {
                        Self::Of(named) => {
                            named.iter().any(|(n, sure)| *sure > 0.7 && *n == w.stem)
                        }
                        _ => UNITS.split_whitespace().any(|unit| unit == w.text),
                    }
            })
        };
        (0..words.len()).any(|i| numeric(&words[i]) && close(i))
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

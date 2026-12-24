//! A question that nothing here answers: "Which platform do my trains leave from?"
//!
//! A word may be missing when several others fit. An unknown subject or one passing
//! mention on its own gives too little evidence to show an answer.

use akash_proto::{Item, ItemBody, ItemKind};

use super::{
    Finder, Found, Gap,
    facts::{Given, Quantity, document_date, names_a_quantity, passages},
    fit::FOUND,
};
use crate::{
    intent::{
        Asks, Clause, Intent, Need, Part, State,
        lexicon::lexicon,
        when,
        words::{self, Word},
    },
    offer::is_name,
};

/// What a question begins with.
const ASKING: &[&str] = &[
    "who", "whom", "whose", "what", "which", "where", "when", "why", "how", "is", "are", "was",
    "were", "am", "do", "does", "did", "has", "have", "had", "can", "could", "should", "would",
    "will", "may", "must",
];
/// Each of them has a word for its own that is found another way: "what time", "what day".
const TIMES: &[&str] = &["time", "day", "date", "month", "year", "week"];

/// Whether somebody wants to know something, and not only sees what there is.
pub(crate) fn asks(request: &str) -> bool {
    let text = request.replace('’', "'").to_lowercase();
    let mut words = text
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|word| !word.is_empty());
    let first = words.next().unwrap_or_default();
    let first = first.split('\'').next().unwrap_or_default();
    let time = words.next().is_some_and(|word| TIMES.contains(&word));
    !time && (ASKING.contains(&first) || request.trim_end().ends_with('?'))
}

impl Finder<'_> {
    /// A timestamp, sender or status is evidence about that field only.
    /// Don't let it stand in for a different fact about the same object.
    fn unsupported(&self, request: &str, intent: &Intent, clause: &Clause, found: &Found) -> bool {
        let says = |names: &[&str]| {
            clause
                .parts
                .iter()
                .any(|p| names.contains(&p.said.as_str()))
        };
        if clause.asks(Asks::Contact)
            && says(&["phone", "telephone", "mobile"])
            && says(&["number"])
        {
            // The address on a message is never a phone number.
            return true;
        }
        // Invitations on this calendar don't give us somebody else's calendar.
        if clause.asks(Asks::Free) && (clause.who().is_some() || clause.topics().next().is_some()) {
            return true;
        }
        if asks(request) {
            let words = words::read(request);
            if self.asks_who_read(&words) {
                return true;
            }
            // "Can I swim at the hotel?" asks about swimming, even if the
            // verb is unfamiliar. A reservation on its own can't say yes.
            if let [first, who, action, ..] = words.as_slice()
                && matches!(first.text.as_str(), "can" | "could" | "may")
                && matches!(who.text.as_str(), "i" | "we")
                && clause.parts.iter().any(|p| {
                    p.doing
                        && p.said == action.text
                        && p.cost > 0.0
                        && !found
                            .groups
                            .iter()
                            .flat_map(|g| &g.items)
                            .any(|&i| self.explains(p, i) >= FOUND)
                })
            {
                return true;
            }
        }
        let Some(first) = found.groups.first() else {
            return false;
        };
        if clause.asks(Asks::When) && matches!(first.kind, ItemKind::File | ItemKind::Note) {
            return document_date(clause, self.item(first.items[0]), self.day).is_none();
        }
        if clause.asks(Asks::Who) && first.kind == ItemKind::Media {
            return true;
        }
        if clause.asks(Asks::HowBig)
            && first.kind == ItemKind::Media
            && !clause.kinds().any(|kind| kind == ItemKind::Media)
        {
            return true;
        }
        // A date on the calendar or on a letter doesn't establish opening hours.
        let hours = matches!(
            intent.opening.as_str(),
            "is" | "are" | "was" | "were" | "did" | "will"
        ) || clause.asks(Asks::When);
        if (hours && says(&["open", "closed", "close"])
            || says(&["opening", "closing"]) && says(&["hours"]))
            && !clause.has(State::Open)
            && !clause.kinds().any(|kind| kind == ItemKind::Todo)
        {
            let item = self.item(first.items[0]);
            return !passages(item)
                .into_iter()
                .flat_map(super::facts::split)
                .any(|line| {
                    let words = words::read(line);
                    words.iter().any(|w| when::clock(&w.text).is_some())
                        && words.iter().any(|w| {
                            matches!(w.stem.as_str(), "open" | "clos" | "shut" | "door" | "hour")
                        })
                });
        }
        first.kind == ItemKind::Todo
            && clause.has(State::Open)
            && !clause
                .parts
                .iter()
                .any(|p| p.need == Need::Kind(ItemKind::Todo) && !p.said.is_empty())
            && clause.topics().any(|p| {
                !lexicon().aside(&p.said) && first.items.iter().all(|&i| self.explains(p, i) < 0.6)
            })
    }

    /// Mail has a local unread flag. Neither it nor a document has a
    /// history of who else opened it.
    fn asks_who_read(&self, words: &[Word]) -> bool {
        let first = words.first().map_or("", |w| w.text.as_str());
        let read = |w: &Word| {
            matches!(w.text.as_str(), "read" | "opened" | "seen" | "viewed")
                || w.text == "open" && matches!(first, "did" | "does" | "do")
        };
        let Some(at) = words.iter().position(read) else {
            return false;
        };
        let before = &words[..at];
        let someone = |w: &Word| {
            matches!(
                w.text.as_str(),
                "who" | "someone" | "somebody" | "anyone" | "anybody" | "they" | "he" | "she"
            ) || !w.owner && self.world.person(w).is_some()
        };
        before.iter().any(someone)
            && !before
                .iter()
                .any(|w| matches!(w.text.as_str(), "i" | "we" | "will" | "should"))
    }

    /// A kind, date or state may narrow the search. It cannot explain an unknown subject.
    pub(super) fn unsaid(&self, request: &str, intent: &Intent, mut found: Found) -> Found {
        let unanswered = || Found {
            gap: Some(Gap::Unanswered),
            ..Found::default()
        };
        if let [clause] = intent.clauses.as_slice()
            && self.unsupported(request, intent, clause, &found)
        {
            return unanswered();
        }
        if matches!(found.gap, Some(Gap::Unknown | Gap::Cannot(_)))
            || found.groups.is_empty() && matches!(found.gap, Some(Gap::Unmatched(_)))
        {
            return found;
        }
        let shown = || {
            found
                .groups
                .iter()
                .flat_map(|group| group.items.iter().copied())
        };
        let unmatched = |words| Found {
            gap: Some(Gap::Unmatched(words)),
            ..Found::default()
        };
        // "rev B" and "rev C" can share every other word of their title.
        if let Some(name) =
            identifiers(request).find(|name| !shown().any(|i| mentions(self.item(i), name)))
        {
            return unmatched(vec![name]);
        }
        let parts = intent.clauses.iter().flat_map(|clause| &clause.parts);
        let parts = parts.filter(|p| p.weighs() && !p.not);
        let single = parts.clone().nth(1).is_none();
        let mut explained = std::collections::HashSet::new();
        let mut missing = vec![];
        let mut unknown = false;
        let mut indirect = false;
        for part in parts {
            let best = shown().map(|i| self.explains(part, i)).fold(0.0, f32::max);
            if best >= 0.5 {
                explained.insert(&part.said);
            }
            // An empty calendar is a real answer. Only subjects can be missing from it.
            if part.need != Need::Topic {
                continue;
            }
            let word = Word::new(&part.said);
            // An explicit number is a constraint, not one more word that two
            // matches can outweigh. Counts, bounds and dates have their own parts.
            let literal = part.said.chars().all(|c| c.is_ascii_digit()) && !part.said.is_empty();
            if literal && best < FOUND && !found.groups.is_empty() {
                return unanswered();
            }
            if !single && lexicon().aside(&part.said) || self.world.everywhere(&word.stem) {
                continue;
            }
            if best >= FOUND && (!single || best > 0.56) {
                continue;
            }
            // An explicit count ("40 cartons") or the action in a task's title is more
            // than a passing mention, even when the question uses a synonym.
            if self.directly_answers(part, intent, &found) {
                continue;
            }
            if self.corroborated(part, intent, &found, literal) {
                indirect = true;
                continue;
            }
            unknown |= !self.world.knows(&word.stem) && lexicon().senses(&[word]).is_none();
            missing.push(part.said.clone());
        }
        // In "open tasks about the invoice", the kind and state cannot
        // make up for the missing subject. The same goes for a sender.
        if !missing.is_empty()
            && !found.groups.is_empty()
            && let [clause] = intent.clauses.as_slice()
            && (clause.who().is_some() || clause.kinds().next().is_some())
            && needs_subject(request, &missing)
        {
            return unanswered();
        }
        if !missing.is_empty() && (unknown || explained.len() < 2) {
            return unmatched(missing);
        }
        if let Some(first) = found.groups.first()
            && found
                .groups
                .iter()
                .all(|group| group.kind == ItemKind::Media)
            && let Some(quantity) = self.quantity(&first.clause, intent)
            && !shown().any(|i| self.gives(&first.clause, &quantity, i) > 0.0)
        {
            return Found {
                gap: Some(Gap::Unknown),
                ..Found::default()
            };
        }
        // Keep a match recovered from secondary evidence on this computer.
        found.guess |= indirect;
        found
    }

    /// A matching word alone may be weak. An event supplies the time of the
    /// activity named in its title, and a literal search asks for a mention.
    fn corroborated(&self, part: &Part, intent: &Intent, found: &Found, literal: bool) -> bool {
        let [group] = found.groups.as_slice() else {
            return false;
        };
        let clause = &group.clause;
        let text = clause.parts.iter().any(|p| {
            matches!(
                p.said.as_str(),
                "text" | "mention" | "mentions" | "mentioning" | "contains" | "containing"
            )
        });
        let stem = words::stem(&part.said);
        group.items.iter().any(|&i| {
            if (text || literal) && self.world.uses(i, &[(stem.clone(), 1.0)]) >= FOUND {
                return true;
            }
            if let Some(alias) = revision_alias(&part.said)
                && mentions(self.item(i), alias)
            {
                return true;
            }
            match &self.item(i).body {
                ItemBody::Event(_) => {
                    intent.asks(Asks::When) && part.doing && self.world.heads(i, &part.echoes)
                }
                ItemBody::Metric(m) => {
                    Given::asked(&part.said) == Some(Given::Share) && Given::Share.fits(&m.unit)
                        || m.goal.is_some()
                            && clause.asks(Asks::Goal)
                            && matches!(part.said.as_str(), "above" | "below")
                }
                ItemBody::Todo(t) if part.said == "project" => {
                    t.project.as_ref().is_some_and(|project| {
                        let name = words::read(project);
                        clause
                            .topics()
                            .any(|p| name.iter().any(|w| w.stem == words::stem(&p.said)))
                    })
                }
                _ => false,
            }
        })
    }

    fn directly_answers(&self, part: &Part, intent: &Intent, found: &Found) -> bool {
        found.groups.iter().any(|group| {
            // A list can name the materials without saying "materials". Check the
            // list in what was already found, without searching for more items.
            if part.said == "materials"
                && group.items.iter().any(|&i| {
                    let names = [
                        "metal", "glass", "wood", "plastic", "leather", "paper", "fabric",
                    ];
                    let named =
                        |name: &&str| self.world.uses(i, &[(name.to_string(), 1.0)]) >= FOUND;
                    names.into_iter().filter(named).nth(1).is_some()
                })
            {
                return true;
            }
            if part.doing && group.kind == ItemKind::Todo {
                let verbs = part.echoes.iter().filter(|(_, sure)| *sure > 0.5);
                let verbs: Vec<_> = verbs.map(|(verb, _)| verb.clone()).collect();
                if group
                    .items
                    .iter()
                    .any(|&i| self.world.title_says(i, &verbs))
                {
                    return true;
                }
            }
            let Some(quantity) = self.quantity(&group.clause, intent) else {
                return false;
            };
            let names =
                |(word, _): &(String, f32)| part.echoes.iter().any(|(echo, _)| echo == word);
            let counted = matches!(&quantity, Quantity::Of(words) if words.iter().any(names));
            (counted || names_a_quantity(&part.said))
                && group
                    .items
                    .iter()
                    .any(|&i| self.gives(&group.clause, &quantity, i) > 0.0)
        })
    }
}

fn needs_subject(request: &str, missing: &[String]) -> bool {
    let words = words::read(request);
    let mut after = words.iter().skip_while(|w| {
        !matches!(
            w.text.as_str(),
            "about" | "regarding" | "mention" | "mentions" | "mentioned" | "containing" | "for"
        )
    });
    after.any(|w| missing.contains(&w.text))
}

/// Paths, flags and revision names lose their meaning if split up or autocorrected.
pub(crate) fn identifiers(request: &str) -> impl Iterator<Item = String> + '_ {
    let mut words = request
        .split_whitespace()
        .map(|w| w.trim_matches(['“', '”', '"', '\'', ',', '?', '!', '.', ':']))
        .peekable();
    std::iter::from_fn(move || {
        while let Some(word) = words.next() {
            if word.starts_with("--") && word.len() > 2
                || is_name(word) && !word.contains('@') && word.contains(char::is_alphabetic)
            {
                return Some(word.to_lowercase());
            }
            if ["rev", "revision", "version"]
                .iter()
                .any(|mark| word.eq_ignore_ascii_case(mark))
                && let Some(next) = words.peek()
                && (next.len() == 1 || next.starts_with(char::is_numeric))
            {
                return Some(format!("{word} {next}").to_lowercase());
            }
        }
        None
    })
}

fn revision_alias(name: &str) -> Option<&'static str> {
    match name {
        "rev" => Some("revision"),
        "revision" => Some("rev"),
        _ => None,
    }
}

fn mentions(item: &Item, name: &str) -> bool {
    let alias = name
        .split_once(' ')
        .and_then(|(mark, code)| Some(format!("{} {code}", revision_alias(mark)?)));
    std::iter::once(item.title.as_str())
        .chain(passages(item))
        .any(|line| {
            let line = line.to_lowercase();
            let edge = |c: char| c.is_alphanumeric() || c == '_';
            let has = |name: &str| {
                line.match_indices(name).any(|(start, _)| {
                    !line[..start].ends_with(edge) && !line[start + name.len()..].starts_with(edge)
                })
            };
            has(name) || alias.as_deref().is_some_and(has)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        gather::{Group, world::World},
        intent::{Clause, Day},
        tests::email,
    };

    #[test]
    fn a_passing_mention_is_not_an_answer_on_its_own() {
        let item = email("mail", "Ara", false).item;
        let world = World::new(vec![item]);
        let finder = Finder::new(&world, Day { now: 0, offset: 0 }, false);
        let topic = |said: &str, strength: f32| Part {
            need: Need::Topic,
            said: said.into(),
            echoes: vec![("study".into(), strength)],
            ..Part::kind(ItemKind::Email)
        };
        let fits = |parts: Vec<Part>| {
            let clause = Clause {
                parts,
                ..Clause::default()
            };
            let intent = Intent {
                clauses: vec![clause.clone()],
                ..Intent::default()
            };
            let found = Found {
                groups: vec![Group {
                    kind: ItemKind::Email,
                    items: vec![0],
                    clause,
                }],
                ..Found::default()
            };
            finder.unsaid("", &intent, found).gap.is_none()
        };
        assert!(!fits(vec![topic("study", 0.56)]));
        assert!(fits(vec![topic("study", 0.57)]));
        let kind = Part::kind(ItemKind::Email);
        assert!(!fits(vec![kind.clone(), topic("light", 0.34)]));
        assert!(fits(vec![kind.clone(), topic("light", 0.35)]));
        let missing = topic("light", 0.0);
        assert!(!fits(vec![
            kind.clone(),
            topic("study", 0.49),
            missing.clone()
        ]));
        assert!(fits(vec![kind.clone(), topic("study", 0.5), missing]));
        assert!(!fits(vec![
            kind.clone(),
            topic("study", 1.0),
            topic("quorvix", 0.0)
        ]));
        assert!(fits(vec![kind, topic("current", 0.0)]));
    }
}

//! A question that nothing here answers: "Which platform do my trains leave from?"
//!
//! A word may be missing when several others fit. An unknown subject or one passing
//! mention on its own gives too little evidence to show an answer.

use akash_proto::{Item, ItemKind};

use super::{
    Finder, Found, Gap,
    facts::{Quantity, names_a_quantity, passages},
    fit::FOUND,
};
use crate::{
    intent::{Intent, Need, Part, lexicon::lexicon, words::Word},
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
    /// A kind, date or state may narrow the search. It cannot explain an unknown subject.
    pub(super) fn unsaid(&self, request: &str, intent: &Intent, found: Found) -> Found {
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
            if lexicon().aside(&part.said) || self.world.everywhere(&word.stem) {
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
            unknown |= !self.world.knows(&word.stem) && lexicon().senses(&[word]).is_none();
            missing.push(part.said.clone());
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
        found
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

fn mentions(item: &Item, name: &str) -> bool {
    std::iter::once(item.title.as_str())
        .chain(passages(item))
        .any(|line| {
            let line = line.to_lowercase();
            let edge = |c: char| c.is_alphanumeric() || c == '_';
            line.match_indices(name).any(|(start, _)| {
                !line[..start].ends_with(edge) && !line[start + name.len()..].starts_with(edge)
            })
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

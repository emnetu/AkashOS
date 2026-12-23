//! A question for one fact that nothing here gives: "Which platform do my trains leave from?"
//!
//! A photo of a train shares a word with that, and is no answer. What was asked for has to be
//! mentioned somewhere, or else it is said that it isn't, and what was found is only the closest.

use akash_proto::ItemKind;

use super::{Finder, Found, Gap, Group};
use crate::intent::{Clause, Intent, Need, lexicon::lexicon, words::Word};

/// How many and how much have a check of their own, and so has a time.
const ASKING: &[&str] = &["which", "what", "whose", "who", "where"];
const TIMES: &[&str] = &["time", "day", "date", "month", "year", "week"];
/// After these comes the name of something.
const NAMING: &[&str] = &["the", "a", "an", "my", "our", "your", "his", "her", "their"];

/// The words that say what is wanted: "platform", and in "Who is Theo's doctor?" the doctor.
pub(crate) fn wanted(request: &str) -> Vec<String> {
    let text = request.replace('’', "'").to_lowercase();
    let said: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|word| !word.is_empty())
        .collect();
    let Some((first, rest)) = said.split_first() else {
        return vec![];
    };
    let first = first.trim_end_matches("'s").trim_end_matches("'re");
    if !ASKING.contains(&first) || rest.first().is_some_and(|word| TIMES.contains(word)) {
        return vec![];
    }
    let names = |before: &str| {
        NAMING.contains(&before) || before.ends_with("'s") || matches!(before, "which" | "whose")
    };
    let mut wanted = vec![];
    for (at, word) in rest.iter().enumerate() {
        let before = if at == 0 { said[0] } else { rest[at - 1] };
        // "What colour is", but not "what happens".
        let what = at == 0 && before == "what";
        let is = |word: &&&str| {
            matches!(
                **word,
                "is" | "are" | "was" | "were" | "do" | "does" | "did"
            )
        };
        if names(before) && !(at == 0 && before.starts_with("what"))
            || what && rest.get(1).as_ref().is_some_and(is)
        {
            wanted.push(word.trim_end_matches("'s").to_owned());
        }
    }
    wanted
}

impl Finder<'_> {
    /// Says so when the very thing that was asked for is mentioned nowhere.
    pub(super) fn unsaid(&self, request: &str, intent: &Intent, mut found: Found) -> Found {
        let Some(first) = found.groups.first() else {
            return found;
        };
        let kinds = intent.clauses.iter().flat_map(Clause::kinds).next();
        if found.gap.is_some() || kinds.is_some() || first.kind == ItemKind::Metric {
            return found;
        }
        // Nobody finds a platform, or a price, by looking at a photo.
        let seen = |group: &Group| group.kind == ItemKind::Media;
        if let Some(quantity) = self.quantity(&first.clause, intent)
            && found.groups.iter().all(seen)
            && !first
                .items
                .iter()
                .any(|&i| self.gives(&first.clause, &quantity, i) > 0.0)
        {
            return Found {
                gap: Some(Gap::Unknown),
                ..Found::default()
            };
        }
        let wanted = wanted(request);
        if wanted.is_empty() {
            return found;
        }
        let shown = || found.groups.iter().flat_map(|group| &group.items);
        let nowhere = |word: &String| {
            let parts = || intent.clauses.iter().flat_map(|clause| &clause.parts);
            let mut same = parts().filter(|part| part.said == *word);
            let strange = same.any(|part| {
                let meant = shown().any(|&i| self.world.uses(i, &part.echoes) >= 0.35);
                part.need == Need::Topic && !part.not && !meant
            });
            let word = Word::new(word);
            strange && !self.world.knows(&word.stem) && lexicon().senses(&[word]).is_none()
        };
        let missing: Vec<String> = wanted.into_iter().filter(nowhere).collect();
        if missing.is_empty() {
            return found;
        }
        found.groups.retain(|group| !seen(group));
        found.gap = Some(Gap::Unmatched(missing));
        found
    }
}

//! The launcher's answer while someone is still typing.
//!
//! It has to be useful early and then settle. A word in progress is read as the most
//! likely word it could become. That choice depends only on what still fits, so more
//! letters can rule a guess out but never bring back one that was dropped.

use std::sync::Arc;

use akash_cards::MAX_TITLE;
use akash_proto::{Deed, Glance, Hit, ItemBody, ItemKind, Offer, WhyNot};

use crate::{
    gather::{Answer, Gap, Recent, unsaid::identifiers, world::World},
    intent::{
        Asks, Day, Need, Part, Scope,
        deeds::{is_app, object_begun},
        lexicon::{Sense, lexicon},
        words::{Word, stem},
    },
    offer::{Told, is_software, not_possible, opens, verb_of},
};

use super::text::{quoted, short, spoken};

const HITS: usize = 5;

/// Words people start with. While one of these is still possible, wait.
const OPENERS: &[&str] = &[
    "what", "which", "when", "where", "who", "whose", "why", "how", "show", "find", "open", "give",
    "get", "can", "could", "please", "is", "are", "do", "does", "did", "have", "has", "any",
    "anything", "the", "my", "tell", "pull", "bring", "look", "list", "see", "let", "hey", "hello",
    "all", "am", "was", "will", "would", "should", "put", "need", "want", "this", "that", "there",
    "so", "sorry", "ok", "okay", "just", "and", "also", "maybe", "then", "im", "it", "chart",
    "plot", "graph", "compare", "two", "three", "four", "five",
];

/// After these, a name or a day comes next.
const NAMING: &[&str] = &[
    "from", "with", "by", "about", "on", "since", "until", "before", "after", "next", "last", "and",
];
/// Unless it is one of these first.
const POINTING: &[&str] = &[
    "the", "this", "that", "my", "our", "a", "an", "how", "what", "when",
];

fn useful(sense: &Sense) -> f32 {
    match sense {
        Sense::Kind(_) => 0.97,
        Sense::Format => 0.96,
        Sense::State(_) => 0.93,
        Sense::Leans(_) | Sense::Shape(_) => 0.6,
        Sense::Pressing | Sense::Missed | Sense::Order(_) => 0.5,
        Sense::Asks(Asks::Trend | Asks::Goal | Asks::Average | Asks::Total | Asks::Attached) => 0.4,
        _ => 0.0,
    }
}

/// Whether a word in progress may turn out to be one of the small ones, such as "the" or
/// "we". In the middle of a sentence it usually does.
fn may_be_small(typed: &str, naming: bool) -> bool {
    if naming {
        return POINTING.iter().any(|word| word.starts_with(typed));
    }
    let small = |senses: &[Sense]| !senses.is_empty() && senses.iter().all(|s| useful(s) == 0.0);
    let mut words = lexicon().words();
    words.any(|(word, senses)| {
        word.starts_with(typed) && small(senses) && lexicon().days().all(|day| day != word)
    })
}

impl Answer {
    pub fn glance(
        world: &Arc<World>,
        query: &str,
        day: Day,
        recent: Option<&Recent>,
        seq: u32,
    ) -> Glance {
        let found = guess(world, query, day, recent);
        match found {
            Some(found) if !found.hits.is_empty() || found.ruled_out() => {
                found.into_glance(query, seq)
            }
            // A half-typed question is no reason to offer something unrelated.
            other => {
                // Beside a word that is nowhere it would pass for an answer to that word.
                if let Some(words) = other.and_then(|found| found.missing()) {
                    return Glance {
                        seq,
                        headline: Some(format!("Nothing here mentions {words} so far")),
                        detail: None,
                        hits: vec![],
                        suggestions: vec![],
                        offers: vec![],
                        took_us: 0,
                    };
                }
                if query.trim().is_empty() {
                    let mut glance =
                        Self::read(world, "What needs me today?", day, None).into_glance("", seq);
                    glance.hits.iter_mut().for_each(|hit| hit.score = 0.0);
                    return glance;
                }
                Glance {
                    seq,
                    headline: Some("Still looking".into()),
                    detail: Some(
                        "Not sure yet what you mean. Try a name, a subject or a day.".into(),
                    ),
                    hits: vec![],
                    suggestions: vec![],
                    offers: vec![],
                    took_us: 0,
                }
            }
        }
    }

    /// What an instruction has to do with the things somebody has.
    pub fn told(world: &Arc<World>, query: &str, day: Day) -> Told {
        let read = Self::read(world, query, day, None);
        let refused = match read.gap {
            Some(Gap::Cannot(what)) => Some(what),
            _ => None,
        };
        let clauses = || read.intent.clauses.iter();
        let verb = verb_of(query);
        let topics = clauses().flat_map(|clause| clause.topics());
        let topics: Vec<&Part> = topics
            .filter(|part| !part.said.starts_with(&verb))
            .collect();
        let first = read.groups.first().map(|group| group.items[0]);
        // Either one thing explains all of it, or all of it are names of things.
        let fits = |part: &&Part| first.is_some_and(|i| world.uses(i, &part.echoes) > 0.5);
        let named = |part: &&Part| {
            let mut echoes = part.echoes.iter();
            echoes.any(|(word, sure)| *sure > 0.9 && world.labelled(word))
        };
        let whole = topics.iter().all(fits) || topics.iter().all(named);
        let says = |what: fn(&Need) -> bool| {
            let mut parts = clauses().flat_map(|clause| &clause.parts);
            parts.any(|part| what(&part.need))
        };
        // A word that neither their things nor the lexicon know says that it's about something else.
        let parts = || clauses().flat_map(|clause| &clause.parts);
        let strange = |part: &&Part| {
            let known = lexicon().writes(&part.said) && !is_software(&part.said);
            part.need == Need::Topic && part.echoes.is_empty() && !known
        };
        let unknown = parts().filter(strange).count();
        let subjects = || clauses().flat_map(|clause| clause.topics());
        let weighing = subjects().filter(|part| !strange(part)).count();
        let everywhere = |part: &Part| part.echoes.iter().any(|(word, _)| world.everywhere(word));
        let used = |part: &Part| first.is_some_and(|i| world.uses(i, &part.echoes) >= 0.35);
        let known = subjects().filter(|part| used(part) || everywhere(part));
        let all = weighing + unknown;
        let matched = read.gap.is_none() && first.is_some();
        let explained = (all > 0 && matched).then(|| known.count() as f32 / all as f32);
        let counts = |i: usize| subjects().any(|part| world.counts(i, &part.echoes));
        Told {
            refused,
            subject: first.is_some_and(|i| subjects().any(|p| world.heads(i, &p.echoes))),
            item: refused.is_some() && first.is_some() || matched && !topics.is_empty() && whole,
            time: clauses().any(|clause| clause.when().is_some()),
            explained,
            counted: unknown == 0 && first.is_some_and(counts),
            day: matches!(read.intent.scope, Scope::Briefing | Scope::Missed),
            person: says(|need| matches!(need, Need::Who(..))),
            kinds: clauses()
                .flat_map(|clause| &clause.parts)
                .filter(|part| {
                    use ItemKind::{Email, Event, Note, Todo};
                    matches!(part.need, Need::Kind(Note | Todo | Event | Email))
                })
                .map(|part| part.said.clone())
                .collect(),
            state: clauses().any(|clause| clause.states().next().is_some()),
            exact: false,
        }
    }

    fn into_glance(self, query: &str, seq: u32) -> Glance {
        let said = self.said();
        let suggestions = self.followups();
        // Large type gives an address in a letter more weight than anywhere else.
        let fits = |line: &String| !line.is_empty() && self.plain(line, 2 * MAX_TITLE);
        let headline = Some(said.headline).filter(fits);
        let headline = headline.or_else(|| said.lines.iter().find(|l| fits(l)).map(|l| short(l)));
        let headline = if self.gap.is_none() && self.hits.iter().any(|hit| hit.item.sample) {
            let source = if self.hits.iter().all(|hit| hit.item.sample) {
                "Sample data"
            } else {
                "Includes sample data"
            };
            headline
                .map(|line| format!("{source} · {line}"))
                .filter(fits)
                .or_else(|| Some(source.to_owned()))
        } else {
            headline
        };
        // What was named stays beside it: "AkashOS can't print yet", and the floor plan.
        let offers = match self.gap {
            _ if self.deletes() => self.deletions(query),
            Some(Gap::Cannot(what)) => vec![not_possible(what, WhyNot::Yet)],
            _ => self.opened(query).into_iter().collect(),
        };
        let mut hits = self.best_hits();
        // The nearest things, when a word fits none of them, are no match for the words.
        if matches!(&self.gap, Some(gap) if !matches!(gap, Gap::Cannot(_))) {
            hits.iter_mut().for_each(|hit| hit.score = 0.0);
        }
        Glance {
            seq,
            offers,
            headline,
            detail: said.detail.filter(|line| self.plain(line, 4 * MAX_TITLE)),
            hits,
            suggestions,
            took_us: 0,
        }
    }

    /// "Open the note about packing", if that is one thing and every word is about it.
    fn opened(&self, query: &str) -> Option<Offer> {
        let [group] = self.groups.as_slice() else {
            return None;
        };
        let [only] = group.items.as_slice() else {
            return None;
        };
        let known = |part: &Part| self.world.uses(*only, &part.echoes) > 0.5;
        let mut topics = self
            .intent
            .clauses
            .iter()
            .flat_map(|clause| clause.topics());
        if self.gap.is_some() || self.guess || !opens(query) || !topics.all(known) {
            return None;
        }
        let item = self.item(*only);
        let effect = match &item.body {
            ItemBody::Email(mail) => format!("Email from {}.", spoken(&mail.from.name)),
            ItemBody::Note(_) => "A note.".into(),
            ItemBody::Todo(_) if item.sample => "A sample task.".into(),
            ItemBody::Todo(_) => "A task.".into(),
            ItemBody::Event(_) => "In your calendar.".into(),
            ItemBody::Media(_) => "A photo.".into(),
            ItemBody::File(_) => "A document.".into(),
            ItemBody::Metric(_) => "Numbers.".into(),
        };
        // A title can come from anyone, and nobody should be led to an address by it.
        self.plain(&item.title, 2 * MAX_TITLE).then(|| Offer {
            label: format!("Open {}", quoted(&item.title)),
            effect,
            way_back: true,
            deed: Deed::ShowItem {
                id: item.id.clone(),
            },
        })
    }

    /// The first of each kind before the second of any.
    fn best_hits(&self) -> Vec<Hit> {
        let mut hits = vec![];
        let most = self.groups.iter().map(|g| g.items.len()).max().unwrap_or(0);
        let mixed = matches!(
            self.intent.scope,
            Scope::Briefing | Scope::Missed | Scope::Overview
        );
        if !mixed {
            return self.hits.iter().take(HITS).cloned().collect();
        }
        for rank in 0..most {
            for group in &self.groups {
                if let Some(&i) = group.items.get(rank)
                    && let Some(hit) = self.hits.iter().find(|h| h.item.id == self.item(i).id)
                    && hits.len() < HITS
                {
                    hits.push(hit.clone());
                }
            }
        }
        hits
    }
}

/// What a request in progress is about, or `None` when it is too early to say.
fn guess(world: &Arc<World>, query: &str, day: Day, recent: Option<&Recent>) -> Option<Answer> {
    let read = |request: &str| Answer::read(world, request, day, recent);
    let query = query.trim_start();
    let last = query
        .trim_end_matches(|c: char| c.is_alphanumeric() || c == '\'')
        .len();
    let (head, last) = query.split_at(last);
    if last.is_empty() || identifiers(query).next().is_some() {
        // The last word is finished, so all of them speak for themselves.
        return Some(read(query)).filter(says_something);
    }
    let word = last.to_lowercase();
    // "Theo's" is Theo, even while the s is still missing.
    let word = word
        .split_once('\'')
        .map_or(word.as_str(), |(owner, _)| owner);
    let letters = word.chars().count();
    let alone = head.trim().is_empty();
    // "wh" is on its way to a question. What needs attention is a fine answer until then.
    if alone && OPENERS.iter().any(|w| w.starts_with(word)) {
        return None;
    }
    let fits = |found: &Answer| !found.hits.is_empty() && found.gap.is_none();
    let told = |found: &Answer| matches!(found.gap, Some(Gap::Cannot(_)));
    let naming = head.split_whitespace().next_back();
    let naming = naming.is_some_and(|w| NAMING.contains(&w.to_lowercase().as_str()));
    let known = match letters {
        _ if word.starts_with(|c: char| c.is_ascii_digit()) || is_app(word) => true,
        1 => false,
        2 => lexicon().writes(word) || world.person(&Word::new(word)).is_some(),
        _ => lexicon().writes(word) || world.writes(word),
    };
    let growing = !known && (lexicon().starts(word) || world.begins(word));
    // A slip is finished once it is as long as the word it was meant to be.
    let known = known
        || letters > 3
            && !growing
            && world.correct(word).is_some_and(|meant| {
                meant.len() <= word.len() || meant.chars().next_back() == word.chars().next_back()
            });
    // In the middle of a sentence "man" is on its way to "many".
    let wait = !alone && may_be_small(word, naming) && !world.labelled(&stem(word));
    let whole = (known && (!wait || lexicon().exact(word).is_some())).then(|| read(query));
    if whole
        .as_ref()
        .is_some_and(|found| fits(found) || told(found))
    {
        return whole;
    }
    // It is a whole word, so whoever presses Enter now gets just this. Something else must not
    // stand here until then.
    let stays = !growing && !lexicon().slipping(word) && !world.slipping(word);
    if !wait
        && letters > 2
        && (known || letters > 3 && stays)
        && (world.writes(word) || !world.begins(word))
    {
        return Some(whole.unwrap_or_else(|| read(query)));
    }
    let before = (!alone).then(|| read(head)).filter(says_something);
    if !known && let Some(object) = object_begun(word) {
        let meant = read(&format!("{head}{object}"));
        if told(&meant) {
            return Some(meant);
        }
    }
    // "Print the fl": it is an instruction already. Only what it is about is still open.
    if before.as_ref().is_some_and(told) {
        let likely = completions(world, word, naming).into_iter().take(6);
        let mut named = likely.map(|(candidate, _)| read(&format!("{head}{candidate}")));
        let named = named.find(|found| told(found) && !found.hits.is_empty());
        return named.or(before);
    }
    // One letter more is worth waiting for, unless a name or a day has to come next.
    let enough = if alone || naming { 2 } else { 3 };
    if letters >= enough && !wait {
        let likely = completions(world, word, naming).into_iter().take(6);
        let found = likely.map(|(candidate, _)| read(&format!("{head}{candidate}")));
        // "Open the termi" can only become one thing.
        let sure = |(at, found): &(usize, Answer)| *at == 0 && letters > 3 && told(found);
        let found = found.enumerate().find(|it| fits(&it.1) || sure(it));
        if let Some((_, found)) = found {
            return Some(found);
        }
        // It is a word, or can no longer become one that is known. Then say what is wrong.
        let growing = growing || !known && (lexicon().slipping(word) || world.slipping(word));
        // "The 5th" is all there.
        let date =
            word.starts_with(|c: char| c.is_ascii_digit()) && !word.ends_with(char::is_numeric);
        if (letters > 3 || date) && !growing {
            let whole = whole.unwrap_or_else(|| read(query));
            let better = before.is_none() || !whole.hits.is_empty() || whole.ruled_out();
            if better && says_something(&whole) {
                return Some(whole);
            }
        }
    }
    before
}

/// Whether there is an answer, or at least a reason for not having one.
fn says_something(found: &Answer) -> bool {
    !found.hits.is_empty()
        || matches!(found.gap, Some(Gap::Unanswered | Gap::Cannot(_)))
        || found
            .intent
            .clauses
            .iter()
            .any(|c| c.anchored() || c.when().is_some() || c.states().next().is_some())
}

/// What a word in progress could become, the likeliest first.
fn completions(world: &World, typed: &str, naming: bool) -> Vec<(String, f32)> {
    let mut found = world.completions(typed);
    if naming {
        for (_, worth) in found.iter_mut().filter(|(_, worth)| *worth > 0.9) {
            *worth = 1.0;
        }
    }
    for (word, senses) in lexicon().words() {
        if word.starts_with(typed) {
            let worth = senses.iter().map(useful).fold(0.0, f32::max);
            // People ask for photos more often than for one photo.
            let kind = senses.iter().any(|s| matches!(s, Sense::Kind(_)));
            let one =
                kind && !word.ends_with('s') && !matches!(word, "mail" | "inbox" | "calendar");
            found.push((word.to_owned() + if one { "s" } else { "" }, worth));
        }
    }
    // "Growi" is as good as "grow".
    if let Some(base) = lexicon().base(typed) {
        found.push((base, 0.45));
    }
    for day in lexicon().days().filter(|day| day.starts_with(typed)) {
        let worth = match day {
            "today" | "tomorrow" => 0.99,
            "week" | "month" => 0.98,
            "yesterday" | "weekend" => 0.95,
            _ if naming => 0.94,
            _ => 0.5,
        };
        found.push((day.to_owned(), worth));
    }
    found.retain(|(word, worth)| *worth > 0.0 && word != typed);
    found.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    found.dedup_by(|a, b| a.0 == b.0);
    found
}

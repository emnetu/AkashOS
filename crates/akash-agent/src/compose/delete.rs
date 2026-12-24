//! "Delete the note about packing": one thing goes into the bin, and comes back from there.
//!
//! Still nobody should lose one thing when they meant another. So it is offered only for what
//! every word fits, and when that is more than a few things, they are shown instead.

use akash_proto::{Deed, HISTORY_DAYS, ItemBody, ItemKind, Offer, WhyNot};

use crate::{
    gather::{Answer, Gap},
    intent::{Count, Intent, Need, deeds::DELETE, words},
    offer::not_possible,
};

use super::text::{quoted, spoken};
use akash_cards::MAX_TITLE;

/// Nobody reads more than this while writing.
const FEW: usize = 3;

impl Answer {
    /// Whether somebody wants something deleted.
    pub(super) fn deletes(&self) -> bool {
        let deed = self.intent.deed.as_ref();
        deed.is_some_and(|deed| deed.what == DELETE)
    }

    /// A line for each thing that this can mean.
    pub(super) fn deletions(&self, query: &str) -> Vec<Offer> {
        // Half a word was read as what it could become, and nobody loses a thing by that.
        if self.request.trim() != query.trim() {
            return vec![];
        }
        if matches!(self.gap, Some(Gap::Cannot(_))) {
            return vec![not_possible(DELETE, WhyNot::Yet)];
        }
        if self.groups.is_empty() {
            return vec![];
        }
        let fitting = match self.titled(query) {
            titled if !titled.is_empty() => titled,
            _ => self.fitting(),
        };
        // An address in a title leads nobody anywhere.
        let shown = |i: &usize| self.plain(&self.item(*i).title, 2 * MAX_TITLE);
        if !(1..=FEW).contains(&fitting.len()) || !fitting.iter().all(shown) {
            let request = self.object();
            return vec![Offer {
                label: "Show what this could mean".into(),
                effect: "Then delete the one you mean.".into(),
                way_back: true,
                deed: Deed::Ask { request },
            }];
        }
        fitting.into_iter().map(|i| self.deletion(i)).collect()
    }

    fn deletion(&self, i: usize) -> Offer {
        let item = self.item(i);
        let what = match &item.body {
            // Anybody can write under any name.
            ItemBody::Email(mail) => match &mail.from.address {
                Some(address) => format!("Message from {}, {address}", spoken(&mail.from.name)),
                None => format!("Message from {}", spoken(&mail.from.name)),
            },
            ItemBody::Note(_) => "Note".into(),
            ItemBody::Todo(_) if item.sample => "Sample task".into(),
            ItemBody::Todo(_) => "Task".into(),
            ItemBody::Event(_) => "In your calendar".into(),
            ItemBody::Media(_) => "Picture".into(),
            ItemBody::File(_) | ItemBody::Metric(_) => "Document".into(),
        };
        Offer {
            label: format!("Delete {}", quoted(&item.title)),
            effect: format!("{what}. You can put it back for {HISTORY_DAYS} days."),
            way_back: true,
            deed: Deed::Delete {
                id: item.id.clone(),
            },
        }
    }

    /// What it should be done to, in the person's words.
    fn object(&self) -> String {
        let deed = self.intent.deed.as_ref();
        let words = deed.and_then(|deed| deed.objects.first());
        let words = words.into_iter().flatten().map(|word| word.text.as_str());
        words.collect::<Vec<_>>().join(" ")
    }

    /// The things whose whole title was said at the end: "delete my note Packing for Tokyo".
    fn titled(&self, query: &str) -> Vec<usize> {
        let text = |text: &str| -> Vec<String> {
            let words = words::read(text).into_iter();
            words.map(|word| word.text).collect()
        };
        let said = text(query);
        let all = 0..self.world.items.len();
        all.filter(|i| {
            let title = text(&self.item(*i).title);
            can(self.item(*i).kind()) && title.len() > 1 && said.ends_with(&title)
        })
        .collect()
    }

    /// Everything that all of the words are about. A kind that was said has to be it.
    fn fitting(&self) -> Vec<usize> {
        let Some(deed) = &self.intent.deed else {
            return vec![];
        };
        let Some(object) = deed.objects.first() else {
            return vec![];
        };
        let asked = Intent::of(object, &self.world, self.day);
        let parts = || asked.clauses.iter().flat_map(|clause| &clause.parts);
        let kinds: Vec<ItemKind> = asked.clauses.iter().flat_map(|c| c.kinds()).collect();
        let many = asked.clauses.iter().any(|c| c.count == Count::Many);
        let topics = || asked.clauses.iter().flat_map(|clause| clause.topics());
        if topics().next().is_none() {
            return vec![];
        }
        let fits = |i: &usize| {
            let kind = self.item(*i).kind();
            let is = kinds.is_empty() || kinds.contains(&kind);
            let about = topics().all(|part| self.world.uses(*i, &part.echoes) > 0.5);
            let theirs = parts().all(|part| match part.need {
                Need::Who(who, tie) => self.world.tied(*i, who, tie) > 0.5,
                _ => true,
            });
            is && can(kind) && about && theirs
        };
        let all: Vec<usize> = (0..self.world.items.len()).filter(fits).collect();
        // "Kenji's mail about the headcount" is one letter, if there is only one.
        if many && all.len() > 1 { vec![] } else { all }
    }
}

/// Numbers are measured, and nobody deletes them.
fn can(kind: ItemKind) -> bool {
    kind != ItemKind::Metric
}

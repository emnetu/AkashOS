//! Holds every item against every part of a clause, and keeps the ones that explain it.
//!
//! A kind, a state, a time or a person has to fit. Every subject is a constraint too:
//! once something fits all of them, things that miss one are out. Search by meaning adds
//! to that, and has the last word on whether an unknown word is worth guessing about.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};

use akash_proto::{Importance, Item, ItemBody, ItemKind, Unit};

use super::{
    Gap,
    facts::{Given, Quantity, names_a_quantity},
    world::{Tie, World},
};
use crate::intent::{
    Asks, Clause, Count, Day, Intent, Need, Order, Part, Shape, State, When,
    words::{self, stem},
};

type Near = HashMap<usize, f32>;
/// Items, and what is not quite right about them, or why there are none.
type Picked = Result<(Vec<usize>, Option<Gap>), Gap>;

pub(crate) struct Finder<'a> {
    pub world: &'a World,
    pub day: Day,
    /// "What did", "was there": plans are looked for behind us too.
    pub past: bool,
    /// What search by meaning said, by what it was asked.
    near: RefCell<HashMap<(String, Vec<ItemKind>), Near>>,
}

/// How well one item answers one clause.
#[derive(Debug, Clone)]
struct Fit {
    item: usize,
    /// How well it says each subject, in so many words.
    each: Vec<f32>,
    /// Those together, weighed, and what meaning adds.
    topic: f32,
    /// How well it gives the quantity asked for.
    gives: f32,
    /// What only breaks ties.
    edge: f32,
    /// How far its name had to stand in: "Brand notes" is a file, not a note.
    loose: u8,
}

/// Below this, a kind, state, time or person does not fit.
const FITS: f32 = 0.6;
/// From here, a word is found in an item, if only through another word like it.
const FOUND: f32 = 0.35;
/// From here, what search by meaning found is worth trusting on its own.
const MEANT: f32 = 0.35;
/// How well meaning stands in for a word that is not there.
const STANDS_IN: f32 = 0.7;

/// Question words that insist on a kind, as "when" does on an event.
const INSISTS: f32 = 1.5;

/// "The thread about the photos" is more than one message.
fn threaded(part: &Part) -> bool {
    !part.not && matches!(part.said.as_str(), "thread" | "exchange")
}

fn most(fits: &[Fit]) -> f32 {
    fits.iter().map(|f| f.topic).fold(0.0, f32::max)
}

impl<'a> Finder<'a> {
    pub fn new(world: &'a World, day: Day, past: bool) -> Self {
        Self {
            world,
            day,
            past,
            near: RefCell::default(),
        }
    }
}

impl Finder<'_> {
    pub fn item(&self, i: usize) -> &Item {
        &self.world.items[i]
    }

    fn all(&self) -> std::ops::Range<usize> {
        0..self.world.items.len()
    }

    /// How well a part fits an item, from 0 to 1.
    pub fn explains(&self, part: &Part, i: usize) -> f32 {
        let item = self.item(i);
        // A word for a kind, a state or a day can also be part of a name: "brand notes",
        // "the Kamakura weekend".
        let named = || 0.9 * self.world.uses(i, &part.echoes);
        match &part.need {
            Need::Topic => self.world.uses(i, &part.echoes),
            Need::Kind(kind) if item.kind() == *kind => 1.0,
            // "The message about the pictures" may call them photos.
            Need::Kind(ItemKind::Media) => {
                let photos = ["photo", "imag", "pictur", "shot"].map(|w| (w.to_owned(), 0.95));
                named().max(0.9 * self.world.uses(i, &photos))
            }
            Need::Kind(_) => named(),
            Need::State(state) => match self.holds(*state, item) {
                Some(true) => 1.0,
                Some(false) => 0.0,
                None => named(),
            },
            Need::When(when) if self.within(when, item) => 1.0,
            Need::When(_) => named(),
            Need::Who(who, tie) => match (&item.body, tie) {
                // Mail that mentions someone, or went to them, is not from them.
                (ItemBody::Email(_), Tie::Any) if self.world.by(i) != Some(*who) => 0.0,
                _ => self.world.tied(i, *who, *tie),
            },
        }
    }

    /// Whether a part fits an item only because its name happens to use the word.
    fn only_named(&self, part: &Part, i: usize) -> bool {
        match &part.need {
            Need::Kind(kind) => *kind != self.item(i).kind(),
            Need::When(when) => !self.within(when, self.item(i)),
            Need::State(state) => self.holds(*state, self.item(i)).is_none(),
            _ => false,
        }
    }

    /// `None` when an item of this kind has no such state.
    fn holds(&self, state: State, item: &Item) -> Option<bool> {
        let late = |ms: i64| ms < self.day.now;
        Some(match (state, &item.body) {
            (State::Reply, ItemBody::Email(m)) => m.needs_reply,
            (State::Unread, ItemBody::Email(m)) => m.unread,
            (State::Important, ItemBody::Email(m)) => m.importance == Importance::High,
            (State::Important, ItemBody::Todo(t)) => t.priority == Importance::High,
            (State::Minor, ItemBody::Email(m)) => m.importance == Importance::Low,
            (State::Minor, ItemBody::Todo(t)) => t.priority == Importance::Low,
            (State::Overdue, ItemBody::Todo(t)) => !t.done && t.due_ms.is_some_and(late),
            (State::Due, ItemBody::Todo(t)) => !t.done && t.due_ms.is_some(),
            (State::Done, ItemBody::Todo(t)) => t.done,
            (State::Open, ItemBody::Todo(t)) => !t.done,
            _ => return None,
        })
    }

    pub fn within(&self, when: &When, item: &Item) -> bool {
        let day = self.day;
        let planned = match &item.body {
            ItemBody::Todo(t) if !t.done => t.due_ms,
            ItemBody::Event(e) => Some(e.start_ms),
            _ => None,
        };
        if let (Some((after, edge)), Some(at), false) = (when.edge, planned, self.past) {
            return if after {
                at >= edge
            } else {
                at < edge && day.distance(at) >= 0
            };
        }
        let at = |ms: i64| day.distance(ms);
        let minutes = |ms: i64| Some((day.minute(ms), day.minute(ms)));
        match &item.body {
            ItemBody::Metric(_) => when.window.is_some(),
            ItemBody::Email(m) => when.holds(at(m.sent_ms), minutes(m.sent_ms), false),
            ItemBody::Todo(t) if t.done => when.holds(at(item.updated_ms), None, false),
            ItemBody::Todo(t) => t
                .due_ms
                .is_some_and(|ms| when.holds(at(ms), minutes(ms), !self.past)),
            ItemBody::Event(e) => {
                let span = (day.minute(e.start_ms), day.minute(e.end_ms - 1));
                when.holds(at(e.start_ms), Some(span), !self.past)
            }
            _ => when.holds(at(item.updated_ms), minutes(item.updated_ms), false),
        }
    }

    /// Finished tasks and past events: there if asked for, out of the way otherwise.
    pub fn stale(&self, i: usize) -> bool {
        match &self.item(i).body {
            ItemBody::Todo(t) => t.done,
            ItemBody::Event(e) => e.end_ms <= self.day.now,
            _ => false,
        }
    }

    fn fit(&self, clause: &Clause, i: usize, said: &HashSet<String>) -> Option<Fit> {
        let mut fit = Fit {
            item: i,
            each: vec![],
            topic: 0.0,
            gives: 0.0,
            edge: 0.0,
            loose: 0,
        };
        let mut unwanted: Option<(f32, f32)> = None;
        for part in &clause.parts {
            let sure = self.explains(part, i);
            if part.not {
                let (got, all) = unwanted.unwrap_or_default();
                unwanted = Some((got + sure * part.gain, all + part.gain));
            } else if part.need != Need::Topic {
                if sure < FITS {
                    return None;
                }
                if self.only_named(part, i) {
                    let kind = matches!(part.need, Need::Kind(_));
                    fit.loose += if kind { 2 } else { 1 };
                }
            } else if part.weighs() {
                fit.each.push(sure);
                fit.topic += part.gain * sure;
            } else {
                fit.edge += part.gain * sure;
            }
        }
        if unwanted.is_some_and(|(got, all)| got >= FITS * all) {
            return None;
        }
        fit.edge += 0.2 * self.world.named(i, said);
        if clause.asks(Asks::Who) {
            // Several people make a list.
            fit.edge += 0.15 * self.world.uses(i, &[("list".into(), 1.0)]);
        }
        // Of all their letters, a request is one that wants something.
        let request = |p: &Part| matches!(p.said.as_str(), "request" | "enquiry" | "inquiry");
        if matches!(&self.item(i).body, ItemBody::Email(m) if m.needs_reply)
            && clause.parts.iter().any(request)
        {
            fit.edge += 0.25;
        }
        fit.edge -= match self.item(i).kind() {
            // A message about the contract is not the contract.
            ItemKind::Email => 0.1,
            // A photo is rarely the answer to a question.
            ItemKind::Media if !clause.asks.is_empty() => 0.2,
            _ => 0.0,
        };
        Some(fit)
    }

    /// What search by meaning makes of a clause.
    fn near(&self, clause: &Clause) -> Near {
        let words: Vec<&str> = clause
            .parts
            .iter()
            .filter(|p| !p.not && !p.said.is_empty())
            .map(|p| p.said.as_str())
            .collect();
        let key = (words.join(" "), clause.kinds().collect::<Vec<_>>());
        let mut known = self.near.borrow_mut();
        let near = known.entry(key.clone()).or_insert_with(|| {
            let near = self.world.near(&key.0, &key.1);
            // Words that are too small to search for match everything.
            let least = near.values().copied().fold(1.0, f32::min);
            if near.len() > 3 && least > 0.99 {
                Near::new()
            } else {
                near
            }
        });
        near.clone()
    }

    /// The items for one clause, best first, and what is not quite right about them.
    /// The one thing that search by meaning is fairly sure of, for a request that nothing
    /// here explains in so many words.
    pub fn closest_to(&self, clause: &Clause) -> Option<usize> {
        const SURE: f32 = 0.45;
        let holds = |i: usize| {
            clause.parts.iter().all(|p| match p.need {
                Need::Topic => !p.must,
                _ => p.not || self.explains(p, i) >= FITS,
            })
        };
        let near = self
            .near(clause)
            .into_iter()
            .filter(|(i, sure)| *sure >= SURE && holds(*i));
        let best = near.max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
        best.map(|(i, _)| i)
            .filter(|&i| self.item(i).kind() != ItemKind::Metric)
    }

    pub fn pick(&self, clause: &Clause, intent: &Intent) -> Picked {
        self.pick_and_read(clause, intent).0
    }

    /// The same, with the clause as it was read to find them.
    pub fn pick_and_read(&self, clause: &Clause, intent: &Intent) -> (Picked, Clause) {
        let found = self.pick_as(clause, intent);
        // "How many lamps are finished" is not about finished tasks. When a state finds
        // nothing, it may have been a word like any other.
        // "How many books are due" is not answered by a task about them.
        let silent = |clause: &Clause, found: &Picked| {
            let Some(quantity) = self.quantity(clause, intent) else {
                return false;
            };
            let gives = |i: &usize| {
                let number = self.item(*i).kind() == ItemKind::Metric;
                number || self.gives(clause, &quantity, *i) > 0.0
            };
            !found
                .as_ref()
                .is_ok_and(|(items, _)| items.iter().any(gives))
        };
        if (found.is_err() || silent(clause, &found))
            && let Some(plain) = clause.stateless()
        {
            let second = self.pick_as(&plain, intent);
            let better = found.is_err() || !silent(&plain, &second);
            if matches!(second, Ok((_, None))) && better {
                return (second, plain);
            }
        }
        // "What does Dad need instead of gloves": it need not be a letter from him.
        if found.is_err()
            && let Some(wider) = clause.unassumed()
        {
            let second = self.pick_as(&wider, intent);
            if matches!(second, Ok((_, None))) {
                return (second, wider);
            }
        }
        // "The photo proof at the printer" is no photo. The word may only describe it.
        let kinds: Vec<ItemKind> = clause.kinds().collect();
        let real = |i: &usize| kinds.contains(&self.item(*i).kind());
        let real = matches!(&found, Ok((items, _)) if items.first().is_some_and(real));
        if !real && !kinds.is_empty() && clause.topics().count() > 1 {
            let plain = clause.described();
            let second = self.pick_as(&plain, intent);
            let known = |i: &usize| clause.topics().all(|p| self.explains(p, *i) >= FITS);
            if matches!(&second, Ok((items, None)) if items.first().is_some_and(known)) {
                return (second, plain);
            }
        }
        // "How tall is the lamp" is not answered by a call that has to do with lamps.
        let about = |i: &usize| {
            let known = |p: &Part| {
                let mut echoes = p.echoes.iter();
                let everywhere = echoes.any(|(w, _)| self.world.everywhere(w));
                self.explains(p, *i) >= if everywhere { 0.85 } else { FITS }
            };
            let measure = |p: &Part| names_a_quantity(&p.said);
            clause.topics().all(|p| measure(p) || known(p)) && clause.topics().any(known)
        };
        if silent(clause, &found)
            && let Ok((items, _)) = &found
            && !items.iter().any(about)
        {
            return (Err(Gap::Unknown), clause.clone());
        }
        (found, clause.clone())
    }

    /// Two numbers in one question: "do more visits mean more preorders". `None` when one
    /// number goes by all of that.
    pub fn apart(&self, clause: &Clause) -> Option<Vec<usize>> {
        let said: HashSet<String> = clause.stems().collect();
        let topics: Vec<&Part> = clause.topics().collect();
        let numbers =
            || (self.world.metrics.iter().copied()).filter(|&i| !self.other_unit(clause, i));
        let counts = |i: usize| topics.iter().any(|p| self.world.counts(i, &p.echoes));
        let compared = clause.shape == Some(Shape::Compare);
        let one = |i: usize| self.world.named(i, &said) > 0.99 && counts(i);
        if clause.kinds().any(|k| k != ItemKind::Metric) || !compared && numbers().any(one) {
            return None;
        }
        let mut found = vec![];
        for part in topics {
            let least = if compared { 0.5 } else { 0.75 };
            let exact: Vec<(String, f32)> = (part.echoes.iter())
                .filter(|(_, sure)| *sure > least)
                .cloned()
                .collect();
            if let Some(i) = numbers().find(|&i| self.world.counts(i, &exact))
                && !found.contains(&i)
            {
                found.push(i);
            }
        }
        (found.len() > 1).then_some(found)
    }

    fn pick_as(&self, clause: &Clause, intent: &Intent) -> Picked {
        let mut clause = clause.clone();
        // "Where Ines and Noor discuss it": whoever wrote, both are in it.
        let any = |p: &&mut Part| matches!(p.need, Need::Who(_, Tie::Any)) && !p.not;
        if clause.parts.iter_mut().filter(any).count() > 1 {
            for part in clause.parts.iter_mut().filter(any) {
                if let Need::Who(who, _) = part.need {
                    part.need = Need::Who(who, Tie::Among);
                }
            }
        }
        self.lean(&mut clause, intent);
        self.relax(&mut clause, intent);
        let topics: Vec<Part> = clause.topics().cloned().collect();
        if topics.is_empty() {
            let found = self.settle(&clause, self.framed(&clause));
            return if found.is_empty() {
                self.another_time(&clause, intent)
            } else {
                Ok((found, None))
            };
        }
        let unmatched: Vec<&Part> = topics
            .iter()
            .filter(|p| self.world.best(&p.echoes) < FOUND)
            .collect();
        let missing = || Gap::Unmatched(unmatched.iter().map(|p| p.said.clone()).collect());
        if unmatched.iter().any(|p| p.must) {
            return Err(missing());
        }
        // "Order me a pizza" is not about orders, nor "play some music" about a mention of it.
        if intent.command.is_some() {
            let about = |p: &&Part| {
                p.echoes
                    .iter()
                    .any(|(w, sure)| *sure > 0.45 && self.world.titled(w))
            };
            let not: Vec<String> = topics
                .iter()
                .filter(|p| !about(p))
                .map(|p| p.said.clone())
                .collect();
            if !not.is_empty() {
                return Err(Gap::Unmatched(not));
            }
        }
        let near = self.near(&clause);
        let weight = |parts: &[&Part]| parts.iter().map(|p| p.cost).sum::<f32>();
        let all: Vec<&Part> = topics.iter().collect();
        let lost = weight(&unmatched) / weight(&all).max(0.01);
        if lost > 0.49 {
            let meant = near.values().any(|sure| *sure >= MEANT);
            // Half of it is still worth an answer, if something here is called that.
            let known = topics
                .iter()
                .filter(|p| !unmatched.iter().any(|u| u.said == p.said));
            let called = |p: &Part| {
                let mut words = p.echoes.iter();
                words.any(|(w, sure)| *sure > 0.7 && self.world.labelled(w))
            };
            let half = lost < 0.67 && known.clone().next().is_some() && known.clone().all(called);
            if !meant && !half && clause.who().is_none() {
                return Err(missing());
            }
            // Someone's mail is still worth showing when its subject is worded differently.
            if !meant && lost > 0.66 {
                let mut rest = clause.clone();
                rest.parts.retain(|p| p.need != Need::Topic || !p.weighs());
                let (items, _) = self.pick(&rest, intent)?;
                return Ok((items, Some(missing())));
            }
        }
        let found = self.settle(&clause, self.cluster(&clause, intent, &near));
        match found.first() {
            None => self.another_time(&clause, intent),
            Some(first) => {
                let meant = near.get(first).is_some_and(|sure| *sure >= MEANT);
                let doubt = lost > 0.49 && !meant;
                Ok((found, doubt.then(missing)))
            }
        }
    }

    /// Nothing fits. If only the time is in the way, says when there was something.
    fn another_time(&self, clause: &Clause, intent: &Intent) -> Picked {
        // A passing mention of the weather is no answer to "weather tomorrow".
        let titled = clause.topics().all(|p| {
            let sure = |(word, sure): &(String, f32)| *sure > 0.75 && self.world.labelled(word);
            p.echoes.iter().any(sure)
        });
        let named = clause.topics().next().is_some() && titled || clause.who().is_some();
        if clause.when().is_some() && named {
            let mut any_time = clause.clone();
            any_time.parts.retain(|p| !matches!(p.need, Need::When(_)));
            any_time.count = Count::One;
            any_time.order = Some(Order::Newest);
            let (items, _) = self.pick(&any_time, intent)?;
            return Ok((items, Some(Gap::OtherTime)));
        }
        let topics: Vec<String> = clause.topics().map(|p| p.said.clone()).collect();
        Err(if topics.is_empty() {
            Gap::Nothing
        } else {
            Gap::Unmatched(topics)
        })
    }

    /// Question words say which kinds are likely, on top of what the verbs said.
    fn lean(&self, clause: &mut Clause, intent: &Intent) {
        // "What time do I need to be there" is about being there, not about a task.
        if clause.asks(Asks::When) || clause.asks(Asks::Where) {
            for (_, weight) in &mut clause.leans {
                *weight = weight.min(INSISTS);
            }
        }
        if clause.asks(Asks::Contact) {
            clause.leans = vec![(ItemKind::Email, INSISTS)];
        }
        let mut add = |kind: ItemKind| clause.leans.push((kind, INSISTS));
        for ask in clause.asks.clone() {
            match ask {
                Asks::When | Asks::HowLong | Asks::Until | Asks::Where | Asks::Free => {
                    add(ItemKind::Event);
                }
                Asks::HowBig => {
                    add(ItemKind::Metric);
                    add(ItemKind::File);
                }
                Asks::HowMany
                | Asks::HowMuch
                | Asks::Average
                | Asks::Total
                | Asks::Goal
                | Asks::Trend
                | Asks::Doing => add(ItemKind::Metric),
                _ => {}
            }
        }
        let extreme = matches!(clause.order, Some(Order::Highest | Order::Lowest));
        // "What share of visitors", "the percentage who order"
        let share = |p: &Part| Given::asked(&p.said) == Some(Given::Share);
        let extreme = extreme || clause.parts.iter().any(share);
        if intent.shape.is_some() || intent.bound.is_some() || extreme {
            add(ItemKind::Metric);
        }
        // "Preorders" means the number before it means anything that mentions them, unless
        // the question is who.
        let head = |i: usize| clause.topics().any(|p| self.world.counts(i, &p.echoes));
        let counted = self.world.metrics.iter().copied().any(head);
        if counted {
            // "What do the last 90 days of revenue look like" is after a graph.
            clause.leans.retain(|(kind, _)| *kind != ItemKind::Media);
        }
        if counted && !clause.asks(Asks::Who) && !clause.asks(Asks::Where) {
            clause.leans.push((ItemKind::Metric, 0.9));
        }
    }

    /// Lets go of words that turn out not to be constraints.
    fn relax(&self, clause: &mut Clause, intent: &Intent) {
        let subject = |p: &Part| !names_a_quantity(&p.said);
        let measuring = self.quantity(clause, intent).is_some()
            && (clause.topics().any(subject) || clause.who().is_some());
        // "Anything planned for the weekend": the time says it all, unless something then
        // really is called a plan.
        let framed: Vec<usize> = self
            .all()
            .filter(|&i| {
                let mut frame = clause.parts.iter().filter(|p| p.need != Need::Topic);
                frame.all(|p| p.not || self.explains(p, i) >= FITS && !self.only_named(p, i))
            })
            .collect();
        // "How many lamps have we sold" is about the number sold, whatever was sold.
        let amounts = [
            Asks::HowMany,
            Asks::HowMuch,
            Asks::Average,
            Asks::Total,
            Asks::Trend,
            Asks::Goal,
            Asks::Doing,
        ];
        let counting = clause.kinds().next().is_none() && amounts.iter().any(|a| clause.asks(*a));
        let tracked: Vec<usize> = (self.world.metrics.iter().copied())
            .filter(|&i| counting && clause.topics().any(|p| self.world.counts(i, &p.echoes)))
            .collect();
        let explained = |p: &Part, among: &[usize], least: f32| {
            let uses = |&i: &usize| self.world.uses(i, &p.echoes) >= least;
            among.iter().any(uses)
        };
        // "How much money did preorders bring in" is about the money, not how many there were.
        // What Priya thinks of the numbers is not in the numbers.
        let theirs = |i: usize| {
            let who = |p: &Part| !matches!(p.need, Need::Who(..)) || self.explains(p, i) >= FITS;
            clause.parts.iter().all(who)
        };
        let given = |&i: &usize| !self.other_unit(clause, i) && theirs(i);
        let tracked: Vec<usize> = tracked.into_iter().filter(given).collect();
        // "How much money is in the reserve" is about the reserve.
        let by = |p: &&Part| tracked.iter().any(|&i| self.world.counts(i, &p.echoes));

        let other = |p: &Part| {
            !names_a_quantity(&p.said)
                && !explained(p, &tracked, FOUND)
                && self.world.best(&p.echoes) >= 0.6
        };
        let loosely = clause
            .topics()
            .filter(by)
            .all(|p| names_a_quantity(&p.said));
        let elsewhere = loosely && clause.topics().any(other);
        let tracked = if elsewhere { vec![] } else { tracked };
        if !tracked.is_empty() {
            clause.parts.push(Part::kind(ItemKind::Metric));
        }
        let stated = clause.states().next().is_some();
        // "When do Noor and I meet": the word already said that it is an event, so only events
        // count as having it.
        let hinted: Vec<ItemKind> = clause.leans.iter().map(|(kind, _)| *kind).collect();
        let likely: Vec<usize> = (framed.iter().copied())
            .filter(|&i| hinted.contains(&self.item(i).kind()))
            .collect();
        for part in &mut clause.parts {
            let framed = if part.spare && part.doing && !likely.is_empty() {
                &likely
            } else {
                &framed
            };
            // "How much does Ines charge" may be answered by a bill.
            let named = measuring && names_a_quantity(&part.said);
            // "Who is still owed a response": the state says it, and the verb adds nothing.
            let stated = part.doing && stated && part.echoes.first().is_none_or(|(_, s)| *s < 0.9);
            // What was done to it can be put in many ways. Another word for it in passing is
            // no reason to insist: mail that "arrived" need not say that anything lands.
            let least = if part.doing { 0.45 } else { 0.4 };
            let loose = (part.spare || part.doing || named) && !explained(part, framed, least);
            let loose = loose || stated;
            let aside = !tracked.is_empty() && !part.must && !explained(part, &tracked, FOUND);
            if part.need == Need::Topic && (loose || aside) {
                part.cost = 0.0;
            }
        }
    }

    /// Whether nothing here says this word, and it does more than name the quantity.
    fn unheard(&self, part: &Part) -> bool {
        !names_a_quantity(&part.said) && self.world.best(&part.echoes) < FOUND
    }

    /// Whether this is a number, but not in what was asked for: a count, when the question is
    /// how much money.
    fn other_unit(&self, clause: &Clause, i: usize) -> bool {
        let ItemBody::Metric(metric) = &self.item(i).body else {
            return false;
        };
        let mut asked = clause.parts.iter().filter(|p| !p.not);
        let asked = asked.find_map(|p| Given::asked(&p.said));
        asked.is_some_and(|given| !given.fits(&metric.unit))
    }

    /// The items a clause without a subject is about.
    fn framed(&self, clause: &Clause) -> Vec<Fit> {
        let none = HashSet::new();
        let fits = self.all().filter_map(|i| self.fit(clause, i, &none));
        let mut fits = self.closest(clause, fits.collect());
        let timed = clause.when().is_some() || clause.states().any(|s| s == State::Done);
        if !timed || clause.asks(Asks::Free) {
            fits.retain(|f| !self.stale(f.item));
        }
        // "My errands" are the tasks that are called that, if some are.
        let called = |f: &Fit| {
            let mut kinds = clause
                .parts
                .iter()
                .filter(|p| matches!(p.need, Need::Kind(_)));
            let exact = |(word, sure): &&(String, f32)| {
                *sure > 0.99 && self.world.uses(f.item, &[(word.clone(), 1.0)]) >= 0.8
            };
            kinds.any(|p| !p.not && p.echoes.iter().any(|echo| exact(&echo)))
        };
        let tasks = clause.kinds().all(|k| k == ItemKind::Todo);
        if tasks && fits.iter().any(called) {
            fits.retain(called);
        }
        self.leaning(clause, fits, 0.0)
    }

    /// Everything that explains about as much as the best item does.
    fn cluster(&self, clause: &Clause, intent: &Intent, near: &Near) -> Vec<Fit> {
        let said: HashSet<String> = clause
            .parts
            .iter()
            .filter(|p| !p.not)
            .flat_map(|p| p.echoes.iter().filter(|(_, sure)| *sure > 0.75))
            .map(|(word, _)| word.clone())
            .collect();
        let quantity = self.quantity(clause, intent);
        let price = [("price".to_owned(), 1.0), ("pric".to_owned(), 1.0)];
        let priced =
            |i: usize| quantity == Some(Quantity::Money) && self.world.uses(i, &price) >= 0.8;
        let mut pairs = intent.pairs.clone();
        pairs.retain(|(a, b)| said.contains(a) && said.contains(b));
        let gains: Vec<f32> = clause.topics().map(|p| p.gain).collect();
        let fits = self.all().filter_map(|i| {
            let mut fit = self.fit(clause, i, &said)?;
            let meant = near.get(&i).copied().unwrap_or_default();
            if fit.topic == 0.0 && meant < 0.5 && !priced(i) {
                return None;
            }
            // "How much is a lamp" asks for a price without saying so.
            fit.topic += if priced(i) { 0.3 } else { 0.0 };
            // Meaning only stands in for words that are missing. Two things that both say
            // what was asked for are equally good.
            for (sure, gain) in fit.each.iter().zip(&gains) {
                fit.topic += (STANDS_IN * meant - sure).max(0.0) * gain;
            }
            fit.edge += 0.15 * meant;
            fit.topic += 0.25 * self.world.quotes(i, &pairs).min(2) as f32;
            Some(fit)
        });
        let mut fits = self.closest(clause, fits.collect());
        fits.retain(|f| !self.other_unit(clause, f.item));
        // A number cannot say who, and only some of them are lengths of time.
        let tells = |f: &Fit| match &self.item(f.item).body {
            ItemBody::Metric(_) if clause.asks(Asks::Who) => false,
            ItemBody::Metric(m) if clause.asks(Asks::HowLong) => {
                matches!(m.unit, Unit::Hours | Unit::Minutes)
            }
            ItemBody::Metric(_) => quantity.as_ref().is_none_or(|q| {
                let counts = |p: &Part| self.world.counts(f.item, &p.echoes);
                clause.topics().any(counts) || self.gives(clause, q, f.item) > 0.0
            }),
            _ => true,
        };
        let named = clause.kinds().next().is_some();
        if !named && fits.iter().any(tells) {
            fits.retain(tells);
        }
        // "How many have we sold" is not after an amount of money.
        let money = |f: &Fit| match &self.item(f.item).body {
            ItemBody::Metric(m) => matches!(m.unit, Unit::Currency { .. }),
            _ => false,
        };
        if clause.asks(Asks::HowMany) && !fits.iter().all(money) {
            fits.retain(|f| !money(f));
        }
        // How long or how much is answered by whatever says so.
        let top = most(&fits);
        if let Some(quantity) = &quantity {
            for fit in fits.iter_mut().filter(|f| f.topic >= 0.4 * top) {
                fit.gives = self.gives(clause, quantity, fit.item);
                fit.topic += fit.gives;
            }
        }
        let top = most(&fits);
        let given = |f: &Fit| f.gives > 0.3 && f.topic >= 0.8 * top;
        if fits.iter().any(given) {
            fits.retain(given);
        }
        if !named {
            fits = self.insisting(clause, fits, !intent.yes_no);
        }
        let past = self.past || intent.settled;
        let total = |f: &Fit| {
            let late = self.stale(f.item) && !past;
            let lean = self.leaned(clause, f.item).min(1.0);
            f.topic + f.edge + 0.25 * lean - if late { 0.2 } else { 0.0 }
        };
        let best = fits.iter().max_by(|a, b| total(a).total_cmp(&total(b)));
        let Some(best) = best.cloned() else {
            return vec![];
        };
        // Every subject the best one covers has to be covered.
        let plain = self.plain(clause);
        fits.retain(|f| {
            let mut each = f.each.iter().zip(&best.each).zip(&plain);
            each.all(|((got, best), plain)| *plain || *best < 0.45 || *got >= 0.4 * best)
        });
        let top = most(&fits);
        // Called exactly this.
        let exact = |f: &Fit| self.world.named(f.item, &said) > 0.99 && f.topic >= 0.8 * top;
        if clause.count != Count::Many && fits.iter().any(exact) {
            fits.retain(exact);
        }
        // Numbers sit close together, so be strict: "preorders" is not "preorder revenue".
        let numbers = clause.kinds().any(|k| k == ItemKind::Metric);
        let share = if named && !numbers { 0.72 } else { 0.85 };
        let top = most(&fits);
        fits.retain(|f| f.topic >= share * top);
        if !past && !fits.iter().all(|f| self.stale(f.item)) {
            fits.retain(|f| !self.stale(f.item));
        }
        if named {
            return fits;
        }
        let mut fits = self.leaning(clause, fits, 0.9 * top);
        // Asked for closely, the thing itself comes before mail about it.
        let mail = |f: &Fit| self.item(f.item).kind() == ItemKind::Email;
        let itself = |f: &Fit| match self.item(f.item).kind() {
            ItemKind::Email => false,
            ItemKind::Media => clause.asks.is_empty(),
            _ => f.topic >= 0.9 * top,
        };
        if self.closely(clause) && fits.iter().any(itself) {
            fits.retain(|f| !mail(f));
        }
        let kind = self.item(best.item).kind();
        let timely = matches!(clause.order, Some(Order::Newest | Order::Oldest));
        if clause.count == Count::One
            && !timely
            && fits.iter().any(|f| self.item(f.item).kind() == kind)
        {
            fits.retain(|f| self.item(f.item).kind() == kind);
        }
        // "Which books", "what goes in the bag" ask for things. A task about them is no answer.
        let task = |f: &Fit| self.item(f.item).kind() == ItemKind::Todo;
        let duty = clause
            .leans
            .iter()
            .any(|(k, w)| *k == ItemKind::Todo && *w > 0.9);
        if intent.thing && !duty && !fits.iter().all(task) {
            fits.retain(|f| !task(f));
        }
        // How something is going shows in what is still to do, who is waiting and what it all
        // leads up to.
        if clause.asks(Asks::Doing) || clause.asks(Asks::Goal) {
            let start = |f: &Fit| match &self.item(f.item).body {
                ItemBody::Event(e) if e.start_ms > self.day.now => Some(e.start_ms),
                _ => None,
            };
            let next = fits.iter().filter_map(start).min();
            let moves = |f: &Fit| match &self.item(f.item).body {
                ItemBody::Todo(t) => !t.done,
                ItemBody::Event(_) => next.is_some() && start(f) == next,
                ItemBody::Email(m) => m.needs_reply,
                _ => false,
            };
            if fits.iter().any(moves) {
                fits.retain(moves);
            }
        }
        fits
    }

    /// How surely an item gives a quantity of what the clause is about.
    pub fn gives(&self, clause: &Clause, quantity: &Quantity, i: usize) -> f32 {
        let named = |part: &Part, stem: &str| {
            let mut echoes = part.echoes.iter();
            echoes.any(|(e, sure)| *sure > 0.5 && e == stem)
        };
        let says = |line: &str| {
            let words = words::read(line);
            clause
                .topics()
                .any(|p| words.iter().any(|w| named(p, &w.stem)))
        };
        let bare = clause.topics().next().is_none();
        let gives = quantity.given_by(self.item(i), &|line| bare || says(line));
        if gives == 0.0 {
            return 0.0;
        }
        // "How many people live in Tokyo": whoever is coming to Tokyo is another number.
        let unheard = |p: &Part| p.need == Need::Topic && self.unheard(p);
        if clause.topics().any(unheard) {
            return 0.0;
        }
        // "How long was our checkout broken": the checkout has to be in it, broken or not.
        let counts = |p: &Part| match quantity {
            Quantity::Of(of) => of.iter().any(|(word, sure)| *sure > 0.9 && named(p, word)),
            _ => false,
        };
        let subject = clause.topics().find(|p| {
            let known = self.world.best(&p.echoes) >= FOUND;
            known && !names_a_quantity(&p.said) && !counts(p)
        });
        // "How long do the lamps take" is not about a call that touches on them.
        let called = |part: &Part| {
            let event = matches!(self.item(i).body, ItemBody::Event(_));
            !event || *quantity != Quantity::Time || self.world.heads(i, &part.echoes)
        };
        let about = subject.is_none_or(|part| {
            self.explains(part, i) >= FOUND && called(part)
                // A price list may leave out what everything here is about.
                || gives >= 1.0 && part.echoes.iter().any(|(w, _)| self.world.everywhere(w))
        });
        if about { gives } else { 0.0 }
    }

    /// What sort of quantity is asked for, when it is not one that is tracked or counted.
    pub fn quantity(&self, clause: &Clause, intent: &Intent) -> Option<Quantity> {
        if clause.kinds().next().is_some() {
            return None;
        }
        let amount = [Asks::HowMany, Asks::HowMuch, Asks::HowBig];
        if amount.iter().any(|a| clause.asks(*a)) {
            let said = clause
                .parts
                .iter()
                .filter(|p| p.need == Need::Topic && !p.not);
            let mut measured = said.map(|p| Quantity::measured(&p.said));
            if let Some(quantity) = measured.find_map(|quantity| quantity) {
                return Some(quantity);
            }
        }
        if clause.asks(Asks::HowMany) {
            // "How many guests said yes" may be written down as "96 yes".
            let mut of = intent.counted.clone()?;
            let said = clause
                .parts
                .iter()
                .filter(|p| p.need == Need::Topic && !p.not);
            let said = said.filter(|p| matches!(p.said.as_str(), "yes" | "no" | "maybe"));
            of.extend(said.flat_map(|p| p.echoes.iter().filter(|(_, s)| *s > 0.9).cloned()));
            return Some(Quantity::Of(of));
        }
        if clause.asks(Asks::HowMuch) {
            // "How much paper is on the way"
            let of = intent.counted.clone().map(Quantity::Of);
            return Some(of.unwrap_or(Quantity::Money));
        }
        clause.asks(Asks::HowLong).then_some(Quantity::Time)
    }

    /// A thing of the named kind comes before a thing merely named like it.
    fn closest(&self, clause: &Clause, mut fits: Vec<Fit>) -> Vec<Fit> {
        let least = fits.iter().map(|f| f.loose).min().unwrap_or(0);
        let real: Vec<Fit> = fits.iter().filter(|f| f.loose == least).cloned().collect();
        if real.len() < fits.len() && most(&real) < 0.8 * most(&fits) {
            fits.retain(|f| f.loose > least);
        } else {
            fits = real;
        }
        // The last one is the last that has been, if anything has. The last one on the calendar
        // is still to come.
        let ahead = clause.parts.iter().any(|p| {
            matches!(
                p.said.as_str(),
                "calendar" | "schedule" | "agenda" | "diary"
            )
        }) || clause.when().is_some_and(|w| w.ahead.1 >= 0);
        if clause.order == Some(Order::Newest) && ahead && !self.past {
            fits.retain(|f| match &self.item(f.item).body {
                ItemBody::Event(e) => e.end_ms > self.day.now,
                _ => true,
            });
        } else if clause.order == Some(Order::Newest) {
            let been = |f: &Fit| match &self.item(f.item).body {
                ItemBody::Event(e) => e.start_ms <= self.day.now,
                _ => true,
            };
            if fits.iter().any(been) {
                fits.retain(been);
            }
        }
        // What comes next is not what should have been done already.
        if clause.order == Some(Order::Soonest) {
            fits.retain(|f| match &self.item(f.item).body {
                ItemBody::Todo(t) => t.due_ms.is_some_and(|ms| self.day.distance(ms) >= 0),
                ItemBody::Event(e) => e.start_ms > self.day.now,
                _ => true,
            });
        }
        fits
    }

    /// "When do I fly to Tokyo" wants the flight, even if a letter about flying lamps to
    /// Tokyo says it more literally.
    fn insisting(&self, clause: &Clause, fits: Vec<Fit>, lists: bool) -> Vec<Fit> {
        let subjects = fits.first().map_or(0, |f| f.each.len());
        let reach: Vec<f32> = (0..subjects)
            .map(|n| fits.iter().map(|f| f.each[n]).fold(0.0, f32::max))
            .collect();
        let plain = self.plain(clause);
        let whole = |f: &Fit| {
            let mut each = f.each.iter().zip(&reach).zip(&plain);
            each.all(|((got, reach), plain)| *plain || *reach < 0.45 || *got >= FOUND)
        };
        let strongest = fits
            .iter()
            .filter(|f| whole(f))
            .map(|f| self.leaned(clause, f.item))
            .fold(0.0, f32::max);
        if strongest < INSISTS {
            return fits;
        }
        // What someone needs to do or bring may be on a list in their notes. "What should I
        // pack" is answered by the list, and not by the task to pack.
        let ought = strongest >= 2.0 && lists;
        let listed = |f: &Fit| match &self.item(f.item).body {
            ItemBody::Note(n) => whole(f) && n.text.starts_with("- "),
            _ => false,
        };
        let doing = |p: &Part| matches!(p.said.as_str(), "done" | "finish" | "finished");
        if ought && !clause.parts.iter().any(doing) && fits.iter().any(listed) {
            return fits.into_iter().filter(listed).collect();
        }
        // A task that says it all needs no note next to it.
        let task = |f: &Fit| self.item(f.item).kind() == ItemKind::Todo && whole(f);
        let ought = ought && !fits.iter().any(task);
        fits.into_iter()
            .filter(|f| {
                let note = ought && self.item(f.item).kind() == ItemKind::Note;
                whole(f) && (self.leaned(clause, f.item) >= strongest || note)
            })
            .collect()
    }

    /// Which subjects go without saying, next to others: "the price of the lamp", for people
    /// who make one lamp.
    fn plain(&self, clause: &Clause) -> Vec<bool> {
        let common = |p: &Part| {
            let first = p.echoes.first();
            first.is_some_and(|(word, _)| self.world.everywhere(word))
        };
        // "The slides for the launch" has one subject. Slides are what kind of file.
        let kind = |p: &Part| {
            let mut parts = clause.parts.iter();
            parts.any(|k| matches!(k.need, Need::Kind(_)) && k.said == p.said)
        };
        let others = clause.topics().any(|p| !common(p) && !kind(p));
        clause.topics().map(|p| others && common(p)).collect()
    }

    /// Whether a clause gives more than one subject, not counting a name as several.
    fn closely(&self, clause: &Clause) -> bool {
        let stems: Vec<String> = clause.topics().map(|p| stem(&p.said)).collect();
        let apart = |w: &&[String]| !self.world.phrase(&[&w[0], &w[1]]);
        stems.windows(2).filter(apart).count() > 0
    }

    fn leaned(&self, clause: &Clause, i: usize) -> f32 {
        let kind = self.item(i).kind();
        let of = clause.leans.iter().filter(|(k, _)| *k == kind);
        of.map(|(_, weight)| *weight).fold(0.0, f32::max)
    }

    /// Keeps the likeliest kinds, if they hold something good enough.
    fn leaning(&self, clause: &Clause, fits: Vec<Fit>, enough: f32) -> Vec<Fit> {
        if clause.kinds().next().is_some() {
            return fits;
        }
        let strongest = fits
            .iter()
            .filter(|f| f.topic >= enough)
            .map(|f| self.leaned(clause, f.item))
            .fold(0.0, f32::max);
        // A list may hold what someone needs to do, and so may a task.
        if strongest == 0.0 || strongest >= 2.0 && enough > 0.0 {
            return fits;
        }
        let likely = |f: &Fit| self.leaned(clause, f.item) >= strongest;
        fits.into_iter().filter(likely).collect()
    }

    /// Puts what was found in order and keeps as many as were asked for.
    fn settle(&self, clause: &Clause, mut fits: Vec<Fit>) -> Vec<usize> {
        let subject = clause.topics().next().is_some();
        // Questions with one answer.
        let moment = [Asks::When, Asks::Until, Asks::HowLong];
        let factual = [Asks::Who, Asks::Where, Asks::HowBig, Asks::HowMuch];
        let asks = |any: &[Asks]| any.iter().any(|a| clause.asks(*a));
        let given = fits.iter().any(|f| f.gives > 0.5) && clause.asks(Asks::HowMany);
        let single = clause.count == Count::One
            || clause.count == Count::Unsaid && given
            || clause.count == Count::Unsaid
                && (asks(&moment) && (subject || clause.who().is_some())
                    || asks(&factual) && subject);
        let total = |f: &Fit| f.topic + f.edge;
        // When only one can win, a better match beats a more pressing one.
        let timely = matches!(
            clause.order,
            Some(Order::Newest | Order::Oldest | Order::First)
        ) && single;
        fits.sort_by(|a, b| {
            if subject && single && !timely && (total(a) - total(b)).abs() > 0.12 {
                return total(b).total_cmp(&total(a));
            }
            let key = |f: &Fit| self.order(clause.order, f.item);
            key(a).cmp(&key(b))
        });
        let mut ranked: Vec<&Fit> = fits.iter().collect();
        ranked.sort_by(|a, b| total(b).total_cmp(&total(a)));
        let mut kinds: Vec<ItemKind> = vec![];
        for fit in ranked {
            let kind = self.item(fit.item).kind();
            if !kinds.contains(&kind) {
                kinds.push(kind);
            }
        }
        let mut items: Vec<usize> = fits.iter().map(|f| f.item).collect();
        // "The latest on the hinges" is whatever came last, a letter or a note.
        if !timely || clause.kinds().next().is_some() {
            items.sort_by_key(|&i| kinds.iter().position(|k| *k == self.item(i).kind()));
        }
        if let Some(n) = clause.nth {
            // "His second email" counts from the first he sent.
            if clause.order.is_none() && clause.kinds().all(|k| k == ItemKind::Email) {
                items.sort_by_key(|&i| self.order(Some(Order::Oldest), i));
            }
            return items.get(n).map(|&i| vec![i]).unwrap_or_default();
        }
        if clause.definite {
            let mut events = 0;
            items.retain(|&i| {
                events += usize::from(self.item(i).kind() == ItemKind::Event);
                self.item(i).kind() != ItemKind::Event || events < 2
            });
        }
        // "What did Dad write about his garden": two letters may both be about it.
        if single
            && subject
            && !timely
            && clause.who().is_some()
            && clause.asks.is_empty()
            && clause.kinds().all(|k| k == ItemKind::Email)
        {
            let best = fits.iter().map(total).fold(0.0, f32::max);
            let close: HashSet<usize> = (fits.iter())
                .filter(|f| total(f) > best - 0.12)
                .map(|f| f.item)
                .collect();
            if (2..4).contains(&close.len()) {
                items.retain(|i| close.contains(i));
                return items;
            }
        }
        // "The document on how we write": only small words, but one of these uses them.
        if clause.count == Count::One && !subject && clause.order.is_none() {
            let mut edges: Vec<&Fit> = fits.iter().collect();
            edges.sort_by(|a, b| b.edge.total_cmp(&a.edge));
            if let [first, second, ..] = edges.as_slice()
                && first.edge >= 0.08
                && first.edge >= 1.5 * second.edge
            {
                return vec![first.item];
            }
        }
        let narrow = subject || clause.who().is_some() || clause.order.is_some();
        match clause.count {
            Count::Exactly(n) => items.truncate(n),
            _ if single && narrow => items.truncate(1),
            Count::Many if clause.order == Some(Order::Newest) => self.lately(&mut items),
            _ if clause.parts.iter().any(threaded) => self.whole_threads(&mut items),
            _ if subject => self.whole_albums(clause, &mut items),
            _ => {}
        }
        items
    }

    /// "Latest photos" are the last batch. "Latest emails" are a handful.
    fn lately(&self, items: &mut Vec<usize>) {
        let Some(&first) = items.first() else { return };
        match self.album(first) {
            Some(newest) => items.retain(|&i| self.album(i) == Some(newest)),
            None => items.truncate(5),
        }
    }

    fn album(&self, i: usize) -> Option<&str> {
        match &self.item(i).body {
            ItemBody::Media(m) => m.album.as_deref(),
            _ => None,
        }
    }

    /// Everything written under the same subject as what was found.
    fn whole_threads(&self, items: &mut Vec<usize>) {
        let subject = |i: usize| {
            let title = self.item(i).title.to_lowercase();
            title.trim_start_matches("re: ").trim().to_owned()
        };
        let found: HashSet<String> = items.iter().map(|&i| subject(i)).collect();
        let mail = |i: &usize| self.item(*i).kind() == ItemKind::Email;
        // One letter is no thread, if others are.
        let long = |s: &str| self.all().filter(mail).filter(|&i| subject(i) == s).count() > 1;
        let threads: HashSet<String> = found.iter().filter(|s| long(s)).cloned().collect();
        let found = if threads.is_empty() { found } else { threads };
        *items = self
            .all()
            .filter(mail)
            .filter(|&i| found.contains(&subject(i)))
            .collect();
        items.sort_by_key(|&i| self.order(Some(Order::Newest), i));
    }

    /// When most of an album fits, the album is what was meant, and a stray photo from
    /// another one is not.
    fn whole_albums(&self, clause: &Clause, items: &mut Vec<usize>) {
        if items.iter().any(|&i| self.album(i).is_none()) {
            return;
        }
        let found: HashSet<usize> = items.iter().copied().collect();
        let mut whole: Vec<usize> = vec![];
        let mut seen: HashSet<&str> = HashSet::new();
        for &i in items.iter() {
            let album = self.album(i).unwrap_or_default();
            if !seen.insert(album) {
                continue;
            }
            let all = &self.world.albums[album];
            // "The weekend by the sea" is the album of that weekend, and not the one photo that
            // is called the sea.
            let titles = |w: &str| {
                all.iter()
                    .any(|&i| self.world.title_says(i, &[w.to_owned()]))
            };
            let photos = |w: &str| matches!(w, "photo" | "shot" | "pictur" | "imag" | "album");
            let named = words::read(album)
                .into_iter()
                .filter(|w| !photos(&w.stem))
                .any(|w| {
                    let mut echoes = clause.parts.iter().flat_map(|p| &p.echoes);
                    echoes.any(|(e, sure)| *sure > 0.9 && *e == w.stem) && !titles(&w.stem)
                });
            if named || 2 * all.iter().filter(|i| found.contains(i)).count() >= all.len() {
                whole.extend(all);
            }
        }
        if !whole.is_empty() {
            whole.sort_by_key(|&i| self.order(None, i));
            *items = whole;
        }
    }

    /// Smaller comes first.
    pub fn order(&self, order: Option<Order>, i: usize) -> (i64, i64, i64) {
        let item = self.item(i);
        let at = match &item.body {
            ItemBody::Email(m) => m.sent_ms,
            ItemBody::Todo(t) => t.due_ms.unwrap_or(i64::MAX / 4),
            ItemBody::Event(e) => e.start_ms,
            _ => item.updated_ms,
        };
        match (order, &item.body) {
            (Some(Order::Newest), _) => return (-at, 0, 0),
            (Some(Order::Oldest | Order::First), _) => return (at, 0, 0),
            (Some(Order::Biggest), ItemBody::File(f)) => return (-(f.size_bytes as i64), 0, 0),
            (Some(Order::Smallest), ItemBody::File(f)) => return (f.size_bytes as i64, 0, 0),
            _ => {}
        }
        match &item.body {
            ItemBody::Email(m) => {
                let rank = 2 * i64::from(m.importance == Importance::High)
                    + 4 * i64::from(m.needs_reply)
                    + i64::from(m.importance != Importance::Low);
                (-rank, -at, 0)
            }
            ItemBody::Todo(t) if t.done => (1, -item.updated_ms, 0),
            ItemBody::Todo(t) => (0, at, -(t.priority as i64)),
            ItemBody::Event(_) => (i64::from(self.stale(i)), at, 0),
            // An album stays together, in the order it was taken.
            ItemBody::Media(m) => {
                let album = self
                    .world
                    .albums
                    .get(m.album.as_deref().unwrap_or_default());
                let taken = album
                    .into_iter()
                    .flatten()
                    .map(|&i| self.item(i).updated_ms);
                (-taken.max().unwrap_or(at), at, i as i64)
            }
            ItemBody::Metric(_) => (i as i64, 0, 0),
            _ => (-at, 0, 0),
        }
    }
}

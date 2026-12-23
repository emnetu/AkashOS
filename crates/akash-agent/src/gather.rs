//! Finds the items that explain the most of what was said.
//!
//! Every item is held against every part of a clause. A kind, a state, a time or a person
//! has to fit. Every subject is a constraint too: once something fits all of them, things
//! that miss one are out. What is left after that is the answer.

use std::{collections::HashSet, sync::Arc};

use akash_cards::{MAX_TITLE, plain_text};
use akash_fs::{AkashFs, Query};
use akash_proto::{Ask, DrillTarget, Hit, Importance, Item, ItemBody, ItemKind, Relation};

use crate::{
    compose::capital,
    intent::{Asks, Clause, Count, Day, Intent, Need, Order, Part, State, When, words::stem},
};
use world::{Tie, World};

mod recent;
pub(crate) mod world;

pub(crate) use recent::Recent;

/// Items of one kind that belong on one card.
#[derive(Debug, Clone)]
pub(crate) struct Group {
    pub kind: ItemKind,
    pub items: Vec<usize>,
    /// What was asked about these.
    pub clause: Clause,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    /// Just what was asked for.
    Search,
    /// What matters over some days.
    Briefing,
    /// What came in or lapsed while away.
    Missed,
    /// Everything around a person or a subject.
    Overview,
    /// One item, opened.
    Item,
    Related,
}

/// Why the answer is not quite what was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Gap {
    /// Nothing mentions these words. What is shown fits the rest.
    Unmatched(Vec<String>),
    /// There is one, but not at that time.
    OtherTime,
    /// Nothing fits.
    Nothing,
}

pub(crate) struct Selection {
    pub request: String,
    pub day: Day,
    pub intent: Intent,
    /// Everything shown. A plan can refer to nothing else.
    pub hits: Vec<Hit>,
    pub groups: Vec<Group>,
    pub scope: Scope,
    pub gap: Option<Gap>,
    pub world: Arc<World>,
}

/// The most items ever considered for one request.
const EVERYTHING: usize = 4096;

impl Selection {
    pub fn gather(
        fs: &AkashFs,
        ask: &Ask,
        day: Day,
        recent: Option<&Recent>,
    ) -> akash_fs::Result<Option<Self>> {
        let world = Arc::new(World::load(fs)?);
        let target = match ask {
            Ask::Request { request }
            | Ask::Drill {
                target: DrillTarget::Ask { request },
            } => return Ok(Some(Self::read(&world, request, day, recent))),
            Ask::Drill { target } => target,
        };
        let more = match target {
            DrillTarget::Related { id } => fs.related(id, 16)?,
            _ => vec![],
        };
        Ok(Self::open(&world, target, day, more))
    }

    /// One item, or everything around it.
    pub fn open(
        world: &Arc<World>,
        target: &DrillTarget,
        day: Day,
        more: Vec<Hit>,
    ) -> Option<Self> {
        let (id, scope) = match target {
            DrillTarget::Item { id } => (id, Scope::Item),
            DrillTarget::Related { id } => (id, Scope::Related),
            DrillTarget::Ask { .. } => return None,
        };
        let at = world.find(id)?;
        let title = &world.items[at].title;
        let title = if plain_text(title, MAX_TITLE - 12) {
            title
        } else {
            "this item"
        };
        let (request, items) = if scope == Scope::Item {
            (format!("Open {title}"), vec![at])
        } else {
            let mut items: Vec<_> = world.linked(at).into_iter().map(|(i, _)| i).collect();
            for hit in more {
                if let Some(i) = world.find(&hit.item.id)
                    && i != at
                    && !items.contains(&i)
                {
                    items.push(i);
                }
            }
            (format!("Related to {title}"), items)
        };
        let found = Found {
            groups: by_kind(world, items, &Clause::default()),
            scope,
            gap: None,
        };
        Some(Self::new(world, &request, day, Intent::default(), found))
    }

    pub fn read(world: &Arc<World>, request: &str, day: Day, recent: Option<&Recent>) -> Self {
        let mut intent = Intent::read(request, world, day);
        let finder = Finder {
            world,
            day,
            past: intent.past,
        };
        let found = recent
            .and_then(|recent| recent.carry_on(&finder, &mut intent))
            .unwrap_or_else(|| finder.answer(&mut intent));
        Self::new(world, request, day, intent, found)
    }

    fn new(world: &Arc<World>, request: &str, day: Day, intent: Intent, mut found: Found) -> Self {
        found.groups.retain(|g| !g.items.is_empty());
        if found.groups.is_empty() && found.gap.is_none() {
            found.gap = Some(Gap::Nothing);
        }
        let hits = found
            .groups
            .iter()
            .flat_map(|group| group.items.iter().map(|&i| (i, &group.clause)))
            .enumerate()
            .map(|(rank, (i, clause))| Hit {
                item: world.items[i].clone(),
                score: (1.0 - rank as f32 * 0.02).max(0.1),
                why: why(world, day, clause, i),
            })
            .collect();
        Self {
            request: request.into(),
            day,
            intent,
            hits,
            groups: found.groups,
            scope: found.scope,
            gap: found.gap,
            world: world.clone(),
        }
    }
}

/// Why something is on show, in a few words.
fn why(world: &World, day: Day, clause: &Clause, i: usize) -> Option<String> {
    let item = &world.items[i];
    if let Some(who) = clause.who()
        && world.by(i) == Some(who)
    {
        let name = &world.people[who].person.name;
        return plain_text(name, 60).then(|| format!("From {name}"));
    }
    let on = |ms: i64| day.name(day.distance(ms));
    Some(match &item.body {
        ItemBody::Email(m) if m.needs_reply => "Needs a reply".into(),
        ItemBody::Email(m) if m.unread => "Unread".into(),
        ItemBody::Email(m) => capital(&on(m.sent_ms)),
        ItemBody::Todo(t) if t.done => "Done".into(),
        ItemBody::Todo(t) if day.distance(t.due_ms?) < 0 => "Overdue".into(),
        ItemBody::Todo(t) => format!("Due {}", on(t.due_ms?)),
        ItemBody::Event(e) => {
            format!("{} at {}", capital(&on(e.start_ms)), day.time(e.start_ms))
        }
        _ => return None,
    })
}

impl World {
    pub fn load(fs: &AkashFs) -> akash_fs::Result<Self> {
        let hits = fs.find(&Query {
            limit: EVERYTHING,
            ..Query::default()
        })?;
        Ok(Self::new(hits.into_iter().map(|hit| hit.item).collect()))
    }
}

/// Splits items by kind, keeping their order.
fn by_kind(world: &World, items: Vec<usize>, clause: &Clause) -> Vec<Group> {
    let mut groups: Vec<Group> = vec![];
    for i in items {
        let kind = world.items[i].kind();
        match groups.iter_mut().find(|g| g.kind == kind) {
            Some(group) => group.items.push(i),
            None => groups.push(Group {
                kind,
                items: vec![i],
                clause: clause.clone(),
            }),
        }
    }
    groups
}

/// The items to show, what sort of answer they make, and what is missing from it.
pub(crate) struct Found {
    pub groups: Vec<Group>,
    pub scope: Scope,
    pub gap: Option<Gap>,
}

pub(crate) struct Finder<'a> {
    pub world: &'a World,
    pub day: Day,
    /// "What did", "was there": plans are looked for behind us too.
    pub past: bool,
}

/// How well one item answers one clause.
#[derive(Debug, Clone)]
struct Fit {
    item: usize,
    /// One value for each subject.
    each: Vec<f32>,
    /// Those together, weighed.
    topic: f32,
    /// What only breaks ties.
    edge: f32,
    /// How far its name had to stand in: "Brand notes" is a file, not a note.
    loose: u8,
}

/// Below this, a kind, state, time or person does not fit.
const FITS: f32 = 0.6;

impl Finder<'_> {
    fn item(&self, i: usize) -> &Item {
        &self.world.items[i]
    }

    pub fn answer(&self, intent: &mut Intent) -> Found {
        self.promote(intent);
        let reaches = |c: &Clause| c.anchored() || !intent.pressing && c.hinted();
        let anchored = intent.clauses.iter().any(reaches);
        // "Before my next call, what should I look at first?" wants the second half.
        if !anchored || intent.overall {
            let when = intent.clauses.iter().find_map(|c| c.when().cloned());
            let states = intent.clauses.iter().flat_map(Clause::states).next();
            if intent.pressing || intent.missed || when.is_some() || states.is_some() {
                return self.brief(intent, when.as_ref());
            }
            return Found {
                groups: vec![],
                scope: Scope::Search,
                gap: Some(Gap::Nothing),
            };
        }
        if intent.pressing {
            // "What's going on with Theo" is not only about meetings.
            for clause in &mut intent.clauses {
                clause.leans.retain(|(_, weight)| *weight > 1.0);
            }
        }
        self.share(&mut intent.clauses);
        let whole = self.in_question(intent).or_else(|| self.both(intent));
        if let Some(found) = whole {
            return found;
        }
        let mut found = Found {
            groups: vec![],
            scope: Scope::Search,
            gap: None,
        };
        for clause in &intent.clauses {
            match self.pick(clause, intent) {
                Ok((items, note)) => {
                    found.gap = found.gap.or(note);
                    let groups = by_kind(self.world, items, clause);
                    if groups.len() > 1 {
                        found.scope = Scope::Overview;
                    }
                    for group in groups {
                        match found.groups.iter_mut().find(|g| g.kind == group.kind) {
                            Some(known) => {
                                for i in group.items {
                                    if !known.items.contains(&i) {
                                        known.items.push(i);
                                    }
                                }
                            }
                            None => found.groups.push(group),
                        }
                    }
                }
                Err(gap) => found.gap = found.gap.or(Some(gap)),
            }
        }
        if intent.asks(Asks::Attached) {
            found.groups = self.attached(&found.groups);
        }
        if intent.around || intent.pressing {
            self.surround(&mut found, intent.around);
        }
        if found.scope == Scope::Overview && intent.clauses.len() == 1 {
            found.groups.sort_by_key(|g| self.urgency(g));
        }
        found
    }

    /// "Have we booked the flights?" is about the task, if there is one.
    fn in_question(&self, intent: &Intent) -> Option<Found> {
        let [clause] = intent.clauses.as_slice() else {
            return None;
        };
        if !intent.own {
            return None;
        }
        let mut task = clause.clone();
        task.parts
            .retain(|p| !matches!(p.need, Need::State(_) | Need::When(_)));
        for part in &mut task.parts {
            // The pictures are part of what was to be done, not what is wanted.
            if matches!(part.need, Need::Kind(_)) && !part.said.is_empty() {
                part.need = Need::Topic;
            }
        }
        task.parts.retain(|p| !matches!(p.need, Need::Kind(_)));
        task.parts.push(Part::kind(ItemKind::Todo));
        task.count = Count::One;
        let (items, gap) = self.pick(&task, intent).ok()?;
        let first = *items.first()?;
        let all = task.topics().all(|p| self.explains(p, first) >= 0.35);
        (all && gap.is_none() && task.topics().next().is_some()).then(|| Found {
            groups: by_kind(self.world, items, &task),
            scope: Scope::Search,
            gap: None,
        })
    }

    /// Adds what the things found are linked to, or only what is pressing among that.
    fn surround(&self, found: &mut Found, everything: bool) {
        let mut items: Vec<usize> = found.groups.iter().flat_map(|g| g.items.clone()).collect();
        for i in items.clone() {
            for (other, _) in self.world.linked(i) {
                let wanted = match &self.item(other).body {
                    ItemBody::Email(m) => everything || m.needs_reply,
                    _ => everything && !self.stale(other),
                };
                if wanted && !items.contains(&other) {
                    items.push(other);
                }
            }
        }
        if items.len() < 2 {
            return;
        }
        let clause = found.groups.first().map(|g| g.clause.clone());
        found.groups = by_kind(self.world, items, &clause.unwrap_or_default());
        found.scope = Scope::Overview;
    }

    /// Someone waiting comes first, then what is due or about to happen.
    fn urgency(&self, group: &Group) -> u8 {
        let soon = |ms: i64| self.day.distance(ms) <= 14;
        let first = group.items.iter().map(|&i| match &self.item(i).body {
            ItemBody::Email(m) if m.needs_reply => 0,
            ItemBody::Todo(t) if !t.done && t.due_ms.is_some_and(soon) => 1,
            ItemBody::Event(e) if e.end_ms > self.day.now && soon(e.start_ms) => 1,
            _ => 2,
        });
        first.min().unwrap_or(2)
    }

    /// "How much did we make": when a number is wanted and nothing names one, the small
    /// words get to say which.
    fn promote(&self, intent: &mut Intent) {
        if intent.clauses.iter().any(Clause::anchored) {
            return;
        }
        let amounts = [Asks::HowMuch, Asks::HowMany, Asks::Average, Asks::Total];
        let moves = [Asks::Goal, Asks::Trend];
        let amount = amounts.into_iter().any(|a| intent.asks(a));
        let move_ = intent.faring || moves.into_iter().any(|a| intent.asks(a));
        if !amount && !move_ {
            return;
        }
        let metrics: Vec<usize> = (0..self.world.items.len())
            .filter(|&i| self.item(i).kind() == ItemKind::Metric)
            .collect();
        let mut named = false;
        for part in intent.clauses.iter_mut().flat_map(|c| &mut c.parts) {
            let uses = |&i: &usize| self.world.counts(i, &part.echoes);
            if part.need == Need::Topic && metrics.iter().any(uses) {
                part.gain = 1.0;
                part.cost = 1.0;
                named = true;
            }
        }
        // "Are we doing better than last week?" is about all of them.
        if named || move_ {
            intent.clauses[0].parts.push(Part::kind(ItemKind::Metric));
        }
    }

    /// "Unread and important" is both at once if anything is. "Overdue and due today"
    /// cannot be, so it stays either.
    fn both(&self, intent: &Intent) -> Option<Found> {
        let bare = |c: &Clause| {
            c.states().next().is_some() && c.topics().next().is_none() && c.who().is_none()
        };
        if intent.clauses.len() < 2 || !intent.clauses.iter().all(bare) {
            return None;
        }
        let kinds: HashSet<ItemKind> = intent.clauses.iter().flat_map(Clause::kinds).collect();
        if kinds.len() > 1 {
            return None;
        }
        let mut both = Clause::default();
        for clause in &intent.clauses {
            both.parts.extend(clause.parts.iter().cloned());
        }
        let (items, _) = self.pick(&both, intent).ok()?;
        Some(Found {
            groups: by_kind(self.world, items, &both),
            scope: Scope::Search,
            gap: None,
        })
    }

    /// "My tasks and meetings for tomorrow": what one side leaves out, the other lends.
    fn share(&self, clauses: &mut [Clause]) {
        for i in 0..clauses.len() {
            let clause = &clauses[i];
            let bare = clause.topics().next().is_none();
            let number = !bare && clause.when().is_none() && self.measured(clause);
            if !bare && !number {
                continue;
            }
            let has = |test: fn(&Need) -> bool| {
                clause.parts.iter().any(|p| test(&p.need) && p.cost > 0.3)
            };
            let kind = has(|n| matches!(n, Need::Kind(_)));
            let rest = has(|n| matches!(n, Need::When(_) | Need::Who(..) | Need::State(_)));
            if kind && rest {
                continue;
            }
            let near = [i.checked_sub(1), Some(i + 1)];
            for j in near.into_iter().flatten().filter(|j| *j < clauses.len()) {
                let lent: Vec<Part> = clauses[j]
                    .parts
                    .iter()
                    .filter(|p| match p.need {
                        Need::When(_) => true,
                        // "Kenji and Theo's emails" lends the kind to the left.
                        Need::Kind(_) => bare && !kind,
                        Need::Who(..) | Need::Topic => bare && kind && p.cost > 0.3,
                        Need::State(_) => false,
                    })
                    .cloned()
                    .collect();
                if lent.is_empty() {
                    continue;
                }
                let mut more = clauses[i].clone();
                more.parts.extend(lent);
                let whole = self.pick(&more, &Intent::default());
                if whole.is_ok_and(|(_, gap)| gap.is_none()) {
                    clauses[i] = more;
                    break;
                }
            }
        }
    }

    /// Whether a clause is about numbers that are tracked.
    fn measured(&self, clause: &Clause) -> bool {
        let found = self.pick(clause, &Intent::default());
        found.is_ok_and(|(items, _)| {
            let mut kinds = items.iter().map(|&i| self.item(i).kind());
            kinds.all(|kind| kind == ItemKind::Metric)
        })
    }

    fn attached(&self, groups: &[Group]) -> Vec<Group> {
        let mut files = vec![];
        for &i in groups.iter().flat_map(|g| &g.items) {
            for (other, relation) in self.world.linked(i) {
                let file = self.item(other).kind() == ItemKind::File;
                if relation == Relation::Attachment && file && !files.contains(&other) {
                    files.push(other);
                }
            }
        }
        by_kind(self.world, files, &Clause::default())
    }

    /// How well a part fits an item, from 0 to 1.
    fn explains(&self, part: &Part, i: usize) -> f32 {
        let item = self.item(i);
        // A word for a kind, a state or a day can also be part of a name: "brand notes",
        // "the Kamakura weekend".
        let named = || 0.9 * self.world.uses(i, &part.echoes);
        match &part.need {
            Need::Topic => self.world.uses(i, &part.echoes),
            Need::Kind(kind) if item.kind() == *kind => 1.0,
            Need::Kind(_) => named(),
            Need::State(state) => match self.holds(*state, item) {
                Some(true) => 1.0,
                Some(false) => 0.0,
                None => named(),
            },
            Need::When(when) if self.within(when, item) => 1.0,
            Need::When(_) => named(),
            Need::Who(who, tie) => {
                let tied = self.world.tied(i, *who, *tie);
                match (&item.body, tie) {
                    // Mail that only mentions someone is not theirs.
                    (ItemBody::Email(_), Tie::Any) if tied < 1.0 => tied * 0.5,
                    _ => tied,
                }
            }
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
        Some(match (state, &item.body) {
            (State::Reply, ItemBody::Email(m)) => m.needs_reply,
            (State::Unread, ItemBody::Email(m)) => m.unread,
            (State::Important, ItemBody::Email(m)) => m.importance == Importance::High,
            (State::Important, ItemBody::Todo(t)) => t.priority == Importance::High,
            (State::Minor, ItemBody::Email(m)) => m.importance == Importance::Low,
            (State::Minor, ItemBody::Todo(t)) => t.priority == Importance::Low,
            (State::Overdue, ItemBody::Todo(t)) => {
                !t.done && t.due_ms.is_some_and(|ms| self.day.distance(ms) < 0)
            }
            (State::Due, ItemBody::Todo(t)) => !t.done && t.due_ms.is_some(),
            (State::Done, ItemBody::Todo(t)) => t.done,
            (State::Open, ItemBody::Todo(t)) => !t.done,
            _ => return None,
        })
    }

    pub fn within(&self, when: &When, item: &Item) -> bool {
        let day = self.day;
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
    fn stale(&self, i: usize) -> bool {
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
                    fit.loose += if matches!(part.need, Need::Kind(_)) {
                        2
                    } else {
                        1
                    };
                }
            } else if part.cost > 0.3 {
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
        if self.item(i).kind() == ItemKind::Email {
            // A message about the contract is not the contract.
            fit.edge -= 0.1;
        }
        Some(fit)
    }

    /// The items for one clause, best first, and what is not quite right about them.
    pub fn pick(&self, clause: &Clause, intent: &Intent) -> Result<(Vec<usize>, Option<Gap>), Gap> {
        let mut clause = clause.clone();
        self.lean(&mut clause, intent);
        self.relax(&mut clause, intent);
        let topics: Vec<&Part> = clause.topics().collect();
        let unmatched: Vec<&Part> = topics
            .iter()
            .copied()
            .filter(|p| (0..self.world.items.len()).all(|i| self.explains(p, i) < 0.35))
            .collect();
        let missing = || Gap::Unmatched(unmatched.iter().map(|p| p.said.clone()).collect());
        // "Order me a pizza" is not about orders.
        if unmatched.iter().any(|p| p.must) || intent.command && !unmatched.is_empty() {
            return Err(missing());
        }
        let weight = |parts: &[&Part]| parts.iter().map(|p| p.cost).sum::<f32>();
        if !topics.is_empty() && weight(&unmatched) > 0.66 * weight(&topics) {
            // Someone's mail is still worth showing when its subject is worded differently.
            if clause.who().is_none() {
                return Err(missing());
            }
            let mut rest = clause.clone();
            rest.parts
                .retain(|p| p.need != Need::Topic || p.cost <= 0.3);
            let (items, _) = self.pick(&rest, intent)?;
            return Ok((items, Some(missing())));
        }
        let subject = !topics.is_empty();
        let found = self.cluster(&clause, intent);
        if found.is_empty() {
            let pinned = subject || clause.who().is_some();
            if clause.when().is_some() && pinned {
                let mut any_time = clause.clone();
                any_time.parts.retain(|p| !matches!(p.need, Need::When(_)));
                any_time.count = Count::One;
                any_time.order = Some(Order::Newest);
                let (items, _) = self.pick(&any_time, intent)?;
                return Ok((items, Some(Gap::OtherTime)));
            }
            return Err(if subject && clause.kinds().next().is_some() {
                Gap::Unmatched(topics.iter().map(|p| p.said.clone()).collect())
            } else {
                Gap::Nothing
            });
        }
        let doubt = !unmatched.is_empty() && weight(&unmatched) >= 0.49 * weight(&topics);
        Ok((self.settle(&clause, intent, found), doubt.then(missing)))
    }

    /// Lets go of words that turn out not to be constraints.
    fn relax(&self, clause: &mut Clause, intent: &Intent) {
        let all = 0..self.world.items.len();
        // "Anything planned for the weekend": the time says it all, unless something then
        // really is called a plan.
        let framed: Vec<usize> = all
            .clone()
            .filter(|&i| {
                let mut frame = clause
                    .parts
                    .iter()
                    .filter(|p| p.need != Need::Topic && !p.not);
                frame.all(|p| self.explains(p, i) >= FITS && !self.only_named(p, i))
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
        let counting = clause.kinds().next().is_none() && amounts.iter().any(|a| intent.asks(*a));
        let metrics: Vec<usize> = all
            .filter(|&i| counting && self.item(i).kind() == ItemKind::Metric)
            .collect();
        let explained = |p: &Part, among: &[usize], least: f32| {
            among
                .iter()
                .any(|&i| self.world.uses(i, &p.echoes) >= least)
        };
        let counted = |p: &Part| metrics.iter().any(|&i| self.world.counts(i, &p.echoes));
        let tracked = clause.topics().any(counted);
        if tracked {
            clause.parts.push(Part::kind(ItemKind::Metric));
        }
        for part in &mut clause.parts {
            let loose = part.spare && !explained(part, &framed, 0.4);
            let counted = tracked && !part.must && !explained(part, &metrics, 0.35);
            if part.need == Need::Topic && (loose || counted) {
                part.cost = 0.0;
            }
        }
    }

    /// Question words say which kinds are likely, on top of what the verbs said.
    fn lean(&self, clause: &mut Clause, intent: &Intent) {
        let mut add = |kind: ItemKind| clause.leans.push((kind, 1.5));
        for ask in &intent.asks {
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
        if intent.shape.is_some() || intent.bound.is_some() || extreme {
            add(ItemKind::Metric);
        }
        // "Preorders" means the number before it means anything that mentions them.
        let head = |i: usize| clause.topics().any(|p| self.world.counts(i, &p.echoes));
        let named = (0..self.world.items.len()).any(head);
        if named && !intent.asks(Asks::Who) && !intent.asks(Asks::Where) {
            clause.leans.push((ItemKind::Metric, 0.9));
        }
    }

    /// Everything that explains about as much as the best item does.
    fn cluster(&self, clause: &Clause, intent: &Intent) -> Vec<Fit> {
        let said: HashSet<String> = clause
            .parts
            .iter()
            .filter(|p| !p.not)
            .flat_map(|p| p.echoes.iter().filter(|(_, sure)| *sure > 0.75))
            .map(|(word, _)| word.clone())
            .collect();
        let mut fits: Vec<Fit> = (0..self.world.items.len())
            .filter_map(|i| self.fit(clause, i, &said))
            .collect();
        let most = |fits: &[Fit]| fits.iter().map(|f| f.topic).fold(0.0, f32::max);
        let subject = clause.topics().next().is_some();
        // A thing of the named kind comes before a thing merely named like it.
        let least = fits.iter().map(|f| f.loose).min().unwrap_or(0);
        let real: Vec<Fit> = fits.iter().filter(|f| f.loose == least).cloned().collect();
        if real.len() < fits.len() {
            if subject && most(&real) < 0.8 * most(&fits) {
                fits.retain(|f| f.loose > least);
            } else {
                fits = real;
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
        let past = self.past || intent.settled;
        if !subject {
            let timed = clause.when().is_some() || clause.states().any(|s| s == State::Done);
            if !timed {
                fits.retain(|f| !self.stale(f.item));
            }
            return self.leaning(clause, fits, 0.0);
        }
        fits.retain(|f| f.topic > 0.0);
        let lean = |f: &Fit| self.leaned(clause, f.item).min(1.0) * 0.25;
        let total = |f: &Fit| {
            let late = if self.stale(f.item) && !past {
                0.2
            } else {
                0.0
            };
            f.topic + f.edge + lean(f) - late
        };
        let Some(best) = fits
            .iter()
            .max_by(|a, b| total(a).total_cmp(&total(b)))
            .cloned()
        else {
            return vec![];
        };
        // Every subject the best one covers has to be covered.
        fits.retain(|f| {
            let mut each = f.each.iter().zip(&best.each);
            each.all(|(got, best)| *best < 0.45 || *got >= 0.4 * best)
        });
        let named = clause.kinds().next().is_some();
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
        // Called exactly this.
        let exact = |f: &Fit| self.world.named(f.item, &said) > 0.99;
        if fits.iter().any(exact) {
            fits.retain(exact);
        }
        let single = clause.count == Count::One;
        let kind = self.item(best.item).kind();
        let mut fits = self.leaning(clause, fits, 0.9 * top);
        // Asked for closely, the thing itself comes before mail about it.
        let mail = |f: &Fit| self.item(f.item).kind() == ItemKind::Email;
        if self.closely(clause) && fits.iter().any(|f| !mail(f) && f.topic >= 0.9 * top) {
            fits.retain(|f| !mail(f));
        }
        if single && fits.iter().any(|f| self.item(f.item).kind() == kind) {
            fits.retain(|f| self.item(f.item).kind() == kind);
        }
        // How something is going shows in what is planned, due and waiting.
        if (intent.asks(Asks::Doing) || intent.asks(Asks::Goal))
            && fits
                .iter()
                .any(|f| self.item(f.item).kind() == ItemKind::Todo)
        {
            fits.retain(|f| {
                matches!(
                    self.item(f.item).kind(),
                    ItemKind::Todo | ItemKind::Event | ItemKind::Email
                )
            });
        }
        fits
    }

    /// Whether a clause gives more than one subject, not counting a name as several.
    fn closely(&self, clause: &Clause) -> bool {
        let stems: Vec<String> = clause.topics().map(|p| stem(&p.said)).collect();
        let apart = stems
            .windows(2)
            .filter(|w| !self.world.phrase(&[&w[0], &w[1]]));
        apart.count() > 0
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
        let good = |f: &&Fit| f.topic >= enough;
        let strongest = fits
            .iter()
            .filter(good)
            .map(|f| self.leaned(clause, f.item))
            .fold(0.0, f32::max);
        if strongest == 0.0 {
            return fits;
        }
        let likely = |f: &Fit| self.leaned(clause, f.item) >= strongest;
        fits.into_iter().filter(likely).collect()
    }

    /// Puts what was found in order and keeps as many as were asked for.
    fn settle(&self, clause: &Clause, intent: &Intent, mut fits: Vec<Fit>) -> Vec<usize> {
        let subject = clause.topics().next().is_some();
        // A question with one answer: who, where, when, how long.
        let factual = [
            Asks::Who,
            Asks::Where,
            Asks::When,
            Asks::Until,
            Asks::HowLong,
            Asks::HowBig,
        ];
        let single = clause.count == Count::One
            || clause.count == Count::Unsaid
                && subject
                && factual.into_iter().any(|a| intent.asks(a));
        let total = |f: &Fit| f.topic + f.edge;
        // When only one can win, a better match beats a more pressing one.
        fits.sort_by(|a, b| {
            if subject && single && (total(a) - total(b)).abs() > 0.12 {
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
        items.sort_by_key(|&i| kinds.iter().position(|k| *k == self.item(i).kind()));
        if let Some(n) = clause.nth {
            return items.get(n).map(|&i| vec![i]).unwrap_or_default();
        }
        let narrow = subject || clause.who().is_some() || clause.order.is_some();
        match clause.count {
            Count::Exactly(n) => items.truncate(n),
            _ if single && narrow => items.truncate(1),
            Count::Many if clause.order == Some(Order::Newest) => self.lately(&mut items),
            _ if subject => self.whole_album(&mut items),
            _ => {}
        }
        items
    }

    /// "Latest photos" are the last batch. "Latest emails" are a handful.
    fn lately(&self, items: &mut Vec<usize>) {
        let Some(&first) = items.first() else { return };
        match &self.item(first).body {
            ItemBody::Media(newest) => items.retain(
                |&i| matches!(&self.item(i).body, ItemBody::Media(m) if m.album == newest.album),
            ),
            _ => items.truncate(5),
        }
    }

    /// When most of an album fits, the album is what was meant.
    fn whole_album(&self, items: &mut Vec<usize>) {
        let album = |i: usize| match &self.item(i).body {
            ItemBody::Media(m) => m.album.as_deref(),
            _ => None,
        };
        let Some(name) = items.first().and_then(|&i| album(i)) else {
            return;
        };
        if items.iter().any(|&i| album(i) != Some(name)) {
            return;
        }
        let mut all: Vec<usize> = (0..self.world.items.len())
            .filter(|&i| album(i) == Some(name))
            .collect();
        if 2 * items.len() >= all.len() {
            all.sort_by_key(|&i| self.order(None, i));
            *items = all;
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
            ItemBody::Todo(t) => (i64::from(t.done), at, -(t.priority as i64)),
            ItemBody::Event(_) => (i64::from(self.stale(i)), at, 0),
            // An album stays together, in the order it was taken.
            ItemBody::Media(m) => {
                let others = self
                    .world
                    .items
                    .iter()
                    .filter_map(|other| match &other.body {
                        ItemBody::Media(o) if o.album == m.album => Some(other.updated_ms),
                        _ => None,
                    });
                (-others.max().unwrap_or(at), at, 0)
            }
            ItemBody::Metric(_) => (i as i64, 0, 0),
            _ => (-at, 0, 0),
        }
    }

    /// What matters over these days: people waiting, things due, places to be.
    fn brief(&self, intent: &Intent, when: Option<&When>) -> Found {
        let today = When::last(1);
        let span = when.unwrap_or(&today);
        let (from, to) = if self.past { span.back } else { span.ahead };
        let now = from <= 0 && to >= 0;
        let missed = intent.missed;
        let mut found: Vec<usize> = (0..self.world.items.len())
            .filter(|&i| match &self.item(i).body {
                ItemBody::Email(m) if missed => m.unread && m.importance != Importance::Low,
                ItemBody::Email(m) => now && m.needs_reply,
                ItemBody::Todo(t) => {
                    let due = t.due_ms.map(|ms| self.day.distance(ms));
                    !t.done
                        && due.is_some_and(|d| {
                            (now || missed) && d < 0 || !missed && (from..=to).contains(&d)
                        })
                }
                ItemBody::Event(e) if !missed => {
                    self.within(span, self.item(i)) && (self.past || e.end_ms > self.day.now)
                }
                _ => false,
            })
            .collect();
        found.sort_by_key(|&i| self.order(None, i));
        let first = if now || missed {
            [ItemKind::Email, ItemKind::Todo, ItemKind::Event]
        } else {
            [ItemKind::Event, ItemKind::Todo, ItemKind::Email]
        };
        found.sort_by_key(|&i| first.iter().position(|k| *k == self.item(i).kind()));
        let clause = intent.clauses.first().cloned().unwrap_or_default();
        Found {
            groups: by_kind(self.world, found, &clause),
            scope: if missed {
                Scope::Missed
            } else {
                Scope::Briefing
            },
            gap: None,
        }
    }
}

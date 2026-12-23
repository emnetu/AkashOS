//! What was just shown, so a request can carry on from it.

use std::mem::discriminant;

use akash_proto::{ItemBody, ItemId, ItemKind, ViewSpec};

use super::{
    Answer, Finder, Found, Gap, Group, by_kind,
    world::{Tie, World},
};
use crate::intent::{Asks, Clause, Count, Intent, Need, Part, Points, Scope, Shape, State};

#[derive(Debug, Clone)]
pub(crate) struct Recent {
    clause: Clause,
    asks: Vec<Asks>,
    shape: Option<Shape>,
    scope: Scope,
    shown: Vec<ItemId>,
}

impl Recent {
    pub fn of(answer: &Answer) -> Option<Self> {
        let first = answer.groups.first()?;
        Some(Self {
            clause: first.clause.clone(),
            asks: answer.intent.asks.clone(),
            shape: answer.intent.shape,
            scope: answer.intent.scope,
            shown: answer.hits.iter().map(|h| h.item.id.clone()).collect(),
        })
    }

    /// What one part of a request found, for the parts after it.
    pub(super) fn of_groups(world: &World, groups: &[Group]) -> Option<Self> {
        let first = groups.first()?;
        let shown = groups.iter().flat_map(|g| &g.items);
        Some(Self {
            clause: first.clause.clone(),
            asks: first.clause.asks.clone(),
            shape: None,
            scope: Scope::Search,
            shown: shown.map(|&i| world.items[i].id.clone()).collect(),
        })
    }

    /// The first thing that is shown.
    pub(super) fn lead(&self, world: &World) -> Option<usize> {
        world.find(self.shown.first()?)
    }

    /// What it was about.
    pub(super) fn topics(&self) -> impl Iterator<Item = &Part> {
        self.clause.topics()
    }

    /// The same request, answered with whatever this view shows.
    pub fn showing(self, view: &ViewSpec) -> Self {
        let items = view.cards.iter().flat_map(|card| &card.items);
        Self {
            shown: items.map(|item| item.id.clone()).collect(),
            ..self
        }
    }

    /// Reads a request that leans on the last answer. `None` when it stands on its own.
    /// `within` is for the second half of a request, which leans on the first.
    pub(super) fn carry_on(
        &self,
        finder: &Finder<'_>,
        intent: &mut Intent,
        within: bool,
    ) -> Option<Found> {
        let world = finder.world;
        let shown: Vec<usize> = self.shown.iter().filter_map(|id| world.find(id)).collect();
        let lead = *shown.first()?;
        let clause = intent.clauses.first()?.clone();
        let anchored = clause.anchored();
        let limits = clause.states().next().is_some() || clause.when().is_some();
        // "Start with the most urgent": the best of what is on show already comes first.
        let plain = clause.when().is_none() && clause.states().all(|s| s == State::Important);
        if intent.pressing && !anchored && plain && !within && self.scope != Scope::Briefing {
            let starts = matches!(intent.opening.as_str(), "start" | "begin" | "most");
            return starts.then(|| Found {
                groups: by_kind(world, vec![lead], &self.clause),
                ..Found::default()
            });
        }
        let back = intent.points.is_some() || intent.carries;
        if !back && (anchored || limits || intent.pressing || intent.missed || clause.hinted()) {
            return None;
        }
        let asks_something = !intent.asks.is_empty() || intent.shape.is_some();
        if !back && clause.nth.is_none() && !asks_something || intent.clauses.len() > 1 {
            return None;
        }
        let show = |items: Vec<usize>, clause: &Clause| Found {
            groups: by_kind(world, items, clause),
            scope: Scope::Search,
            ..Found::default()
        };

        // "And after that?"
        if let (Some(after), ItemBody::Event(e)) = (intent.then, &world.items[lead].body) {
            let start = e.start_ms;
            let others = (0..world.items.len()).filter_map(|i| match &world.items[i].body {
                ItemBody::Event(e) if after && e.start_ms > start => Some((e.start_ms, i)),
                ItemBody::Event(e) if !after && e.start_ms < start => Some((-e.start_ms, i)),
                _ => None,
            });
            let next = others.min().map(|(_, i)| i);
            return Some(show(next.into_iter().collect(), &clause));
        }
        // "Without the newsletters"
        if clause.parts.iter().any(|p| p.not) && !anchored {
            let mut kept = clause.clone();
            kept.parts.retain(|p| p.not);
            kept.parts
                .extend(self.clause.parts.iter().filter(|p| !p.not).cloned());
            let (mut items, _) = finder.pick(&kept, &Intent::default()).ok()?;
            items.retain(|i| shown.contains(i));
            return Some(show(items, &kept));
        }

        if let Some(n) = clause.nth {
            let chosen = shown.get(n).copied().into_iter().collect();
            return Some(show(chosen, &clause));
        }
        if intent.asks(Asks::Attached) && !anchored {
            let lead = show(vec![lead], &clause).groups;
            return Some(Found {
                groups: finder.attached(&lead),
                ..show(vec![], &clause)
            });
        }
        let said = clause
            .leans
            .iter()
            .any(|(kind, _)| *kind == ItemKind::Email);
        let person = intent.points == Some(Points::Person);
        let asked = [Asks::Else, Asks::When, Asks::Until];
        let meant = within || said || asked.iter().any(|a| intent.asks(*a));
        if person && (anchored || meant) {
            return self.theirs(finder, intent, &clause, &shown);
        }

        // Slides are what kind of file, and not what it is about.
        let kind = |p: &Part| {
            let mut parts = clause.parts.iter();
            parts.any(|k| matches!(k.need, Need::Kind(_)) && k.said == p.said)
        };
        let about = clause.topics().any(|p| !kind(p)) || clause.who().is_some();
        if matches!(intent.points, Some(Points::One | Points::Many)) && !limits {
            // "Is there a task for that?"
            let kinds: Vec<ItemKind> = clause.kinds().collect();
            // "Before I answer the magazine, bring up their request": that is what they wrote.
            let there = |&&i: &&usize| kinds.contains(&world.items[i].kind());
            if within && !about && shown.iter().any(|i| there(&i)) {
                let items = shown.iter().filter(there).copied().collect();
                return Some(show(items, &self.clause));
            }
            if !kinds.is_empty() && !about {
                // "The talk and the event it's for": the talk says which.
                if within {
                    let own = &world.items[lead].links;
                    let own = own.iter().filter_map(|link| world.find(&link.to));
                    let own: Vec<usize> = own
                        .filter(|&i| kinds.contains(&world.items[i].kind()))
                        .collect();
                    if !own.is_empty() {
                        return Some(show(own, &clause));
                    }
                }
                // "What do I still have to do for it?", when it goes by a name.
                let mut named = clause.clone();
                named.parts.extend(self.topics().cloned());
                if self.topics().next().is_some()
                    && let Ok((items, None)) = finder.pick(&named, &Intent::default())
                    && (!within || finder.covers(&named, &items))
                    && items
                        .iter()
                        .all(|&i| kinds.contains(&world.items[i].kind()))
                {
                    return Some(show(items, &named));
                }
                let near = shown.iter().take(3).flat_map(|&i| world.linked(i));
                let mut linked: Vec<usize> = vec![];
                for (i, _) in near {
                    if kinds.contains(&world.items[i].kind()) && !linked.contains(&i) {
                        linked.push(i);
                    }
                }
                if !linked.is_empty() {
                    return Some(show(linked, &clause));
                }
            }
            // "How many pages is it?"
            if kinds.is_empty() && clause.who().is_none() && !intent.asks.is_empty() {
                return Some(show(vec![lead], &clause));
            }
        }

        if within {
            return None;
        }

        // "Just the unread ones": some of what is already here.
        let narrows = limits || clause.who().is_some() || clause.topics().next().is_some();
        if narrows && back && intent.points != Some(Points::One) {
            let among = Clause {
                count: Count::Unsaid,
                ..clause.clone()
            };
            if let Ok((mut items, None)) = finder.pick(&among, &Intent::default()) {
                items.retain(|i| shown.contains(i));
                if !items.is_empty() && items.len() < shown.len() {
                    return Some(show(items, &among));
                }
            }
        }

        if !anchored && intent.points == Some(Points::One) && intent.asks(Asks::Else) {
            let linked = world.linked(lead).into_iter().map(|(i, _)| i).collect();
            return Some(Found {
                scope: Scope::Related,
                ..show(linked, &clause)
            });
        }
        // "When is it due?" after an email: the email has no date, but its task does.
        let due = clause.states().any(|s| s == State::Due);
        if due && !anchored_beyond_due(&clause) && intent.points.is_some() {
            let dated = |i: &usize| matches!(&world.items[*i].body, ItemBody::Todo(t) if t.due_ms.is_some());
            let near = std::iter::once(lead).chain(world.linked(lead).into_iter().map(|(i, _)| i));
            let task = near.into_iter().find(dated)?;
            return Some(show(vec![task], &clause));
        }
        // "Where is it?", "who's coming?"
        if !anchored && !limits && intent.shape.is_none() {
            return Some(show(vec![lead], &clause));
        }
        self.changed(finder, intent, &clause)
    }

    /// "Anything else from him?", "his number"
    fn theirs(
        &self,
        finder: &Finder<'_>,
        intent: &Intent,
        clause: &Clause,
        shown: &[usize],
    ) -> Option<Found> {
        let world = finder.world;
        let lead = shown[0];
        let taking_part = (0..world.people.len()).find(|&p| world.tied(lead, p, Tie::Any) >= 1.0);
        let who = world.by(lead).or(self.clause.who()).or(taking_part)?;
        let mut theirs = clause.clone();
        theirs.count = Count::Unsaid;
        // "What I owe him" need not say "owe".
        let doing = |kind: &ItemKind| matches!(kind, ItemKind::Todo | ItemKind::Event);
        if theirs.leans.iter().any(|(kind, _)| doing(kind)) {
            for part in theirs.parts.iter_mut().filter(|p| p.spare) {
                part.cost = 0.0;
            }
        }
        theirs.parts.push(Part {
            need: Need::Who(who, Tie::Any),
            gain: 1.2,
            cost: 1.2,
            ..Part::kind(ItemKind::Email)
        });
        if theirs.kinds().next().is_none() {
            // "When do I see her", "what do I owe him"
            let coming = [Asks::When, Asks::Where, Asks::Until];
            let kind = if coming.iter().any(|a| clause.asks(*a)) {
                ItemKind::Event
            } else {
                let mut leans = clause.leans.clone();
                leans.sort_by(|a, b| b.1.total_cmp(&a.1));
                leans.first().map_or(ItemKind::Email, |(kind, _)| *kind)
            };
            theirs.parts.push(Part::kind(kind));
        }
        let (mut items, _) = finder.pick(&theirs, intent).ok()?;
        if intent.asks(Asks::Else) {
            items.retain(|i| !shown.contains(i));
        }
        // "The numbers she liked" are numbers, not a letter that mentions them.
        let kinds: Vec<ItemKind> = theirs.kinds().collect();
        if !items
            .iter()
            .all(|&i| kinds.contains(&world.items[i].kind()))
        {
            return None;
        }
        Some(Found {
            gap: items.is_empty().then_some(Gap::Nothing),
            groups: by_kind(world, items, &theirs),
            ..Found::default()
        })
    }

    /// "And last month?", "what about revenue": the same question with one part changed.
    fn changed(&self, finder: &Finder<'_>, intent: &mut Intent, clause: &Clause) -> Option<Found> {
        if matches!(self.scope, Scope::Briefing | Scope::Missed) {
            return None;
        }
        let new: Vec<Part> = clause
            .parts
            .iter()
            .filter(|p| p.need != Need::Topic || p.cost > 0.3)
            .cloned()
            .collect();
        let mut merged = self.clause.clone();
        let tie = merged.parts.iter().find_map(|p| match p.need {
            Need::Who(_, tie) => Some(tie),
            _ => None,
        });
        // "And the week before?"
        let mut new = new;
        for part in &mut new {
            if let (Need::When(when), Some(last)) = (&mut part.need, self.clause.when()) {
                match when.shift {
                    1 => *when = last.followed_by(when, finder.day),
                    -1 => *when = last.before(finder.day)?,
                    _ => {}
                }
            }
        }
        let replaced: Vec<_> = new.iter().map(|p| discriminant(&p.need)).collect();
        merged
            .parts
            .retain(|p| !replaced.contains(&discriminant(&p.need)));
        merged.parts.extend(new.into_iter().map(|mut part| {
            // "Emails from Kenji", "and Theo?" keeps the "from".
            if let (Need::Who(who, Tie::Any), Some(tie)) = (&part.need, tie) {
                part.need = Need::Who(*who, tie);
            }
            part
        }));
        if clause.count != Count::Unsaid {
            merged.count = clause.count;
        }
        if !clause.asks.is_empty() {
            merged.asks.clone_from(&clause.asks);
        }
        let mut whole = intent.clone();
        if whole.asks.is_empty() {
            whole.asks.clone_from(&self.asks);
        }
        whole.shape = whole.shape.or(self.shape);
        let (items, gap) = finder.pick(&merged, &whole).ok()?;
        whole.clauses = vec![merged.clone()];
        *intent = whole;
        let groups = by_kind(finder.world, items, &merged);
        let scope = if groups.len() > 1 {
            Scope::Overview
        } else {
            Scope::Search
        };
        Some(Found {
            groups,
            scope,
            gap,
            about: None,
            guess: false,
        })
    }
}

/// Whether a clause names something besides the task that "due" implies.
fn anchored_beyond_due(clause: &Clause) -> bool {
    clause.who().is_some()
        || clause.topics().next().is_some()
        || clause
            .parts
            .iter()
            .any(|p| matches!(p.need, Need::Kind(_)) && !p.said.is_empty())
}

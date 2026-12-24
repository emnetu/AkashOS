//! Finds what a request is about and sorts it into what belongs on each card.

use std::{collections::HashSet, ops::Deref, sync::Arc};

use akash_fs::{AkashFs, Query};
use akash_proto::{
    Ask, DrillTarget, Email, Hit, Importance, Item, ItemBody, ItemId, ItemKind, Relation,
};

use crate::{
    compose::capital,
    intent::{
        Asks, Clause, Count, Day, Intent, Need, Part, Points, Scope, Shape, When,
        deeds::{About, DELETE, Deed},
        lexicon::{Sense, lexicon},
        words::{self, Word},
    },
};
use world::World;

pub(crate) mod facts;
mod fit;
mod recent;
pub(crate) mod unsaid;
pub(crate) mod world;

pub(crate) use fit::Finder;
pub(crate) use recent::Recent;

/// Items of one kind that belong on one card.
#[derive(Debug, Clone)]
pub(crate) struct Group {
    pub kind: ItemKind,
    pub items: Vec<usize>,
    /// What was asked about these.
    pub clause: Clause,
}

/// A word that could name something.
struct Told<'w> {
    word: &'w Word,
    forms: Vec<String>,
    /// Who it is, by name or by what they do.
    who: Option<usize>,
}

/// Why the answer is not quite what was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Gap {
    /// Nothing mentions these words. What is shown fits the rest.
    Unmatched(Vec<String>),
    /// The subject may be here, but the requested fact isn't established.
    Unanswered,
    /// There is one, but not at that time.
    OtherTime,
    /// A number was asked for that nothing here gives.
    Unknown,
    /// Asked for something to be done, which AkashOS does not do. What is shown is the
    /// thing that was meant, as far as there is one.
    Cannot(&'static str),
    /// Nothing fits.
    Nothing,
}

/// A request as understood, and the items a view for it may use, best first.
pub(crate) struct Selection {
    pub request: String,
    pub day: Day,
    pub intent: Intent,
    pub hits: Vec<Hit>,
    /// What to call whoever wrote a letter, where their own name would mislead.
    pub aliases: Vec<(ItemId, String)>,
}

/// What the local composer found.
pub(crate) struct Answer {
    pub selection: Selection,
    pub groups: Vec<Group>,
    pub gap: Option<Gap>,
    /// The item that this is all about, when it is not among them.
    pub about: Option<usize>,
    /// What would have been among them, but cannot be drawn.
    pub left_out: Vec<usize>,
    /// Nothing says what was asked for. What is shown is the closest thing there is.
    pub guess: bool,
    pub world: Arc<World>,
}

impl Deref for Answer {
    type Target = Selection;

    fn deref(&self) -> &Selection {
        &self.selection
    }
}

impl Selection {
    /// What a model may choose from, for a request that leans on nothing before it.
    #[cfg(test)]
    pub fn gather(fs: &Arc<AkashFs>, ask: &Ask, day: Day) -> akash_fs::Result<Option<Self>> {
        let world = World::load(fs, None)?;
        Ok(Answer::gather(fs, &world, ask, day, None)?.map(Answer::for_model))
    }
}

/// More than anyone has.
const EVERYTHING: usize = 1 << 24;

impl Answer {
    pub fn gather(
        fs: &Arc<AkashFs>,
        world: &Arc<World>,
        ask: &Ask,
        day: Day,
        recent: Option<&Recent>,
    ) -> akash_fs::Result<Option<Self>> {
        let target = match ask {
            Ask::Request { request }
            | Ask::Drill {
                target: DrillTarget::Ask { request },
            } => return Ok(Some(Self::read(world, request, day, recent))),
            Ask::Drill { target } => target,
        };
        let more = match target {
            DrillTarget::Related { id } => fs.related(id, 16)?,
            _ => vec![],
        };
        Ok(Self::open(world, target, day, more))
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
        // A view of one thing is titled the same, which is how it is known to be opened.
        let title = world.title(at).unwrap_or_else(|| "this".into());
        let about = (scope == Scope::Related).then_some(at);
        let (request, items) = if scope == Scope::Item {
            (format!("Open {title}"), vec![at])
        } else {
            let close = more.into_iter().filter_map(|hit| {
                let i = world.find(&hit.item.id)?;
                (i != at).then_some((i, hit.score))
            });
            let near = goes_with(world, day, close.collect());
            (format!("What goes with {title}"), near)
        };
        let found = Found {
            groups: by_kind(world, items, &Clause::default()),
            scope,
            gap: None,
            about,
            guess: false,
        };
        Some(Self::new(world, &request, day, Intent::default(), found))
    }

    pub fn read(world: &Arc<World>, request: &str, day: Day, recent: Option<&Recent>) -> Self {
        let mut intent = Intent::read(request, world, day);
        let finder = Finder::new(world, day, intent.past);
        let named = world.called_exactly(request);
        let named = if named.is_empty() {
            let one = finder.opened(request);
            let one = one.or_else(|| finder.verbatim(request, &intent));
            one.into_iter().collect()
        } else {
            named.to_vec()
        };
        let found = if named.is_empty() {
            finder.answer(request, &mut intent, recent)
        } else {
            Found {
                groups: by_kind(world, named, &Clause::default()),
                scope: Scope::Item,
                gap: None,
                about: None,
                guess: false,
            }
        };
        Self::new(world, request, day, intent, found)
    }

    fn new(
        world: &Arc<World>,
        request: &str,
        day: Day,
        mut intent: Intent,
        mut found: Found,
    ) -> Self {
        let mut left_out = vec![];
        for group in &mut found.groups {
            group.items.retain(|i| {
                let broken = world.broken.contains(i);
                if broken && !left_out.contains(i) {
                    left_out.push(*i);
                }
                !broken
            });
        }
        found.groups.retain(|g| !g.items.is_empty());
        if found.groups.is_empty() && found.gap.is_none() {
            found.gap = Some(Gap::Nothing);
        }
        // Mail and numbers from "the 14th" are from the last one, and plans are for the next.
        let back = |kind: ItemKind| !matches!(kind, ItemKind::Event | ItemKind::Todo);
        let over = |i: usize| match &world.items[i].body {
            ItemBody::Event(e) => day.distance(e.start_ms) < 0,
            ItemBody::Todo(t) => t.due_ms.is_some_and(|due| day.distance(due) < 0),
            _ => true,
        };
        for group in &mut found.groups {
            if over(group.items[0]) {
                group.clause.look_back();
            }
        }
        let shown = !found.groups.is_empty() && found.groups.iter().all(|g| over(g.items[0]));
        for clause in &mut intent.clauses {
            let asked = clause.kinds().next().is_some_and(back);
            if shown || asked || intent.past && found.groups.is_empty() {
                clause.look_back();
            }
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
        intent.scope = found.scope;
        let asked = found.groups.iter().find_map(|g| g.clause.when()?.window);
        intent.days = asked.map_or(30, |(days, _)| days);
        Self {
            selection: Selection {
                request: request.into(),
                day,
                intent,
                hits,
                aliases: vec![],
            },
            groups: found.groups,
            gap: found.gap,
            about: found.about,
            left_out,
            guess: found.guess,
            world: world.clone(),
        }
    }

    /// What a model gets to see: the things that match, as shown here, and nothing else.
    pub fn for_model(self) -> Selection {
        let alias = |hit: &Hit| {
            let who = self.world.by(self.world.find(&hit.item.id)?)?;
            let mail = matches!(hit.item.body, ItemBody::Email(_));
            (mail && !self.world.goes_by(who))
                .then(|| (hit.item.id.clone(), self.world.called(who)))
        };
        let aliases = self.hits.iter().filter_map(alias).collect();
        Selection {
            aliases,
            ..self.selection
        }
    }

    /// Whether there is anything a model could add. It cannot do what AkashOS cannot, and
    /// what is only a guess did not match, so it stays here.
    pub fn stays_local(&self) -> bool {
        let settled = matches!(
            self.gap,
            Some(Gap::Cannot(_) | Gap::Unknown | Gap::Unmatched(_))
        );
        let settled = settled || self.intent.deed.is_some();
        self.hits.is_empty()
            || self.guess
            || settled
            || self.groups.iter().any(|group| self.missing_share(group))
    }
}

/// The few things that help most with something that was opened, best first. What someone
/// wrote or read about it says more than a list of dates.
fn goes_with(world: &World, day: Day, mut close: Vec<(usize, f32)>) -> Vec<usize> {
    const FEW: usize = 4;
    let helps = |i: usize| match &world.items[i].body {
        ItemBody::Note(_) => 0.3,
        ItemBody::File(_) => 0.2,
        ItemBody::Event(e) => match day.distance(e.start_ms) {
            _ if e.end_ms <= day.now => -0.3,
            0..=1 => 0.15,
            _ => -0.1,
        },
        ItemBody::Todo(t) if t.done => -0.3,
        ItemBody::Todo(_) => 0.1,
        ItemBody::Email(m) if m.needs_reply => 0.1,
        ItemBody::Email(_) | ItemBody::Metric(_) => 0.0,
        ItemBody::Media(_) => -0.05,
    };
    // What is only a little alike is not what goes with it.
    let nearest = close.iter().map(|(_, score)| *score).fold(0.0, f32::max);
    close.retain(|(_, score)| *score >= 0.55 * nearest);
    for (i, score) in &mut close {
        *score += helps(*i);
    }
    close.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let best = close.first().map_or(0.0, |(_, score)| *score);
    let mut few: Vec<usize> = vec![];
    for (i, score) in close {
        let kind = world.items[i].kind();
        let same = few
            .iter()
            .filter(|&&j| world.items[j].kind() == kind)
            .count();
        if few.len() < FEW && same < 2 && score >= 0.45 * best {
            few.push(i);
        }
    }
    few
}

/// Why something is on show, in a few words.
fn why(world: &World, day: Day, clause: &Clause, i: usize) -> Option<String> {
    let item = &world.items[i];
    if let Some(who) = clause.who()
        && world.by(i) == Some(who)
    {
        let name = world.full_name(who);
        return Some(format!("From {name}"));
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
    /// Everything there is, indexed. While nothing has changed the `last` index still serves.
    pub fn load(fs: &Arc<AkashFs>, last: Option<Arc<Self>>) -> akash_fs::Result<Arc<Self>> {
        let revision = fs.revision();
        if let Some(last) = last.filter(|last| last.revision == revision) {
            return Ok(last);
        }
        let hits = fs.find(&Query {
            limit: EVERYTHING,
            ..Query::default()
        })?;
        // "Closest to now" changes by the minute. An order that stays put is easier to trust.
        let mut items: Vec<Item> = hits.into_iter().map(|hit| hit.item).collect();
        items.sort_by(|a, b| a.id.cmp(&b.id));
        let mut world = Self::new(items);
        world.fs = Some(fs.clone());
        world.revision = revision;
        Ok(Arc::new(world))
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
#[derive(Default)]
pub(crate) struct Found {
    pub groups: Vec<Group>,
    pub scope: Scope,
    pub gap: Option<Gap>,
    pub about: Option<usize>,
    pub guess: bool,
}

/// Whether two numbers belong on one card: drawn alike, over the same days.
fn alike(a: &Group, b: &Group) -> bool {
    let days = |g: &Group| g.clause.when().and_then(|w| w.window);
    a.kind == b.kind
        && (a.kind != ItemKind::Metric
            || a.clause.shape == b.clause.shape
                && a.clause.asks(Asks::Trend) == b.clause.asks(Asks::Trend)
                && days(a) == days(b))
}

impl Found {
    /// Adds what another part of the request found.
    fn add(&mut self, groups: Vec<Group>) {
        for group in groups {
            // One thing cannot be on two cards. Its history says what its figure does.
            let same = |g: &&mut Group| g.items.iter().any(|i| group.items.contains(i));
            if group.kind == ItemKind::Metric
                && let Some(known) = self.groups.iter_mut().find(same)
                && !alike(known, &group)
            {
                let drawn = |g: &Group| g.clause.shape.is_some() || g.clause.asks(Asks::Trend);
                if drawn(&group) && !drawn(known) {
                    known.clause = group.clause;
                }
                for i in group.items {
                    if !known.items.contains(&i) {
                        known.items.push(i);
                    }
                }
                continue;
            }
            let Some(known) = self.groups.iter_mut().find(|g| alike(g, &group)) else {
                self.groups.push(group);
                continue;
            };
            if known.items == group.items {
                known.clause.asks.extend(&group.clause.asks);
                continue;
            }
            // Whatever is said about them now has to be true of both.
            let theirs = &group.clause.parts;
            known.clause.parts.retain(|p| {
                let mut theirs = theirs.iter();
                theirs.any(|q| q.need == p.need && q.said == p.said)
            });
            for i in group.items {
                if !known.items.contains(&i) {
                    known.items.push(i);
                }
            }
        }
    }
}

impl Found {
    /// Puts numbers that are held against each other on one chart.
    fn compare(&mut self) {
        let days = |g: &Group| g.clause.when().and_then(|w| w.window);
        let Some(first) = self.groups.iter().position(|g| g.kind == ItemKind::Metric) else {
            return;
        };
        let span = days(&self.groups[first]);
        let mut more = vec![];
        let mut at = 0;
        self.groups.retain(|g| {
            let same = at > first && g.kind == ItemKind::Metric && days(g) == span;
            at += 1;
            if same {
                more.extend(g.items.iter().copied());
            }
            !same
        });
        let known = &mut self.groups[first];
        known.clause.shape = Some(Shape::Compare);
        for i in more {
            if !known.items.contains(&i) {
                known.items.push(i);
            }
        }
    }
}

impl Finder<'_> {
    fn answer(&self, request: &str, intent: &mut Intent, recent: Option<&Recent>) -> Found {
        let Some(deed) = intent.deed.clone() else {
            if let Some(carried) = recent.and_then(|recent| recent.carry_on(self, intent, false)) {
                return carried;
            }
            let found = self
                .named_metric(request, intent)
                .unwrap_or_else(|| self.find(intent));
            return self.unsaid(request, intent, found);
        };
        // A path is not permission to delete items that share a word with its stem.
        if deed.what == DELETE
            && let Some(name) = unsaid::identifiers(request).next()
        {
            return Found {
                gap: Some(Gap::Unmatched(vec![name])),
                ..Found::default()
            };
        }
        let meant = by_kind(self.world, self.meant(&deed, recent), &Clause::default());
        // One thing can go into the bin, and whoever sees it can do that there. Several at once
        // can't, and what isn't here is only that.
        if deed.what == DELETE {
            let found = Found {
                groups: meant,
                ..Found::default()
            };
            let found = match found.groups.is_empty() {
                true => self.find(intent),
                false => return found,
            };
            if found.groups.is_empty() && matches!(found.gap, Some(Gap::Unmatched(_))) {
                return found;
            }
            return Found {
                gap: Some(Gap::Cannot(deed.what)),
                ..Found::default()
            };
        }
        Found {
            groups: meant,
            gap: Some(Gap::Cannot(deed.what)),
            ..Found::default()
        }
    }

    /// A chart or a best day can name a whole rate. Its last word can also
    /// name the count, so resolve the title before ranking the individual words.
    fn named_metric(&self, request: &str, intent: &Intent) -> Option<Found> {
        let [clause] = intent.clauses.as_slice() else {
            return None;
        };
        if intent.shape.is_none() && clause.order.is_none() && clause.when().is_none() {
            return None;
        }
        let said = words::read(request);
        let mut named = self.world.metrics.iter().copied().filter(|&i| {
            let title = words::read(&self.item(i).title);
            let exact = |run: &[Word]| run.iter().zip(&title).all(|(w, t)| w.text == t.text);
            title.len() > 1
                && said.windows(title.len()).any(exact)
                && clause
                    .parts
                    .iter()
                    .filter(|part| part.weighs())
                    .all(|part| {
                        !part.not
                            && match part.need {
                                Need::When(_) | Need::Kind(ItemKind::Metric) => true,
                                Need::Topic => title.iter().any(|w| w.text == part.said),
                                _ => false,
                            }
                    })
        });
        let i = named.next()?;
        named.next().is_none().then(|| Found {
            groups: by_kind(self.world, vec![i], clause),
            ..Found::default()
        })
    }

    /// The thing that something was to be done to, if it is here. It has to be named: the
    /// lights are not the photos of light, and a flight to Paris is not the one to Tokyo.
    fn meant(&self, deed: &Deed, recent: Option<&Recent>) -> Vec<usize> {
        const FEW: usize = 3;
        let world = self.world;
        let (kinds, waits) = match deed.about {
            About::Nothing => return vec![],
            About::New => (&[][..], false),
            About::These(kinds) => (kinds, false),
            About::Somebody(kinds) => (kinds, true),
        };
        let kind = |i: usize| self.item(i).kind();
        let over = |i: &usize| match &self.item(*i).body {
            ItemBody::Todo(t) => t.done,
            ItemBody::Event(e) => e.end_ms <= self.day.now,
            _ => false,
        };
        let few = |mut items: Vec<usize>| {
            if items.iter().any(|i| !over(i)) {
                items.retain(|i| !over(i));
            }
            let first = kinds.iter().find(|k| items.iter().any(|&i| kind(i) == **k));
            items.retain(|&i| first.is_none_or(|k| kind(i) == *k));
            (1..=FEW).contains(&items.len()).then_some(items)
        };
        // "Call Dad" is the name of a task, and so is a whole line typed again. One word is not
        // enough for that: "mark it as read" is not about a note called "Reading".
        let titled = (0..world.items.len()).filter(|&i| {
            let shown = !matches!(kind(i), ItemKind::Metric | ItemKind::Media);
            shown && world.title_words(i) > 1 && world.title_said(i, &deed.said) > 0.99
        });
        if let Some(items) = few(titled.collect()) {
            return items;
        }
        for words in &deed.objects {
            // "Fix the table" is the task that starts with it: "Fix the short leg on the big
            // table".
            let object = self.telling(words);
            let task = |i: &usize| {
                let starts = kind(*i) == ItemKind::Todo && world.starts_with(*i, &deed.verb);
                starts && self.names(&object, *i, true)
            };
            if let Some(items) = few((0..world.items.len()).filter(task).collect()) {
                return items;
            }
            let named = |i: &usize| kinds.contains(&kind(*i)) && self.names(&object, *i, false);
            let mut asked = Intent::of(words, world, self.day);
            let found = self.find(&mut asked);
            let sure = found.gap.is_none() && !found.guess;
            let near = found.groups.iter().flat_map(|g| g.items.iter().copied());
            let near: Vec<usize> = near.filter(|_| sure).collect();
            // "The flight confirmation": one thing is all of that, whatever it is called.
            let all = |i: usize| {
                let mut topics = asked.clauses.iter().flat_map(Clause::topics);
                topics.all(|p| self.explains(p, i) >= 0.5)
            };
            if let ([one], true) = (near.as_slice(), object.len() > 1)
                && kinds.contains(&kind(*one))
                && all(*one)
            {
                return near;
            }
            if let Some(items) = few(near.into_iter().filter(|i| named(i)).collect()) {
                return items;
            }
            let said: Vec<String> = words.iter().map(|w| w.stem.clone()).collect();
            let fits = (0..world.items.len()).filter(named);
            let fits: Vec<(usize, f32)> = fits.map(|i| (i, world.title_said(i, &said))).collect();
            let best = fits.iter().map(|(_, said)| *said).fold(0.0, f32::max);
            let best = fits
                .iter()
                .filter(|(_, said)| *said >= best)
                .map(|(i, _)| *i);
            if let Some(items) = few(best.collect()) {
                return items;
            }
        }
        let wall = recent.filter(|_| deed.this).and_then(|r| r.lead(world));
        if let Some(lead) = wall.filter(|&i| kinds.contains(&kind(i))) {
            return vec![lead];
        }
        // "Tell Theo yes" is an answer to what he asked.
        let asks = (0..world.items.len()).filter_map(|i| match &self.item(i).body {
            ItemBody::Email(m) if m.needs_reply && world.by(i) == deed.to => Some((m.sent_ms, i)),
            _ => None,
        });
        let asks = asks.max().filter(|_| waits && deed.to.is_some());
        asks.map(|(_, i)| i).into_iter().collect()
    }

    /// "Open the launch" is about the one thing that is a launch, and not about everything that
    /// has to do with it.
    fn opened(&self, request: &str) -> Option<usize> {
        const DOORS: &[&str] = &["open the", "go to the", "take me to the", "jump to the"];
        let words = words::read(request);
        let text = |n: usize| -> Option<String> {
            let words: Vec<&str> = words.get(..n)?.iter().map(|w| w.text.as_str()).collect();
            Some(words.join(" "))
        };
        let door = DOORS.iter().find_map(|door| {
            let n = door.split(' ').count();
            (text(n)? == *door).then_some(n)
        })?;
        let object = &words[door..];
        let plain = |w: &Word| !world::little(&w.text);
        if object.is_empty() || object.len() > 3 || !object.iter().all(plain) {
            return None;
        }
        let told = self.telling(object);
        let is_one = |i: &usize| {
            let mut words = object.iter().map(|w| [(w.stem.clone(), 1.0)]);
            words.any(|word| self.world.heads(*i, &word)) && self.names(&told, *i, false)
        };
        let mut found = (0..self.world.items.len()).filter(is_one);
        found.next().filter(|_| found.next().is_none())
    }

    /// The words that could name something, and every way they are written here.
    fn telling<'w>(&self, words: &'w [Word]) -> Vec<Told<'w>> {
        let small = |w: &&Word| {
            let senses = lexicon().exact(&w.text).unwrap_or_default();
            !world::little(&w.text) && senses != [Sense::Quiet]
        };
        let told = |word: &'w Word| Told {
            word,
            forms: self
                .world
                .forms(&word.stem)
                .into_iter()
                .map(str::to_owned)
                .collect(),
            who: self.world.person(word).or_else(|| self.world.role_of(word)),
        };
        words.iter().filter(small).map(told).collect()
    }

    /// Whether these words name an item: each of them is in its title, on a label, the kind of
    /// thing it is, or somebody who has to do with it. Nobody's name is enough by itself, unless
    /// something else is already `sure`.
    fn names(&self, told: &[Told<'_>], i: usize, sure: bool) -> bool {
        let kind = self.item(i).kind();
        let (mut labelled, mut sort, mut theirs) = (sure, false, false);
        for Told { word, forms, who } in told {
            let senses = lexicon().exact(&word.text).unwrap_or_default();
            let same = |s: &Sense| match s {
                Sense::Kind(k) => *k == kind,
                Sense::Format => kind == ItemKind::File,
                _ => false,
            };
            let label = forms.iter().any(|form| self.world.labels(i, form));
            if let Some(who) = who {
                let known = &self.world.people[*who].names;
                theirs |= label
                    || self.world.involves(i, *who)
                    || known.iter().any(|name| self.world.labels(i, name));
                if !theirs {
                    return false;
                }
            } else if label {
                labelled = true;
            } else if senses.iter().any(same) {
                sort = true;
            } else if !senses.contains(&Sense::Vague) {
                return false;
            }
        }
        !told.is_empty() && (labelled || sort && theirs)
    }

    /// "Who do I have to call", "what do I need to buy for Dad": the tasks that begin with that,
    /// or else have it in their title.
    fn to_do(&self, intent: &Intent) -> Option<Vec<usize>> {
        let [clause] = intent.clauses.as_slice() else {
            return None;
        };
        if !clause.leans.contains(&(ItemKind::Todo, 2.0)) {
            return None;
        }
        let deed = clause.parts.iter().rfind(|p| !p.not && p.doing)?;
        let echoes = || deed.echoes.iter().filter(|(_, sure)| *sure > 0.5);
        let begins = |i: usize| echoes().any(|(word, _)| self.world.starts_with(i, word));
        // "What do I need to pack" is on the list called "Packing for Tokyo".
        let listed = |i: usize| {
            let kind = self.item(i).kind();
            matches!(kind, ItemKind::Note | ItemKind::File) && begins(i)
        };
        let all = 0..self.world.items.len();
        if intent.opening == "what" && all.clone().any(listed) {
            return None;
        }
        let rest = |p: &&Part| !p.not && !p.doing && p.weighs();
        let rest: Vec<&Part> = clause.parts.iter().filter(rest).collect();
        let fits = |i: &usize| {
            let open = matches!(&self.item(*i).body, ItemBody::Todo(t) if !t.done);
            open && rest.iter().all(|p| self.explains(p, *i) >= 0.4)
        };
        let open: Vec<usize> = all.filter(fits).collect();
        let titled = |i: usize| {
            let said: Vec<String> = echoes().map(|(word, _)| word.clone()).collect();
            deed.gain > 0.2 && self.world.title_says(i, &said)
        };
        let found: Vec<usize> = open.iter().copied().filter(|&i| begins(i)).collect();
        let found = if found.is_empty() {
            open.into_iter().filter(|&i| titled(i)).collect()
        } else {
            found
        };
        (!found.is_empty()).then_some(found)
    }

    /// "The presentation about who we are": small words, but exactly these are in it.
    fn verbatim(&self, request: &str, intent: &Intent) -> Option<usize> {
        const BEFORE: &[&str] = &[
            "about", "says", "say", "saying", "called", "named", "titled",
        ];
        let words = words::read(request);
        let from = words
            .iter()
            .position(|w| BEFORE.contains(&w.text.as_str()))?
            + 1;
        let run = words.get(from..).filter(|run| run.len() > 2)?;
        let small = |w: &Word| {
            let senses = lexicon().exact(&w.text).unwrap_or_default();
            world::little(&w.text) || senses.contains(&Sense::Quiet)
        };
        if !run.iter().all(small) {
            return None;
        }
        let kinds: Vec<ItemKind> = intent.clauses.iter().flat_map(Clause::kinds).collect();
        let says = |i: &usize| {
            let item = self.item(*i);
            (kinds.is_empty() || kinds.contains(&item.kind()))
                && facts::passages(item).into_iter().any(|text| {
                    let text = words::read(text);
                    let same = |at: &[Word]| at.iter().zip(run).all(|(a, b)| a.text == b.text);
                    text.windows(run.len()).any(same)
                })
        };
        let mut found = (0..self.world.items.len()).filter(says);
        found.next().filter(|_| found.next().is_none())
    }

    fn find(&self, intent: &mut Intent) -> Found {
        self.promote(intent);
        if let Some(tasks) = self.to_do(intent) {
            return Found {
                groups: by_kind(self.world, tasks, &intent.clauses[0]),
                ..Found::default()
            };
        }
        // "I'm meeting Theo later, what should I know?" is about Theo.
        if intent.overall
            && let Some(who) = intent.clauses.iter().find_map(Clause::who)
        {
            let theirs = Part {
                need: Need::Who(who, world::Tie::Any),
                gain: 1.2,
                cost: 1.2,
                ..Part::kind(ItemKind::Email)
            };
            intent.clauses = vec![Clause {
                parts: vec![theirs],
                ..Clause::default()
            }];
            intent.overall = false;
        }
        let reaches = |c: &Clause| c.anchored() || !intent.pressing && c.hinted();
        // "Before my next call, what should I look at first?" wants the second half.
        if intent.overall || !intent.clauses.iter().any(reaches) {
            let when = intent.clauses.iter().find_map(|c| c.when().cloned());
            let states = intent.clauses.iter().flat_map(Clause::states).next();
            if intent.pressing || intent.missed || when.is_some() || states.is_some() {
                return self.brief(intent, when.as_ref());
            }
            return Found::default();
        }
        if intent.pressing {
            // "What's going on with Theo" is not only about meetings.
            for clause in &mut intent.clauses {
                clause.leans.retain(|(_, weight)| *weight > 1.0);
            }
        }
        // "Am I free?" means now, unless it says otherwise.
        if intent.asks(Asks::Free) && intent.clauses.iter().all(|c| c.when().is_none()) {
            let today = Part {
                need: Need::When(When::last(1)),
                ..Part::kind(ItemKind::Event)
            };
            intent.clauses[0].parts.push(today);
        }
        let own = |c: &Clause| c.topics().next().is_some();
        let apart = intent.clauses.len() > 1 && intent.clauses.iter().all(own);
        self.share(&mut intent.clauses);
        self.join(&mut intent.clauses, &intent.asks);
        lean_back(&mut intent.clauses);
        let whole = self
            .in_question(intent)
            .or_else(|| self.both(intent))
            .or_else(|| self.as_one(intent));
        if let Some(found) = whole {
            return found;
        }
        let mut found = Found::default();
        let mut before: Option<Recent> = None;
        for clause in &intent.clauses {
            // "Ines's mail and what I owe her": the second half carries on from the first.
            if let (Some(points), Some(before)) = (clause.points, &before) {
                let mut own = Intent {
                    clauses: vec![clause.clone()],
                    points: Some(points),
                    asks: clause.asks.clone(),
                    shape: clause.shape,
                    ..Intent::default()
                };
                let good = |f: &Found| !f.groups.is_empty() && f.gap.is_none();
                let named = clause.topics().next().is_some();
                // "Ines's invoice and the shoot it was for" is not the invoice twice.
                let new = |f: &Found| {
                    let mut items = f.groups.iter().flat_map(|g| &g.items);
                    items.any(|i| !found.groups.iter().any(|g| g.items.contains(i)))
                };
                let more = self.belonging(clause, before).filter(|f| named && new(f));
                let more = more.or_else(|| before.carry_on(self, &mut own, true).filter(good));
                // Photos may not be linked to a visit, but they go by its name.
                let more = more.or_else(|| self.belonging(clause, before).filter(&new));
                if let Some(more) = more {
                    found.add(more.groups);
                    continue;
                }
                // "The task for it", when there is none, is not every task.
                if !clause.anchored() || clause.only_a_kind() {
                    continue;
                }
            }

            let two = self.apart(clause).filter(|_| clause.count != Count::One);
            if let Some(items) = two {
                found.add(by_kind(self.world, items, clause));
                continue;
            }
            if let Some(linked) = self.through(clause) {
                found.add(by_kind(self.world, linked, clause));
                continue;
            }
            let (mut picked, clause) = self.pick_and_read(clause, intent);
            // "Gift ideas for Dad" are in a note, if there is one about that.
            let written = |items: &[usize]| self.item(items[0]).kind() == ItemKind::Note;
            let noted = clause.noted();
            let fits = |items: &[usize]| {
                written(items) && noted.as_ref().is_none_or(|n| self.covers(n, items))
            };
            if !matches!(&picked, Ok((items, _)) if fits(items))
                && let Some(noted) = noted
                && let Ok((items, None)) = self.pick(&noted, intent)
                && self.covers(&noted, &items)
            {
                picked = Ok((items, None));
            }
            match picked {
                Ok((items, note)) => {
                    found.gap = found.gap.or(note);
                    let groups = by_kind(self.world, items, &clause);
                    if groups.len() > 1 {
                        found.scope = Scope::Overview;
                    }
                    let mut groups = groups;
                    // "The launch, its budget and my talk": of several things, one of each.
                    let named = clause.topics().next().is_some() && clause.kinds().next().is_none();
                    if apart || named && intent.clauses.len() > 1 {
                        groups.truncate(1);
                        found.scope = Scope::Search;
                    }
                    before = Recent::of_groups(self.world, &groups).or(before);
                    found.add(groups);
                }
                Err(gap) => found.gap = found.gap.or(Some(gap)),
            }
        }
        // Better the closest thing there is, and what was not understood, than nothing.
        if found.groups.is_empty()
            && matches!(found.gap, Some(Gap::Unmatched(_)))
            && let [clause] = intent.clauses.as_slice()
            && let Some(i) = self.closest_to(clause)
        {
            found.groups = by_kind(self.world, vec![i], clause);
            found.guess = true;
        }
        if intent.company
            && let Some(near) = self.company(&found)
        {
            return near;
        }
        // "Which email came with attached photos" is after the email.
        let mail = |c: &Clause| c.kinds().any(|k| k == ItemKind::Email);
        let letter = intent.opening == "which" && intent.clauses.iter().any(mail);
        if intent.asks(Asks::Attached) && !letter {
            // Nothing is attached, and the letter says why.
            let attached = self.attached(&found.groups);
            if !attached.is_empty() || !intent.clauses.iter().any(|c| c.kinds().next().is_some()) {
                found.groups = attached;
            }
        }
        if intent.shape == Some(Shape::Compare) {
            found.compare();
        }
        // "How close are we to being ready" wants what is left, not all there is.
        let faring = intent.asks(Asks::Goal) || intent.asks(Asks::Doing);
        if intent.around && !faring || intent.pressing {
            self.surround(&mut found, intent.around);
        }
        self.measure(&mut found);
        if found.scope == Scope::Overview && intent.clauses.len() == 1 && !intent.everything {
            found.groups.sort_by_key(|g| self.urgency(g));
        }
        found
    }

    /// "Which pictures did Ines choose": no picture says so. Her letter does, and the
    /// pictures are linked to it.
    fn through(&self, clause: &Clause) -> Option<Vec<usize>> {
        let mut kinds = clause.kinds();
        let kind = kinds
            .next()
            .filter(|k| matches!(k, ItemKind::Media | ItemKind::File))?;
        let own = |p: &Part| {
            let mut parts = clause.parts.iter();
            !parts.any(|k| matches!(k.need, Need::Kind(_)) && k.said == p.said)
        };
        if kinds.next().is_some() || clause.count == Count::One || !clause.topics().any(own) {
            return None;
        }
        let all = |i: usize| {
            let known = |p: &Part| {
                p.need != Need::Topic || !p.weighs() || !own(p) || self.explains(p, i) >= 0.6
            };
            let who = |p: &Part| !matches!(p.need, Need::Who(..)) || self.explains(p, i) >= 0.6;
            clause
                .parts
                .iter()
                .filter(|p| !p.not)
                .all(|p| known(p) && who(p))
        };
        let items = || 0..self.world.items.len();
        let direct = |i: usize| {
            let mut topics = clause.topics().filter(|p| own(p));
            topics.any(|p| self.explains(p, i) >= 0.6)
        };
        let verb = |p: &Part| p.doing || p.need == Need::Topic && !p.weighs();
        if items().any(|i| self.item(i).kind() == kind && direct(i))
            && !clause.topics().filter(|p| own(p)).all(verb)
        {
            return None;
        }
        let says = items().find(|&i| self.item(i).kind() != kind && all(i))?;
        let linked = self.world.linked(says).into_iter().map(|(other, _)| other);
        let mut linked: Vec<usize> = linked.filter(|&i| self.item(i).kind() == kind).collect();
        linked.sort_by_key(|&i| self.order(None, i));
        (!linked.is_empty()).then_some(linked)
    }

    /// Whether one item, and not just the clause as a whole, covers every subject.
    fn covers(&self, clause: &Clause, items: &[usize]) -> bool {
        let first = items.first();
        first.is_some_and(|&i| {
            let mut topics = clause.topics().peekable();
            topics.peek().is_some() && topics.all(|p| self.explains(p, i) >= 0.35)
        })
    }

    /// "Have we booked the flights?" is about the task, if there is one.
    fn in_question(&self, intent: &Intent) -> Option<Found> {
        let [clause] = intent.clauses.as_slice() else {
            return None;
        };
        // "Did we sell more than last week" is not about a task.
        let numbers = intent.shape.is_some() || intent.asks(Asks::Trend);
        if !intent.own || numbers {
            return None;
        }
        // The pictures are part of what was to be done, not what is wanted.
        let mut task = clause.described();
        task.parts
            .retain(|p| !matches!(p.need, Need::State(_) | Need::When(_)));
        task.parts.push(Part::kind(ItemKind::Todo));
        task.count = Count::One;
        // "The last six" is what they are called, and not the latest.
        task.order = None;
        let (items, gap) = self.pick(&task, intent).ok()?;
        (gap.is_none() && self.covers(&task, &items)).then(|| Found {
            groups: by_kind(self.world, items, &task),
            ..Found::default()
        })
    }

    /// "Pictures and facts for journalists" is one thing, if one thing has them all.
    fn as_one(&self, intent: &Intent) -> Option<Found> {
        let [first, second] = intent.clauses.as_slice() else {
            return None;
        };
        let bare = first
            .parts
            .iter()
            .all(|p| matches!(p.need, Need::Kind(_)) || !p.weighs());
        if !bare || first.kinds().next().is_none() || second.kinds().next().is_some() {
            return None;
        }
        let mut one = first.described();
        one.parts.extend(second.parts.iter().cloned());
        one.asks.extend(&second.asks);
        let (items, gap) = self.pick(&one, intent).ok()?;
        (gap.is_none() && self.covers(&one, &items)).then(|| Found {
            groups: by_kind(self.world, items, &one),
            ..Found::default()
        })
    }

    /// "The email with the loading times" is one thing, if one thing has it all. "The email
    /// with the matching task" is two.
    fn join(&self, clauses: &mut Vec<Clause>, asks: &[Asks]) {
        let mut i = 1;
        while i < clauses.len() {
            // What came before it is often no more than a kind: "the email".
            let bare = clauses[i - 1].only_a_kind() && clauses[i].kinds().next().is_none();
            if clauses[i].with || bare && i + 1 < clauses.len() {
                let mut one = clauses[i - 1].clone();
                one.parts.extend(clauses[i].described().parts);
                let asked = Intent {
                    asks: asks.to_vec(),
                    ..Intent::default()
                };
                // "The loading email with the floor plan": there is such a plan, so it is two.
                let kinds: Vec<ItemKind> = clauses[i - 1].kinds().collect();
                let other = clauses[i].with
                    && self
                        .pick(&clauses[i], &Intent::default())
                        .is_ok_and(|(items, gap)| {
                            let last = clauses[i].topics().last();
                            let itself = |&i: &usize| {
                                !kinds.contains(&self.item(i).kind())
                                    && last.is_some_and(|p| self.world.heads(i, &p.echoes))
                            };
                            gap.is_none()
                                && self.covers(&clauses[i], &items)
                                && items.iter().any(itself)
                        });
                if other {
                    i += 1;
                    continue;
                }
                let found = self.pick(&one, &asked);
                if found.is_ok_and(|(items, gap)| gap.is_none() && self.covers(&one, &items)) {
                    clauses[i - 1] = one;
                    clauses.remove(i);
                    continue;
                }
            }
            i += 1;
        }
    }

    /// "The launch and its budget": the subject before it, with this one's own words.
    fn belonging(&self, clause: &Clause, before: &Recent) -> Option<Found> {
        if !clause.anchored() {
            return None;
        }
        let subject = before.topics().cloned();
        let subject: Vec<Part> = subject.map(|p| Part { spare: false, ..p }).collect();
        // "The hinge samples mail and my ideas for it": for the hinge, if not the samples.
        (1..=subject.len()).rev().find_map(|n| {
            let mut whole = clause.clone().settled();
            whole.parts.extend(subject[..n].iter().cloned());
            let (items, gap) = self.pick(&whole, &Intent::default()).ok()?;
            (gap.is_none() && self.covers(&whole, &items)).then(|| Found {
                groups: by_kind(self.world, items, clause),
                ..Found::default()
            })
        })
    }

    /// What goes with the first thing found, without the thing itself.
    fn company(&self, found: &Found) -> Option<Found> {
        let about = *found.groups.first()?.items.first()?;
        let id = &self.item(about).id;
        let more = self.world.fs.as_ref()?.related(id, 16).ok()?;
        let close = more.into_iter().filter_map(|hit| {
            let i = self.world.find(&hit.item.id)?;
            (i != about).then_some((i, hit.score))
        });
        let near = goes_with(self.world, self.day, close.collect());
        (!near.is_empty()).then(|| Found {
            groups: by_kind(self.world, near, &Clause::default()),
            scope: Scope::Related,
            gap: None,
            about: Some(about),
            guess: false,
        })
    }

    /// How a launch is going also shows in what it sells: adds the number that goes by the
    /// same name.
    fn measure(&self, found: &mut Found) {
        let moving = |g: &Group| g.clause.asks(Asks::Doing) || g.clause.asks(Asks::Goal);
        let numbers = found.groups.iter().any(|g| g.kind == ItemKind::Metric);
        if numbers || !found.groups.iter().any(moving) {
            return;
        }
        let events = found.groups.iter().filter(|g| g.kind == ItemKind::Event);
        let names: Vec<(String, f32)> = events
            .flat_map(|g| &g.items)
            .flat_map(|&i| words::read(&self.item(i).title))
            .filter(|w| !world::little(&w.text))
            .map(|w| (w.stem, 1.0))
            .collect();
        let numbers = self.world.metrics.iter().copied();
        let named = numbers.map(|i| (i, self.world.uses(i, &names)));
        let best = named
            .filter(|(_, sure)| *sure >= 0.8)
            .max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
        if let Some((metric, _)) = best {
            found.groups.push(Group {
                kind: ItemKind::Metric,
                items: vec![metric],
                clause: Clause::default(),
            });
            found.scope = Scope::Overview;
        }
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

    /// Someone waiting comes first, then mail from whoever was asked about, then what is
    /// due or about to happen.
    fn urgency(&self, group: &Group) -> u8 {
        let soon = |ms: i64| self.day.distance(ms) <= 14;
        let theirs = group.clause.who().is_some();
        let first = group.items.iter().map(|&i| match &self.item(i).body {
            ItemBody::Email(m) if m.needs_reply => 0,
            ItemBody::Email(_) if theirs => 1,
            ItemBody::Todo(t) if !t.done && t.due_ms.is_some_and(soon) => 2,
            ItemBody::Event(e) if e.end_ms > self.day.now && soon(e.start_ms) => 2,
            _ => 3,
        });
        first.min().unwrap_or(3)
    }

    /// "How much did we make", "how many people are coming": when a number is wanted and
    /// nothing names one, the small words get to say which.
    fn promote(&self, intent: &mut Intent) {
        if intent.clauses.iter().any(Clause::anchored) {
            return;
        }
        let amounts = [Asks::HowMuch, Asks::HowMany, Asks::Average, Asks::Total];
        let moves = [Asks::Goal, Asks::Trend];
        let amount = amounts.into_iter().any(|a| intent.asks(a));
        let moving = intent.faring || moves.into_iter().any(|a| intent.asks(a));
        if !amount && !moving {
            return;
        }
        let tracked = |part: &Part| {
            let mut items = self.world.metrics.iter().copied();
            part.need == Need::Topic && items.any(|i| self.world.counts(i, &part.echoes))
        };
        let mut parts: Vec<&mut Part> = intent
            .clauses
            .iter_mut()
            .flat_map(|c| &mut c.parts)
            .collect();
        // "How much have we taken this month" can only be about money.
        let number = parts.iter().any(|p| tracked(p));
        let unsaid = intent.asks.contains(&Asks::HowMuch) && !number && intent.counted.is_none();
        for part in &mut parts {
            // What is counted, unless the count is one that is kept.
            let counted = intent.counted.as_ref() == Some(&part.echoes);
            if tracked(part) || !number && counted {
                part.gain = 1.0;
                part.cost = 1.0;
            }
        }
        if unsaid && !moving {
            let money = Part {
                need: Need::Topic,
                said: "money".into(),
                echoes: self.world.echoes("money"),
                gain: 1.0,
                cost: 1.0,
                ..Part::kind(ItemKind::Metric)
            };
            if tracked(&money) {
                intent.clauses[0].parts.push(money);
                intent.clauses[0].parts.push(Part::kind(ItemKind::Metric));
            }
            return;
        }
        // "Are we doing better than last week?" is about all of them.
        if number || moving {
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
            both.asks.extend(&clause.asks);
        }
        let (items, _) = self.pick(&both, intent).ok()?;
        Some(Found {
            groups: by_kind(self.world, items, &both),
            ..Found::default()
        })
    }

    /// "My tasks and meetings for tomorrow": what one side leaves out, the other lends.
    fn share(&self, clauses: &mut [Clause]) {
        for i in 0..clauses.len() {
            // "Tomorrow's meetings and anything due then"
            if clauses[i].then && clauses[i].when().is_none() && i > 0 {
                let when = clauses[i - 1]
                    .parts
                    .iter()
                    .find(|p| matches!(p.need, Need::When(_)));
                let when = when.cloned();
                clauses[i].parts.extend(when);
                continue;
            }
            let clause = &clauses[i];
            if clause.points.is_some() {
                continue;
            }
            let bare = clause.topics().next().is_none() || clause.jotted() || clause.meets();
            let number = !bare && clause.when().is_none() && self.measured(clause);
            if !bare && !number {
                continue;
            }
            let has =
                |test: fn(&Need) -> bool| clause.parts.iter().any(|p| test(&p.need) && p.weighs());
            let kind = has(|n| matches!(n, Need::Kind(_)))
                || i > 0 && (clause.shape.is_some() || clause.jotted() || clause.written());
            let rest = has(|n| matches!(n, Need::When(_) | Need::Who(..) | Need::State(_)));
            let drawn = clause.shape.is_some() && !has(|n| matches!(n, Need::Kind(_)));
            if kind && rest && !drawn {
                continue;
            }
            let next = Some(i + 1).filter(|j| *j < clauses.len());
            let near = i.checked_sub(1).into_iter().chain(next);
            // "Kura Hall contract, floor plan and photos" are all of Kura Hall.
            let far = (0..i.saturating_sub(1)).rev();
            for (j, headless) in near
                .map(|j| (j, false))
                .chain(far.map(|j| (j, true)))
                .collect::<Vec<_>>()
            {
                // "The hinge email": the email is what it is, and the hinge what it is about.
                let kind_said = |p: &Part| matches!(p.need, Need::Kind(_)) && !p.said.is_empty();
                let whole = clauses[j].parts.iter().any(kind_said);
                let last = clauses[j].topics().last().map(|p| p.said.clone());
                let last = last.filter(|_| !whole);
                let lent: Vec<Part> = clauses[j]
                    .parts
                    .iter()
                    .filter(|p| {
                        !headless || p.need == Need::Topic && Some(&p.said) != last.as_ref()
                    })
                    .filter(|p| match p.need {
                        // "Theo's last mail and when we talk": only with whom.
                        _ if clause.meets() => matches!(p.need, Need::Who(..)) && p.weighs(),
                        Need::When(_) => true,
                        // "Kenji and Theo's emails" lends the kind to the left.
                        Need::Kind(_) => bare && !kind,
                        Need::Who(..) | Need::Topic => bare && kind && p.weighs(),
                        Need::State(_) => false,
                    })
                    .cloned()
                    .map(|part| Part {
                        // "What did Theo say and when do we talk": he sent one, and is on the other.
                        need: match part.need {
                            Need::Who(who, _) if clause.meets() => Need::Who(who, world::Tie::Any),
                            need => need,
                        },
                        spare: false,
                        ..part
                    })
                    .collect();
                if lent.is_empty() {
                    continue;
                }
                let mut more = clauses[i].clone().settled();
                if more.shape.is_some() && more.kinds().next().is_none() {
                    more.parts.push(Part::kind(ItemKind::Metric));
                }
                more.parts.extend(lent);
                let whole = self.pick(&more, &Intent::default());
                let kinds: Vec<ItemKind> = more.kinds().collect();
                let right = |i: &usize| kinds.is_empty() || kinds.contains(&self.item(*i).kind());
                if whole.is_ok_and(|(items, gap)| gap.is_none() && items.iter().all(right)) {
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

    /// What matters over these days: people waiting, things due, places to be.
    fn brief(&self, intent: &Intent, when: Option<&When>) -> Found {
        let today = When::last(1);
        let span = when.unwrap_or(&today);
        let (from, to) = if self.past { span.back } else { span.ahead };
        let now = from <= 0 && to >= 0;
        let missed = intent.missed;
        // A day that is over is told by what came in and what got done.
        let over = to < 0;
        let told = |m: &Email| {
            let least = if to - from < 2 {
                Importance::Normal
            } else {
                Importance::High
            };
            m.importance >= least && (from..=to).contains(&self.day.distance(m.sent_ms))
        };
        let mut found: Vec<usize> = (0..self.world.items.len())
            .filter(|&i| match &self.item(i).body {
                ItemBody::Email(m) if missed => m.unread && m.importance != Importance::Low,
                ItemBody::Email(m) if over => told(m),
                ItemBody::Email(m) => now && m.needs_reply,
                ItemBody::Todo(t) if over && t.done => self.within(span, self.item(i)),
                ItemBody::Todo(t) => {
                    let due = t.due_ms.map(|ms| self.day.distance(ms));
                    !t.done
                        && due.is_some_and(|d| {
                            let hour = t.due_ms.map(|ms| self.day.minute(ms));
                            // "Thursday morning" leaves out what is due that evening.
                            let hours = span.hours.zip(hour);
                            let then =
                                hours.is_none_or(|((from, to), at)| (from..=to).contains(&at));
                            (now || missed) && d < 0 || !missed && (from..=to).contains(&d) && then
                        })
                }
                ItemBody::Event(e) if !missed => {
                    let been = self.past || over || e.end_ms > self.day.now;
                    self.within(span, self.item(i)) && been
                }
                _ => false,
            })
            .collect();
        found.sort_by_key(|&i| self.order(None, i));
        let first = if now || missed || over {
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
            about: None,
            guess: false,
        }
    }
}

/// "Ines's bill and the task for it", "the quote and their request": what the second half
/// is follows from how it is put, and the first half is something else.
fn lean_back(clauses: &mut [Clause]) {
    for i in 1..clauses.len() {
        let clause = &mut clauses[i];
        let person = clause.points == Some(Points::Person);
        if clause.points.is_none() || person || clause.topics().next().is_some() {
            continue;
        }
        if clause.kinds().next().is_none()
            && clause.asks.is_empty()
            && let Some((kind, _)) = clause.leans.iter().find(|(_, weight)| *weight >= 1.0)
        {
            let kind = *kind;
            clause.parts.push(Part::kind(kind));
        }
        if !clause.only_a_kind() || clauses[i - 1].kinds().next().is_some() {
            continue;
        }
        let kinds: Vec<ItemKind> = clauses[i].kinds().collect();
        for kind in kinds {
            clauses[i - 1].parts.push(Part {
                not: true,
                ..Part::kind(kind)
            });
        }
    }
}

impl Clause {
    /// "The task for it": says what kind of thing, and nothing else.
    fn only_a_kind(&self) -> bool {
        let mut parts = self.parts.iter().filter(|p| p.weighs() && !p.not);
        self.kinds().next().is_some() && parts.all(|p| matches!(p.need, Need::Kind(_)))
    }

    fn hints(&self, kind: ItemKind) -> bool {
        let spare = self.topics().next().is_some() && self.topics().all(|p| p.spare);
        spare && self.leans.iter().any(|(lean, _)| *lean == kind)
    }

    /// "My ideas", "my thoughts": in a note, about whatever was mentioned before.
    fn jotted(&self) -> bool {
        // A list may be a file as well.
        self.hints(ItemKind::Note) && !self.leans.contains(&(ItemKind::File, 1.5))
    }

    /// The same clause, looking for a note, when it asks for ideas about something.
    fn noted(&self) -> Option<Self> {
        let ideas = self.parts.iter().any(|p| p.spare);
        let own = self.topics().any(|p| !p.spare) || self.who().is_some();
        let leans = self.leans.contains(&(ItemKind::Note, 1.0)) && self.kinds().next().is_none();
        (leans && ideas && own).then(|| {
            let mut clause = self.clone();
            for part in clause.parts.iter_mut().filter(|p| p.spare) {
                part.cost = 0.0;
            }
            clause.parts.push(Part::kind(ItemKind::Note));
            clause
        })
    }

    /// "When we talk", "when we meet": with whoever was mentioned before.
    fn meets(&self) -> bool {
        self.hints(ItemKind::Event) && self.who().is_none() && self.asks(Asks::When)
    }

    /// The same clause, with "ideas" as a kind of thing rather than its subject.
    fn settled(mut self) -> Self {
        if self.jotted() {
            for part in self.parts.iter_mut().filter(|p| p.spare) {
                part.cost = 0.0;
            }
            self.parts.push(Part::kind(ItemKind::Note));
        }
        self
    }

    /// The same clause without what was only assumed: that what Dad needs is in a letter from
    /// him. `None` when nothing was.
    fn unassumed(&self) -> Option<Self> {
        let assumed = |p: &Part| matches!(p.need, Need::Kind(_)) && p.said.is_empty() && !p.not;
        if !self.parts.iter().any(assumed) || self.topics().next().is_none() {
            return None;
        }
        let mut clause = self.clone();
        clause.parts.retain(|p| !assumed(p));
        for part in &mut clause.parts {
            if let Need::Who(who, _) = part.need {
                part.need = Need::Who(who, world::Tie::Any);
            }
        }
        Some(clause)
    }

    /// The same clause with its states taken as words like any other. `None` when there is
    /// nothing else in it.
    fn stateless(&self) -> Option<Self> {
        let said = |p: &Part| matches!(p.need, Need::State(_)) && !p.said.is_empty() && !p.not;
        if !self.parts.iter().any(said) || self.topics().next().is_none() {
            return None;
        }
        let mut clause = self.clone();
        for part in clause.parts.iter_mut().filter(|p| said(p)) {
            part.need = Need::Topic;
        }
        clause
            .parts
            .retain(|p| !p.said.is_empty() || matches!(p.need, Need::When(_)));
        Some(clause)
    }

    /// The same clause with the kinds it names taken as part of a description.
    pub(super) fn described(&self) -> Self {
        let mut clause = self.clone();
        for part in &mut clause.parts {
            if matches!(part.need, Need::Kind(_)) && !part.said.is_empty() {
                part.need = Need::Topic;
            }
        }
        clause.parts.retain(|p| !matches!(p.need, Need::Kind(_)));
        clause
    }
}

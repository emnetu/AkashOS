//! Chooses the fewest cards that answer, one of them in the lead.

use std::{
    collections::BTreeSet,
    sync::{Arc, PoisonError},
};

use akash_cards::{MAX_TITLE, plain_text, variant};
use akash_proto::{
    CardKind, CardPlan, DrillTarget, Emphasis, Item, ItemBody, ItemId, ItemKind, Layout, Notice,
    NoticeReason, ViewPlan,
};

use crate::{
    gather::{
        Answer, Finder, Gap, Group,
        facts::Given,
        world::{Lead, little},
    },
    intent::{
        Asks, Clause, Count, Part, Scope, Shape, State,
        lexicon::{Sense, lexicon},
        words::{self, Word},
    },
};

mod delete;
mod glance;
mod mail;
mod numbers;
mod plans;
mod say;
mod text;
mod things;

pub(crate) use text::{capital, spoken};
use text::{count, quoted};

/// "Deck", "pdfs": what sort of file, and not what it is about.
fn is_format(word: &str) -> bool {
    let senses = lexicon()
        .senses(&[Word::new(word)])
        .map_or(&[][..], |(_, senses)| senses);
    senses.contains(&Sense::Format)
}

/// More than this is a pile, not an answer.
const CARDS: usize = 4;

impl Answer {
    /// `None` when there is nothing to draw. [`Answer::notice`] then says why.
    pub fn plan(&self) -> Option<ViewPlan> {
        if self.groups.is_empty() {
            return self.answer();
        }
        let (carded, _) = self.carded();
        let cards: Vec<CardPlan> = carded
            .into_iter()
            .enumerate()
            .map(|(at, group)| self.card(group, at))
            .collect();
        let rows = cards[0].items.len();
        let layout = match (cards.len(), cards[0].kind) {
            (1, CardKind::Media) => Layout::Gallery,
            (1, CardKind::Metric | CardKind::Chart) => Layout::Focus,
            (1, _) if rows > 1 => Layout::Column,
            (1, _) => Layout::Focus,
            (2, _) => Layout::Split,
            _ => Layout::Board,
        };
        Some(ViewPlan {
            title: self.title(),
            summary: self.summary(),
            layout,
            cards,
            followups: self.followups(),
        })
    }

    /// What gets a card, and what is only counted. Pictures are seen at a glance, so they come
    /// along even beside a few other things.
    fn carded(&self) -> (Vec<&Group>, Vec<&Group>) {
        let most = match self.intent.everything {
            true => 2 * CARDS,
            false => CARDS,
        };
        let (first, rest) = self.groups.split_at(self.groups.len().min(most));
        let (pictures, rest): (Vec<_>, Vec<_>) =
            rest.iter().partition(|g| g.kind == ItemKind::Media);
        (first.iter().chain(pictures).collect(), rest)
    }

    /// A request that shows exactly these things: "Show the three Tokyo emails".
    fn asks_for(&self, group: &Group) -> Option<String> {
        let subject = self.subject(group)?;
        let noun = match group.kind {
            ItemKind::Email => "email*",
            ItemKind::Todo => "task*",
            ItemKind::Event => "event*",
            ItemKind::Metric => "number*",
            ItemKind::Media => "photo*",
            ItemKind::File => "file*",
            ItemKind::Note => "note*",
        };
        let some = count(group.items.len(), noun);
        let (number, noun) = some.split_once(' ')?;
        let shown = group.items.iter().map(|&i| self.item(i).id.clone());
        let shown: BTreeSet<ItemId> = shown.collect();
        let asks = [
            format!("Show the {number} {subject} {noun}"),
            format!("Show the {some} about {subject}"),
            format!("{} about {subject}", capital(noun)),
            format!("{} from {subject}", capital(noun)),
        ];
        asks.into_iter().find(|ask| self.lead(ask).shown == shown)
    }

    /// A question can have a true answer without a single item: "Am I free on Thursday?"
    fn answer(&self) -> Option<ViewPlan> {
        let clause = self.intent.clauses.first()?;
        let understood = clause.kinds().next().is_some()
            || clause.states().next().is_some()
            || clause.when().is_some()
            || self.intent.pressing
            || self.intent.missed
            || self.gap == Some(Gap::Unknown);
        if !understood
            || matches!(
                self.gap,
                Some(Gap::Unanswered | Gap::Unmatched(_) | Gap::Cannot(_))
            )
        {
            return None;
        }
        let named = clause
            .when()
            .map(|w| capital(w.said.trim_start_matches("on ")));
        let named = named.filter(|title| self.plain(title, MAX_TITLE));
        let title = named.unwrap_or_else(|| "Nothing there".into());
        let nothing = Some(self.nothing()).filter(|said| self.plain(said, 280));
        Some(ViewPlan {
            title,
            summary: None,
            layout: Layout::Focus,
            cards: vec![CardPlan {
                kind: CardKind::Answer,
                variant: Some("headline".into()),
                emphasis: Emphasis::Hero,
                title: None,
                note: nothing.or_else(|| Some("Nothing here fits that".into())),
                items: vec![],
                window_days: None,
                window_ended_days_ago: None,
                window_against: None,
                drill: None,
            }],
            followups: self.followups(),
        })
    }

    /// Why there is no view, in words about this request.
    pub fn notice(&self) -> Notice {
        let (title, detail) = match &self.gap {
            Some(Gap::Unanswered) => (
                self.nothing(),
                "Try the subject alone to see what was recorded. Projects weren't searched.",
            ),
            Some(Gap::Unmatched(words)) if self.there(words) => (
                self.nothing(),
                "Something else here does mention it. Try the name alone.",
            ),
            Some(Gap::Unmatched(_)) => (
                self.nothing(),
                "None of your documents, photos or numbers mention it either. Projects weren't searched.",
            ),
            Some(Gap::Cannot(what)) => (
                format!("AkashOS can't {what} yet"),
                "It finds what you have and answers questions about it.",
            ),
            _ if !self.left_out.is_empty() => (
                self.nothing(),
                "Its data is damaged or incomplete, so there is nothing to draw.",
            ),
            _ => (
                "Not sure what you're after".into(),
                "Try a name, a subject or a day. AkashOS checks mail, files, notes, tasks, photos, numbers and the calendar.",
            ),
        };
        Notice {
            reason: NoticeReason::NothingFound,
            title,
            detail: detail.into(),
            can_compose_locally: false,
            next: None,
        }
    }

    fn card(&self, group: &Group, at: usize) -> CardPlan {
        let items: Vec<&Item> = group.items.iter().map(|&i| self.item(i)).collect();
        let (kind, style) = self.style(group, &items, at == 0);
        let most = akash_cards::library()
            .iter()
            .find(|card| card.kind == kind)
            .and_then(|card| card.variants.iter().find(|v| v.id == style))
            .map_or(1, |v| v.accepts.max);
        let shown = items.len().min(most);
        debug_assert!(variant(kind, Some(style), shown).is_some());
        let window = items.first().and_then(|item| match &item.body {
            ItemBody::Metric(metric) => Some(self.window(group, metric)),
            _ => None,
        });
        let first = &items[0].id;
        let drill = match kind {
            CardKind::Metric if items.len() == 1 && plain_text(&items[0].title, MAX_TITLE) => {
                DrillTarget::Ask {
                    request: format!("Chart {}", items[0].title),
                }
            }
            _ if self.intent.scope == Scope::Item => DrillTarget::Related { id: first.clone() },
            _ => DrillTarget::from(first),
        };
        CardPlan {
            kind,
            variant: Some(style.into()),
            emphasis: match at {
                0 => Emphasis::Hero,
                1 => Emphasis::Regular,
                _ => Emphasis::Quiet,
            },
            title: (items.len() > 1)
                .then(|| self.heading(group))
                .filter(|title| self.plain(title, MAX_TITLE)),
            note: (shown < items.len()).then(|| format!("The first {shown} of {}.", items.len())),
            items: items.iter().take(shown).map(|i| i.id.clone()).collect(),
            window_days: window.map(|window| window.days),
            window_ended_days_ago: window.map(|it| it.ended_days_ago).filter(|ago| *ago > 0),
            window_against: window.and_then(|window| window.against),
            drill: Some(drill),
        }
    }

    fn style(&self, group: &Group, items: &[&Item], lead: bool) -> (CardKind, &'static str) {
        let n = items.len();
        let one_day = |day: &dyn Fn(&ItemBody) -> Option<i64>| {
            let days: Vec<_> = items.iter().map(|i| day(&i.body)).collect();
            days.iter().all(|d| *d == days[0])
        };
        match group.kind {
            ItemKind::Email if n == 1 && lead => (CardKind::Email, "letter"),
            ItemKind::Email if n <= 5 => (CardKind::Email, "digest"),
            ItemKind::Email => (CardKind::Email, "inbox"),
            ItemKind::Todo if n == 1 => (CardKind::Todo, "task"),
            ItemKind::Todo => {
                let same = one_day(&|b| match b {
                    // Everything late belongs together, however late it is.
                    ItemBody::Todo(t) => Some(self.day.distance(t.due_ms?).max(-1)),
                    _ => None,
                });
                (CardKind::Todo, if same { "checklist" } else { "grouped" })
            }
            ItemKind::Event if n == 1 => (CardKind::Agenda, "event"),
            ItemKind::Event => {
                let same = one_day(&|b| match b {
                    ItemBody::Event(e) => Some(self.day.distance(e.start_ms)),
                    _ => None,
                });
                (
                    CardKind::Agenda,
                    if same || n < 3 { "timeline" } else { "week" },
                )
            }
            ItemKind::Media if n == 1 => (CardKind::Media, "lightbox"),
            ItemKind::Media if n <= 12 => (CardKind::Media, "filmstrip"),
            ItemKind::Media => (CardKind::Media, "grid"),
            ItemKind::File if n == 1 => (CardKind::File, "preview"),
            ItemKind::File => {
                let covers = items
                    .iter()
                    .all(|i| matches!(&i.body, ItemBody::File(f) if f.cover.is_some()));
                let style = if covers && n <= 8 { "covers" } else { "list" };
                (CardKind::File, style)
            }
            ItemKind::Note if n == 1 => (CardKind::Note, "page"),
            ItemKind::Note => (CardKind::Note, "stack"),
            ItemKind::Metric => self.metric_style(group, items),
        }
    }

    fn metric_style(&self, group: &Group, items: &[&Item]) -> (CardKind, &'static str) {
        let ItemBody::Metric(metric) = &items[0].body else {
            return (CardKind::Metric, "strip");
        };
        let days = self.window(group, metric).days;
        // "The last 90 days of revenue" is a stretch to look along, unless a sum is wanted.
        let sums = [
            Asks::HowMany,
            Asks::HowMuch,
            Asks::Total,
            Asks::Average,
            Asks::Goal,
        ];
        let shape = self.shape(&group.clause);
        let along = days >= 14
            && group.clause.when().is_some_and(|w| w.rolling)
            && !sums.iter().any(|a| group.clause.asks(*a));
        // "The percentage of visitors who order" is a figure, whatever the days.
        let share = |p: &Part| Given::asked(&p.said) == Some(Given::Share);
        let along = along && !group.clause.parts.iter().any(share);
        // Two numbers in one question are held against each other.
        let together = items.len() > 1 && self.apart(&group.clause);
        // One day is a figure, not a line.
        let moving = days > 1
            && (along
                || together
                || shape.is_some()
                || group.clause.asks(Asks::Trend)
                || group.clause.asks(Asks::Why)
                || self.extreme(group).is_some()
                || self.intent.scope == Scope::Item);
        match (moving, items.len()) {
            (true, 1) => {
                let bars = shape == Some(Shape::Bars) || days <= 14;
                (CardKind::Chart, if bars { "bars" } else { "line" })
            }
            (true, 2..=4) => (CardKind::Chart, "compare"),
            (_, 1) if metric.goal.is_some() => (CardKind::Metric, "goal"),
            (_, 1) => (CardKind::Metric, "stat"),
            _ => (CardKind::Metric, "strip"),
        }
    }

    /// How some numbers are to be drawn. Of several things asked for, each has its own way.
    pub(crate) fn shape(&self, clause: &Clause) -> Option<Shape> {
        if self.groups.len() > 1 && self.intent.shape != Some(Shape::Compare) {
            return clause.shape;
        }
        self.intent.shape
    }

    fn apart(&self, clause: &Clause) -> bool {
        let finder = Finder::new(&self.world, self.day, false);
        clause.count != Count::One && finder.apart(clause).is_some()
    }

    // ---- Naming

    /// The subject as the person's own things spell it: "Kura Hall". Only words that are on
    /// what is shown will do: nobody has "stressed tasks".
    fn subject(&self, group: &Group) -> Option<String> {
        if let Some(who) = group.clause.who() {
            let name = self.world.full_name(who);
            return (name.chars().count() <= 60).then_some(name);
        }
        let typed = words::read(&self.request);

        let label = |stem: &str| {
            let forms = self.world.forms(stem);
            let on = |i: &usize| forms.iter().any(|form| self.world.labels(*i, form));
            group.items.iter().any(on)
        };
        let mut said: Vec<String> = vec![];
        for part in group.clause.topics().take(4) {
            let stem = words::stem(&part.said);
            if is_format(&part.said) || !label(&stem) {
                continue;
            }
            let at = typed.iter().position(|w| w.text == part.said);
            // "Small hours" is one name, though "small" alone says nothing.
            let before = at.filter(|&at| at > 0 && typed[at].gap == words::Gap::Space);
            let before = before.map(|at| &typed[at - 1]);
            let before = before.filter(|w| !little(&w.text));
            if let Some(before) = before.filter(|w| self.world.phrase(&[&w.stem, &stem]))
                && !said.contains(&before.text)
            {
                said.push(before.text.clone());
            }
            // "The photos of Moth" are Moth photos.
            let of = at.is_some_and(|at| at > 1 && typed[at - 1].text == "of");
            let of = of
                && said
                    .last()
                    .is_some_and(|last| at.is_some_and(|at| typed[at - 2].text == *last));
            let place = said.len() - usize::from(of);
            said.insert(place, part.said.clone());
        }
        let spell = |word: &String| {
            if self.world.proper(word) {
                capital(word)
            } else {
                word.clone()
            }
        };
        let words: Vec<String> = said.iter().map(spell).collect();
        let said = capital(&words.join(" "));
        (!words.is_empty() && plain_text(&said, 40)).then_some(said)
    }

    /// "Decks", "PDFs": the sort of files that were asked for.
    fn formats(&self, clause: &Clause) -> Option<String> {
        let formats: Vec<&str> = clause.topics().map(|p| p.said.as_str()).collect();
        let formats: Vec<&str> = formats.into_iter().filter(|word| is_format(word)).collect();
        let many = |word: &str| {
            let one = word.strip_suffix('s').unwrap_or(word);
            let one = if one == "pdf" { "PDF" } else { one };
            format!("{one}s")
        };
        let last = many(formats.last()?);
        let before = formats[..formats.len() - 1].iter().map(|w| (*w).to_owned());
        let said: Vec<String> = before.chain([last]).collect();
        Some(capital(&said.join(" ")))
    }

    /// What a list is: "Due today", "From Kenji", "Kura Hall visit".
    fn heading(&self, group: &Group) -> String {
        let clause = &group.clause;
        let has = |state: State| clause.has(state);
        let when = clause.when().map(|w| w.said.clone());
        let briefing = matches!(self.intent.scope, Scope::Briefing | Scope::Missed);
        let named = |noun: &str| match self.subject(group) {
            Some(subject) if clause.who().is_none() => format!("{subject} {noun}"),
            _ => capital(noun),
        };
        match group.kind {
            ItemKind::Email => {
                let all = |test: fn(&akash_proto::Email) -> bool| {
                    group
                        .items
                        .iter()
                        .all(|&i| matches!(&self.item(i).body, ItemBody::Email(m) if test(m)))
                };
                let items: Vec<&Item> = group.items.iter().map(|&i| self.item(i)).collect();
                let senders = self.senders(&items);
                if has(State::Reply) || briefing && all(|m| m.needs_reply) {
                    "Waiting for a reply".into()
                } else if has(State::Unread) || briefing && all(|m| m.unread) {
                    "Unread".into()
                } else if clause.who().is_some() {
                    format!("From {}", text::list(&senders))
                } else if has(State::Important) {
                    "Important mail".into()
                } else if let Some(when) = when {
                    format!("Mail {when}")
                } else if let Some(subject) = self.subject(group) {
                    subject
                } else if senders.len() <= 3 {
                    format!("From {}", text::list(&senders))
                } else {
                    "Inbox".into()
                }
            }
            ItemKind::Todo => {
                let days: Vec<i64> = group
                    .items
                    .iter()
                    .filter_map(|&i| match &self.item(i).body {
                        ItemBody::Todo(t) if !t.done => Some(self.day.distance(t.due_ms?)),
                        _ => None,
                    })
                    .collect();
                let every = |test: fn(i64) -> bool| {
                    days.len() == group.items.len() && days.iter().all(|d| test(*d))
                };
                if every(|d| d < 0) {
                    "Overdue".into()
                } else if every(|d| d == 0) {
                    "Due today".into()
                } else if has(State::Done) {
                    "Done".into()
                } else if let Some(when) = when.filter(|_| !briefing) {
                    format!("Due {when}")
                } else {
                    named("tasks")
                }
            }
            ItemKind::Event => match when {
                Some(when) => capital(when.trim_start_matches("on ")),
                None if briefing => "Today".into(),
                None => "Coming up".into(),
            },
            ItemKind::Media => {
                let albums: Vec<_> = group
                    .items
                    .iter()
                    .filter_map(|&i| match &self.item(i).body {
                        ItemBody::Media(m) => Some(m.album.as_deref()),
                        _ => None,
                    })
                    .collect();
                match albums[0] {
                    Some(album)
                        if albums.iter().all(|a| *a == Some(album))
                            && plain_text(album, MAX_TITLE) =>
                    {
                        album.into()
                    }
                    _ => "Photos".into(),
                }
            }
            // "The contract and the floor plan"
            ItemKind::File | ItemKind::Note
                if group.items.len() == 2 && clause.topics().next().is_none() =>
            {
                let titles: Vec<String> = (group.items.iter())
                    .map(|&i| self.item(i).title.clone())
                    .collect();
                text::join(&titles)
            }
            ItemKind::File => {
                let formats = self.formats(clause);
                formats.unwrap_or_else(|| named("files"))
            }
            ItemKind::Note => named("notes"),
            ItemKind::Metric => {
                let titles: Vec<String> = group
                    .items
                    .iter()
                    .map(|&i| self.item(i).title.clone())
                    .collect();
                let all = text::list(&titles);
                if titles.len() <= 3 && plain_text(&all, MAX_TITLE) {
                    all
                } else {
                    "Your numbers".into()
                }
            }
        }
    }

    fn title(&self) -> String {
        let when = self.intent.clauses.iter().find_map(Clause::when);
        let title = match self.intent.scope {
            Scope::Missed => "What you missed".into(),
            Scope::Briefing => when.map_or("Today".into(), |w| {
                capital(w.said.trim_start_matches("on "))
            }),
            Scope::Related => match self.about.map(|i| &self.item(i).title) {
                Some(title) if plain_text(title, MAX_TITLE - 18) => {
                    format!("What goes with {}", quoted(title))
                }
                _ => "What goes with it".into(),
            },
            Scope::Overview => self
                .groups
                .first()
                .and_then(|g| self.subject(g))
                .unwrap_or_else(|| "At a glance".into()),
            _ if self.hits.len() == 1 => {
                let title = self.world.title(self.groups[0].items[0]);
                title.unwrap_or_default()
            }
            _ => {
                let names: Vec<String> = self
                    .groups
                    .iter()
                    .map(|g| match g.items.as_slice() {
                        [one] => match &self.item(*one).body {
                            ItemBody::Email(m) => format!("Mail from {}", self.sender(m)),
                            _ => self.item(*one).title.clone(),
                        },
                        _ => self.heading(g),
                    })
                    .collect();
                if names.len() > 2 {
                    "At a glance".into()
                } else {
                    text::list(&names)
                }
            }
        };
        if self.plain(&title, MAX_TITLE) {
            title
        } else {
            "Here it is".into()
        }
    }

    /// Where a next step would lead. People type faster than that changes, so it is worked
    /// out once a minute at most.
    fn lead(&self, ask: &str) -> Arc<Lead> {
        const MOST: usize = 256;
        let known = || {
            let leads = self.world.leads.lock();
            leads.unwrap_or_else(PoisonError::into_inner)
        };
        let key = (ask.to_owned(), self.day.now.div_euclid(60_000));
        if let Some(lead) = known().get(&key) {
            return lead.clone();
        }
        let found = Self::read(&self.world, ask, self.day, None);
        let lead = Arc::new(Lead {
            shown: found.hits.iter().map(|hit| hit.item.id.clone()).collect(),
            days: found.intent.days,
            shaped: found.intent.shape.is_some()
                || found
                    .groups
                    .iter()
                    .any(|group| found.extreme(group).is_some()),
            numbers: found.groups.iter().all(|g| g.kind == ItemKind::Metric),
            whole: found.gap.is_none(),
        });
        let mut known = known();
        if known.len() >= MOST {
            known.clear();
        }
        known.insert(key, lead.clone());
        lead
    }

    // ---- What next

    /// Up to three requests that lead somewhere from here. Each one makes sense by
    /// itself, because a view can be opened again long after it was made.
    pub(crate) fn followups(&self) -> Vec<String> {
        if matches!(
            self.gap,
            Some(Gap::Unanswered | Gap::Unmatched(_) | Gap::Unknown)
        ) {
            return vec![];
        }
        let mut next: Vec<String> = vec![];
        let lead = self.groups.first();
        let first = lead.map(|g| g.items[0]);
        let single = self.hits.len() == 1 || self.intent.scope == Scope::Item;
        if let Some(i) = first.filter(|_| single) {
            // What it is connected to, by name.
            for (other, _) in self.world.linked(i) {
                let title = &self.item(other).title;
                if title.chars().count() <= 48 && next.len() < 2 {
                    next.push(format!("Open “{title}”"));
                }
            }
        }
        if lead.is_none() && self.lapsed() > 0 {
            next.push("What's overdue?".into());
        }
        // Whatever is counted leads somewhere.
        let (_, counted) = self.carded();
        next.extend(counted.into_iter().filter_map(|group| self.asks_for(group)));
        let known = self.person().filter(|who| self.world.goes_by(*who));
        if let Some(who) = known.filter(|_| lead.is_some()) {
            let name = self.world.called(who);
            if self.namesake().is_some() {
                next.push(format!("Mail from the other {name}"));
            }
            if self.hits.len() > 1 && self.intent.scope != Scope::Overview {
                next.push(format!("What does {name} want?"));
            }
            if self.intent.scope != Scope::Overview {
                next.push(format!("Everything from {name}"));
            }
        }
        if let Some(group) = lead {
            let title = &self.item(group.items[0]).title;
            match group.kind {
                ItemKind::Metric => {
                    let shown = self.intent.shape.is_some();
                    let mut readings = vec![];
                    // On the first of a month that is all there is of it.
                    let begun = group.clause.when().and_then(|when| when.has_just_begun());
                    if let Some(days) = begun {
                        readings.push(format!("{title} in the last {days} days"));
                    }
                    readings.push(format!("Chart {title} for 90 days"));
                    if !shown {
                        readings.push(format!("{title} by day for 2 weeks"));
                    }
                    readings.push(format!("What was the best day for {title}?"));
                    // A full title can share words with several different numbers.
                    let id = &self.item(group.items[0]).id;
                    readings.retain(|ask| {
                        let led = self.lead(ask);
                        led.shown.len() == 1 && led.shown.contains(id)
                    });
                    next.splice(0..0, readings);
                }
                ItemKind::Event => {
                    let item = self.item(group.items[0]);
                    if matches!(&item.body, ItemBody::Event(e) if e.start_ms > self.day.now) {
                        next.insert(0, format!("How long until {}?", plans::titled(item)));
                    }
                    next.push("What's on this week?".into());
                }
                ItemKind::Media => next.push("All my photos".into()),
                ItemKind::Todo => next.push("What's overdue?".into()),
                ItemKind::Email => next.push("Which emails need a reply?".into()),
                ItemKind::File => next.push("Latest files".into()),
                ItemKind::Note => next.push("All my notes".into()),
            }
        }
        next.extend(
            [
                "What needs me today?",
                "Which emails need a reply?",
                "What's due this week?",
                "What's on my calendar?",
            ]
            .map(String::from),
        );
        // Only what leads somewhere new. "Which emails need a reply?" is no follow-up to
        // "What needs a reply?"
        let mut seen: Vec<BTreeSet<ItemId>> =
            vec![self.hits.iter().map(|hit| hit.item.id.clone()).collect()];
        let mut fresh = vec![];
        for ask in next {
            if fresh.len() == 3 {
                break;
            }
            let same = ask.eq_ignore_ascii_case(self.request.trim());
            if same || fresh.contains(&ask) || !plain_text(&ask, 120) {
                continue;
            }
            let lead = self.lead(&ask);
            // The same number over other days is something new.
            let moved = lead.days != self.intent.days || lead.shaped;
            let new = !seen.contains(&lead.shown) || lead.numbers && moved;
            if new && !lead.shown.is_empty() && lead.whole {
                seen.push(lead.shown.clone());
                fresh.push(ask);
            }
        }
        fresh
    }
}

//! Puts an answer into words. Every name and number here is read from the items.
//!
//! An answer has one point, the thing most worth knowing, and something that frames it.
//! The launcher sets the point large, so it gets a shorter form there.

use akash_cards::plain_text;
use akash_proto::{Event, Item, ItemBody, ItemKind};

use super::text::{
    away, count, join, list, number, quoted, short, stopped, uncapital, unstopped, verb,
};
use crate::{
    gather::{Answer, Finder, Gap, Group, Selection, world::Tie},
    intent::{Asks, Clause, Intent, Scope, State},
};

const SUMMARY: usize = 260;

/// For a quantity that nothing gives.
pub(super) const UNKNOWN: &str = "That number is not written down anywhere here";

/// An answer in words, from the point outwards.
#[derive(Debug, Clone, Default)]
pub(super) struct Said {
    /// Only the point, in a few words.
    pub headline: String,
    /// What frames it.
    pub detail: Option<String>,
    /// The same in whole sentences, the most important first.
    pub lines: Vec<String>,
}

impl Said {
    /// Sentences that work in both places.
    pub fn new(point: impl Into<String>, frame: impl Into<Option<String>>) -> Self {
        let point = stopped(&point.into());
        let frame = frame.into().map(|f| stopped(&f));
        Self {
            headline: short(&point),
            detail: frame.clone(),
            lines: std::iter::once(point).chain(frame).collect(),
        }
    }

    /// The same answer, said differently in the launcher.
    pub fn headed(mut self, headline: impl AsRef<str>, detail: impl Into<Option<String>>) -> Self {
        self.headline = short(headline.as_ref());
        self.detail = detail.into().map(|d| stopped(&d));
        self
    }

    pub fn then(mut self, line: Option<String>) -> Self {
        self.lines.extend(line.map(|l| stopped(&l)));
        self
    }

    /// With something else as the frame.
    fn framed(self, frame: &str) -> Self {
        let frame = stopped(frame);
        Self {
            headline: self.headline,
            detail: Some(frame.clone()),
            lines: self.lines.into_iter().take(1).chain([frame]).collect(),
        }
    }

    /// "Yes: Kenji needs the headcount."
    fn confirmed(mut self) -> Self {
        self.headline = format!("Yes: {}", self.headline);
        if let Some(first) = self.lines.first_mut() {
            *first = format!("Yes: {first}");
        }
        self
    }
}

impl Answer {
    /// One or two sentences for the view.
    pub(super) fn summary(&self) -> Option<String> {
        let mut said = String::new();
        for line in self.said().lines.into_iter().take(2) {
            if said.chars().count() + line.chars().count() < SUMMARY && plain_text(&line, SUMMARY) {
                if !said.is_empty() {
                    said.push(' ');
                }
                said.push_str(&line);
            }
        }
        (!said.is_empty()).then_some(said)
    }

    pub(super) fn said(&self) -> Said {
        if self.groups.is_empty() {
            let frame = matches!(self.gap, Some(Gap::Cannot(_)))
                .then(|| "It finds what you have and answers questions about it".to_owned());
            return Said::new(self.nothing(), frame);
        }
        let mut said = match self.intent.scope {
            Scope::Related => self.company(),
            Scope::Briefing | Scope::Missed => self.briefing(),
            Scope::Overview if self.groups.len() > 1 => self.overview(),
            _ if self.groups.len() == 1 => self.group(&self.groups[0]),
            _ => self.mixed(),
        };
        // "How many people are coming?" is not answered by mail about them.
        if let Some(uncounted) = self.uncounted() {
            let point = said.lines.first().cloned().unwrap_or_default();
            said = Said::new(uncounted, point);
        }
        match &self.gap {
            // What was understood comes first, then what was not.
            Some(Gap::Unmatched(words)) => {
                let words: Vec<String> = words.iter().map(|w| self.as_typed(w)).collect();
                // Only names are worth it. "Nothing here mentions gorgeous" helps nobody.
                let missed = |word: &String| self.introduced(word);
                let words: Vec<String> = words.into_iter().filter(missed).collect();
                if !words.is_empty() {
                    said = said.framed(&format!("Nothing here mentions {}", list(&words)));
                }
            }
            Some(Gap::OtherTime) => {
                let when = self.intent.clauses.first().and_then(Clause::when);
                if let Some(when) = when {
                    let caveat = format!("Nothing {}. This is the closest", when.said);
                    let point = std::mem::take(&mut said.headline);
                    said.headline = short(&caveat);
                    said.detail = Some(stopped(&point));
                    said.lines.insert(0, stopped(&caveat));
                }
            }
            Some(Gap::Cannot(what)) => {
                let point = said.lines.first().cloned().unwrap_or_default();
                said = Said::new(format!("AkashOS can't {what} yet"), point);
            }
            _ => {}
        }
        said
    }

    /// Says that a number was asked for and is written down nowhere.
    fn uncounted(&self) -> Option<String> {
        let group = self.groups.first()?;
        let clause = &group.clause;
        if group.kind == ItemKind::Metric {
            return None;
        }
        let finder = Finder::new(&self.world, self.day, false);
        let quantity = finder.quantity(clause, &self.intent)?;
        let given = |i: usize| finder.gives(clause, &quantity, i) > 0.0;
        if self.shown().any(given) {
            return None;
        }
        Some(UNKNOWN.into())
    }

    /// What goes with something, each by its name.
    fn company(&self) -> Said {
        let names: Vec<String> = self
            .shown()
            .take(4)
            .map(|i| {
                let item = self.item(i);
                let title = quoted(&item.title);
                match &item.body {
                    ItemBody::Email(m) => format!("{title} from {}", self.called(&m.from.name)),
                    ItemBody::Event(e) => {
                        format!("{} {}", unstopped(&item.title), self.moment(e.start_ms))
                    }
                    ItemBody::Todo(t) if self.late(t) => format!("{title}, which is late"),
                    _ => title,
                }
            })
            .collect();
        let about = self.about.map(|i| quoted(&self.item(i).title));
        let said = Said::new(join(&names), None);
        match about {
            Some(title) => {
                let headline = said.headline.clone();
                said.headed(headline, format!("What goes with {title}"))
            }
            None => said,
        }
    }

    /// The words nothing was found for, if they leave no room for an answer: whatever is
    /// added to "mail from Marcus", there is none.
    pub(super) fn ruled_out(&self) -> bool {
        match &self.gap {
            Some(Gap::Unmatched(missing)) => {
                let asked: Vec<String> = self
                    .request
                    .split(|c: char| !c.is_alphanumeric())
                    .map(str::to_lowercase)
                    .filter(|w| !matches!(w.as_str(), "" | "the" | "a" | "my" | "our"))
                    .collect();
                let bound = |at: usize| {
                    let before = at.checked_sub(1).map(|b| asked[b].as_str());
                    matches!(before, Some("from" | "by" | "about" | "called" | "named"))
                };
                (0..asked.len()).any(|at| bound(at) && missing.contains(&asked[at]))
            }
            Some(Gap::Cannot(_)) => true,
            _ => self.plan().is_some(),
        }
    }

    /// Whether a word was used as the name of something: with a capital, or after a word
    /// such as "the" or "from".
    fn introduced(&self, word: &str) -> bool {
        const BEFORE: &[&str] = &[
            "the", "a", "an", "my", "our", "from", "by", "about", "with", "for", "of", "in", "at",
            "to",
        ];
        let mut before = String::new();
        for next in self.request.split(|c: char| !c.is_alphanumeric()) {
            if next == word {
                let proper = !before.is_empty() && next.starts_with(char::is_uppercase);
                return proper || BEFORE.contains(&before.as_str());
            }
            if !next.is_empty() {
                before = next.to_lowercase();
            }
        }
        false
    }

    /// The words nothing was found for.
    pub(super) fn missing(&self) -> Option<String> {
        let Some(Gap::Unmatched(words)) = &self.gap else {
            return None;
        };
        let words: Vec<String> = words.iter().map(|w| self.as_typed(w)).collect();
        Some(list(&words))
    }

    /// The same person and day with nothing asked, for plain statements.
    fn unasked(&self, intent: Intent) -> Self {
        Self {
            selection: Selection {
                request: String::new(),
                day: self.day,
                intent,
                hits: vec![],
            },
            groups: vec![],
            gap: None,
            about: None,
            world: self.world.clone(),
        }
    }

    pub(super) fn item(&self, i: usize) -> &Item {
        &self.world.items[i]
    }

    /// "today at 08:12", "on Sunday at 15:30", "on 6 December"
    pub(super) fn moment(&self, ms: i64) -> String {
        let n = self.day.distance(ms);
        if n.abs() < 7 {
            format!("{} at {}", self.day.name(n), self.day.time(ms))
        } else {
            self.day.name(n)
        }
    }

    pub(super) fn day_of(&self, ms: i64) -> String {
        self.day.name(self.day.distance(ms))
    }

    pub(super) fn group(&self, group: &Group) -> Said {
        let items: Vec<&Item> = group.items.iter().map(|&i| self.item(i)).collect();
        match group.kind {
            ItemKind::Email => self.emails(group, &items),
            ItemKind::Todo => self.todos(group, &items),
            ItemKind::Event => self.events(group, &items),
            ItemKind::Metric => self.metrics(group, &items),
            ItemKind::Media => self.media(group, &items),
            ItemKind::File => self.files(group, &items),
            ItemKind::Note => self.notes(group, &items),
        }
    }

    /// First names for people, whole names for everyone else.
    pub(super) fn called(&self, name: &str) -> String {
        let human = self
            .world
            .people
            .iter()
            .any(|p| p.person.name == name && p.human);
        match name.split_whitespace().next() {
            Some(first) if human => first.into(),
            _ => name.into(),
        }
    }

    /// Who someone is or how to reach them, when that was the question.
    pub(super) fn introduction(&self, clause: &Clause, who: Option<usize>) -> Option<String> {
        let person = &self.world.people[who?].person;
        if clause.asks(Asks::Contact) {
            return Some(format!("{}: {}", person.name, person.address.clone()?));
        }
        if !clause.asks(Asks::Who) {
            return None;
        }
        let role = uncapital(person.role.as_deref()?);
        Some(format!("{}, {role}", person.name))
    }

    /// Each kind in a few words, for when there is more than one.
    fn brief(&self, group: &Group) -> Vec<String> {
        let n = group.items.len();
        let having = |test: &dyn Fn(&ItemBody) -> bool| {
            let bodies = group.items.iter().map(|&i| &self.item(i).body);
            bodies.filter(|b| test(b)).count()
        };
        vec![match group.kind {
            ItemKind::Email => {
                let replies = having(&|b| matches!(b, ItemBody::Email(m) if m.needs_reply));
                let unread = having(&|b| matches!(b, ItemBody::Email(m) if m.unread));
                if replies == n {
                    count(n, "email* to answer")
                } else if unread == n {
                    count(n, "unread email")
                } else {
                    count(n, "email")
                }
            }
            ItemKind::Todo => {
                let late = having(&|b| matches!(b, ItemBody::Todo(t) if self.late(t)));
                let today = having(&|b| matches!(b, ItemBody::Todo(t) if self.today(t)));
                if late == n {
                    count(n, "overdue task")
                } else if today == n {
                    count(n, "task* due today")
                } else if today + late == n {
                    let today = count(today, "task* due today");
                    return vec![today, format!("{} overdue", number(late))];
                } else if late > 0 {
                    format!("{} with {} overdue", count(n, "task"), number(late))
                } else {
                    count(n, "task")
                }
            }
            ItemKind::Event => count(n, "event"),
            ItemKind::Metric => count(n, "number"),
            ItemKind::Media => count(n, "photo"),
            ItemKind::File => count(n, "file"),
            ItemKind::Note => count(n, "note"),
        }]
    }

    fn counts(&self) -> String {
        let parts: Vec<String> = self.groups.iter().flat_map(|g| self.brief(g)).collect();
        join(&parts)
    }

    fn shown(&self) -> impl Iterator<Item = usize> {
        self.groups.iter().flat_map(|g| g.items.iter().copied())
    }

    /// The one thing most worth knowing among several.
    fn pressing(&self) -> Option<Said> {
        // Something about to start cannot wait for a reply to be written.
        let soon = |e: &Event| (0..=15 * 60_000).contains(&(e.start_ms - self.day.now));
        let find = |test: &dyn Fn(&ItemBody) -> bool| {
            let found = self.shown().find(|&i| test(&self.item(i).body))?;
            Some(self.stated(found))
        };
        find(&|b| matches!(b, ItemBody::Event(e) if soon(e)))
            .or_else(|| find(&|b| matches!(b, ItemBody::Email(m) if m.needs_reply)))
            .or_else(|| find(&|b| matches!(b, ItemBody::Todo(t) if self.late(t))))
            .or_else(|| find(&|b| matches!(b, ItemBody::Event(e) if e.end_ms > self.day.now)))
            .or_else(|| find(&|b| matches!(b, ItemBody::Todo(t) if !t.done)))
    }

    /// One item, said plainly, with whoever it is from.
    fn stated(&self, i: usize) -> Said {
        if let ItemBody::Email(m) = &self.item(i).body {
            return Said::new(self.gist(m, false), None).headed(self.wanted(m, false), None);
        }
        self.unasked(Intent::default()).group(&Group {
            kind: self.item(i).kind(),
            items: vec![i],
            clause: Clause::default(),
        })
    }

    fn briefing(&self) -> Said {
        let mut shown = self.shown();
        let said = if let (Some(only), None) = (shown.next(), shown.next()) {
            self.stated(only)
        } else {
            let when = self.intent.clauses.iter().find_map(Clause::when);
            let when = when
                .filter(|w| w.said != "today")
                .map(|w| format!(" {}", w.said));
            let counts = self.counts() + &when.unwrap_or_default();
            match self.pressing() {
                Some(said) => said.framed(&counts),
                None => Said::new(counts, None),
            }
        };
        if self.intent.yes_no {
            said.confirmed()
        } else {
            said
        }
    }

    fn overview(&self) -> Said {
        let none = Clause::default();
        let clause = self.groups.first().map_or(&none, |g| &g.clause);
        let pressing = self.pressing();
        if let Some(introduction) = self.introduction(clause, clause.who()) {
            let next = pressing.and_then(|s| s.lines.into_iter().next());
            return Said::new(introduction, next.unwrap_or_else(|| self.counts()));
        }
        if (clause.asks(Asks::Doing) || clause.asks(Asks::Goal))
            && let Some(said) = self.progress(clause)
        {
            return said;
        }
        match pressing.or_else(|| Some(self.stated(self.shown().next()?))) {
            Some(said) => said.framed(&self.counts()),
            None => Said::new(self.counts(), None),
        }
    }

    /// How far along something is: when it is, what is left, and what is late.
    fn progress(&self, clause: &Clause) -> Option<Said> {
        let coming = self.shown().find_map(|i| match &self.item(i).body {
            ItemBody::Event(e) if e.start_ms > self.day.now => Some((i, e.start_ms)),
            _ => None,
        });
        let open = |i: &usize| matches!(&self.item(*i).body, ItemBody::Todo(t) if !t.done);
        let late = |i: &usize| matches!(&self.item(*i).body, ItemBody::Todo(t) if self.late(t));
        let left: Vec<usize> = self.shown().filter(open).collect();
        let late: Vec<usize> = left.iter().copied().filter(late).collect();
        let when = coming.map(|(i, start)| {
            let title = unstopped(&self.item(i).title);
            format!("{title} is {}", away(self.day.distance(start)))
        });
        let tasks = count(left.len(), "task");
        let worst = late.first().map(|&i| self.stated(i));
        let worst = worst.and_then(|s| s.lines.into_iter().next());
        if self.intent.yes_no && clause.asks(Asks::Goal) && !left.is_empty() {
            let is = |n| verb(n, "is", "are");
            return Some(match late.len() {
                0 => {
                    let point = format!(
                        "So far, yes: nothing is late, and {tasks} {} left",
                        is(left.len())
                    );
                    Said::new(point, when)
                }
                n => {
                    let point = format!("Not quite: {} of {tasks} {} overdue", number(n), is(n));
                    Said::new(point, worst).then(when)
                }
            });
        }
        let to_go = (!left.is_empty()).then(|| match late.len() {
            0 => format!("{tasks} to go, none of them late"),
            n => format!("{tasks} to go, {} of them overdue", number(n)),
        });
        Some(Said::new(when?, to_go).then(worst))
    }

    /// Two things asked for at once: the first is the point, the second frames it.
    fn mixed(&self) -> Said {
        if self.groups.len() > 2 {
            return self.overview();
        }
        let first = self.group(&self.groups[0]);
        let mut rest = self.unasked(Intent {
            yes_no: false,
            settled: false,
            ..self.intent.clone()
        });
        rest.selection.request.clone_from(&self.request);
        match rest.group(&self.groups[1]).lines.first() {
            Some(second) => first.framed(second),
            None => first,
        }
    }

    /// A plain "there is none", naming what was looked for.
    pub(super) fn nothing(&self) -> String {
        let none = Clause::default();
        let clause = self.intent.clauses.first().unwrap_or(&none);
        let when = clause.when().map(|w| format!(" {}", w.said));
        let when = when.unwrap_or_default();
        if let Some(Gap::Cannot(what)) = &self.gap {
            return format!("AkashOS can't {what} yet");
        }
        if self.gap == Some(Gap::Unknown) {
            return UNKNOWN.into();
        }
        if let Some(Gap::Unmatched(words)) = &self.gap {
            let from = clause.topics().any(|p| p.must && p.from);
            let words: Vec<String> = words.iter().map(|w| self.as_typed(w)).collect();
            let how = if from { "from" } else { "about" };
            return format!("Nothing {how} {}", list(&words));
        }
        if clause.asks(Asks::Free) {
            let free = if self.intent.busy { "No" } else { "Yes" };
            let today = clause
                .when()
                .is_some_and(|w| w.back.1 == 0 && w.ahead.1 == 0);
            let more = if today && self.day.minute(self.day.now) > 12 * 60 {
                "nothing more"
            } else {
                "nothing"
            };
            return format!("{free}, {more} on your calendar{when}");
        }
        let who = clause.who().map(|w| {
            let name = self.called(&self.world.people[w].person.name);
            format!(" from {name}")
        });
        let who = who.unwrap_or_default();
        match clause.kinds().next() {
            _ if clause.has(State::Reply) => format!("No email{who} is waiting for a reply"),
            _ if clause.has(State::Unread) => format!("No unread email{who}{when}"),
            None | Some(ItemKind::Todo) if clause.has(State::Overdue) => {
                "Nothing is overdue".into()
            }
            Some(ItemKind::Todo) if clause.has(State::Done) => format!("No tasks finished{when}"),
            Some(ItemKind::Todo) if self.lapsed() > 0 => {
                let late = count(self.lapsed(), "task* from today");
                let are = verb(self.lapsed(), "is", "are");
                format!("Nothing is left to do today, but {late} {are} late")
            }
            Some(ItemKind::Todo) if !when.is_empty() => format!("Nothing is due{when}"),
            Some(ItemKind::Event) if self.day_is_done() => {
                format!("Nothing more on your calendar{when}")
            }
            Some(ItemKind::Event) => format!("Nothing on your calendar{when}"),
            // There is mail from Theo, but not what was asked for.
            Some(ItemKind::Email)
                if clause.who().is_some_and(|w| {
                    (0..self.world.items.len()).any(|i| self.world.by(i) == Some(w))
                }) && when.is_empty() =>
            {
                format!("Nothing like that{who}")
            }
            Some(ItemKind::Email) => format!("No email{who}{when}"),
            Some(ItemKind::Todo) => format!("No tasks{who}"),
            Some(ItemKind::Media) => format!("No photos{who}{when}"),
            Some(ItemKind::File) => format!("No files{who}{when}"),
            Some(ItemKind::Note) => format!("No notes{who}{when}"),
            Some(ItemKind::Metric) => format!("No numbers{when}"),
            None => format!("Nothing{who}{when}"),
        }
    }

    /// Whether today is among the days asked about.
    fn about_today(&self) -> bool {
        let when = self.intent.clauses.iter().find_map(Clause::when);
        when.is_some_and(|w| w.ahead.0 <= 0 && w.ahead.1 >= 0)
    }

    /// How many tasks were due earlier today and are not done.
    pub(super) fn lapsed(&self) -> usize {
        let late = |item: &&Item| match &item.body {
            ItemBody::Todo(t) => {
                self.late(t) && t.due_ms.is_some_and(|ms| self.day.distance(ms) == 0)
            }
            _ => false,
        };
        let all = self.world.items.iter().filter(late).count();
        if self.about_today() { all } else { 0 }
    }

    /// Whether there were plans today, and all of them have passed.
    fn day_is_done(&self) -> bool {
        let past = |item: &Item| match &item.body {
            ItemBody::Event(e) => self.day.distance(e.start_ms) == 0 && e.end_ms <= self.day.now,
            _ => false,
        };
        self.about_today() && self.world.items.iter().any(past)
    }

    /// The word as the person wrote it, capitals and all.
    fn as_typed(&self, word: &str) -> String {
        let mut words = self.request.split(|c: char| !c.is_alphanumeric());
        words
            .find(|w| w.to_lowercase() == word)
            .unwrap_or(word)
            .into()
    }

    /// Whoever the first thing shown is from or with.
    pub(super) fn person(&self) -> Option<usize> {
        let first = *self.groups.first()?.items.first()?;
        let people = &self.world.people;
        let author = self.world.by(first).filter(|&w| people[w].human);
        author.or_else(|| {
            (0..people.len())
                .find(|&w| people[w].human && self.world.tied(first, w, Tie::Any) >= 1.0)
        })
    }
}

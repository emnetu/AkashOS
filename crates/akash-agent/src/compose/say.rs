//! Says what was found. Every name and number here is read from the items.

use akash_cards::plain_text;
use akash_proto::{Email, Event, Importance, Item, ItemBody, ItemKind, Todo};

use super::text::{
    away, capital, count, duration, list, quoted, shorten, size, stopped, uncapital, verb,
};
use crate::{
    gather::{Gap, Group, Scope, Selection, world::Tie},
    intent::{Asks, Clause, Need, Order, State, words},
};

const SUMMARY: usize = 260;

impl Selection {
    /// One or two sentences: the answer, then the thing most worth knowing next.
    pub(super) fn summary(&self) -> Option<String> {
        let mut said = String::new();
        for line in self.lines().into_iter().take(2) {
            if said.chars().count() + line.chars().count() < SUMMARY {
                if !said.is_empty() {
                    said.push(' ');
                }
                said.push_str(&line);
            }
        }
        (!said.is_empty()).then_some(said)
    }

    /// Whole sentences, the most important first.
    pub(super) fn lines(&self) -> Vec<String> {
        let mut lines = match self.scope {
            _ if self.groups.is_empty() => vec![self.nothing()],
            Scope::Briefing | Scope::Missed => self.briefing(),
            Scope::Overview | Scope::Related => self.overview(),
            _ if self.groups.len() == 1 => self.group(&self.groups[0]),
            _ => self.mixed(),
        };
        if !self.groups.is_empty() {
            match &self.gap {
                Some(Gap::Unmatched(words)) => {
                    let words: Vec<String> = words.iter().map(|w| self.as_typed(w)).collect();
                    lines.insert(0, format!("Nothing here mentions {}.", list(&words)));
                }
                Some(Gap::OtherTime) => {
                    if let Some(when) = self.intent.clauses.first().and_then(Clause::when) {
                        lines.insert(0, format!("Nothing {}, but this is close.", when.said));
                    }
                }
                _ => {}
            }
        }
        lines.retain(|line| plain_text(line, SUMMARY));
        lines
    }

    pub(super) fn item(&self, i: usize) -> &Item {
        &self.world.items[i]
    }

    pub(super) fn asks(&self, what: Asks) -> bool {
        self.intent.asks(what)
    }

    fn yes(&self) -> &'static str {
        if self.intent.yes_no { "Yes, " } else { "" }
    }

    /// "today at 08:12", "on Sunday at 15:30", "on 6 December".
    fn moment(&self, ms: i64) -> String {
        let n = self.day.distance(ms);
        let name = self.day.name(n);
        if n.abs() < 7 {
            format!("{name} at {}", self.day.time(ms))
        } else {
            name
        }
    }

    fn day_of(&self, ms: i64) -> String {
        self.day.name(self.day.distance(ms))
    }

    pub(super) fn group(&self, group: &Group) -> Vec<String> {
        let items: Vec<&Item> = group.items.iter().map(|&i| self.item(i)).collect();
        match group.kind {
            ItemKind::Email => self.emails(group, &items),
            ItemKind::Todo => self.todos(group, &items),
            ItemKind::Event => self.events(group, &items),
            ItemKind::Metric => self.metrics(group, &items),
            ItemKind::Media => self.media(&items),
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

    /// "Kenji needs the final headcount by tomorrow evening."
    pub(super) fn gist(&self, m: &Email) -> String {
        const ACTS: &str = "needs wants asks offers loves loved says tells sends sent shares shared
            confirms confirmed agrees agreed found invites invited reminds suggests proposes
            reports answers promises apologises wonders hopes writes wrote likes thinks replied";
        let name = self.called(&m.from.name);
        let gist = shorten(&m.gist);
        if gist.contains(&name) {
            return stopped(&gist);
        }
        let first = gist
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_lowercase();
        if ACTS.split_whitespace().any(|act| act == first) {
            return stopped(&format!("{name} {}", uncapital(&gist)));
        }
        stopped(&format!("{name}: {gist}"))
    }

    fn senders(&self, mail: &[&Email]) -> Vec<String> {
        let mut names = vec![];
        for m in mail {
            let name = self.called(&m.from.name);
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    /// Who someone is or how to reach them, when that was the question.
    fn introduction(&self, who: Option<usize>) -> Option<String> {
        let person = &self.world.people[who?].person;
        let about = if self.asks(Asks::Contact) {
            person.address.clone()?
        } else if self.asks(Asks::Who) {
            uncapital(person.role.as_deref()?)
        } else {
            return None;
        };
        Some(format!("{}: {about}.", person.name))
    }

    fn emails(&self, group: &Group, items: &[&Item]) -> Vec<String> {
        let mail: Vec<&Email> = items
            .iter()
            .filter_map(|i| match &i.body {
                ItemBody::Email(m) => Some(m),
                _ => None,
            })
            .collect();
        let Some(lead) = mail.first() else {
            return vec![];
        };
        let clause = &group.clause;
        let mut lines: Vec<String> = self.introduction(clause.who()).into_iter().collect();
        let name = self.called(&lead.from.name);
        let sent = self.moment(lead.sent_ms);
        if mail.len() == 1 {
            let wrote = format!("{name} wrote {sent}.");
            if self.asks(Asks::When) {
                lines.push(wrote);
                lines.push(self.gist(lead));
            } else if self.intent.yes_no {
                lines.push(format!("Yes, {wrote}"));
                lines.push(self.gist(lead));
            } else {
                if lines.is_empty() {
                    lines.extend(self.introduction(self.person()));
                }
                lines.push(self.gist(lead));
                lines.push(wrote);
            }
            return lines;
        }

        let n = mail.len();
        let replies = mail.iter().filter(|m| m.needs_reply).count();
        let unread = mail.iter().filter(|m| m.unread).count();
        let high = mail
            .iter()
            .filter(|m| m.importance == Importance::High)
            .count();
        let senders = self.senders(&mail);
        let from = list(&senders);
        let yes = self.yes();
        let answering = clause.states().any(|s| s == State::Reply);
        lines.push(if replies == n && answering && self.intent.settled {
            format!("No, {} still need a reply, from {from}.", count(n, "email"))
        } else if replies == n {
            format!("{yes}{} need a reply, from {from}.", count(n, "email"))
        } else if clause.states().any(|s| s == State::Unread) {
            let note = if high > 0 {
                format!(", {high} of them important")
            } else {
                String::new()
            };
            format!("{yes}{}{note}.", count(n, "unread email"))
        } else if high == n {
            let note = if replies > 0 {
                format!(", {replies} waiting for your reply")
            } else {
                String::new()
            };
            format!("{yes}{}{note}.", count(n, "important email"))
        } else if clause.who().is_some() && senders.len() == 1 {
            let latest = mail.iter().map(|m| m.sent_ms).max().unwrap_or(lead.sent_ms);
            format!(
                "{yes}{} from {from}, the latest {}.",
                count(n, "email"),
                self.moment(latest)
            )
        } else {
            let when = clause.when().map(|w| format!(" {}", w.said));
            let mut notes = vec![];
            if unread > 0 {
                notes.push(format!("{unread} unread"));
            }
            if replies > 0 {
                notes.push(format!("{replies} waiting for a reply"));
            }
            if notes.is_empty() {
                notes.push(format!("from {from}"));
            }
            format!(
                "{yes}{}{}, {}.",
                count(n, "email"),
                when.unwrap_or_default(),
                list(&notes)
            )
        });
        lines.push(self.gist(lead));
        lines
    }

    fn late(&self, t: &Todo) -> bool {
        !t.done && t.due_ms.is_some_and(|ms| self.day.distance(ms) < 0)
    }

    fn today(&self, t: &Todo) -> bool {
        !t.done && t.due_ms.is_some_and(|ms| self.day.distance(ms) == 0)
    }

    fn due(&self, t: &Todo) -> String {
        let Some(ms) = t.due_ms else {
            return "has no date".into();
        };
        match self.day.distance(ms) {
            -1 => "was due yesterday".into(),
            n if n < 0 => format!("is {} days late", -n),
            0 => format!("is due today at {}", self.day.time(ms)),
            n => format!("is due {}", self.day.name(n)),
        }
    }

    fn todos(&self, group: &Group, items: &[&Item]) -> Vec<String> {
        let tasks: Vec<(&Item, &Todo)> = items
            .iter()
            .filter_map(|i| match &i.body {
                ItemBody::Todo(t) => Some((*i, t)),
                _ => None,
            })
            .collect();
        let Some((item, lead)) = tasks.first() else {
            return vec![];
        };
        let title = quoted(&item.title);
        let n = tasks.len();
        let yes = self.yes();
        if n == 1 {
            if lead.done {
                return vec![format!(
                    "{yes}{title} was done {}.",
                    self.day_of(item.updated_ms)
                )];
            }
            let asked = self.intent.yes_no && group.clause.topics().next().is_some();
            let no = if asked { "Not yet. " } else { "" };
            let yes = if asked { "" } else { yes };
            let mut lines = vec![format!("{no}{yes}{title} {}.", self.due(lead))];
            lines.extend(lead.detail.as_deref().map(stopped));
            return lines;
        }
        let overdue = tasks.iter().filter(|(_, t)| self.late(t)).count();
        let today = tasks.iter().filter(|(_, t)| self.today(t)).count();
        let open = tasks.iter().filter(|(_, t)| !t.done).count();
        let first = if open == 0 {
            format!("{} done", count(n, "task"))
        } else if overdue == n {
            format!("{} are overdue", count(n, "task"))
        } else if today == n {
            format!("{} are due today", count(n, "task"))
        } else if let Some(when) = group.clause.when() {
            format!("{} due {}", count(open, "task"), when.said)
        } else {
            let mut said = vec![];
            if overdue > 0 {
                said.push(format!("{overdue} overdue"));
            }
            if today > 0 {
                said.push(format!("{today} due today"));
            }
            let notes = if said.is_empty() {
                String::new()
            } else {
                format!(", {}", list(&said))
            };
            format!("{}{notes}", count(open, "open task"))
        };
        let second = if lead.done {
            format!("{title} was the last, {}.", self.day_of(item.updated_ms))
        } else {
            format!("{title} {}.", self.due(lead))
        };
        vec![format!("{yes}{first}."), second]
    }

    /// "today at 14:30", "on Thursday 31 December at 18:30"
    fn starts(&self, e: &Event) -> String {
        let n = self.day.distance(e.start_ms);
        let time = self.day.time(e.start_ms);
        if n.abs() < 7 {
            return format!("{} at {time}", self.day.name(n));
        }
        let (weekday, date) = (self.day.weekday_name(n), self.day.date(n));
        format!("on {weekday} {date} at {time}")
    }

    fn events(&self, group: &Group, items: &[&Item]) -> Vec<String> {
        let events: Vec<(&Item, &Event)> = items
            .iter()
            .filter_map(|i| match &i.body {
                ItemBody::Event(e) => Some((*i, e)),
                _ => None,
            })
            .collect();
        let Some((item, lead)) = events.first() else {
            return vec![];
        };
        let when = group.clause.when().map(|w| format!(" {}", w.said));
        let when = when.unwrap_or_default();
        let total = count(events.len(), "event");
        if self.asks(Asks::Free) {
            let hours = format!(
                "{}, {} to {}.",
                item.title,
                self.day.time(lead.start_ms),
                self.day.time(lead.end_ms)
            );
            let busy = if self.intent.busy {
                "Yes"
            } else {
                "Not entirely"
            };
            return vec![format!("{busy}, {total}{when}."), hours];
        }
        if events.len() == 1 {
            return self.event(&group.clause, item, lead);
        }
        let mut lines = vec![format!("{}{total}{when}.", self.yes())];
        if let Some((item, next)) = events.iter().find(|(_, e)| e.end_ms > self.day.now) {
            lines.push(format!("Next is {}, {}.", item.title, self.starts(next)));
        }
        lines
    }

    fn event(&self, clause: &Clause, item: &Item, e: &Event) -> Vec<String> {
        let title = item.title.trim_end_matches('.');
        let past = e.end_ms <= self.day.now;
        let (is, takes) = if past {
            ("was", "took")
        } else {
            ("is", "takes")
        };
        let starts = self.starts(e);
        let days = self.day.distance(e.start_ms);
        let when = if days.abs() > 1 {
            format!("{title} {is} {starts}, {}.", away(days))
        } else {
            format!("{title} {is} {starts}.")
        };
        let mut lines = vec![];
        let when = format!("{}{when}", self.yes());
        let detail = e.detail.as_deref().map(stopped);
        let at = e.place.as_deref().map(|p| format!("At {p}."));
        if self.asks(Asks::Until) {
            return vec![match days {
                1 => format!("1 day until {title}, {starts}."),
                2.. => format!("{days} days until {title}, {starts}."),
                _ => when,
            }];
        }
        if self.asks(Asks::HowLong) {
            let (from, to) = (self.day.time(e.start_ms), self.day.time(e.end_ms));
            let lasts = duration(e.end_ms - e.start_ms);
            lines.push(format!("{title} {takes} {lasts}, {from} to {to}."));
        }
        if self.asks(Asks::Where) {
            lines.push(match &e.place {
                Some(place) => format!("{title} {is} at {place}."),
                None => format!("No place is noted for {title}."),
            });
        }
        if self.asks(Asks::Who) {
            let names: Vec<String> = e.people.iter().map(|p| self.called(&p.name)).collect();
            lines.push(if names.is_empty() {
                format!("Nobody else is listed for {title}.")
            } else {
                format!("With {}.", list(&names))
            });
        }
        // "What terminal", "what time do doors open": lead with the fact that has the word.
        let asked = |fact: &Option<String>| {
            let fact = words::read(fact.as_deref().unwrap_or_default());
            let title = words::read(title);
            let named = |w: &words::Word| title.iter().any(|t| t.stem == w.stem);
            let topics = clause
                .parts
                .iter()
                .filter(|p| p.need == Need::Topic && p.gain > 0.2);
            topics.into_iter().any(|p| {
                let sure = |w: &&words::Word| {
                    !named(w)
                        && p.echoes
                            .iter()
                            .any(|(e, sure)| *sure > 0.75 && *e == w.stem)
                };
                fact.iter().any(|w| sure(&w))
            })
        };
        let facts = [detail, at];
        let (first, rest): (Vec<_>, Vec<_>) = facts.into_iter().partition(asked);
        lines.extend(first.into_iter().flatten());
        lines.push(when);
        lines.extend(rest.into_iter().flatten());
        lines
    }

    fn media(&self, items: &[&Item]) -> Vec<String> {
        let mut albums: Vec<&str> = vec![];
        for item in items {
            if let ItemBody::Media(m) = &item.body
                && let Some(album) = m.album.as_deref()
                && !albums.contains(&album)
            {
                albums.push(album);
            }
        }
        let Some((item, ItemBody::Media(m))) = items.first().map(|i| (i, &i.body)) else {
            return vec![];
        };
        let at = m.place.as_deref().map(|p| {
            let place = p.strip_prefix("The ").map(|rest| format!("the {rest}"));
            format!(" at {}", place.unwrap_or_else(|| p.into()))
        });
        let at = at.unwrap_or_default();
        if items.len() == 1 {
            let taken = format!("Taken {}{at}.", self.day_of(item.updated_ms));
            let caption = format!("{}{}", self.yes(), stopped(&m.caption));
            return if self.asks(Asks::When) || self.asks(Asks::Where) {
                vec![taken, caption]
            } else {
                vec![caption, taken]
            };
        }
        let n = count(items.len(), "photo");
        match albums.as_slice() {
            [] => vec![format!("{n}.")],
            [album] => vec![
                format!("{n} from {}.", quoted(album)),
                format!("Taken {}{at}.", self.day_of(item.updated_ms)),
            ],
            many => vec![format!("{n} in {}.", count(many.len(), "album"))],
        }
    }

    fn files(&self, group: &Group, items: &[&Item]) -> Vec<String> {
        let Some((item, ItemBody::File(f))) = items.first().map(|i| (i, &i.body)) else {
            return vec![];
        };
        if items.len() > 1 {
            let newest = items.iter().max_by_key(|i| i.updated_ms).unwrap_or(item);
            let edited = self.day_of(newest.updated_ms);
            return vec![
                format!("{}{}.", self.yes(), count(items.len(), "file")),
                format!("{} is the newest, edited {edited}.", quoted(&newest.title)),
            ];
        }
        let mut facts = vec![];
        if let Some(n) = f.pages.filter(|n| *n > 1) {
            let deck = f.format.to_lowercase().contains("deck");
            facts.push(count(n as usize, if deck { "slide" } else { "page" }));
        }
        if let Some(author) = &f.author {
            facts.push(format!("from {}", author.name));
        }
        facts.push(format!("edited {}", self.day_of(item.updated_ms)));
        let facts = stopped(&facts.join(", "));
        let summary = format!("{}{}", self.yes(), stopped(&shorten(&f.summary)));
        let sized = matches!(group.clause.order, Some(Order::Biggest | Order::Smallest));
        if self.asks(Asks::HowBig) || sized {
            let big = format!("{} is {}.", quoted(&item.title), size(f.size_bytes));
            return vec![big, summary];
        }
        let about_it = [Asks::Who, Asks::When, Asks::HowMany, Asks::HowLong];
        if about_it.into_iter().any(|a| self.asks(a)) {
            return vec![facts, summary];
        }
        vec![summary, facts]
    }

    fn notes(&self, group: &Group, items: &[&Item]) -> Vec<String> {
        let Some((item, ItemBody::Note(note))) = items.first().map(|i| (i, &i.body)) else {
            return vec![];
        };
        let day = self.day_of(item.updated_ms);
        if items.len() > 1 {
            return vec![
                format!("{}{}.", self.yes(), count(items.len(), "note")),
                format!("{} is the newest, written {day}.", quoted(&item.title)),
            ];
        }
        let wrote = format!("Written {day}.");
        let mut said: Vec<String> = best_sentence(&note.text, &group.clause)
            .into_iter()
            .collect();
        let at = if self.asks(Asks::When) { 0 } else { said.len() };
        said.insert(at, wrote);
        said
    }

    /// Each kind in a few words, for when there is more than one.
    fn brief(&self, group: &Group) -> String {
        let n = group.items.len();
        let having = |test: &dyn Fn(&ItemBody) -> bool| {
            let bodies = group.items.iter().map(|&i| &self.item(i).body);
            bodies.filter(|b| test(b)).count()
        };
        let plain = |noun| count(n, noun);
        match group.kind {
            ItemKind::Email => {
                let replies = having(&|b| matches!(b, ItemBody::Email(m) if m.needs_reply));
                let unread = having(&|b| matches!(b, ItemBody::Email(m) if m.unread));
                if replies == n {
                    format!("{} {} a reply", plain("email"), verb(n, "needs", "need"))
                } else if replies > 0 {
                    format!("{} ({replies} waiting for a reply)", plain("email"))
                } else if unread == n {
                    plain("unread email")
                } else {
                    plain("email")
                }
            }
            ItemKind::Todo => {
                let late = having(&|b| matches!(b, ItemBody::Todo(t) if self.late(t)));
                let today = having(&|b| matches!(b, ItemBody::Todo(t) if self.today(t)));
                let are = |n| verb(n, "is", "are");
                if late == n {
                    format!("{} {} overdue", plain("task"), are(n))
                } else if today == n {
                    format!("{} {} due today", plain("task"), are(n))
                } else if today + late == n {
                    let first = count(today, "task");
                    format!("{first} {} due today, {late} overdue", are(today))
                } else if late > 0 {
                    format!("{} ({late} overdue)", plain("task"))
                } else if today > 0 {
                    format!("{} ({today} due today)", plain("task"))
                } else {
                    plain("task")
                }
            }
            ItemKind::Event => plain("event"),
            ItemKind::Metric => plain("number"),
            ItemKind::Media => plain("photo"),
            ItemKind::File => plain("file"),
            ItemKind::Note => plain("note"),
        }
    }

    /// The one thing most worth knowing among several.
    fn pressing(&self) -> Option<String> {
        let all = || {
            self.groups
                .iter()
                .flat_map(|g| &g.items)
                .map(|&i| self.item(i))
        };
        let waiting = all().find_map(|i| match &i.body {
            ItemBody::Email(m) if m.needs_reply => Some(self.gist(m)),
            _ => None,
        });
        waiting.or_else(|| {
            all().find_map(|i| match &i.body {
                ItemBody::Event(e) if e.end_ms > self.day.now => {
                    Some(format!("{} is {}.", i.title, self.starts(e)))
                }
                _ => None,
            })
        })
    }

    fn counts(&self) -> String {
        let parts: Vec<String> = self.groups.iter().map(|g| self.brief(g)).collect();
        list(&parts)
    }

    fn briefing(&self) -> Vec<String> {
        let when = self.intent.clauses.iter().find_map(Clause::when);
        let when = when
            .filter(|w| w.said != "today")
            .map(|w| format!(" {}", w.said));
        let mut lines = vec![stopped(&(self.counts() + &when.unwrap_or_default()))];
        lines.extend(self.pressing());
        lines
    }

    fn overview(&self) -> Vec<String> {
        let who = self.groups.iter().find_map(|g| g.clause.who());
        let mut lines: Vec<String> = self.introduction(who).into_iter().collect();
        if self.asks(Asks::Doing) || self.asks(Asks::Goal) {
            let coming =
                self.groups
                    .iter()
                    .flat_map(|g| &g.items)
                    .find_map(|&i| match &self.item(i).body {
                        ItemBody::Event(e) if e.start_ms > self.day.now => Some((self.item(i), e)),
                        _ => None,
                    });
            if let Some((item, event)) = coming {
                let days = self.day.distance(event.start_ms);
                lines.push(format!("{} is {}.", item.title, away(days)));
            }
        }
        lines.push(stopped(&self.counts()));
        lines.extend(self.pressing());
        lines
    }

    fn mixed(&self) -> Vec<String> {
        let lines = self
            .groups
            .iter()
            .filter_map(|g| self.group(g).into_iter().next());
        let lines: Vec<String> = lines.collect();
        let long = lines.iter().map(|l| l.chars().count()).sum::<usize>() > SUMMARY;
        if lines.len() > 2 || long {
            return vec![stopped(&self.counts())];
        }
        lines
    }

    /// A plain "there is none", naming what was looked for.
    pub(super) fn nothing(&self) -> String {
        let none = Clause::default();
        let clause = self.intent.clauses.first().unwrap_or(&none);
        let when = clause.when().map(|w| format!(" {}", w.said));
        let when = when.unwrap_or_default();
        if let Some(Gap::Unmatched(words)) = &self.gap {
            let how = if clause.topics().any(|p| p.must) {
                "from"
            } else {
                "about"
            };
            let words: Vec<String> = words.iter().map(|w| self.as_typed(w)).collect();
            return format!("Nothing {how} {}.", list(&words));
        }
        if self.asks(Asks::Free) {
            let free = if self.intent.busy {
                "No, nothing"
            } else {
                "Yes, nothing"
            };
            return format!("{free} on your calendar{when}.");
        }
        let who = clause.who().map(|w| {
            let name = self.called(&self.world.people[w].person.name);
            format!(" from {name}")
        });
        let who = who.unwrap_or_default();
        let state = clause.states().next();
        let thing = match (clause.kinds().next(), state) {
            (_, Some(State::Reply)) => return format!("No email{who} needs a reply."),
            (_, Some(State::Unread)) => "No unread email",
            (_, Some(State::Overdue)) => return "Nothing is overdue.".into(),
            (Some(ItemKind::Todo), Some(State::Done)) => "No finished tasks",
            (Some(ItemKind::Todo), _) if !when.is_empty() => {
                return format!("Nothing is due{when}.");
            }
            (Some(ItemKind::Event), _) => return format!("Nothing on your calendar{when}."),
            (Some(ItemKind::Email), _) => "No email",
            (Some(ItemKind::Todo), _) => "No tasks",
            (Some(ItemKind::Media), _) => "No photos",
            (Some(ItemKind::File), _) => "No files",
            (Some(ItemKind::Note), _) => "No notes",
            (Some(ItemKind::Metric), _) => "No numbers",
            (None, _) => "Nothing",
        };
        format!("{thing}{who}{when}.")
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

/// The sentence that says the most about the subject, or else the first one.
fn best_sentence(text: &str, clause: &Clause) -> Option<String> {
    let echoes: Vec<&(String, f32)> = clause.topics().flat_map(|p| &p.echoes).collect();
    let worth = |sentence: &str| {
        let sure = |w: &words::Word| {
            let hits = echoes.iter().filter(|(e, _)| *e == w.stem);
            hits.map(|(_, sure)| *sure).fold(0.0, f32::max)
        };
        words::read(sentence).iter().map(sure).sum::<f32>()
    };
    let mut best: Option<(f32, &str)> = None;
    for sentence in text
        .split('\n')
        .flat_map(|line| line.split_inclusive(['.', '?', '!']))
    {
        let sentence = sentence.trim().trim_start_matches("- ");
        if !(12..160).contains(&sentence.chars().count()) {
            continue;
        }
        let worth = worth(sentence);
        if best.is_none_or(|(w, _)| worth > w) {
            best = Some((worth, sentence));
        }
    }
    best.map(|(_, sentence)| capital(&stopped(sentence)))
}

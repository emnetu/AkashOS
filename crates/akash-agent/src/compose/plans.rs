//! What is to be done and where to be.

use akash_figures::Written;
use akash_proto::{Event, Item, ItemBody, Todo};

use super::{
    say::Said,
    text::{away, capital, count, join, list, number, quoted, stopped, unstopped},
};
use crate::{
    gather::{Answer, Finder, Group},
    intent::{Asks, Clause, Need, Part, words},
};

impl Answer {
    /// Its time has passed, if only by a minute.
    pub(super) fn late(&self, t: &Todo) -> bool {
        !t.done && t.due_ms.is_some_and(|ms| ms < self.day.now)
    }

    /// Still to be done before the day is over.
    pub(super) fn today(&self, t: &Todo) -> bool {
        !t.done && !self.late(t) && t.due_ms.is_some_and(|ms| self.day.distance(ms) == 0)
    }

    /// "“Pay Ines's invoice” is 4 days late", "Call Dad by 19:30 today"
    fn state_of(&self, item: &Item, t: &Todo) -> String {
        let title = quoted(&item.title);
        if t.done {
            return format!("{title} was done {}", self.day_of(item.updated_ms));
        }
        let Some(ms) = t.due_ms else {
            return format!("{title} has no date");
        };
        match self.day.distance(ms) {
            -1 => format!("{title} was due yesterday"),
            n if n < 0 => format!("{title} is {} days late", -n),
            0 if self.late(t) => format!("{title} was due today at {}", self.day.time(ms)),
            0 if item.sample => format!("{title} is due today at {}", self.day.time(ms)),
            // Tasks are written as something to do, so they read as one.
            0 => format!("{} by {} today", unstopped(&item.title), self.day.time(ms)),
            n => format!("{title} is due {}", self.day.name(n)),
        }
    }

    pub(super) fn todos(&self, group: &Group, items: &[&Item]) -> Said {
        let tasks: Vec<(&Item, &Todo)> = items
            .iter()
            .filter_map(|i| match &i.body {
                ItemBody::Todo(t) => Some((*i, t)),
                _ => None,
            })
            .collect();
        let Some(&(item, lead)) = tasks.first() else {
            return Said::default();
        };
        let clause = &group.clause;
        let n = tasks.len();
        let state = self.state_of(item, lead);
        if n == 1 {
            // "Is Ines paid?" and "did I call Dad?" ask about this very task.
            let asked = self.intent.yes_no && clause.topics().next().is_some();
            let detail = lead.detail.clone();
            if let Some(quantity) = self.quantity_in(clause, item) {
                // What else the note says about it comes before when it is due.
                let rest = detail
                    .as_deref()
                    .and_then(|d| d.strip_prefix(quantity.as_str()));
                let rest = rest.map(str::trim).filter(|r| !r.is_empty());
                return Said::new(quantity, rest.map_or(state, str::to_owned));
            }
            return match (self.intent.yes_no, asked, lead.done) {
                (true, _, true) => {
                    let done = format!("Yes, done {}", self.day_of(item.updated_ms));
                    Said::new(done, detail.unwrap_or_else(|| quoted(&item.title)))
                }
                (true, true, false) if !self.any_at_all() && self.done_or_not() => {
                    Said::new(format!("Not yet: {state}"), detail)
                }
                (true, false, false) => Said::new(format!("Yes: {state}"), detail),
                (true, _, false) if self.any_at_all() => Said::new(format!("Yes: {state}"), detail),
                _ => Said::new(state, detail),
            };
        }
        let overdue = tasks.iter().filter(|(_, t)| self.late(t)).count();
        let today = tasks.iter().filter(|(_, t)| self.today(t)).count();
        let open = tasks.iter().filter(|(_, t)| !t.done).count();
        let kind = if open == 0 {
            "finished task*".into()
        } else if overdue == n {
            "overdue task*".into()
        } else if today == n {
            "task* due today".into()
        } else if let Some(when) = clause.when() {
            format!("task* due {}", when.said)
        } else {
            "open task*".into()
        };
        // The one named first is not counted again.
        let single = overdue == 1 && self.late(lead);
        let numbers = clause.asks(Asks::HowMany) || self.intent.yes_no;
        let mut notes = vec![];
        if overdue > 0 && overdue < n && (numbers || !single) {
            notes.push(format!("{} overdue", number(overdue)));
        }
        if today > 0 && today < n {
            notes.push(format!("{} due today", number(today)));
        }
        let notes = if notes.is_empty() {
            String::new()
        } else {
            format!(", {}", join(&notes))
        };
        let all = format!("{}{notes}", count(n, &kind));
        if clause.asks(Asks::HowMany) {
            return Said::new(all, state);
        }
        if self.intent.yes_no {
            return Said::new(format!("Yes, {all}"), state);
        }
        let place = match (self.late(lead), overdue) {
            _ if open == 0 => "The last",
            (true, 1) => "The only one overdue",
            (true, _) => "The most overdue",
            _ => "The first",
        };
        Said::new(state, format!("{place} of {all}"))
    }

    /// Whether the question is if something has been done, as in "is Ines paid", rather than
    /// how someone feels about it.
    fn done_or_not(&self) -> bool {
        const DONE: &[&str] = &[
            "paid", "sent", "done", "bought", "sold", "made", "told", "given", "written", "read",
            "taken", "put", "found", "chosen", "ready", "sorted", "sent",
        ];
        let words = words::read(&self.request);
        let done = |w: &words::Word| w.text.ends_with("ed") || DONE.contains(&w.text.as_str());
        self.intent.settled || words.iter().any(done)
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

    pub(super) fn events(&self, group: &Group, items: &[&Item]) -> Said {
        let events: Vec<(&Item, &Event)> = items
            .iter()
            .filter_map(|i| match &i.body {
                ItemBody::Event(e) => Some((*i, e)),
                _ => None,
            })
            .collect();
        let Some(&(item, lead)) = events.first() else {
            return Said::default();
        };
        let when = group.clause.when().map(|w| format!(" {}", w.said));
        let when = when.unwrap_or_default();
        let total = count(events.len(), &format!("event*{when}"));
        let hours = format!(
            "{}, {} to {}",
            unstopped(&item.title),
            self.day.time(lead.start_ms),
            self.day.time(lead.end_ms)
        );
        if group.clause.asks(Asks::Free) {
            let busy = if self.intent.busy {
                "Yes"
            } else {
                "Not entirely"
            };
            return Said::new(format!("{busy}, {total}"), hours);
        }
        if events.len() == 1 {
            return self.event(&group.clause, item, lead);
        }
        let next = events.iter().find(|(_, e)| e.end_ms > self.day.now);
        let next = next.map(|(item, e)| {
            let starts = if e.start_ms <= self.day.now {
                format!("on now, until {}", self.day.time(e.end_ms))
            } else {
                self.starts(e)
            };
            (titled(item), starts)
        });
        let Some((title, starts)) = next else {
            let over = if events.len() == 2 {
                "both over"
            } else {
                "all over"
            };
            return Said::new(format!("{total}, {over}"), hours);
        };
        if group.clause.asks(Asks::HowMany) {
            return Said::new(total, format!("Next is {title}, {starts}"));
        }
        if self.intent.yes_no {
            return Said::new(
                format!("Yes, {total}"),
                format!("Next is {title}, {starts}"),
            );
        }
        Said::new(
            format!("{title} is {starts}"),
            format!("The next of {total}"),
        )
    }

    fn event(&self, clause: &Clause, item: &Item, e: &Event) -> Said {
        let title = &titled(item);
        let past = e.end_ms <= self.day.now;
        let is = if past { "was" } else { "is" };
        let starts = self.starts(e);
        let days = self.day.distance(e.start_ms);
        let time = if days.abs() > 1 {
            format!("{starts}, {}", away(days))
        } else {
            starts.clone()
        };
        let running = e.start_ms <= self.day.now && !past;
        let time = if running {
            format!("on now, until {}", self.day.time(e.end_ms))
        } else {
            time
        };
        let when = format!("{title} {is} {time}");
        // Once it has been named, "it" will do.
        let then = format!("It {is} {time}");
        let framed = format!("{title}, {}", starts.trim_start_matches("on "));
        let place = e.place.as_deref();
        if clause.asks(Asks::Until) && days > 0 {
            let left = if days == 1 {
                "1 day".into()
            } else {
                format!("{days} days")
            };
            return Said::new(format!("{left} until {title}, {starts}"), None).headed(left, framed);
        }
        if clause.asks(Asks::HowLong) {
            let lasts = Written::length(e.end_ms - e.start_ms).to_string();
            let hours = format!(
                "{} to {}",
                self.day.time(e.start_ms),
                self.day.time(e.end_ms)
            );
            let takes = if past { "took" } else { "takes" };
            return Said::new(format!("{title} {takes} {lasts}, {hours}"), then)
                .headed(lasts, format!("{title}, {hours}"));
        }
        if clause.asks(Asks::Where) {
            return match place {
                // "Moth launch at Kura Hall is at Kura Hall" says it twice.
                Some(place) if title.contains(place.split(',').next().unwrap_or(place)) => {
                    Said::new(format!("At {place}"), when).headed(place, framed)
                }
                Some(place) => {
                    Said::new(format!("{title} {is} at {place}"), then).headed(place, framed)
                }
                None => Said::new(format!("No place is noted for {title}"), then),
            };
        }
        // "Who's got the window seat" is written down, and not a list of who is coming.
        if clause.asks(Asks::Who)
            && let Some(fact) = self.fact(clause, item)
        {
            return Said::new(fact, when);
        }
        if clause.asks(Asks::Who) {
            let names: Vec<String> = e.people.iter().map(|p| self.companion(p)).collect();
            return if names.is_empty() {
                Said::new(format!("Nobody else is listed for {title}"), then)
            } else {
                Said::new(format!("With {}", list(&names)), when)
            };
        }
        // "What terminal", "what time do doors open": lead with the fact that has the word.
        let at = place.map(|p| format!("At {p}"));
        let timed = clause.asks(Asks::When);
        let asked = |fact: &Option<String>| {
            let fact = fact.as_deref().unwrap_or_default();
            self.names_a_topic(clause, item, fact) && (!timed || gives_a_time(fact))
        };
        let facts = [e.detail.clone(), at];
        if let Some(fact) = facts.iter().find(|f| asked(f)).cloned().flatten() {
            return Said::new(fact, when);
        }
        let [detail, at] = facts;
        if timed {
            let time = capital(time.trim_start_matches("on "));
            return Said::new(when, detail).then(at).headed(time, title.clone());
        }
        let point = if self.intent.yes_no {
            format!("Yes: {when}")
        } else {
            when
        };
        Said::new(point, detail).then(at)
    }

    /// Whether some text has a word that was asked about and that the title does not have.
    fn names_a_topic(&self, clause: &Clause, item: &Item, text: &str) -> bool {
        let title = words::read(&item.title);
        let text = words::read(text);
        let topics = clause.parts.iter().filter(|p| p.need == Need::Topic);
        let mut topics = topics.filter(|p| p.gain > 0.2);
        topics.any(|p| {
            let says = |w: &words::Word| p.echoes.iter().any(|(e, s)| *s > 0.75 && *e == w.stem);
            !title.iter().any(says) && text.iter().any(says)
        })
    }

    /// What an item says that gives the quantity asked for: of several amounts, the one that
    /// uses the most of what was asked.
    pub(super) fn quantity_in(&self, clause: &Clause, item: &Item) -> Option<String> {
        let finder = Finder::new(&self.world, self.day, false);
        let quantity = finder.quantity(clause, &self.intent)?;
        let asked: Vec<&Part> = clause
            .parts
            .iter()
            .filter(|p| p.need == Need::Topic && !p.not && p.said != "one")
            .collect();
        let uses = |line: &str| -> f32 {
            let words = words::read(line);
            let sure = |p: &&Part| {
                let says = |(e, _): &&(String, f32)| words.iter().any(|w| w.stem == *e);
                let sure = p.echoes.iter().find(says).map_or(0.0, |(_, sure)| *sure);
                sure * p.gain.max(0.1)
            };
            asked.iter().map(sure).sum()
        };
        let at = self.world.find(&item.id)?;
        if finder.gives(clause, &quantity, at) == 0.0 {
            return None;
        }
        // A task or an event is called by its title anyway.
        let titled = matches!(item.body, ItemBody::Todo(_) | ItemBody::Event(_));
        let mut best: Option<(f32, &str)> = None;
        for (worth, line) in quantity.statements(item) {
            // The gist says it better than the letter.
            let score = 2.0 * worth + uses(line);
            let skip = titled && line == item.title;
            if !skip && best.is_none_or(|(most, _)| score > most + 0.01) {
                best = Some((score, line));
            }
        }
        let (_, line) = best?;
        // What somebody wrote stays in their own words.
        let theirs = matches!(&item.body, ItemBody::Email(m) if !m.gist.contains(line) && line != item.title);
        Some(if theirs {
            quoted(unstopped(line))
        } else {
            stopped(line)
        })
    }
}

/// "Dentist", but "“Read the talk to Noor”": a title that is something to do needs quotes to
/// be the subject of a sentence.
pub(super) fn titled(item: &Item) -> String {
    const DOING: &[&str] = &[
        "read", "pick", "drop", "take", "get", "bring", "meet", "see", "send", "write", "buy",
        "pay", "collect", "fix", "make", "finish", "prepare", "print", "pack", "choose", "go",
        "watch",
    ];
    let title = unstopped(&item.title);
    let first = title
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_lowercase();
    if DOING.contains(&first.as_str()) {
        quoted(title)
    } else {
        title.to_owned()
    }
}

pub(super) fn gives_a_time(text: &str) -> bool {
    text.split_whitespace().any(|word| {
        let mut parts = word.trim_end_matches(['.', ',']).split(':');
        let digits = |p: Option<&str>| p.is_some_and(|p| p.len() == 2 && p.parse::<u8>().is_ok());
        digits(parts.next()) && digits(parts.next())
    })
}

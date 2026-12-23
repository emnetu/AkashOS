//! What is on: one appointment with everything written in it, or several on their days.

use akash_figures::{Block, Column, Entry, Frame, Now, Timetable, When};
use akash_proto::{Card, Event, Item, ItemBody};
use leptos::prelude::*;

use super::{
    Drill, Here, Way,
    parts::{Date, Head, Plan, Schedule, Stretch},
    rows::together,
    said::lower,
};
use crate::canvas::cards::{
    Around,
    format::{Clock, capital, count, length, typeset},
};

const MINUTE: i64 = 60_000;
/// How long a line is while it is worked out.
const LINE: f64 = 100.0;
/// With more than these, what was written about each stands only in the appointment itself.
const TOLD: usize = 4;

/// How much is said at a stroke.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
enum Says {
    /// How far off it is and how long it takes. The rest stands around it.
    Length,
    /// Its name, its hours and its place.
    Name,
    /// And what was written about it.
    Detail,
    /// And who is there. It is the only one, so there is no line to compare it on.
    People,
}

/// `None` when there is something else in the card. Then a table shows all of it.
pub fn piece(card: &Card, head: Head, around: &Around) -> Option<AnyView> {
    let is_event = |item: &Item| matches!(item.body, ItemBody::Event(_));
    if card.items.is_empty() || !card.items.iter().all(is_event) {
        return None;
    }
    let items = card.items.clone();
    if around.alone && card.variant == "event" {
        return items.into_iter().next().map(page);
    }
    let says = match items.len() {
        1 => Says::People,
        2..=TOLD if card.variant == "timeline" => Says::Detail,
        _ => Says::Name,
    };
    let today = |words: &str| words.to_lowercase().contains("today");
    let is_today = today(&around.title) || head.says.as_deref().is_some_and(today);
    let here = Here::expect();
    let clock = minutes(here);
    let plan = Memo::new(move |_| {
        let items: Vec<Item> = items.iter().map(|item| here.now(item)).collect();
        plan(&items, clock.get(), says, is_today)
    });
    Some(view! { <Schedule head plan /> }.into_any())
}

/// The present, to the minute.
fn minutes(here: Here) -> Memo<Clock> {
    Memo::new(move |_| {
        let clock = here.clock.get();
        let now_ms = clock.now_ms.div_euclid(MINUTE) * MINUTE;
        Clock { now_ms, ..clock }
    })
}

/// One whole appointment. Its name, its date, its hours and its place stand above it.
fn page(item: Item) -> AnyView {
    let ItemBody::Event(event) = &item.body else {
        return ().into_any();
    };
    let clock = minutes(Here::expect());
    let detail = event.detail.as_deref().map(|detail| {
        let lines = detail
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty());
        let lines = lines.map(|line| view! { <p>{typeset(line)}</p> });
        view! { <div class="w-answer-text">{lines.collect_view()}</div> }
    });
    let people = event.people.iter().map(|person| {
        view! {
            <li>
                <b>{person.name.clone()}</b>
                <span>{person.role.as_deref().map(typeset)}</span>
                <small>{person.address.clone()}</small>
            </li>
        }
    });
    let people = people.collect_view();
    let people = (!event.people.is_empty()).then(|| view! { <ul class="invited">{people}</ul> });
    let related = (!item.links.is_empty()).then(|| Way::related(&item));
    let id = item.id.to_string();
    let plan = Memo::new(move |_| {
        let item = std::slice::from_ref(&item);
        plan(item, clock.get(), Says::Length, true)
    });
    view! {
        <article class="w-answer-letter" data-testid="item" data-item-id=id>
            {detail}
            {people}
            <Schedule head=Head::default() plan />
            {related.map(|way| {
                view! {
                    <p class="line">
                        <Drill way>"See what goes with it"</Drill>
                    </p>
                }
            })}
        </article>
    }
    .into_any()
}

/// When it is, in full: "Tuesday 29 December, 10:55 to 23:20".
pub fn date(event: &Event, clock: Clock) -> String {
    let entry = Entry::of(event, now(clock));
    let (start, end) = (event.start_ms, event.end_ms.max(event.start_ms));
    let day = |ms: i64| {
        let (date, month) = clock.date(ms);
        match clock.days_away(ms) {
            -1..=1 => format!("{}, {date} {month}", clock.named(ms)),
            _ => format!("{} {date} {month}", clock.weekday(ms)),
        }
    };
    // The next day needs no date after that of the first.
    let ends = |ms: i64| match entry.days {
        ..=2 => clock.weekday(ms).to_owned(),
        _ => day(ms),
    };
    let last = (end - 1).max(start);
    match (entry.all_day, entry.days) {
        (true, 1) => format!("{}, all day", day(start)),
        (true, _) => format!("{} to {}", day(start), day(last)),
        (false, 1) => format!("{}, {}", day(start), hours(event, clock)),
        (false, _) => {
            let (from, to) = (clock.exact(start), clock.exact(end));
            format!("{}, {from} to {to} on {}", day(start), ends(end))
        }
    }
}

fn now(clock: Clock) -> Now {
    Now {
        ms: clock.now_ms,
        offset_min: clock.offset_min,
    }
}

/// "14:30 to 15:00", and the day it ends if that is another one.
fn hours(event: &Event, clock: Clock) -> String {
    let start = clock.exact(event.start_ms);
    if event.end_ms <= event.start_ms {
        start
    } else {
        format!("{start} to {}", until(event, event.start_ms, clock))
    }
}

/// When it ends, seen from a day.
fn until(event: &Event, day_ms: i64, clock: Clock) -> String {
    let last = event.end_ms - 1;
    let time = if clock.days_away(last) == clock.days_away(event.end_ms) {
        clock.exact(event.end_ms)
    } else {
        "midnight".into()
    };
    if clock.days_away(last) == clock.days_away(day_ms) {
        time
    } else {
        format!("{time}, {}", lower(&clock.day(last)))
    }
}

fn plan(items: &[Item], clock: Clock, says: Says, is_today: bool) -> Plan {
    let events: Vec<(&Event, &Item)> = items
        .iter()
        .filter_map(|item| match &item.body {
            ItemBody::Event(event) => Some((event, item)),
            _ => None,
        })
        .collect();
    let list: Vec<&Event> = events.iter().map(|(event, _)| *event).collect();
    let is_on = |event: &&Event| event.start_ms <= clock.now_ms && clock.now_ms < event.end_ms;
    let mut days: Vec<i64> = list.iter().map(|it| clock.days_away(it.start_ms)).collect();
    let is_running = list.iter().any(is_on);
    days.extend(is_running.then_some(0));
    days.sort_unstable();
    days.dedup();
    let is_plain = says == Says::People;
    if is_plain {
        days = days
            .into_iter()
            .filter(|day| *day == 0 || !is_running)
            .take(1)
            .collect();
    }
    // Around a single day its name may be said already, and its date is known today.
    let known = says == Says::Length || (is_today && days == [0]);
    let table = Timetable::of(&list, now(clock), days, Frame::new(1.0, LINE), 0.0);
    let day = Day {
        events: &events,
        clock,
        says,
        // What is over is pale beside what is still to come. Alone it isn't.
        pales: list.iter().any(|event| clock.now_ms < event.end_ms),
    };
    let dates = table.columns.iter().map(|column| Date {
        at_ms: column.at_ms,
        named: (!known).then(|| {
            let (date, month) = clock.date(column.at_ms);
            [clock.named(column.at_ms).into(), format!("{date} {month}")]
        }),
        now: column.now.filter(|_| !is_plain).map(|now| now / LINE),
        on: day.on(column),
    });
    let hour = |ms: u8| format!("{ms:02}:00");
    if is_plain {
        return Plan {
            dates: dates.collect(),
            ..Plan::default()
        };
    }
    Plan {
        dates: dates.collect(),
        hours: table.hours(25).len().saturating_sub(1),
        named: table
            .hours(6)
            .iter()
            .map(|at| (at.y / LINE, hour(at.hour)))
            .collect(),
    }
}

/// What a day needs to know about what is on.
struct Day<'a> {
    events: &'a [(&'a Event, &'a Item)],
    clock: Clock,
    says: Says,
    pales: bool,
}

impl Day<'_> {
    /// What takes all of it comes first, and then everything in order of its start.
    fn on(&self, column: &Column) -> Vec<Stretch> {
        let whole = column.all_day.iter().map(|&at| {
            let event = self.events[at].0;
            let is_last = self.clock.days_away(event.end_ms - 1) == column.from_today;
            let until = (!is_last).then(|| lower(&self.clock.day(event.end_ms - 1)));
            let when = until.map_or("All day".into(), |day| format!("All day, until {day}"));
            let over = if column.from_today < 0 { 1.0 } else { 0.0 };
            self.stretch(at, (0.0, 1.0), when, over)
        });
        let hours = column.blocks.iter().enumerate().map(|(place, block)| {
            let long = (block.to_ms - block.from_ms).max(1) as f64;
            let over = (self.clock.now_ms - block.from_ms) as f64 / long;
            let line = (block.y / LINE, (block.y + block.height) / LINE);
            let mut stretch = self.stretch(block.event, line, self.when(block, column), over);
            stretch.before = self.before(place, column);
            let earlier =
                |event: &usize| column.blocks[..place].iter().any(|it| it.event == *event);
            if let Some(other) = block.clashes_with.filter(earlier) {
                let other = typeset(&self.events[other].1.title);
                stretch
                    .more
                    .insert(0, format!("At the same time as {other}"));
            }
            stretch
        });
        whole.chain(hours).collect()
    }

    fn stretch(&self, at: usize, (from, to): (f64, f64), when: String, over: f64) -> Stretch {
        let (event, item) = self.events[at];
        let has = |says: Says| self.says >= says;
        let people = with(event, &item.title).filter(|_| has(Says::People));
        let detail = event.detail.as_deref().filter(|_| has(Says::Detail));
        Stretch {
            id: item.id.to_string(),
            way: Way::item(item),
            name: has(Says::Name).then(|| typeset(&item.title)),
            when,
            place: event
                .place
                .as_deref()
                .filter(|_| has(Says::Name))
                .map(typeset),
            more: people.into_iter().chain(detail.map(typeset)).collect(),
            from,
            to,
            passed: if self.pales {
                over.clamp(0.0, 1.0)
            } else {
                0.0
            },
            before: None,
        }
    }

    fn when(&self, block: &Block, column: &Column) -> String {
        let (event, clock) = (self.events[block.event].0, self.clock);
        if self.says == Says::Length {
            return far(event, clock);
        }
        let until = || until(event, column.at_ms, clock);
        match block.when {
            When::Now if column.from_today == 0 => format!("On until {}", until()),
            _ if block.began_before => format!("Until {}", until()),
            When::Past if column.from_today == 0 && self.pales => {
                format!("{}, over", hours(event, clock))
            }
            _ => hours(event, clock),
        }
    }

    /// How long nothing is on before it. The answer may not know everything about a day, so
    /// it doesn't say that somebody is free.
    fn before(&self, place: usize, column: &Column) -> Option<(f64, String)> {
        let block = &column.blocks[place];
        let now = column.now.filter(|_| self.clock.now_ms < block.from_ms);
        let free = column.free.iter().find(|free| free.to_ms == block.from_ms);
        let is_first = place == 0 || column.blocks[place - 1].from_ms < block.from_ms;
        let words = |from_ms: i64| capital(&length(block.from_ms - from_ms));
        match (free, now) {
            _ if !is_first || self.says == Says::Length => None,
            (Some(free), Some(_)) if self.clock.now_ms < free.from_ms => {
                Some((free.y / LINE, format!("{} in between", words(free.from_ms))))
            }
            (None, Some(_)) if place > 0 => None,
            (_, Some(now)) => Some((
                now / LINE,
                format!("{} until then", words(self.clock.now_ms)),
            )),
            (Some(free), None) => {
                Some((free.y / LINE, format!("{} in between", words(free.from_ms))))
            }
            (None, None) => None,
        }
    }
}

/// "In six days, for about 12 hours".
fn far(event: &Event, clock: Clock) -> String {
    let entry = Entry::of(event, now(clock));
    let takes = match (entry.all_day, entry.days as i64) {
        (true, 1) => ", all day".into(),
        (true, days) => format!(", for {} days", count(days)),
        (false, _) if event.end_ms <= event.start_ms => String::new(),
        (false, _) => format!(", for {}", length(event.end_ms - event.start_ms)),
    };
    let away = |ms: i64| capital(&clock.away(ms)) + &takes;
    match entry.when {
        When::Ahead => away(event.start_ms),
        When::Now if entry.all_day => capital(takes.trim_start_matches(", ")),
        When::Now => format!("On for another {}", length(event.end_ms - clock.now_ms)),
        When::Past if clock.days_away(event.end_ms) == 0 => {
            format!("Over since {}", clock.exact(event.end_ms))
        }
        When::Past => away(event.end_ms - 1),
    }
}

/// Who is there, except those its name says already.
fn with(event: &Event, title: &str) -> Option<String> {
    let is_named = |name: &str| {
        name.split_whitespace()
            .next()
            .is_some_and(|it| title.contains(it))
    };
    let people = event.people.iter().filter(|person| !is_named(&person.name));
    let people: Vec<_> = people.cloned().collect();
    (!people.is_empty()).then(|| format!("With {}", together(&people)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use akash_proto::{ItemId, Person};

    const HOUR: i64 = 3_600_000;
    const DAY: i64 = 24 * HOUR;
    /// 23 December 2026, a Wednesday.
    const TODAY: i64 = 1_797_984_000_000;

    fn at(hour: f64) -> Clock {
        Clock {
            now_ms: TODAY + (hour * HOUR as f64) as i64,
            offset_min: 60,
        }
    }

    /// Hours count from the beginning of today, an hour east of Greenwich.
    fn event(title: &str, from: f64, to: f64) -> Item {
        let ms = |hour: f64| TODAY - HOUR + (hour * HOUR as f64) as i64;
        Item {
            id: ItemId(title.to_lowercase().replace(' ', "-")),
            title: title.into(),
            created_ms: 0,
            updated_ms: 0,
            tags: Vec::new(),
            links: Vec::new(),
            sample: true,
            body: ItemBody::Event(Event {
                start_ms: ms(from),
                end_ms: ms(to),
                place: None,
                people: Vec::new(),
                detail: Some("Bring the lamp.".into()),
            }),
        }
    }

    /// The names, hours and gaps of every row, when it is so late today.
    fn rows(items: &[Item], hour: f64) -> Vec<String> {
        let plan = plan(items, at(hour - 1.0), Says::Name, false);
        let row = |on: &Stretch| {
            let name = on.name.clone().unwrap_or_default();
            let before = on.before.as_ref().map_or("", |(_, words)| words);
            [name, on.when.clone(), before.into()].join(" | ")
        };
        let day = |date: &Date| {
            let named = date.named.clone().map(|named| named.join(" "));
            named
                .into_iter()
                .chain(date.on.iter().map(row))
                .collect::<Vec<_>>()
        };
        plan.dates.iter().flat_map(day).collect()
    }

    fn when(event: &Item, hour: f64) -> String {
        match &event.body {
            ItemBody::Event(event) => date(event, at(hour - 1.0)),
            _ => unreachable!(),
        }
    }

    #[test]
    fn everything_stands_on_its_day_in_the_order_of_its_start() {
        let events = [
            event("Dentist", 48.0 + 8.5, 48.0 + 9.0),
            event("Call", 14.5, 15.0),
            event("Proof", 10.0, 10.5),
        ];
        let seen = [
            "Today 23 December",
            "Proof | 10:00 to 10:30, over | ",
            "Call | 14:30 to 15:00 | Two and a half hours until then",
            "Friday 25 December",
            "Dentist | 08:30 to 09:00 | ",
        ];
        assert_eq!(rows(&events, 12.0), seen);
    }

    #[test]
    fn the_only_one_among_other_cards_has_no_line_of_hours() {
        let items = [event("Flight to Tokyo", 154.9, 167.3)];
        let plan = plan(&items, at(9.7), Says::People, false);
        assert_eq!((plan.hours, plan.named.len()), (0, 0));
        assert_eq!(plan.dates.len(), 1);
        assert_eq!(plan.dates[0].on.len(), 1);
        assert_eq!(plan.dates[0].now, None);
    }

    #[test]
    fn an_answer_never_says_that_somebody_is_free() {
        let events = [event("Proof", 10.0, 10.5), event("Call", 14.5, 15.0)];
        let gaps = rows(&events, 9.0);
        assert!(gaps[1].ends_with("| An hour until then"), "{gaps:?}");
        assert!(gaps[2].ends_with("| Four hours in between"), "{gaps:?}");
    }

    #[test]
    fn what_goes_on_says_until_when_on_each_of_its_days() {
        let night = [
            event("Night train", 22.0, 30.0),
            event("Breakfast", 32.0, 33.0),
        ];
        let seen = [
            "Today 23 December",
            "Night train | 22:00 to 06:00, tomorrow | ",
            "Tomorrow 24 December",
            "Night train | Until 06:00 | ",
            "Breakfast | 08:00 to 09:00 | Two hours in between",
        ];
        // The first row would say how long it is until then.
        let mut now = rows(&night, 23.0);
        assert_eq!(now[1], "Night train | On until 06:00, tomorrow | ");
        now[1] = seen[1].into();
        assert_eq!(now, seen);
        let fair = [event("Fair", 0.0, 72.0), event("Dinner", 43.0, 45.0)];
        assert_eq!(rows(&fair, 9.0)[1], "Fair | All day, until Friday | ");
    }

    #[test]
    fn what_is_over_is_pale_only_beside_what_is_to_come() {
        let events = [event("Proof", 10.0, 10.5), event("Call", 14.0, 15.0)];
        let passed = |hour: f64| -> Vec<f64> {
            let plan = plan(&events, at(hour - 1.0), Says::Name, true);
            plan.dates[0].on.iter().map(|on| on.passed).collect()
        };
        assert_eq!(passed(12.0), [1.0, 0.0]);
        assert_eq!(passed(14.5), [1.0, 0.5]);
        assert_eq!(passed(16.0), [0.0, 0.0]);
    }

    #[test]
    fn an_appointment_says_its_date_in_full() {
        let flight = event("Flight", 6.0 * 24.0 + 10.0, 6.0 * 24.0 + 23.0);
        assert_eq!(when(&flight, 9.0), "Tuesday 29 December, 10:00 to 23:00");
        let call = event("Call", 14.5, 15.0);
        assert_eq!(when(&call, 9.0), "Today, 23 December, 14:30 to 15:00");
        let party = event("Party", 20.0, 24.0);
        assert_eq!(when(&party, 9.0), "Today, 23 December, 20:00 to midnight");
        let train = event("Train", 22.0, 30.0);
        assert_eq!(
            when(&train, 9.0),
            "Today, 23 December, 22:00 to 06:00 on Thursday"
        );
        let fair = event("Fair", 48.0, 96.0);
        assert_eq!(
            when(&fair, 9.0),
            "Friday 25 December to Saturday 26 December"
        );
    }

    #[test]
    fn an_opened_appointment_says_how_far_off_it_is() {
        let says = |item: &Item, hour: f64| {
            let plan = plan(
                std::slice::from_ref(item),
                at(hour - 1.0),
                Says::Length,
                true,
            );
            plan.dates[0].on[0].when.clone()
        };
        let flight = event("Flight", 6.0 * 24.0 + 11.0, 6.0 * 24.0 + 23.0);
        assert_eq!(says(&flight, 9.0), "In six days, for twelve hours");
        let call = event("Call", 14.5, 15.0);
        assert_eq!(says(&call, 14.0), "In 30 minutes, for 30 minutes");
        assert_eq!(says(&call, 14.75), "On for another 15 minutes");
        assert_eq!(says(&call, 16.0), "Over since 15:00");
        assert_eq!(says(&call, 40.0), "Yesterday, for 30 minutes");
    }

    #[test]
    fn whoever_the_name_says_already_is_not_said_again() {
        let person = |name: &str| Person {
            name: name.into(),
            address: None,
            role: None,
        };
        let event = Event {
            start_ms: 0,
            end_ms: 0,
            place: None,
            people: vec![person("Noor Haddad"), person("Theo Lindqvist")],
            detail: None,
        };
        let said = with(&event, "Check-in with Noor");
        assert_eq!(said.as_deref(), Some("With Theo Lindqvist"));
        let both = with(&event, "Setup").unwrap_or_default();
        assert_eq!(both, "With Noor Haddad and Theo Lindqvist");
        assert_eq!(with(&event, "Noor and Theo"), None);
    }
}

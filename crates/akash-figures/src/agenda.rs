use std::cmp::Reverse;

use akash_proto::Event;

use crate::window::{HOUR, Now, narrow};

/// Events as a list, on the person's own days. Here and in a
/// [`Timetable`](crate::Timetable) an event is named by its position in what was passed in.
#[derive(Debug, Clone, PartialEq)]
pub struct Agenda {
    /// From top to bottom. Each event is there once, on the day it starts.
    pub rows: Vec<Row>,
    /// The days with something on them, counted from today.
    pub days: Vec<i64>,
    /// The next event to start.
    pub next: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    Day {
        /// Local midnight.
        at_ms: i64,
        /// 0 today, 1 tomorrow, -1 yesterday.
        from_today: i64,
    },
    Event(Entry),
    /// Nothing planned between two events on one day. The stretch that is going on now is
    /// given in two parts, before and after `Now`.
    Free {
        from_ms: i64,
        to_ms: i64,
    },
    /// The present, unless an event is going on. A list that is all before today, or all
    /// after it, has none.
    Now,
}

/// One event as it stands now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Entry {
    pub event: usize,
    /// It takes whole days, so its hours mean nothing.
    pub all_day: bool,
    /// How many days it is on. 2 when it runs past midnight.
    pub days: usize,
    pub when: When,
    /// How much of it is over, from 0 to 1.
    pub passed: f64,
    /// Another event that is on at the same time, the first of them to start.
    pub clashes_with: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    Past,
    Now,
    Ahead,
}

impl Agenda {
    pub fn of(events: &[&Event], now: Now) -> Self {
        let spans = spans(events, now);
        let today = now.day(now.ms);
        let busy = |s: &Span| !s.all_day && s.when(now) == When::Now;
        let mut unmarked = !spans.iter().any(busy);
        let mut rows = Vec::new();
        let mut until = i64::MIN;
        for group in spans.chunk_by(|a, b| now.day(a.from) == now.day(b.from)) {
            let day = now.day(group[0].from);
            let at_ms = now.midnight(day);
            if day > today {
                if unmarked && !rows.is_empty() {
                    rows.push(Row::Now);
                }
                unmarked = false;
            }
            rows.push(Row::Day {
                at_ms,
                from_today: day - today,
            });
            for span in group {
                if !span.all_day {
                    let mut free = (until > at_ms).then_some(until);
                    if unmarked && day == today && span.from > now.ms {
                        rows.extend(free.and_then(|from| free_time(from, now.ms)));
                        rows.push(Row::Now);
                        unmarked = false;
                        free = Some(now.ms);
                    }
                    rows.extend(free.and_then(|from| free_time(from, span.from)));
                    until = until.max(span.to);
                }
                rows.push(Row::Event(span.entry(&spans, now)));
            }
            if unmarked && day == today {
                rows.push(Row::Now);
                unmarked = false;
            }
        }
        let mut days: Vec<i64> = spans
            .iter()
            .flat_map(|s| (now.day(s.from)..=s.last_day(now)).take(366))
            .map(|day| day - today)
            .collect();
        days.sort_unstable();
        days.dedup();
        Self {
            rows,
            days,
            next: spans.iter().find(|s| s.from > now.ms).map(|s| s.event),
        }
    }
}

fn free_time(from_ms: i64, to_ms: i64) -> Option<Row> {
    (from_ms < to_ms).then_some(Row::Free { from_ms, to_ms })
}

impl Entry {
    /// For a card about a single event.
    pub fn of(event: &Event, now: Now) -> Self {
        let spans = spans(&[event], now);
        spans[0].entry(&spans, now)
    }
}

/// An event with times that can be relied on.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Span {
    pub event: usize,
    pub from: i64,
    /// Never before `from`.
    pub to: i64,
    /// If so, both times are local midnights.
    pub all_day: bool,
}

/// In the order of a list: by day, whole days first, then by start.
pub(crate) fn spans(events: &[&Event], now: Now) -> Vec<Span> {
    let mut spans: Vec<Span> = events
        .iter()
        .enumerate()
        .map(|(event, e)| {
            let from = narrow(e.start_ms.into());
            let to = narrow(e.end_ms.into()).max(from);
            // Some calendars end a day at 23:59, and after the clocks have changed a
            // midnight is an hour off.
            let midnight = |ms: i64| now.midnight(now.day(ms + HOUR));
            let whole = |ms: i64| (ms - midnight(ms)).abs() <= HOUR;
            let all_day = to - from >= 23 * HOUR && whole(from) && whole(to);
            Span {
                event,
                from: if all_day { midnight(from) } else { from },
                to: if all_day { midnight(to) } else { to },
                all_day,
            }
        })
        .collect();
    spans.sort_by_key(|s| (now.day(s.from), !s.all_day, s.from, Reverse(s.to)));
    spans
}

impl Span {
    /// Ending at midnight is not being on the next day.
    pub fn last_day(&self, now: Now) -> i64 {
        now.day((self.to - 1).max(self.from))
    }

    pub fn when(&self, now: Now) -> When {
        if now.ms < self.from {
            When::Ahead
        } else if now.ms < self.to {
            When::Now
        } else {
            When::Past
        }
    }

    pub fn clashes_with(&self, spans: &[Self]) -> Option<usize> {
        let meets = |other: &&Self| {
            !self.all_day
                && !other.all_day
                && other.event != self.event
                && other.from < self.to
                && self.from < other.to
        };
        spans.iter().find(meets).map(|other| other.event)
    }

    fn entry(&self, spans: &[Self], now: Now) -> Entry {
        let when = self.when(now);
        Entry {
            event: self.event,
            all_day: self.all_day,
            days: (self.last_day(now) - now.day(self.from) + 1) as usize,
            when,
            passed: match when {
                When::Past => 1.0,
                When::Now => (now.ms - self.from) as f64 / (self.to - self.from) as f64,
                When::Ahead => 0.0,
            },
            clashes_with: self.clashes_with(spans),
        }
    }
}

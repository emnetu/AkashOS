//! The agenda. A day runs down a cord of sand, thick where something is planned and thin
//! where nothing is. A week is a strip of paper for each day. One event is its invitation.

use std::f64::consts::FRAC_PI_2;

use akash_figures::{Agenda, Entry, Now, Row, When};
use akash_proto::{Card, DrillTarget, Event, Item, ItemBody};
use leptos::prelude::*;

use super::{
    Desk, Drill, Ground, beside,
    format::{Clock, capital, length, typeset},
    grain::{Grain, MIST, Shape},
};

const MINUTE: i64 = 60_000;
const DAY: i64 = 86_400_000;

pub(crate) type Events = Vec<(Event, Item)>;

pub fn draw(card: Card) -> impl IntoView {
    let events: Events = card
        .items
        .into_iter()
        .filter_map(|item| match &item.body {
            ItemBody::Event(event) => Some((event.clone(), item)),
            _ => None,
        })
        .collect();
    match card.variant.as_str() {
        "timeline" => timeline(events).into_any(),
        "week" => week(events).into_any(),
        _ => events.into_iter().next().map(occasion).into_any(),
    }
}

/// The present, to the minute.
fn minutes(desk: Desk) -> Memo<Now> {
    Memo::new(move |_| {
        let clock = desk.clock.get();
        Now {
            ms: clock.now_ms.div_euclid(MINUTE) * MINUTE,
            offset_min: clock.offset_min,
        }
    })
}

pub(crate) fn agenda(events: &Events, now: Now) -> Agenda {
    let events: Vec<&Event> = events.iter().map(|(event, _)| event).collect();
    Agenda::of(&events, now)
}

fn whole_day(events: &Events, at: usize, now: Now) -> bool {
    Entry::of(&events[at].0, now).all_day
}

fn state(when: When) -> &'static str {
    match when {
        When::Past => "past",
        When::Now => "now",
        When::Ahead => "ahead",
    }
}

/// When it ends, with the day if that is another one.
pub(crate) fn until(clock: Clock, event: &Event) -> String {
    let time = clock.time(event.end_ms);
    if clock.days_away(event.start_ms) == clock.days_away(event.end_ms - 1) {
        time
    } else {
        format!("{time}, {}", clock.day(event.end_ms))
    }
}

/// One row beside the cord. Rows that move with the time are known by the end that stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Step {
    Day { at_ms: i64 },
    Event(usize),
    Free { from_ms: i64, to_ms: i64 },
    Passed { from_ms: i64 },
    Now,
    FreeUntil { to_ms: i64 },
}

/// Rows with their heights in rem. A long stretch is taller than a short one, but not by
/// as much as it is longer.
fn steps(events: &Events, now: Now) -> Vec<(Step, f64)> {
    let tall = |ms: i64, least: f64, more: f64, most: f64| {
        let hours = ms.max(0) as f64 / 3_600_000.0;
        (least + more * hours.sqrt()).min(most)
    };
    let rows = agenda(events, now).rows;
    let is_now = |row: Option<&Row>| matches!(row, Some(Row::Now));
    let steps = rows.iter().enumerate().map(|(i, row)| match *row {
        Row::Day { at_ms, .. } => (Step::Day { at_ms }, 0.0),
        Row::Now => (Step::Now, 0.0),
        Row::Event(entry) => {
            let event = &events[entry.event].0;
            let ms = if entry.all_day {
                0
            } else {
                event.end_ms - event.start_ms
            };
            (Step::Event(entry.event), tall(ms, 3.0, 1.1, 7.0))
        }
        Row::Free { from_ms, to_ms } => {
            let (step, least) = if is_now(rows.get(i + 1)) {
                (Step::Passed { from_ms }, 1.3)
            } else if i > 0 && is_now(rows.get(i - 1)) {
                (Step::FreeUntil { to_ms }, 2.4)
            } else {
                (Step::Free { from_ms, to_ms }, 1.8)
            };
            (step, tall(to_ms - from_ms, least, 1.2, 5.0))
        }
    });
    steps.collect()
}

fn timeline(events: Events) -> impl IntoView {
    let desk = Desk::expect();
    let now = minutes(desk);
    let words = events.len() <= 6;
    let events = StoredValue::new(events);
    let steps = Memo::new(move |_| events.with_value(|events| steps(events, now.get())));
    let days = Memo::new(move |_| {
        steps.with(|steps| {
            let days = steps.iter().filter(|s| matches!(s.0, Step::Day { .. }));
            days.count()
        })
    });
    let row = move |(step, _): (Step, f64)| {
        let tall = Memo::new(move |_| {
            steps.with(|steps| steps.iter().find(|s| s.0 == step).map_or(0.0, |s| s.1))
        });
        let height = move || format!("{:.2}rem", tall.get());
        let clock = desk.clock;
        match step {
            Step::Day { at_ms } => view! {
                <li class="hour-day">
                    <h3>
                        <span class="say" data-size="title">
                            {move || {
                                if days.get() == 1 {
                                    clock.get().weekday(at_ms)
                                } else {
                                    clock.get().named(at_ms)
                                }
                            }}
                        </span>
                        <span class="small quiet">
                            {move || {
                                let (date, month) = clock.get().date(at_ms);
                                format!("{date} {month}")
                            }}
                        </span>
                    </h3>
                </li>
            }
            .into_any(),
            Step::Now => view! {
                <li class="hour-now">
                    <span class="unseen">"Now, "</span>
                    <time class="small tabular">{move || clock.get().time(clock.get().now_ms)}</time>
                    <i aria-hidden="true"></i>
                </li>
            }
            .into_any(),
            Step::Event(at) => hour(events, at, now, words, height).into_any(),
            Step::Free { .. } | Step::FreeUntil { .. } | Step::Passed { .. } => view! {
                <li class="hour-free" style=("--tall", height)>
                    <Cord shapes=thread />
                    {match step {
                        Step::Free { from_ms, to_ms } => {
                            Some(format!("{} free", capital(&length(to_ms - from_ms))))
                        }
                        Step::FreeUntil { to_ms } => {
                            Some(format!("Free until {}", clock.get_untracked().time(to_ms)))
                        }
                        _ => None,
                    }
                        .map(|said| view! { <p class="small quiet">{said}</p> })}
                </li>
            }
            .into_any(),
        }
    };
    view! {
        <div class="sheet hours">
            <Ground />
            <ol>
                <For each=move || steps.get() key=|step| step.0 children=row />
            </ol>
        </div>
    }
}

/// Time with nothing in it.
fn thread((width, height): (f64, f64)) -> Vec<Shape> {
    let thin = (width - 3.0) / 2.0;
    vec![Shape::column((thin, 0.0, 3.0, height), 0.0).weigh(0.5)]
}

#[component]
fn Cord(#[prop(into)] shapes: Callback<(f64, f64), Vec<Shape>>) -> impl IntoView {
    let size = RwSignal::new((0.0, 0.0));
    let drawn = Signal::derive(move || match size.get() {
        (0.0, _) => Vec::new(),
        size => shapes.run(size),
    });
    view! {
        <span class="cord" aria-hidden="true">
            <Grain shapes=drawn size />
        </span>
    }
}

fn hour(
    events: StoredValue<Events>,
    at: usize,
    now: Memo<Now>,
    words: bool,
    height: impl Fn() -> String + Send + Sync + 'static,
) -> impl IntoView {
    let desk = Desk::expect();
    let clock = desk.clock;
    let entry = Memo::new(move |_| {
        events.with_value(|events| {
            let rows = agenda(events, now.get()).rows;
            rows.into_iter().find_map(|row| match row {
                Row::Event(entry) if entry.event == at => Some(entry),
                _ => None,
            })
        })
    });
    let when = move || entry.get().map_or("ahead", |entry| state(entry.when));
    let (event, item) = events.with_value(|events| events[at].clone());
    let whole = events.with_value(|events| whole_day(events, at, now.get_untracked()));
    let clash = events.with_value(|events| {
        let overlaps = |(i, (other, _)): &(usize, &(Event, Item))| {
            *i != at
                && !whole_day(events, *i, now.get_untracked())
                && other.start_ms < event.end_ms
                && event.start_ms < other.end_ms
        };
        let other = events.iter().enumerate().find(overlaps);
        other
            .filter(|_| !whole)
            .map(|(_, (_, item))| format!("At the same time as {}", typeset(&item.title)))
    });
    let bead = move |(width, height): (f64, f64)| {
        let entry = entry.get();
        let passed = entry.map_or(0.0, |entry| entry.passed);
        let place = (0.0, 1.0, width, height - 2.0);
        let shape = Shape::column(place, 6.0);
        if passed <= 0.0 || passed >= 1.0 {
            return vec![shape.weigh(if passed > 0.0 { 0.35 } else { 1.0 })];
        }
        let over = place.3 * passed;
        vec![
            Shape::column((0.0, 1.0, width, over), 0.0).weigh(0.35),
            Shape::column((0.0, 1.0 + over, width, place.3 - over), 0.0),
        ]
    };
    let (start, ends) = (event.start_ms, event.clone());
    let id = item.id.clone();
    view! {
        <li
            class="hour"
            data-testid="item"
            data-item-id=item.id.0
            data-when=when
            style=("--tall", height)
        >
            <p class="hour-time small tabular">
                {if whole {
                    view! { "All day" }.into_any()
                } else {
                    view! {
                        <b>{move || clock.get().time(start)}</b>
                        <span class="unseen">" to "</span>
                        <span class="quiet">{move || until(clock.get(), &ends)}</span>
                    }
                        .into_any()
                }}
            </p>
            <Cord shapes=bead />
            <Drill class="hour-open" to=DrillTarget::Item { id }>
                <span class="gist">{typeset(&item.title)}</span>
                {event.place.as_deref().map(|at| view! { <span class="small">{typeset(at)}</span> })}
                {clash.map(|clash| view! { <span class="small">{clash}</span> })}
                {event
                    .detail
                    .as_deref()
                    .filter(|_| words)
                    .map(|detail| view! { <span class="written">{typeset(detail)}</span> })}
            </Drill>
        </li>
    }
}

/// A day of a week: how far off it is, its midnight, and what is on.
pub(crate) type Strip = (i64, i64, Vec<usize>);

/// A whole week when everything fits in one, so that you see what is free. Of a longer
/// stretch, only the days that have something.
pub(crate) fn strips(events: &Events, now: Now) -> Vec<Strip> {
    let mut busy: Vec<Strip> = Vec::new();
    for row in agenda(events, now).rows {
        match row {
            Row::Day { at_ms, from_today } => busy.push((from_today, at_ms, Vec::new())),
            Row::Event(entry) => {
                if let Some((_, _, on)) = busy.last_mut() {
                    on.push(entry.event);
                }
            }
            _ => {}
        }
    }
    let Some(&(first, midnight, _)) = busy.first() else {
        return busy;
    };
    if busy.last().is_none_or(|last| last.0 >= first + 7) {
        return busy;
    }
    (0..7)
        .map(|day| {
            let on = busy.iter().find(|strip| strip.0 == first + day);
            let on = on.map_or_else(Vec::new, |strip| strip.2.clone());
            (first + day, midnight + day * DAY, on)
        })
        .collect()
}

/// How the strips share the wall. A day with nothing on is only as wide as its number.
fn columns(strips: &[Strip]) -> String {
    if strips.len() > 7 {
        let rows = strips.len().div_ceil(7);
        return format!("repeat({}, minmax(0, 1fr))", strips.len().div_ceil(rows));
    }
    let wide = |strip: &Strip| match strip.2.len() {
        0 => "4.25rem",
        _ => "minmax(0, 1fr)",
    };
    strips.iter().map(wide).collect::<Vec<_>>().join(" ")
}

fn week(events: Events) -> impl IntoView {
    let desk = Desk::expect();
    let now = minutes(desk);
    let today = Memo::new(move |_| desk.clock.get().today());
    let events = StoredValue::new(events);
    let strips = Memo::new(move |_| {
        today.track();
        events.with_value(|events| strips(events, now.get_untracked()))
    });
    let shown = move || {
        let clock = desk.clock.get_untracked();
        let mut before = "";
        let strips = strips.get();
        let days = strips.into_iter().enumerate().map(|(place, strip)| {
            let month = clock.date(strip.1).1;
            let new = month != std::mem::replace(&mut before, month);
            day(events, strip, now, place == 0, new.then_some(month))
        });
        days.collect_view()
    };
    view! {
        <ol class="week" style=("--days", move || strips.with(|strips| columns(strips)))>
            {shown}
        </ol>
    }
}

fn day(
    events: StoredValue<Events>,
    (away, midnight, on): Strip,
    now: Memo<Now>,
    first: bool,
    month: Option<&'static str>,
) -> impl IntoView {
    let desk = Desk::expect();
    let clock = desk.clock.get_untracked();
    let date = clock.date(midnight).0;
    let empty = on.is_empty();
    let listed = on
        .into_iter()
        .map(|at| {
            let (event, item) = events.with_value(|events| events[at].clone());
            let whole = events.with_value(|events| whole_day(events, at, now.get_untracked()));
            let id = item.id.clone();
            let when = {
                let event = event.clone();
                move || state(Entry::of(&event, now.get()).when)
            };
            let start = event.start_ms;
            view! {
                <li data-testid="item" data-item-id=item.id.0 data-when=when>
                    <Drill class="day-open" to=DrillTarget::Item { id }>
                        <span class="small tabular">
                            {move || {
                                if whole { "All day".into() } else { desk.clock.get().time(start) }
                            }}
                        </span>
                        <span class="gist">{typeset(&item.title)}</span>
                        {event
                            .place
                            .as_deref()
                            .map(|at| view! { <span class="small quiet">{typeset(at)}</span> })}
                    </Drill>
                </li>
            }
        })
        .collect_view();
    view! {
        <li
            class="sheet day"
            data-empty=empty.to_string()
            data-today=(away == 0).to_string()
            data-past=(away < 0).to_string()
            data-lead=first.to_string()
        >
            <Ground />
            <h3>
                <span class="small">{clock.named(midnight)}</span>
                <span class="figure">{date}</span>
                {month.map(|month| view! { <span class="small quiet">{month}</span> })}
            </h3>
            <ol>{listed}</ol>
        </li>
    }
}

fn occasion((event, item): (Event, Item)) -> impl IntoView {
    let desk = Desk::expect();
    let clock = desk.clock;
    let now = minutes(desk);
    let entry = {
        let event = event.clone();
        Memo::new(move |_| Entry::of(&event, now.get()))
    };
    let (start, end) = (event.start_ms, event.end_ms);
    let whole = entry.get_untracked().all_day;
    let today = Memo::new(move |_| clock.get().days_away(start) == 0 && !whole);
    let date = move || {
        let clock = clock.get();
        let (date, month) = clock.date(start);
        // On the day itself the hour is what you need.
        let (above, large, below) = if today.get() {
            (
                "Today".to_owned(),
                clock.time(start),
                format!("to {}", clock.time(end)),
            )
        } else {
            (
                clock.weekday(start).into(),
                date.to_string(),
                month.to_owned(),
            )
        };
        view! {
            <span>{above}</span>
            <span class="figure">{large}</span>
            <span>{below}</span>
        }
    };
    let hours = {
        let event = event.clone();
        move || {
            let (clock, days) = (clock.get(), entry.get().days);
            match (whole, days) {
                (true, 1) => Some("All day".to_owned()),
                (true, _) => Some(format!("Until {}", clock.day(end - DAY))),
                _ if today.get() => None,
                _ => Some(format!("{} to {}", clock.time(start), until(clock, &event))),
            }
        }
    };
    let left = move || {
        let clock = clock.get();
        match entry.get().when {
            When::Ahead => clock.away(start),
            When::Now if whole => "today".into(),
            When::Now => format!("{} left", length(end - clock.now_ms)),
            When::Past => clock.away(end),
        }
    };
    let on = move || entry.get().when == When::Now && !whole;
    let size = RwSignal::new((0.0, 0.0));
    let heap = Signal::derive(move || match size.get() {
        (0.0, _) => Vec::new(),
        size => dune(size, entry.get().passed, 1.0),
    });
    let people: Vec<_> = event.people.iter().map(|p| typeset(&p.name)).collect();
    view! {
        <div
            class="sheet occasion"
            data-testid="item"
            data-item-id=item.id.0.clone()
            data-when=move || state(entry.get().when)
        >
            <Ground />
            <i class="printed" aria-hidden="true"></i>
            <p class="date">{date}</p>
            <h3 class="say" data-size="head">
                {typeset(&item.title)}
            </h3>
            <p class="occasion-facts">
                {move || hours().map(|hours| view! { <span>{hours}</span> })}
                {event.place.as_deref().map(|at| view! { <span>{typeset(at)}</span> })}
            </p>
            <p class="away">{left}</p>
            {move || {
                on().then(|| view! { <span class="so-far"><Grain shapes=heap size foot=6.0 /></span> })
            }}
            {event.detail.as_deref().map(|said| view! { <p class="written">{typeset(said)}</p> })}
            <ul class="names">
                {people.into_iter().map(|name| view! { <li>{name}</li> }).collect_view()}
            </ul>
            {beside(&item)}
        </div>
    }
}

/// A dune on its way to the right: how far something has come, and the ground up to where
/// it is going. Both are shares of the width.
pub fn dune((width, height): (f64, f64), come: f64, aim: f64) -> Vec<Shape> {
    const STEPS: usize = 32;
    let end = width * come.clamp(0.0, 1.0);
    let ground = height - 1.0;
    let far = width * aim;
    let mut shapes = Vec::new();
    if end > 2.0 {
        // It climbs slowly and slips down where it is heading.
        let slip = (height * 2.2).min(end * 0.4);
        let up = end - slip;
        let high = |x: f64| {
            if x < up {
                (x / up * FRAC_PI_2).sin().powf(1.3)
            } else {
                (1.0 - (x - up) / slip).max(0.0).powf(1.5)
            }
        };
        let place = |step: f64| {
            let x = end * step / (3 * STEPS) as f64;
            (x, ground - (ground - 1.0) * high(x))
        };
        let (x, y) = place(0.0);
        let mut line = format!("M{x} {y}");
        for step in 0..STEPS {
            line.push('C');
            for part in 1..=3 {
                let (x, y) = place((step * 3 + part) as f64);
                line.push_str(&format!("{x} {y} "));
            }
        }
        shapes.push(Shape::hill(&line, ground - MIST + 1.0).fade(8.0, 0.0));
        shapes.push(Shape::thread(&line, 1.5).fade(8.0, 0.0));
    }
    if far > end + 8.0 {
        let way = far - end - 5.0;
        let (from, third) = (end + 5.0, way / 3.0);
        let line = format!(
            "M{from} {ground} C{} {ground} {} {ground} {far} {ground}",
            from + third,
            from + 2.0 * third
        );
        shapes.push(Shape::dashed(&line, 1.5));
    }
    shapes
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tuesday 3 February 2026, midnight.
    const TODAY: i64 = 1_770_076_800_000;
    const HOUR: i64 = 60 * MINUTE;
    const NOW: Now = Now {
        ms: TODAY + 9 * HOUR,
        offset_min: 0,
    };

    fn events(spans: &[(i64, i64)]) -> Events {
        spans
            .iter()
            .map(|&(from, to)| {
                let event = Event {
                    start_ms: TODAY + from,
                    end_ms: TODAY + to,
                    place: None,
                    people: Vec::new(),
                    detail: None,
                };
                let item = Item {
                    id: "event".into(),
                    title: String::new(),
                    created_ms: 0,
                    updated_ms: 0,
                    tags: Vec::new(),
                    links: Vec::new(),
                    sample: true,
                    body: ItemBody::Event(event.clone()),
                };
                (event, item)
            })
            .collect()
    }

    #[test]
    fn rows_keep_their_names_while_time_passes() {
        let day = events(&[(8 * HOUR, 8 * HOUR + 1), (14 * HOUR, 15 * HOUR)]);
        let names = |ms: i64| -> Vec<Step> {
            let now = Now { ms, ..NOW };
            steps(&day, now).into_iter().map(|step| step.0).collect()
        };
        assert_eq!(names(NOW.ms), names(NOW.ms + 2 * HOUR));
        assert_eq!(names(NOW.ms)[3], Step::Now);
        assert_eq!(
            names(NOW.ms)[4],
            Step::FreeUntil {
                to_ms: TODAY + 14 * HOUR
            }
        );
    }

    #[test]
    fn a_week_shows_free_days_and_a_longer_stretch_does_not() {
        let on = |days: &[i64]| {
            let spans: Vec<_> = days.iter().map(|d| (d * DAY, d * DAY + HOUR)).collect();
            let strips = strips(&events(&spans), NOW);
            strips
                .into_iter()
                .map(|s| (s.0, s.2.len()))
                .collect::<Vec<_>>()
        };
        let busy = [(1, 2), (2, 0), (3, 1), (4, 0), (5, 0), (6, 0), (7, 0)];
        assert_eq!(on(&[1, 1, 3]), busy);
        assert_eq!(on(&[0, 9]), [(0, 1), (9, 1)]);
    }
}

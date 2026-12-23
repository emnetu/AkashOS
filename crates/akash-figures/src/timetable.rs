use akash_proto::Event;

use crate::{
    agenda::{Span, When, spans},
    frame::Frame,
    window::{DAY, HOUR, Now},
};

/// Days beside each other, with the same hours running down each of them.
///
/// For hours that run across, pass a frame with its width and height swapped, and swap
/// `x` with `y` and `width` with `height` in what comes back.
#[derive(Debug, Clone, PartialEq)]
pub struct Timetable {
    pub columns: Vec<Column>,
    /// The hours drawn, from 0 to 24.
    first: i64,
    last: i64,
    frame: Frame,
}

/// One day of a timetable.
#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub x: f64,
    pub width: f64,
    /// Local midnight.
    pub at_ms: i64,
    /// 0 today, 1 tomorrow, -1 yesterday.
    pub from_today: i64,
    /// Events that take all of this day. They have no place among the hours.
    pub all_day: Vec<usize>,
    /// In order of their start. No two of them touch the same spot.
    pub blocks: Vec<Block>,
    /// Between the blocks.
    pub free: Vec<Free>,
    /// The `y` of now, if this is today and that hour is drawn.
    pub now: Option<f64>,
}

/// The part of an event that is on one day.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Block {
    pub event: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub from_ms: i64,
    pub to_ms: i64,
    /// It started on an earlier day, or ends on a later one.
    pub began_before: bool,
    pub goes_on: bool,
    pub when: When,
    /// Another event that is on at the same time, the first of them to start. Two short
    /// ones can sit side by side without.
    pub clashes_with: Option<usize>,
}

/// Nothing planned between two events.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Free {
    pub y: f64,
    pub height: f64,
    pub from_ms: i64,
    pub to_ms: i64,
}

/// A whole hour to name beside a timetable, from 0 to 24.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HourTick {
    pub y: f64,
    pub hour: u8,
}

/// Drawn even when nothing is planned in them, so that a short day looks short.
const WORKDAY: (i64, i64) = (9, 17);

/// Closer than this is touching, not overlapping.
const TOUCH: f64 = 0.01;

impl Timetable {
    /// `days` are counted from today: `0..7` for the week ahead, or
    /// [`Agenda::days`](crate::Agenda) for those with something on them.
    ///
    /// No block is shorter than `least`, so that a title fits.
    pub fn of(
        events: &[&Event],
        now: Now,
        days: impl IntoIterator<Item = i64>,
        frame: Frame,
        least: f64,
    ) -> Self {
        let frame = frame.usable();
        let spans = spans(events, now);
        let days: Vec<Day> = days
            .into_iter()
            .map(|from_today| Day::of(&spans, now, from_today))
            .collect();
        let parts = || days.iter().flat_map(|day| &day.parts);
        let first = parts().map(|p| p.from.div_euclid(HOUR)).min();
        let last = parts().map(|p| (p.to + HOUR - 1).div_euclid(HOUR)).max();
        let mut table = Self {
            columns: Vec::new(),
            first: first.map_or(WORKDAY.0, |hour| hour.min(WORKDAY.0)),
            last: last.map_or(WORKDAY.1, |hour| hour.max(WORKDAY.1)),
            frame,
        };
        let width = frame.width / days.len().max(1) as f64;
        table.columns = days
            .into_iter()
            .enumerate()
            .map(|(i, day)| {
                let x = frame.left + width * i as f64;
                let blocks = table.blocks(&day, &spans, now, (x, width), least);
                let passed = now.time(now.ms);
                let drawn = table.first * HOUR..=table.last * HOUR;
                Column {
                    x,
                    width,
                    at_ms: day.at_ms,
                    from_today: day.from_today,
                    all_day: day.all_day,
                    free: free(&blocks),
                    blocks,
                    now: (day.from_today == 0 && drawn.contains(&passed)).then(|| table.y(passed)),
                }
            })
            .collect();
        table
    }

    /// Up to `most` hours to name, earliest first.
    pub fn hours(&self, most: usize) -> Vec<HourTick> {
        let every = |step: i64| (self.first..=self.last).filter(move |hour| hour % step == 0);
        let step = [1, 2, 3, 4, 6, 12]
            .into_iter()
            .find(|step| every(*step).count() <= most)
            .unwrap_or(12);
        let tick = |hour| HourTick {
            y: self.y(hour * HOUR),
            hour: hour as u8,
        };
        every(step).take(most).map(tick).collect()
    }

    fn y(&self, time: i64) -> f64 {
        let hours = (self.last - self.first) * HOUR;
        let share = (time - self.first * HOUR) as f64 / hours as f64;
        self.frame.top + share * self.frame.height
    }

    fn blocks(
        &self,
        day: &Day,
        spans: &[Span],
        now: Now,
        (x, width): (f64, f64),
        least: f64,
    ) -> Vec<Block> {
        let least = least.max(0.0).min(self.frame.height);
        let extents: Vec<(f64, f64)> = day
            .parts
            .iter()
            .map(|part| {
                let top = self.y(part.from).min(self.frame.bottom() - least);
                (top, self.y(part.to).max(top + least))
            })
            .collect();
        let lanes = lanes(&extents);
        let parts = day.parts.iter().zip(extents).zip(lanes);
        parts
            .map(|((part, (top, bottom)), lane)| {
                let span = &spans[part.span];
                let lane_width = width / lane.of as f64;
                Block {
                    event: span.event,
                    x: x + lane_width * lane.from as f64,
                    y: top,
                    width: lane_width * lane.across as f64,
                    height: bottom - top,
                    from_ms: day.at_ms + part.from,
                    to_ms: day.at_ms + part.to,
                    began_before: span.from < day.at_ms,
                    goes_on: span.to > day.at_ms + DAY,
                    when: span.when(now),
                    clashes_with: span.clashes_with(spans),
                }
            })
            .collect()
    }
}

struct Day {
    at_ms: i64,
    from_today: i64,
    all_day: Vec<usize>,
    /// In order of their start, as the spans are.
    parts: Vec<Part>,
}

/// Part of a span, in milliseconds since this day began.
struct Part {
    span: usize,
    from: i64,
    to: i64,
}

impl Day {
    fn of(spans: &[Span], now: Now, from_today: i64) -> Self {
        let from_today = from_today.clamp(-1_000_000, 1_000_000);
        let at_ms = now.midnight(now.day(now.ms) + from_today);
        let mut day = Self {
            at_ms,
            from_today,
            all_day: Vec::new(),
            parts: Vec::new(),
        };
        for (i, span) in spans.iter().enumerate() {
            let from = (span.from - at_ms).max(0);
            let to = (span.to - at_ms).min(DAY);
            let moment = span.from == span.to && from == to && from < DAY;
            if from == 0 && to == DAY {
                day.all_day.push(span.event);
            } else if from < to || moment {
                day.parts.push(Part { span: i, from, to });
            }
        }
        day
    }
}

fn free(blocks: &[Block]) -> Vec<Free> {
    let mut free = Vec::new();
    let mut busy: Option<(i64, f64)> = None;
    for block in blocks {
        if let Some((until, bottom)) = busy
            && until < block.from_ms
            && bottom < block.y
        {
            free.push(Free {
                y: bottom,
                height: block.y - bottom,
                from_ms: until,
                to_ms: block.from_ms,
            });
        }
        let end = (block.to_ms, block.y + block.height);
        busy = Some(busy.map_or(end, |(until, bottom)| (until.max(end.0), bottom.max(end.1))));
    }
    free
}

#[derive(Clone, Copy)]
struct Lane {
    from: usize,
    /// How many lanes it fills.
    across: usize,
    of: usize,
}

/// Puts things that overlap side by side, each as wide as its neighbours allow. They come
/// in order of their tops.
fn lanes(extents: &[(f64, f64)]) -> Vec<Lane> {
    let overlap = |a: (f64, f64), b: (f64, f64)| a.0 + TOUCH < b.1 && b.0 + TOUCH < a.1;
    let mut lanes: Vec<Lane> = Vec::with_capacity(extents.len());
    let mut start = 0;
    while start < extents.len() {
        let mut bottoms: Vec<f64> = Vec::new();
        let mut end = start;
        while end < extents.len()
            && (end == start || bottoms.iter().any(|b| extents[end].0 + TOUCH < *b))
        {
            let (top, bottom) = extents[end];
            let open = bottoms.iter().position(|b| *b <= top + TOUCH);
            let from = open.unwrap_or(bottoms.len());
            if open.is_some() {
                bottoms[from] = bottom;
            } else {
                bottoms.push(bottom);
            }
            lanes.push(Lane {
                from,
                across: 1,
                of: 1,
            });
            end += 1;
        }
        for i in start..end {
            let blocked = (start..end)
                .filter(|j| lanes[*j].from > lanes[i].from && overlap(extents[i], extents[*j]))
                .map(|j| lanes[j].from)
                .min();
            lanes[i].of = bottoms.len();
            lanes[i].across = blocked.unwrap_or(bottoms.len()) - lanes[i].from;
        }
        start = end;
    }
    lanes
}

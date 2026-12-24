//! A metric laid out on its own intervals, such as days or months. Everything else asks
//! this which recordings belong to a window, so there is one answer to that.

use akash_proto::{Metric, Rollup, Unit};

use crate::{
    calendar::Months,
    window::{DAY, HOUR, Now, Window, narrow},
};

/// A recorded value and the interval it counts for. Interval 0 is the newest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Cell {
    pub slot: i64,
    pub at_ms: i64,
    pub value: f64,
}

pub(crate) struct Series<'a> {
    pub metric: &'a Metric,
    /// Oldest first, at most one for each interval.
    pub cells: Vec<Cell>,
    pub now: Now,
    /// The day it is, or the newest recording's day if that is later. A pinned card
    /// can hold fresher numbers than the moment it was made for.
    pub today: i64,
    /// The interval that is going on now.
    pub running: i64,
    /// When interval 0 starts.
    newest_ms: i64,
    /// How long an interval is on average.
    step: i64,
    months: Option<Months>,
}

impl<'a> Series<'a> {
    pub fn new(metric: &'a Metric, now: Now) -> Option<Self> {
        let step = narrow(metric.step_ms.into());
        let mut points: Vec<_> = metric
            .points
            .iter()
            .filter(|p| p.value.is_finite())
            .collect();
        points.sort_by_key(|p| p.at_ms);
        let newest = points.last()?.at_ms;
        if step <= 0 {
            return None;
        }
        let starts = |ms: i64| {
            if step >= DAY {
                now.midnight(day(ms, now))
            } else {
                narrow(ms.into())
            }
        };
        let newest_ms = starts(newest);
        let months = Months::of(step, points.iter().map(|p| day(p.at_ms, now)));
        let step = months.map_or(step, Months::average);
        let mut cells: Vec<Cell> = Vec::with_capacity(points.len());
        for point in points {
            let at_ms = starts(point.at_ms);
            let cell = Cell {
                slot: steps(at_ms - newest_ms, step),
                at_ms,
                value: point.value,
            };
            match cells.last_mut() {
                Some(last) if last.slot == cell.slot => *last = cell,
                _ => cells.push(cell),
            }
        }
        let today = now.day(now.ms).max(now.day(newest_ms));
        let mut series = Self {
            metric,
            cells,
            now,
            today,
            running: 0,
            newest_ms,
            step,
            months,
        };
        series.running = series.during(if step >= DAY {
            now.midnight(today)
        } else {
            narrow(now.ms.into()).max(newest_ms)
        });
        Some(series)
    }

    /// When an interval starts: at its recording if it has one. If not, months start where
    /// the calendar says, and anything else a number of steps from the newest.
    pub fn ms(&self, slot: i64) -> i64 {
        if let Some(cell) = self.at(slot) {
            return cell.at_ms;
        }
        match self.months {
            Some(months) => self.now.midnight(months.start(slot)),
            None => narrow(i128::from(self.newest_ms) + i128::from(slot) * i128::from(self.step)),
        }
    }

    /// The interval a time is in.
    fn during(&self, ms: i64) -> i64 {
        // None starts as much as a step away from where equal ones would.
        let even = (ms - self.newest_ms).div_euclid(self.step);
        let mut near = (even - 1..=even + 1).rev();
        near.find(|slot| self.ms(*slot) <= ms).unwrap_or(even)
    }

    pub fn at(&self, slot: i64) -> Option<&Cell> {
        let i = self.cells.partition_point(|c| c.slot < slot);
        self.cells.get(i).filter(|c| c.slot == slot)
    }

    pub fn between(&self, first: i64, last: i64) -> &[Cell] {
        let from = self.cells.partition_point(|c| c.slot < first);
        let to = self.cells.partition_point(|c| c.slot <= last);
        &self.cells[from..to.max(from)]
    }

    /// A total that is still being added to.
    pub fn unfinished(&self, slot: i64) -> bool {
        slot == self.running && self.metric.rollup == Rollup::Sum
    }

    /// Whether a total can go down again, as money that comes and goes can. If not, an
    /// unfinished one can only end higher than it is.
    pub fn falls(&self) -> bool {
        self.cells.iter().any(|c| c.value < 0.0)
    }

    /// The newest interval that is fair to hold against an earlier one. Sales, minutes
    /// and money add up through the day, so a day that is still going on is left out.
    /// The contract cannot say whether today's average of such a unit is final.
    pub fn newest_settled(&self) -> i64 {
        let adds_up = match self.metric.rollup {
            Rollup::Sum => true,
            Rollup::Last => false,
            Rollup::Mean => !matches!(self.metric.unit, Unit::Percent | Unit::Rating { .. }),
        };
        if adds_up { self.running - 1 } else { i64::MAX }
    }

    /// How long a window has to be to go back to the first recording.
    pub fn days(&self) -> u16 {
        let first = self.cells[0];
        let days = if self.step >= DAY {
            let count = i128::from(self.running - first.slot + 1);
            steps(narrow(count * i128::from(self.step)), DAY)
        } else {
            self.today - self.now.day(first.at_ms) + 1
        };
        days.clamp(1, u16::MAX.into()) as u16
    }

    /// The part of the series a window covers. `None` when nothing was recorded in it.
    pub fn view(&self, window: Window) -> Option<View<'_>> {
        let days = i64::from(window.days.max(1)) * DAY;
        let ended = self.today - i64::from(window.ended_days_ago);
        let last_day = self.now.midnight(ended);
        let length = steps(days, self.step).max(1);
        let back = window.against.map_or(length, |days| {
            steps(i64::from(days) * DAY, self.step).max(1)
        });
        let (first, end) = if self.step >= DAY {
            let end = self.during(last_day);
            (end - length + 1, end)
        } else {
            let until = last_day + DAY;
            (self.during(until - days - 1) + 1, self.during(until - 1))
        };
        let last = end.min(self.running);
        let cells = self.between(first, last);
        (!cells.is_empty()).then_some(View {
            series: self,
            first,
            last,
            end,
            length,
            back,
            cells,
        })
    }
}

/// One window of a series.
pub(crate) struct View<'a> {
    pub series: &'a Series<'a>,
    pub first: i64,
    pub last: i64,
    /// The last interval of the last day. Later than `last` when it is still to come.
    pub end: i64,
    /// Intervals from this window to the same place in the one before it.
    pub length: i64,
    /// Intervals back to the one that each is held against.
    pub back: i64,
    /// Never empty.
    pub cells: &'a [Cell],
}

impl View<'_> {
    /// The first interval there could be a recording for.
    pub fn begins(&self) -> i64 {
        self.first.max(self.series.cells[0].slot)
    }

    /// How many intervals the window covers so far.
    pub fn asked(&self) -> usize {
        (self.last - self.first + 1) as usize
    }

    /// Each value, and whether it is a total that can still grow.
    pub fn values(&self) -> impl Iterator<Item = (f64, bool)> {
        let cells = self.cells.iter();
        cells.map(|c| (c.value, self.series.unfinished(c.slot)))
    }
}

/// The local day a recording counts for. Days are stamped at local midnight or shortly
/// after, and when the clocks have changed since, that reads as 23:00 the evening before,
/// or as 23:30 in a few places. Any later is the end of a day.
fn day(ms: i64, now: Now) -> i64 {
    let before = (23 * HOUR..=24 * HOUR - HOUR / 4).contains(&now.time(ms));
    now.day(ms) + i64::from(before)
}

/// How many steps come closest to a length of time.
pub(crate) fn steps(ms: i64, step: i64) -> i64 {
    let (ms, step) = (i128::from(ms), i128::from(step));
    narrow((2 * ms + step).div_euclid(2 * step))
}

/// One value for several. The answer is always finite.
pub(crate) fn roll(rollup: Rollup, values: impl ExactSizeIterator<Item = f64> + Clone) -> f64 {
    let count = values.len().max(1) as f64;
    let mut sum: f64 = values.clone().sum();
    // Gains and losses that cancel out add up to a speck of dust instead of nothing.
    if sum.abs() <= values.clone().map(|v| v.abs() * 1e-12).sum() {
        sum = 0.0;
    }
    let value = match rollup {
        Rollup::Sum => sum,
        Rollup::Mean if sum.is_finite() => sum / count,
        Rollup::Mean => values.map(|v| v / count).sum(),
        Rollup::Last => values.last().unwrap_or_default(),
    };
    value.clamp(f64::MIN, f64::MAX)
}

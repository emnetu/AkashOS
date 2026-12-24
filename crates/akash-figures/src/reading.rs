use std::fmt;

use akash_proto::{Metric, Rollup, Unit};

use crate::{
    moment::{self, Moment},
    number::Written,
    series::{Cell, Series, View, roll},
    window::{DAY, Window},
};

/// What a metric says over a window. The service writes its sentence from this and
/// the surface draws its card from it, so the two cannot disagree.
#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub value: f64,
    /// "1,284", "$308,160", "7 h 10 min", "4.8/5".
    pub text: Written,
    /// "1.3k", "$308k", "7.2 h", "4.8".
    pub short: Written,
    /// The total can still grow, because today is not over.
    pub unfinished: bool,
    /// Against the same number of days just before the window, or against the days it names, or
    /// why there is nothing fair to say.
    pub change: Result<Change, NoChange>,
    pub goal: Option<Goal>,
    /// The best and the worst day, by whether higher is better. `None` when there is
    /// only one, or they all read the same.
    pub best: Option<Mark>,
    pub worst: Option<Mark>,
    /// A sudden spike or dip, only when it stands well clear of the usual ups and downs.
    pub moment: Option<Moment>,
    /// The first and the last recording in the window.
    pub from_ms: i64,
    pub to_ms: i64,
    /// Days with a recording, out of the days asked for. Weeks or hours when that is how
    /// often the metric is recorded.
    pub recorded: usize,
    pub asked: usize,
    /// How long the days in the value are together, such as "21 days", when some are
    /// missing. "The last 30 days" is only true without this.
    pub over: Option<Written>,
}

impl Reading {
    /// `None` when nothing was recorded in the window.
    pub fn of(metric: &Metric, window: Window) -> Option<Self> {
        let series = Series::new(metric, window.now)?;
        let view = series.view(window)?;
        let unit = &metric.unit;
        let value = roll(metric.rollup, view.cells.iter().map(|c| c.value));
        let mark = |i: usize| Mark {
            at_ms: view.cells[i].at_ms,
            value: view.cells[i].value,
            text: Written::full(view.cells[i].value, unit),
        };
        let (best, worst) = extremes(&series, view.values()).unzip();
        let (recorded, asked) = (view.cells.len(), view.asked());
        let partly = recorded < asked && metric.rollup != Rollup::Last;
        Some(Self {
            value,
            text: Written::full(value, unit),
            short: Written::short(value, unit),
            unfinished: series.unfinished(view.cells[view.cells.len() - 1].slot),
            change: Change::of(&view),
            goal: metric
                .goal
                .filter(|goal| goal.is_finite())
                .map(|goal| Goal::of(&view, value, goal)),
            best: best.map(mark),
            worst: worst.map(mark),
            moment: moment::find(&view).map(|found| Moment::of(&view, found)),
            from_ms: view.cells[0].at_ms,
            to_ms: view.cells[view.cells.len() - 1].at_ms,
            recorded,
            asked,
            over: partly.then(|| covering(&series, view.cells.iter())),
        })
    }
}

/// How long the intervals of some recordings are together.
fn covering<'a>(series: &Series, cells: impl ExactSizeIterator<Item = &'a Cell>) -> Written {
    let step = series.metric.step_ms;
    Written::length(if step < DAY {
        // Hours are not recorded to the second.
        step * cells.len() as i64
    } else {
        cells.map(|c| series.ms(c.slot + 1) - c.at_ms).sum()
    })
}

/// One day worth pointing at.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub at_ms: i64,
    pub value: f64,
    pub text: Written,
}

/// Where the best and the worst of some values are, if they can be told apart in writing.
/// Each comes with whether it is a total that is short of days. It may already be the
/// highest if it can only grow, but it cannot be called the lowest.
pub(crate) fn extremes(
    series: &Series,
    values: impl Iterator<Item = (f64, bool)>,
) -> Option<(usize, usize)> {
    let falls = series.falls();
    let mut high: Option<(usize, f64)> = None;
    let mut low: Option<(usize, f64)> = None;
    for (i, (value, short)) in values.enumerate() {
        if !(short && falls) && high.is_none_or(|(_, most)| value >= most) {
            high = Some((i, value));
        }
        if !short && low.is_none_or(|(_, least)| value <= least) {
            low = Some((i, value));
        }
    }
    let ((high, most), (low, least)) = (high?, low?);
    let text = |value: f64| Written::full(value, &series.metric.unit);
    (text(least) != text(most)).then_some(if series.metric.higher_is_better {
        (high, low)
    } else {
        (low, high)
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    /// Any difference is too small to show.
    Level,
}

/// Two like-for-like values. `to_string` gives "up 12%", "down 25 min" or "level".
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    /// The part of this window that was compared, and the same part of the one before.
    /// A day that is not over is left out of both, so `now` can differ from the reading.
    pub now: f64,
    pub before: f64,
    /// How many days were compared.
    pub days: usize,
    /// How long that is, such as "6 days", when it is not all of the window: today is
    /// not over, or days are missing. The value beside it can cover more, so say this
    /// with the change.
    pub over: Option<Written>,
    /// Today's recording was set aside until the day ends. This also happens for
    /// some averages, even though only a total is marked as unfinished.
    pub skips_today: bool,
    pub direction: Direction,
    /// Whether it is good news. `None` when level.
    pub better: Option<bool>,
    /// The size alone: "12%", "25 min", "0.4 points".
    pub text: Written,
}

impl fmt::Display for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.direction {
            Direction::Up => write!(f, "up {}", self.text),
            Direction::Down => write!(f, "down {}", self.text),
            Direction::Level => f.write_str("level"),
        }
    }
}

/// Why there is no fair comparison.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoChange {
    /// The history does not cover the period before.
    TooShort,
    /// Today is all there is to compare, and it is not over.
    TooEarly,
    /// Too many days are missing on one side.
    Gaps,
}

impl fmt::Display for NoChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooShort => "Not enough history to compare",
            Self::TooEarly => "Too early to compare",
            Self::Gaps => "Too many gaps to compare",
        })
    }
}

impl Change {
    fn of(view: &View) -> Result<Self, NoChange> {
        let series = view.series;
        let metric = series.metric;
        let oldest = series.cells[0].slot;
        let last = view.last.min(series.newest_settled());
        if last < view.first {
            return Err(NoChange::TooEarly);
        }
        let asked = view.asked();
        let (now, before, days, over) = if metric.rollup == Rollup::Last {
            let newest = view.cells[view.cells.len() - 1];
            let then = newest.slot - view.length;
            if oldest > then {
                return Err(NoChange::TooShort);
            }
            let before = series.between(view.first - view.length, then).last();
            let before = before.ok_or(NoChange::Gaps)?;
            (newest.value, before.value, asked, None)
        } else {
            if oldest > view.first - view.back {
                return Err(NoChange::TooShort);
            }
            let earlier = |c: &Cell| {
                let then = c.slot - view.back;
                (then < view.first).then(|| series.at(then)).flatten()
            };
            let pairs: Vec<(&Cell, &Cell)> = series
                .between(view.first, last)
                .iter()
                .filter_map(|c| Some((c, earlier(c)?)))
                .collect();
            let possible = (last - view.first + 1).min(view.back);
            if (pairs.len() as i64) * 4 < possible * 3 {
                return Err(NoChange::Gaps);
            }
            (
                roll(metric.rollup, pairs.iter().map(|(now, _)| now.value)),
                roll(metric.rollup, pairs.iter().map(|(_, before)| before.value)),
                pairs.len(),
                (pairs.len() < asked).then(|| covering(series, pairs.iter().map(|(now, _)| *now))),
            )
        };
        let text = size(now, before, &metric.unit);
        let direction = match &text {
            None => Direction::Level,
            Some(_) if now > before => Direction::Up,
            Some(_) => Direction::Down,
        };
        Ok(Self {
            now,
            before,
            days,
            over,
            skips_today: metric.step_ms == DAY && last < view.last,
            direction,
            better: (direction != Direction::Level)
                .then_some((direction == Direction::Up) == metric.higher_is_better),
            text: text.unwrap_or_else(|| Written::full(0.0, &metric.unit)),
        })
    }
}

/// How to say the size of a change. Percent of a percentage is ambiguous, and a share
/// of nothing or of a handful says little, so those are given as plain differences.
fn size(now: f64, before: f64, unit: &Unit) -> Option<Written> {
    let share = now / before - 1.0;
    let enough = match unit {
        Unit::Count => before >= 10.0,
        Unit::Currency { .. } => before > 0.0,
        _ => false,
    };
    let difference = Written::between(now, before, unit)?;
    if enough && share.abs() < 10.0 {
        Written::percent(share)
    } else {
        Some(difference)
    }
}

/// A value against its target.
#[derive(Debug, Clone, PartialEq)]
pub struct Goal {
    /// A goal is for one recording, such as hours of sleep a night. For a total it is
    /// multiplied by the days that were recorded, so that both sides cover the same time.
    pub target: f64,
    pub text: Written,
    /// Judged on the exact numbers, also when the value and the target read the same.
    pub met: bool,
    /// How far the value is from the target, on either side, however little that is.
    /// `None` when it is right on it.
    pub apart: Option<Written>,
    /// Days that met the goal, out of those whose result is known. 0 out of 0 when there is
    /// only today and that can still change.
    pub days_met: usize,
    pub days: usize,
    value: f64,
}

/// Whether two numbers are equal. Ten times 0.1 is a hair less than 1.
fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= a.abs().max(b.abs()) * 1e-12
}

/// Whether a value is on the right side of a target, or right on it.
pub(crate) fn reaches(metric: &Metric, value: f64, target: f64) -> bool {
    same(value, target) || (value > target) == metric.higher_is_better
}

/// Days that pass a test, out of those whose result is known. A day that is not over is
/// one of them once more of it cannot change the outcome.
fn count(view: &View, rising: bool, passes: impl Fn(f64) -> bool) -> (usize, usize) {
    let settled = |passed: bool| passed == rising && !view.series.falls();
    let known: Vec<bool> = view
        .values()
        .map(|(value, unfinished)| (passes(value), unfinished))
        .filter(|(passed, unfinished)| !unfinished || settled(*passed))
        .map(|(passed, _)| passed)
        .collect();
    (known.iter().filter(|passed| **passed).count(), known.len())
}

/// How many days were on one side of a line, as in "12 of 30 nights were above 7 h". One
/// that is right on it is on neither. Counted in the same way as the days of a [`Goal`].
#[derive(Debug, Clone, PartialEq)]
pub struct Tally {
    pub days: usize,
    /// Days whose result is known. Today can be left out until it is over.
    pub out_of: usize,
    /// "7 h".
    pub line: Written,
}

impl Tally {
    /// `None` when there is no day to count.
    pub fn above(metric: &Metric, window: Window, line: f64) -> Option<Self> {
        Self::of(metric, window, line, true)
    }

    /// `None` when there is no day to count.
    pub fn below(metric: &Metric, window: Window, line: f64) -> Option<Self> {
        Self::of(metric, window, line, false)
    }

    fn of(metric: &Metric, window: Window, line: f64, above: bool) -> Option<Self> {
        let series = Series::new(metric, window.now)?;
        let view = series.view(window).filter(|_| line.is_finite())?;
        let (days, out_of) = count(&view, above, |value| {
            !same(value, line) && (value > line) == above
        });
        (out_of > 0).then(|| Self {
            days,
            out_of,
            line: Written::full(line, &metric.unit),
        })
    }
}

/// Lengths along a goal's track.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Track {
    pub value: f64,
    pub target: f64,
}

impl Goal {
    fn of(view: &View, value: f64, goal: f64) -> Self {
        let metric = view.series.metric;
        let target = if metric.rollup == Rollup::Sum {
            (goal * view.cells.len() as f64).clamp(f64::MIN, f64::MAX)
        } else {
            goal
        };
        let reaches = |value: f64, target: f64| reaches(metric, value, target);
        let (days_met, days) = count(view, metric.higher_is_better, |v| reaches(v, goal));
        Self {
            target,
            text: Written::full(target, &metric.unit),
            met: reaches(value, target),
            apart: (!same(value, target)).then(|| Written::apart(value, target, &metric.unit)),
            days_met,
            days,
            value,
        }
    }

    /// How far along a track of this length to fill, and where the target sits on it.
    /// Past the target the whole track is filled and the target moves inwards.
    pub fn track(&self, length: f64) -> Track {
        let most = self.value.max(self.target).max(0.0);
        let along = |value: f64| {
            if most > 0.0 {
                value.max(0.0) / most * length
            } else {
                0.0
            }
        };
        Track {
            value: along(self.value),
            target: along(self.target),
        }
    }
}

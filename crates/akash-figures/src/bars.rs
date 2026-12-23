use akash_proto::{Metric, Rollup};

use crate::{
    across::{Across, TimeTick, some},
    frame::{Frame, Path, UNIT_BOX},
    line::nearest,
    moment::{self, MomentKind},
    number::Written,
    reading::{extremes, reaches},
    scale::{Scale, Tick},
    series::{Cell, Series, roll, steps},
    window::{DAY, HOUR, Window},
};

/// One bar, and the days it stands for.
#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    /// 0 when the value is. Otherwise at least a pixel, so that it can be seen.
    pub height: f64,
    /// Its first and its last day with a recording. The same for a bar of one day.
    pub from_ms: i64,
    pub to_ms: i64,
    pub value: f64,
    pub text: Written,
    /// A total that can still grow, because today is not over.
    pub unfinished: bool,
    /// Some of its days have no recording, or lie before the window. A total is lower
    /// for it than the bars around it.
    pub partial: bool,
    /// Whether it reaches the goal, judged on the exact numbers. A total that should stay
    /// low has not done so before all of its days are in.
    pub met: bool,
}

/// A metric over a window as bars, which always start from zero.
#[derive(Debug, Clone, PartialEq)]
pub struct Bars {
    /// Oldest first and never empty. There is none for a day without a recording. For
    /// arrow keys, move an index into this by one.
    pub bars: Vec<Bar>,
    /// How long one bar is: a day, or a week or more where days would be too thin. Say so
    /// when it is not a day. [`Written::length`] gives "7 days".
    pub each_ms: i64,
    /// Where zero is.
    pub baseline: f64,
    pub scale: Scale,
    /// How high the goal is, for as many days as a bar has. A total that is `unfinished` or
    /// `partial` covers less time, so being below it says nothing yet.
    pub goal: Option<f64>,
    /// What that line stands for. A [`Goal`](crate::Goal) is for the whole window instead, so
    /// for a total its text is another number.
    pub aim: Option<Written>,
    /// Which bars to point at. With a bar for each day they are the days a
    /// [`Reading`](crate::Reading) names. With longer ones they are the best and the worst
    /// bar, and the one its moment is in if that bar shows it.
    pub best: Option<usize>,
    pub worst: Option<usize>,
    pub moment: Option<usize>,
    across: Across,
}

/// What a bar can cover when there is no room for one for each recording.
const LENGTHS: [i64; 12] = [
    HOUR,
    2 * HOUR,
    3 * HOUR,
    6 * HOUR,
    12 * HOUR,
    DAY,
    7 * DAY,
    14 * DAY,
    28 * DAY,
    91 * DAY,
    182 * DAY,
    364 * DAY,
];

impl Bars {
    /// `gap` is the space between two bars, which are at least twice as wide as that.
    /// `None` when nothing was recorded in the window.
    pub fn of(metric: &Metric, window: Window, frame: Frame, gap: f64) -> Option<Self> {
        let series = Series::new(metric, window.now)?;
        let view = series.view(window)?;
        let frame = frame.usable();
        let gap = if gap.is_finite() { gap.max(0.0) } else { 0.0 };

        // Which bar a recording is in, counted back from the end of the window, so that
        // only the oldest bar can be cut short.
        let bar = |slot: i64, each: i64| (slot - view.end - 1).div_euclid(each);
        let count = |each: i64| bar(view.last, each) - bar(view.begins(), each) + 1;
        let roomy = |each: i64| {
            let width = (frame.width + gap) / count(each) as f64 - gap;
            width >= 2.0 * gap && (width >= 2.0 || frame.width < UNIT_BOX)
        };
        let step = metric.step_ms;
        let mut each = 1;
        for length in LENGTHS {
            if !roomy(each) {
                each = each.max(steps(length, step));
            }
        }

        let count = count(each);
        let gap = gap.min(frame.width / (2 * count - 1) as f64);
        let pitch = (frame.width + gap) / count as f64;
        // One or two that fill the frame would look like blocks.
        let width = (pitch - gap).min(frame.width / 5.0);
        let first = bar(view.begins(), each);
        let middle = |slot: i64| {
            let place = (bar(slot, each) - first) as f64 + 0.5;
            frame.left - gap / 2.0 + pitch * place
        };

        let groups: Vec<&[Cell]> = view
            .cells
            .chunk_by(|a, b| bar(a.slot, each) == bar(b.slot, each))
            .collect();
        let values: Vec<f64> = groups
            .iter()
            .map(|days| roll(metric.rollup, days.iter().map(|c| c.value)))
            .collect();
        let total = metric.rollup == Rollup::Sum;
        let goal = metric.goal.filter(|goal| goal.is_finite()).map(|goal| {
            let times = if total { each as f64 } else { 1.0 };
            (goal * times).clamp(f64::MIN, f64::MAX)
        });
        let scale = Scale::fit(metric, values.iter().copied(), goal, true, frame);
        let baseline = scale.baseline();
        let pixel = if frame.height < UNIT_BOX {
            frame.height / 200.0
        } else {
            1.0
        };
        let bars: Vec<Bar> = groups
            .iter()
            .zip(values)
            .map(|(days, value)| {
                let (oldest, newest) = (days[0], days[days.len() - 1]);
                let room = if value < 0.0 {
                    frame.bottom() - baseline
                } else {
                    baseline - frame.top
                };
                let height = if value == 0.0 {
                    0.0
                } else {
                    (scale.y(value) - baseline).abs().max(pixel.min(room))
                };
                let unfinished = series.unfinished(newest.slot);
                let partial = (days.len() as i64) < each;
                let grows = metric.higher_is_better && !series.falls();
                let settled = grows || !total || !(unfinished || partial);
                Bar {
                    x: middle(oldest.slot) - width / 2.0,
                    y: if value < 0.0 {
                        baseline
                    } else {
                        baseline - height
                    },
                    width,
                    height,
                    from_ms: oldest.at_ms,
                    to_ms: newest.at_ms,
                    value,
                    text: Written::full(value, &metric.unit),
                    unfinished,
                    partial,
                    met: goal.is_some_and(|goal| settled && reaches(metric, value, goal)),
                }
            })
            .collect();
        let short = |bar: &Bar| total && (bar.unfinished || bar.partial);
        let (best, worst) = extremes(&series, bars.iter().map(|b| (b.value, short(b)))).unzip();
        let moment = moment::find(&view).and_then(|found| {
            let slot = view.cells[found.at].slot;
            let at = groups.partition_point(|days| days[0].slot <= slot) - 1;
            // Two bad days can drown in a good week.
            let shows = || {
                let beside = [at.wrapping_sub(1), at + 1].into_iter();
                let mut beside = beside
                    .filter_map(|i| bars.get(i))
                    .filter(|b| !short(b))
                    .peekable();
                let value = bars[at].value;
                beside.peek().is_some()
                    && match found.kind {
                        MomentKind::Spike => beside.all(|b| b.value < value),
                        MomentKind::Dip => !short(&bars[at]) && beside.all(|b| b.value > value),
                    }
            };
            (each == 1 || shows()).then_some(at)
        });
        let (from, to) = (middle(view.begins()), middle(view.last));
        Some(Self {
            bars,
            each_ms: each * step,
            baseline,
            goal: goal.map(|goal| scale.y(goal)),
            aim: goal.map(|goal| Written::full(goal, &metric.unit)),
            scale,
            best,
            worst,
            moment,
            across: Across {
                from_ms: series.ms(view.begins()),
                to_ms: series.ms(view.last),
                step_ms: step,
                now: window.now,
                frame: Frame {
                    left: from,
                    width: to - from,
                    ..frame
                },
            },
        })
    }

    /// The bar closest to a pointer, as an index into `bars`.
    pub fn nearest(&self, x: f64) -> usize {
        nearest(&self.bars, x, Bar::middle)
    }

    /// Up to `most` round values to name beside the chart, lowest first.
    pub fn ticks(&self, most: usize) -> Vec<Tick> {
        self.scale.ticks(most)
    }

    /// Up to `most` days to name, earliest first, each under the middle of its bar. For
    /// bars longer than a day it is the first day of one.
    pub fn days(&self, most: usize) -> Vec<TimeTick> {
        let time = |bar: &Bar| TimeTick {
            x: bar.middle(),
            at_ms: bar.from_ms,
        };
        let bars: Vec<_> = self.bars.iter().map(time).collect();
        if self.each_ms > self.across.step_ms.min(DAY) {
            some(&bars, most)
        } else {
            self.across.named(most, &bars)
        }
    }
}

impl Bar {
    /// Its outline as a path, with the two corners away from zero rounded.
    pub fn path(&self, radius: f64) -> String {
        let r = radius.max(0.0).min(self.width / 2.0).min(self.height);
        let (left, right) = (self.x, self.x + self.width);
        let (top, bottom) = (self.y, self.y + self.height);
        let (zero, end, turn, clockwise) = if self.value < 0.0 {
            (top, bottom, bottom - r, 0.0)
        } else {
            (bottom, top, top + r, 1.0)
        };
        let mut path = Path::new(Frame::new(self.width, self.height));
        path.add('M', &[left, zero]);
        path.add('V', &[turn]);
        path.add('A', &[r, r, 0.0, 0.0, clockwise, left + r, end]);
        path.add('H', &[right - r]);
        path.add('A', &[r, r, 0.0, 0.0, clockwise, right, turn]);
        path.add('V', &[zero]);
        path.add('Z', &[]);
        path.text
    }

    fn middle(&self) -> f64 {
        self.x + self.width / 2.0
    }
}

use akash_proto::Metric;

use crate::{
    across::{Across, TimeTick},
    curve::{curve, thin},
    frame::{Frame, Path},
    moment,
    number::Written,
    reading::extremes,
    scale::{Scale, Tick},
    series::{Series, View},
    window::Window,
};

/// One recording and where it is drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
    /// The start of the day it counts for.
    pub at_ms: i64,
    pub value: f64,
    pub text: Written,
    /// A total that can still grow, because today is not over.
    pub unfinished: bool,
}

/// A metric over a window as one smooth curve, which passes through every value and
/// never beyond one.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// Every recording in the window, oldest first and never empty. For arrow keys, move
    /// an index into this by one.
    pub spots: Vec<Spot>,
    /// The curve. Give it round caps, so that a day on its own shows as a dot.
    pub path: String,
    /// Across days with no recording. Dash it or leave it out. Often empty.
    pub gaps: String,
    /// On to a total that can still grow. Dash it. Often empty.
    pub tail: String,
    /// `path` closed down to `baseline`, to fill.
    pub area: String,
    /// Where zero is, or the edge nearest to it when zero is out of sight.
    pub baseline: f64,
    pub scale: Scale,
    /// How high the goal is.
    pub goal: Option<f64>,
    /// Which spots to point at. They are the days a [`Reading`](crate::Reading) names.
    pub best: Option<usize>,
    pub worst: Option<usize>,
    pub moment: Option<usize>,
    across: Across,
}

impl Line {
    /// `None` when nothing was recorded in the window.
    pub fn of(metric: &Metric, window: Window, frame: Frame) -> Option<Self> {
        let series = Series::new(metric, window.now)?;
        let view = series.view(window)?;
        let across = Across {
            from_ms: series.ms(view.begins()),
            to_ms: series.ms(view.last),
            step_ms: metric.step_ms,
            now: window.now,
            frame: frame.usable(),
        };
        Some(Self::draw(&view, across))
    }

    pub(crate) fn draw(view: &View, across: Across) -> Self {
        let series = view.series;
        let metric = series.metric;
        let goal = metric.goal.filter(|goal| goal.is_finite());
        let values = view.cells.iter().map(|c| c.value);
        let scale = Scale::fit(metric, values, goal, false, across.frame);
        let spots: Vec<Spot> = view
            .cells
            .iter()
            .map(|c| Spot {
                x: across.x(series.ms(c.slot)),
                y: scale.y(c.value),
                at_ms: c.at_ms,
                value: c.value,
                text: Written::full(c.value, &metric.unit),
                unfinished: series.unfinished(c.slot),
            })
            .collect();
        let (best, worst) = extremes(view).unzip();
        let moment = moment::find(view).map(|found| found.at);
        let marked = [best, worst, moment];

        // Stretches with no day missing, as ranges of spots.
        let mut runs = Vec::new();
        for run in view.cells.chunk_by(|a, b| b.slot - a.slot == 1) {
            let from = runs.last().map_or(0, |r: &std::ops::Range<usize>| r.end);
            runs.push(from..from + run.len());
        }
        let mut shape = Shape::new(across.frame, scale.baseline());
        shape.trace(&spots, &keep(&spots, &runs, across.frame.width, &marked));
        Self {
            path: shape.path.text,
            gaps: shape.gaps.text,
            tail: shape.tail.text,
            area: shape.area.text,
            baseline: shape.baseline,
            goal: goal.map(|goal| scale.y(goal)),
            scale,
            spots,
            best,
            worst,
            moment,
            across,
        }
    }

    /// The spot closest to a pointer, as an index into `spots`.
    pub fn nearest(&self, x: f64) -> usize {
        nearest(&self.spots, x, |spot| spot.x)
    }

    /// Up to `most` round values to name beside the chart, lowest first.
    pub fn ticks(&self, most: usize) -> Vec<Tick> {
        self.scale.ticks(most)
    }

    /// Up to `most` days to name under the chart, earliest first.
    pub fn days(&self, most: usize) -> Vec<TimeTick> {
        let ticks = self.across.ticks(most).into_iter();
        ticks
            .map(|at_ms| TimeTick {
                x: self.across.x(at_ms),
                at_ms,
            })
            .collect()
    }
}

/// Which of some things, in order from left to right, has its centre closest to `x`.
pub(crate) fn nearest<T>(things: &[T], x: f64, centre: impl Fn(&T) -> f64) -> usize {
    let after = things.partition_point(|thing| centre(thing) < x);
    if after == 0 {
        0
    } else if after == things.len() || x - centre(&things[after - 1]) < centre(&things[after]) - x {
        after - 1
    } else {
        after
    }
}

/// A spot the curve passes through, and the run it belongs to.
struct Kept {
    spot: usize,
    run: usize,
}

/// Every spot while they are at least two pixels apart. In a narrower frame the ones
/// that keep its shape, always with the marked ones.
fn keep(
    spots: &[Spot],
    runs: &[std::ops::Range<usize>],
    width: f64,
    marked: &[Option<usize>],
) -> Vec<Kept> {
    // Anything this narrow is a unit box to be stretched, not a size in pixels.
    let room = if width < 16.0 { f64::MAX } else { width / 2.0 };
    let mut kept = Vec::with_capacity(spots.len());
    for (run, range) in runs.iter().enumerate() {
        let points: Vec<_> = spots[range.clone()].iter().map(|s| (s.x, s.y)).collect();
        let share = room * points.len() as f64 / spots.len() as f64;
        let mut some = thin(&points, share.ceil() as usize);
        some.extend(
            marked
                .iter()
                .flatten()
                .filter(|spot| range.contains(spot))
                .map(|spot| spot - range.start),
        );
        some.sort_unstable();
        some.dedup();
        kept.extend(some.into_iter().map(|i| Kept {
            spot: range.start + i,
            run,
        }));
    }
    kept
}

struct Shape {
    path: Path,
    gaps: Path,
    tail: Path,
    area: Path,
    baseline: f64,
}

impl Shape {
    fn new(frame: Frame, baseline: f64) -> Self {
        Self {
            path: Path::new(frame),
            gaps: Path::new(frame),
            tail: Path::new(frame),
            area: Path::new(frame),
            baseline,
        }
    }

    fn trace(&mut self, spots: &[Spot], kept: &[Kept]) {
        let points: Vec<_> = kept
            .iter()
            .map(|k| (spots[k.spot].x, spots[k.spot].y))
            .collect();
        let pieces = curve(&points);
        let unfinished = |i: usize| spots[kept[i].spot].unfinished;
        let solid =
            |i: usize| i < pieces.len() && kept[i].run == kept[i + 1].run && !unfinished(i + 1);
        for (i, (x, y)) in points.into_iter().enumerate() {
            let joined = i > 0 && solid(i - 1);
            if solid(i) {
                if !joined {
                    self.path.add('M', &[x, y]);
                    self.area.add('M', &[x, self.baseline]);
                    self.area.add('V', &[y]);
                }
                self.path.add('C', &pieces[i]);
                self.area.add('C', &pieces[i]);
                continue;
            }
            if joined {
                self.area.add('V', &[self.baseline]);
                self.area.add('Z', &[]);
            } else if !unfinished(i) || i == 0 {
                let dot = if unfinished(i) {
                    &mut self.tail
                } else {
                    &mut self.path
                };
                dot.add('M', &[x, y]);
                dot.add('h', &[0.0]);
            }
            if let Some(piece) = pieces.get(i) {
                let bridge = if unfinished(i + 1) {
                    &mut self.tail
                } else {
                    &mut self.gaps
                };
                bridge.add('M', &[x, y]);
                bridge.add('C', piece);
            }
        }
    }
}

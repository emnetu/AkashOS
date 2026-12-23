use akash_proto::Metric;

use crate::{
    across::{Across, TimeTick},
    frame::Frame,
    line::{Line, nearest},
    series::{Series, View},
    window::{DAY, Window},
};

/// Several metrics over the same window, a chart for each. A day is in the same place in
/// all of them. Each has its own scale, since preorders and dollars share none.
#[derive(Debug, Clone, PartialEq)]
pub struct Compare {
    /// One for each metric, in the order given. `None` when nothing was recorded.
    pub lines: Vec<Option<Line>>,
    /// Every day with a recording in any of them, oldest first and never empty. For arrow
    /// keys, move an index into this by one.
    pub stops: Vec<Stop>,
    across: Across,
}

/// One day, in all the charts at once.
#[derive(Debug, Clone, PartialEq)]
pub struct Stop {
    pub x: f64,
    pub at_ms: i64,
    /// For each line, which of its spots. `None` when it has none for this day. A metric
    /// recorded once a week has the same one for seven days.
    pub spots: Vec<Option<usize>>,
}

impl Compare {
    /// `frame` is where one chart goes. They all get the same, so put each in its own
    /// `<svg>` or `<g>`. `None` when nothing was recorded in any of them.
    pub fn of(metrics: &[&Metric], window: Window, frame: Frame) -> Option<Self> {
        let series: Vec<Option<Series>> = metrics
            .iter()
            .map(|metric| Series::new(metric, window.now))
            .collect();
        let views: Vec<Option<View>> = series
            .iter()
            .map(|series| series.as_ref()?.view(window))
            .collect();
        let shown = || views.iter().flatten();
        let across = Across {
            from_ms: shown().map(|v| v.series.ms(v.begins())).min()?,
            to_ms: shown().map(|v| v.series.ms(v.last)).max()?,
            step_ms: shown().map(|v| v.series.metric.step_ms).min()?,
            now: window.now,
            frame: frame.usable(),
        };
        // Days all begin at midnight, but hours from two services rarely at the same
        // second. A recording up to half a step earlier shares the stop of the later one.
        let close = across.step_ms.min(DAY) / 2;
        let mut times: Vec<i64> = shown().flat_map(|v| v.cells).map(|c| c.at_ms).collect();
        times.sort_unstable_by(|a, b| b.cmp(a));
        times.dedup_by(|earlier, kept| *kept - *earlier <= close);
        times.reverse();
        let stop = |at_ms: i64| {
            let spot = |view: &Option<View>| {
                let view = view.as_ref()?;
                let begun = view.cells.partition_point(|c| c.at_ms <= at_ms);
                let i = begun.checked_sub(1)?;
                (at_ms < view.series.ms(view.cells[i].slot + 1)).then_some(i)
            };
            Stop {
                x: across.x(at_ms),
                at_ms,
                spots: views.iter().map(spot).collect(),
            }
        };
        let draw = |view: &Option<View>| Some(Line::draw(view.as_ref()?, across));
        Some(Self {
            lines: views.iter().map(draw).collect(),
            stops: times.into_iter().map(stop).collect(),
            across,
        })
    }

    /// The stop closest to a pointer in any of the charts, as an index into `stops`.
    pub fn nearest(&self, x: f64) -> usize {
        nearest(&self.stops, x, |stop| stop.x)
    }

    /// Up to `most` days to name, earliest first. Once is enough for all the charts.
    pub fn days(&self, most: usize) -> Vec<TimeTick> {
        let time = |stop: &Stop| TimeTick {
            x: stop.x,
            at_ms: stop.at_ms,
        };
        let stops: Vec<_> = self.stops.iter().map(time).collect();
        self.across.named(most, &stops)
    }
}

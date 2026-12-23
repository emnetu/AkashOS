use akash_proto::Metric;

use crate::{
    across::{Across, TimeTick},
    frame::Frame,
    line::{Line, nearest},
    series::{Series, View},
    window::Window,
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
        let finest = shown().map(|v| v.series).min_by_key(|s| s.metric.step_ms)?;
        let across = Across {
            from_ms: shown().map(|v| v.series.ms(v.begins())).min()?,
            to_ms: shown().map(|v| v.series.ms(v.last)).max()?,
            step_ms: finest.metric.step_ms,
            now: window.now,
            frame: frame.usable(),
        };
        let mut slots: Vec<i64> = shown()
            .flat_map(|v| v.cells.iter().map(|c| finest.from(v.series.ms(c.slot))))
            .collect();
        slots.sort_unstable();
        slots.dedup();
        let stop = |slot: i64| {
            let ms = finest.ms(slot).min(across.to_ms);
            let spot = |view: &Option<View>| {
                let view = view.as_ref()?;
                let slot = view.series.during(ms);
                view.cells.binary_search_by_key(&slot, |c| c.slot).ok()
            };
            Stop {
                x: across.x(ms),
                at_ms: finest.at(slot).map_or(ms, |c| c.at_ms),
                spots: views.iter().map(spot).collect(),
            }
        };
        let draw = |view: &Option<View>| Some(Line::draw(view.as_ref()?, across));
        Some(Self {
            lines: views.iter().map(draw).collect(),
            stops: slots.into_iter().map(stop).collect(),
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

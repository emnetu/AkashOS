use akash_proto::{Card, Metric};

use crate::series::Series;

pub(crate) const HOUR: i64 = 3_600_000;
pub(crate) const DAY: i64 = 24 * HOUR;

/// The moment something is drawn for, on the person's own clock.
///
/// For metrics and charts pass `view.created_ms`, not a ticking clock. The service
/// wrote its sentence for that moment, and both have to look at the same days. An
/// agenda is about the present, so for that pass a clock that ticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Now {
    pub ms: i64,
    /// Minutes to add to UTC to get local time.
    pub offset_min: i32,
}

impl Now {
    fn local(self, ms: i64) -> i128 {
        i128::from(ms) + i128::from(self.offset_min) * 60_000
    }

    /// Days since 1 January 1970 on the person's calendar.
    pub(crate) fn day(self, ms: i64) -> i64 {
        narrow(self.local(ms).div_euclid(i128::from(DAY)))
    }

    /// Milliseconds since that day began.
    pub(crate) fn time(self, ms: i64) -> i64 {
        narrow(self.local(ms).rem_euclid(i128::from(DAY)))
    }

    pub(crate) fn midnight(self, day: i64) -> i64 {
        narrow(i128::from(day) * i128::from(DAY) - i128::from(self.offset_min) * 60_000)
    }
}

/// Keeps odd input far from the edge, so later sums cannot overflow.
pub(crate) fn narrow(n: i128) -> i64 {
    n.clamp(-(1 << 60), 1 << 60) as i64
}

/// The days a metric or chart covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub days: u16,
    /// 0 when the window ends today, 1 when it ended yesterday.
    pub ended_days_ago: u16,
    /// How many days earlier the days are that a change is measured against. Without it, they
    /// are the ones just before the window.
    pub against: Option<u16>,
    pub now: Now,
}

impl Window {
    /// What a card asks for: 30 days unless it says otherwise.
    pub fn of(card: &Card, now: Now) -> Self {
        Self {
            against: card.window_against,
            ..Self::last(card.window_days.unwrap_or(30), now)
                .ending(card.window_ended_days_ago.unwrap_or(0))
        }
    }

    /// The last `days` days, today included.
    pub fn last(days: u16, now: Now) -> Self {
        Self {
            days: days.max(1),
            ended_days_ago: 0,
            against: None,
            now,
        }
    }

    /// Every day since the first recording, also those that were missed.
    pub fn all(metric: &Metric, now: Now) -> Self {
        Self::last(Series::new(metric, now).map_or(1, |s| s.days()), now)
    }

    /// The same number of days, ending earlier. `Window::last(7, now).ending(7)` is
    /// the week before this one.
    pub fn ending(self, days_ago: u16) -> Self {
        Self {
            ended_days_ago: days_ago,
            ..self
        }
    }

    /// Measured against the same days that much earlier. For 1 to 23 December, 30 makes that 1
    /// to 23 November. A day that would fall into the window itself has none to be held against:
    /// December is one day longer than November.
    pub fn against(self, days_earlier: u16) -> Self {
        Self {
            against: Some(days_earlier.max(1)),
            ..self
        }
    }
}

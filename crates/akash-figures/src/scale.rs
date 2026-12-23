use akash_proto::{Metric, Rollup, Unit};

use crate::{
    frame::Frame,
    number::{Written, ten},
};

/// Where values sit between the bottom and the top of a frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Scale {
    /// The value at the bottom of the frame, and the one at the top.
    pub low: f64,
    pub high: f64,
    frame: Frame,
    unit: Unit,
    whole: bool,
    zeros: bool,
}

/// A round value to label.
#[derive(Debug, Clone, PartialEq)]
pub struct Tick {
    pub y: f64,
    pub value: f64,
    /// Short, with the same number of decimals on every tick.
    pub text: Written,
}

impl Scale {
    /// Fits the values, and the goal if there is one, so that nothing is cut off.
    pub(crate) fn fit(
        metric: &Metric,
        values: impl Iterator<Item = f64> + Clone,
        goal: Option<f64>,
        from_zero: bool,
        frame: Frame,
    ) -> Self {
        let whole = metric.unit == Unit::Count && values.clone().all(|v| v.fract() == 0.0);
        let (mut low, mut high) = values
            .chain(goal)
            .fold((f64::MAX, f64::MIN), |(low, high), v| {
                (low.min(v), high.max(v))
            });
        let zeros = low == 0.0 && high == 0.0;
        let floor = if low >= 0.0 { 0.0 } else { f64::MIN };
        let ceiling = match metric.unit {
            Unit::Percent if high <= 100.0 => 100.0,
            Unit::Rating { out_of } if high <= f64::from(out_of) => f64::from(out_of),
            _ => f64::MAX,
        };
        // Without zero in sight a total looks far more dramatic than it was. A level that
        // never comes near zero would be a flat line with it.
        let grounded = from_zero || metric.rollup == Rollup::Sum;
        if low > 0.0 && (grounded || low <= high / 3.0) {
            low = 0.0;
        }
        if high < 0.0 && (grounded || high >= low / 3.0) {
            high = 0.0;
        }
        if zeros {
            high = 1.0;
        }
        // The lowest day must not sit on the floor, where it would pass for zero.
        let room = (high - low) * 0.1;
        if low > 0.0 {
            low = (low - room).max(0.0);
        }
        if high < 0.0 {
            high = (high + room).min(0.0);
        }
        // An almost steady series should look almost steady.
        let least = match metric.unit {
            Unit::Rating { .. } => 1.0,
            _ => low.abs().max(high.abs()) * 0.1,
        };
        let short = least - (high - low);
        if short > 0.0 {
            low -= short / 2.0;
            high += short / 2.0;
            if low < floor {
                (low, high) = (floor, high + (floor - low));
            }
            if high > ceiling {
                (low, high) = (low - (high - ceiling), ceiling);
            }
        }
        Self {
            low: low.max(f64::MIN),
            high: high.min(f64::MAX),
            frame,
            unit: metric.unit.clone(),
            whole,
            zeros,
        }
    }

    pub fn y(&self, value: f64) -> f64 {
        // Halves, because the distance between two huge values can overflow.
        let low = self.low / 2.0;
        let span = self.high / 2.0 - low;
        let share = if span > 0.0 {
            (value / 2.0 - low) / span
        } else {
            0.5
        };
        self.frame.bottom() - share * self.frame.height
    }

    /// Where a filled shape should end: zero, or the edge nearest to it when zero is out
    /// of sight.
    pub(crate) fn baseline(&self) -> f64 {
        self.y(0.0_f64.clamp(self.low, self.high))
    }

    /// Up to `most` round values inside the frame, lowest first.
    pub fn ticks(&self, most: usize) -> Vec<Tick> {
        let span = self.high / 2.0 - self.low / 2.0;
        if most == 0 || span < 1e-280 {
            return Vec::new();
        }
        if most == 1 {
            return self.ticks(3).pop().into_iter().collect();
        }
        let rough = span / most as f64;
        let mut power = 0;
        while ten(power + 1) <= rough {
            power += 1;
        }
        while power <= 0 && 1.0 / ten(-power) > rough {
            power -= 1;
        }
        // Quarters read well in percent and money, not in hours, stars or whole things.
        let reads_well = |digits: f64, power: i32| match self.unit {
            Unit::Percent | Unit::Currency { .. } => true,
            Unit::Count => digits != 2.5 || power > 0 || !self.whole,
            _ => digits != 2.5,
        };
        if self.whole {
            power = power.max(0);
        }
        let steps = (power..power + 3).flat_map(|p| [(1.0, p), (2.0, p), (2.5, p), (5.0, p)]);
        for (digits, power) in steps.filter(|(digits, power)| reads_well(*digits, *power)) {
            let at = |n: f64| {
                if power < 0 {
                    n * digits / ten(-power)
                } else {
                    n * digits * ten(power)
                }
            };
            let step = at(1.0);
            let first = (self.low / step - 1e-9).ceil();
            let last = (self.high / step + 1e-9).floor();
            if last - first + 1.0 > most as f64 {
                continue;
            }
            let largest = self.low.abs().max(self.high.abs());
            return (0..=(last - first) as i64)
                .map(|i| at(first + i as f64) + 0.0)
                .filter(|value| !self.zeros || *value == 0.0)
                .map(|value| Tick {
                    y: self.y(value),
                    value,
                    text: Written::tick(value, largest, (digits, power), &self.unit),
                })
                .collect();
        }
        Vec::new()
    }
}

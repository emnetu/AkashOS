use akash_proto::Unit;

use crate::{
    number::Written,
    series::{Cell, View},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MomentKind {
    Spike,
    Dip,
}

/// A few days that stand out from the ones on both sides. A step to a new level, a slow
/// drift and a weekly rhythm are not moments.
#[derive(Debug, Clone, PartialEq)]
pub struct Moment {
    pub kind: MomentKind,
    /// The furthest day of it.
    pub at_ms: i64,
    pub value: f64,
    pub text: Written,
    /// What the days around it were like.
    pub usual: f64,
    pub usual_text: Written,
    /// Its first and last day, which are the same for a moment of one day.
    pub from_ms: i64,
    pub to_ms: i64,
}

/// A moment as positions in a view.
#[derive(Clone, Copy)]
pub(crate) struct Found {
    pub at: usize,
    pub kind: MomentKind,
    from: usize,
    to: usize,
    usual: f64,
}

/// Recordings on each side that say what is usual, and how few will do.
const AROUND: usize = 7;
const ENOUGH: usize = 4;
/// Longer than this it is a new level, not a moment.
const LONGEST: usize = 3;
/// How far back and ahead the same thing happening twice more makes it a rhythm.
const NEARBY: usize = 60;
/// How many times the usual ups and downs a moment has to clear. At 4.5, charts of random
/// numbers show a false one at most about 2% of the time, and mostly far less.
const CLEAR: f64 = 4.5;

impl Moment {
    pub(crate) fn of(view: &View, found: Found) -> Self {
        let unit = &view.series.metric.unit;
        let cell = view.cells[found.at];
        Self {
            kind: found.kind,
            at_ms: cell.at_ms,
            value: cell.value,
            text: Written::full(cell.value, unit),
            usual: found.usual,
            usual_text: Written::full(found.usual, unit),
            from_ms: view.cells[found.from].at_ms,
            to_ms: view.cells[found.to].at_ms,
        }
    }
}

/// How far a recording stands above both sides, or below them if negative. With only one
/// side to go by, `both` is false.
#[derive(Clone, Copy)]
struct Stands {
    by: f64,
    usual: f64,
    both: bool,
}

/// The scale differences are judged on. On it a fall to a quarter counts for about as
/// much as a rise to double, and chance varies a count by the same amount at any size.
fn even(value: f64) -> f64 {
    value.signum() * value.abs().sqrt()
}

/// The clearest moment in the window, judged against everything recorded around it.
pub(crate) fn find(view: &View) -> Option<Found> {
    let series = view.series;
    let settled = series.newest_settled();
    let all = &series.cells[..series.cells.partition_point(|c| c.slot <= settled)];
    let stands: Vec<Option<Stands>> = (0..all.len()).map(|i| stands(all, i)).collect();
    let before = series.cells.partition_point(|c| c.slot < view.first);

    let mut clearest: Option<(f64, Found)> = None;
    for at in before..all.len().min(before + view.cells.len()) {
        let Some(Stands {
            by,
            usual,
            both: true,
        }) = stands[at]
        else {
            continue;
        };
        let text = |value: f64| Written::full(value, &series.metric.unit);
        if by == 0.0 || text(all[at].value) == text(usual) {
            continue;
        }
        let share = |i: usize| (even(all[i].value) - even(usual)) / by;
        let part = |i: &usize| {
            (all[*i].slot - all[at].slot).unsigned_abs() as usize == i.abs_diff(at)
                && share(*i) >= 0.5
        };
        let from = (0..at).rev().take_while(part).last().unwrap_or(at);
        let to = (at + 1..all.len()).take_while(part).last().unwrap_or(at);
        let days = to - from + 1;
        if days > LONGEST || (from..=to).any(|i| share(i) > 1.0) {
            continue;
        }
        // Two bad days in a row say more than one.
        let total = (from..=to).map(share).sum::<f64>() * by.abs();
        let chance = noise(all, at, usual, &series.metric.unit) * (days as f64).sqrt();
        let clear = total / chance;
        if clear < CLEAR || clearest.is_some_and(|(most, _)| clear <= most) {
            continue;
        }
        let alike = |i: usize| {
            !(from..=to).contains(&i) && stands[i].is_some_and(|other| other.by / by >= 0.5)
        };
        let again = (at.saturating_sub(NEARBY)..all.len().min(at + NEARBY + 1))
            .filter(|i| alike(*i) && !(*i > 0 && alike(i - 1)))
            .count();
        if again < 2 {
            let end = view.cells.len() - 1;
            clearest = Some((
                clear,
                Found {
                    at: at - before,
                    from: from.saturating_sub(before),
                    to: (to - before).min(end),
                    kind: if by > 0.0 {
                        MomentKind::Spike
                    } else {
                        MomentKind::Dip
                    },
                    usual,
                },
            ));
        }
    }
    clearest.map(|(_, found)| found)
}

fn stands(all: &[Cell], i: usize) -> Option<Stands> {
    let near = |c: &&Cell| (c.slot - all[i].slot).unsigned_abs() <= 2 * AROUND as u64;
    let side = |cells: Vec<f64>| (cells.len() >= ENOUGH).then(|| median(cells));
    let value = |c: &Cell| c.value;
    let older = all[..i].iter().rev().take(AROUND).filter(near).map(value);
    let newer = all[i + 1..].iter().take(AROUND).filter(near).map(value);
    let (older, newer) = (side(older.collect()), side(newer.collect()));
    let (one, other) = (older.or(newer)?, newer.or(older)?);
    let value = all[i].value;
    // The nearer of the two sides, so that a step to a new level does not stand out.
    let usual = value.clamp(one.min(other), one.max(other));
    Some(Stands {
        by: even(value) - even(usual),
        usual,
        both: older.is_some() && newer.is_some(),
    })
}

/// The usual ups and downs around a recording, as a standard deviation. Never less than
/// chance or rounding alone would give.
fn noise(all: &[Cell], at: usize, usual: f64, unit: &Unit) -> f64 {
    let steps: Vec<f64> = all[at.saturating_sub(30)..all.len().min(at + 31)]
        .windows(2)
        .filter(|pair| pair[1].slot - pair[0].slot == 1)
        .map(|pair| (even(pair[1].value) - even(pair[0].value)).abs())
        .collect();
    let above = |more: f64| (even(usual + more) - even(usual)).abs();
    let least = match unit {
        Unit::Count => 0.5,
        Unit::Rating { out_of } => above(f64::from(*out_of) * 0.01),
        _ => above(usual * 0.05),
    };
    // The median step between two random recordings is 0.95 standard deviations.
    let typical = if steps.is_empty() {
        0.0
    } else {
        median(steps) * 1.05
    };
    typical.max(least)
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    if values.len().is_multiple_of(2) {
        values[middle - 1] / 2.0 + values[middle] / 2.0
    } else {
        values[middle]
    }
}

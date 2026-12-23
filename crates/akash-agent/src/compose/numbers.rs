//! What a metric says over a stretch of days.

use akash_proto::{Item, ItemBody, Metric, Rollup, Unit};

use super::text::{away, capital, count, grouped, list, stopped, uncapital};
use crate::{
    gather::{Group, Selection},
    intent::{Asks, Order, Shape, words::stem},
};

const DAY: i64 = 86_400_000;

/// Values over `days`, ending `ago` days before the last point.
fn span(metric: &Metric, days: u16, ago: u16) -> Option<Vec<f64>> {
    let steps = |days: u16| (i64::from(days) * DAY).checked_div(metric.step_ms);
    let end = metric.points.len().checked_sub(steps(ago)? as usize)?;
    let start = end.saturating_sub(steps(days)?.max(1) as usize);
    let points: Vec<f64> = metric.points[start..end].iter().map(|p| p.value).collect();
    (!points.is_empty()).then_some(points)
}

fn reading(metric: &Metric, days: u16, ago: u16) -> Option<f64> {
    let points = span(metric, days, ago)?;
    let sum = points.iter().sum::<f64>();
    Some(match metric.rollup {
        Rollup::Sum => sum,
        Rollup::Mean => sum / points.len() as f64,
        Rollup::Last => *points.last()?,
    })
}

fn known_days(metric: &Metric) -> i64 {
    (metric.points.len() as i64 * metric.step_ms / DAY).max(1)
}

fn amount(value: f64, unit: &Unit) -> String {
    match unit {
        Unit::Count if value.abs() < 100.0 && (value - value.round()).abs() > 0.05 => {
            format!("{value:.1}")
        }
        Unit::Count => grouped(value),
        Unit::Percent => format!("{value:.1}%"),
        Unit::Currency { code } if code == "USD" => format!("${}", grouped(value)),
        Unit::Currency { code } => format!("{} {code}", grouped(value)),
        Unit::Hours => format!("{value:.1} h"),
        Unit::Minutes => format!("{} min", grouped(value)),
        Unit::Rating { out_of } => format!("{value:.1} out of {out_of}"),
    }
}

fn metrics<'a>(items: &[&'a Item]) -> Vec<(&'a Item, &'a Metric)> {
    items
        .iter()
        .filter_map(|i| match &i.body {
            ItemBody::Metric(m) => Some((*i, m)),
            _ => None,
        })
        .collect()
}

impl Selection {
    /// How many days a number covers, and how long ago they ended.
    pub(super) fn window(&self, group: &Group, metric: &Metric) -> (u16, u16) {
        if let Some(window) = group.clause.when().and_then(|w| w.window) {
            return window;
        }
        let whole = known_days(metric).min(366) as u16;
        let sought = self.extreme(group).is_some();
        let totals = [Asks::Total, Asks::HowMany, Asks::HowMuch];
        let everything = totals.into_iter().any(|a| self.asks(a)) && metric.rollup == Rollup::Sum;
        let days = if sought || everything {
            whole
        } else if metric.goal.is_some() && self.intent.shape.is_none() {
            whole.min(7)
        } else {
            whole.min(30)
        };
        (days, 0)
    }

    /// Whether the best or the worst was asked for.
    pub(super) fn extreme(&self, group: &Group) -> Option<bool> {
        match group.clause.order {
            Some(Order::Highest | Order::Biggest) => Some(true),
            Some(Order::Lowest | Order::Smallest) => Some(false),
            _ => None,
        }
    }

    fn over(&self, days: u16, ago: u16) -> String {
        match (days, ago) {
            (1, ago) => self.day.name(-i64::from(ago)),
            (days, 0) => format!("in the last {days} days"),
            (days, ago) => {
                let date = |ago: u16| self.day.date(-i64::from(ago));
                format!("from {} to {}", date(ago + days - 1), date(ago))
            }
        }
    }

    /// "Moth preorders", "sleep": a title inside a sentence.
    fn noun(&self, item: &Item) -> String {
        let first = item.title.split_whitespace().next().unwrap_or_default();
        if self.world.proper(first) {
            item.title.clone()
        } else {
            uncapital(&item.title)
        }
    }

    fn beat(&self, item: &Item) -> &'static str {
        if stem(&item.title.to_lowercase()) == "sleep" {
            "night"
        } else {
            "day"
        }
    }

    /// "214 Moth preorders in the last 30 days"
    fn measure(&self, item: &Item, metric: &Metric, days: u16, ago: u16) -> Option<String> {
        let value = amount(reading(metric, days, ago)?, &metric.unit);
        let (noun, over) = (self.noun(item), self.over(days, ago));
        Some(match (metric.rollup, &metric.unit) {
            (Rollup::Last, Unit::Count) if ago == 0 => format!("{value} {noun} now"),
            (Rollup::Sum, Unit::Count) => format!("{value} {noun} {over}"),
            (Rollup::Mean, Unit::Hours | Unit::Minutes) if days > 1 => {
                format!("{value} of {noun} a {} {over}", self.beat(item))
            }
            (Rollup::Sum, _) | (_, Unit::Hours | Unit::Minutes) => {
                format!("{value} of {noun} {over}")
            }
            _ => format!("{}: {value} {over}", item.title),
        })
    }

    /// "41 Moth preorders", "5.9 h of sleep"
    fn figure(&self, item: &Item, metric: &Metric, value: f64) -> String {
        let said = amount(value, &metric.unit);
        match metric.unit {
            Unit::Count => format!("{said} {}", self.noun(item)),
            Unit::Rating { .. } | Unit::Percent => said,
            _ => format!("{said} of {}", self.noun(item)),
        }
    }

    /// Against as many days before, when there are that many: percent, and in words.
    fn change(&self, metric: &Metric, days: u16, ago: u16) -> Option<(f64, String)> {
        if known_days(metric) < i64::from(ago) + 2 * i64::from(days) {
            return None;
        }
        let (now, then) = (
            reading(metric, days, ago)?,
            reading(metric, days, ago + days)?,
        );
        let percent = 100.0 * (now - then) / then;
        if !percent.is_finite() {
            return None;
        }
        let before = if days == 1 {
            "the day before".into()
        } else {
            format!("the {days} days before")
        };
        let said = if percent.abs() < 1.0 {
            format!("About the same as {before}.")
        } else {
            let way = if percent > 0.0 { "Up" } else { "Down" };
            format!("{way} {:.0}% on {before}.", percent.abs())
        };
        Some((percent, said))
    }

    pub(super) fn metrics(&self, group: &Group, items: &[&Item]) -> Vec<String> {
        match metrics(items).as_slice() {
            [] => vec![],
            [(item, metric)] => self.metric(group, item, metric),
            many => self.several(group, many),
        }
    }

    fn metric(&self, group: &Group, item: &Item, metric: &Metric) -> Vec<String> {
        let (days, ago) = self.window(group, metric);
        let Some(measure) = self.measure(item, metric, days, ago) else {
            let over = self.over(days, ago);
            return vec![format!("{} has no numbers {over}.", item.title)];
        };
        let change = self.change(metric, days, ago);
        let story = metric.story.as_deref().map(stopped);
        let mut lines = vec![];
        if let Some((above, limit)) = self.intent.bound {
            let points = span(metric, days, ago).unwrap_or_default();
            let passed = |v: f64| if above { v > limit } else { v < limit };
            lines.push(format!(
                "{} of {} {}s were {} {}.",
                points.iter().filter(|v| passed(**v)).count(),
                points.len(),
                self.beat(item),
                if above { "above" } else { "below" },
                amount(limit, &metric.unit)
            ));
        }
        if let Some(high) = self.extreme(group)
            && let Some((value, n)) = self.peak(metric, days, high)
        {
            lines.push(format!(
                "The {} {} was {}, {}, with {}.",
                if high { "best" } else { "worst" },
                self.beat(item),
                self.day.date(n),
                away(n),
                self.figure(item, metric, value)
            ));
            lines.extend(story.clone().filter(|_| high));
        }
        if self.asks(Asks::Why) {
            lines.extend(story.clone());
        }
        if self.asks(Asks::Trend)
            && self.intent.yes_no
            && let Some((percent, said)) = &change
        {
            let moving = percent.abs() >= 1.0;
            let as_asked = match self.intent.rising {
                Some(up) => up == ((*percent > 0.0) == metric.higher_is_better),
                None => true,
            };
            let answer = if moving && as_asked { "Yes" } else { "No" };
            lines.push(format!("{answer}. {said}"));
        }
        match metric.goal {
            Some(goal) if days > 1 => {
                lines.push(self.against_goal(metric, &measure, goal, (days, ago)));
            }
            _ => lines.push(stopped(&measure)),
        }
        lines.extend(change.map(|(_, said)| said));
        lines.extend(story);
        let mut seen = vec![];
        lines.retain(|line| {
            let new = !seen.contains(line);
            seen.push(line.clone());
            new
        });
        lines
    }

    /// The highest or lowest value, and which day it was.
    fn peak(&self, metric: &Metric, days: u16, high: bool) -> Option<(f64, i64)> {
        let from = metric.points.len().saturating_sub(days as usize);
        let value = |p: &akash_proto::Point| if high { p.value } else { -p.value };
        // The latest one wins when there are several.
        let best = metric.points[from..]
            .iter()
            .max_by(|a, b| value(a).total_cmp(&value(b)))?;
        Some((best.value, self.day.distance(best.at_ms)))
    }

    fn against_goal(
        &self,
        metric: &Metric,
        measure: &str,
        goal: f64,
        (days, ago): (u16, u16),
    ) -> String {
        let value = reading(metric, days, ago).unwrap_or(goal);
        let apart = (value - goal).abs();
        let level = apart < 0.05;
        let met = level || (value > goal) == metric.higher_is_better;
        let target = amount(goal, &metric.unit);
        let gap = if level {
            format!("right on your {target} goal")
        } else {
            let side = if value > goal { "over" } else { "under" };
            format!("{} {side} your {target} goal", amount(apart, &metric.unit))
        };
        let answer = match (self.intent.yes_no && !self.asks(Asks::Trend), met) {
            (false, _) => "",
            (true, true) => "Yes: ",
            (true, false) => "Not quite: ",
        };
        stopped(&format!("{answer}{measure}, {gap}"))
    }

    fn several(&self, group: &Group, metrics: &[(&Item, &Metric)]) -> Vec<String> {
        let (days, ago) = self.window(group, metrics[0].1);
        if metrics.len() > 3 {
            // One day against the day before says little about eight numbers.
            let days = if group.clause.when().is_some() {
                days.max(7)
            } else {
                30
            };
            return self.movers(metrics, days);
        }
        let values: Vec<String> = metrics
            .iter()
            .filter_map(|(item, metric)| {
                Some(self.figure(item, metric, reading(metric, days, ago)?))
            })
            .collect();
        let mut lines = vec![stopped(&format!(
            "{} {}",
            list(&values),
            self.over(days, ago)
        ))];
        let moves: Vec<String> = metrics
            .iter()
            .filter_map(|(item, metric)| {
                let (percent, _) = self.change(metric, days, ago)?;
                let way = match percent {
                    p if p.abs() < 1.0 => "level".into(),
                    p if p > 0.0 => format!("up {p:.0}%"),
                    p => format!("down {:.0}%", -p),
                };
                Some(format!("{} {way}", self.noun(item)))
            })
            .collect();
        if moves.len() == metrics.len() {
            let before = match days {
                1 => "on the day before".into(),
                _ => format!("on the {days} days before"),
            };
            lines.push(stopped(&format!("{} {before}", list(&moves))));
            if self.intent.shape == Some(Shape::Compare) {
                lines.swap(0, 1);
            }
        }
        lines
    }

    /// With everything on show, what moved is worth more than eight numbers.
    fn movers(&self, metrics: &[(&Item, &Metric)], days: u16) -> Vec<String> {
        let mut moves: Vec<(f64, &Item)> = metrics
            .iter()
            .filter_map(|(item, metric)| Some((self.change(metric, days, 0)?.0, *item)))
            .collect();
        moves.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut lines = vec![];
        if let Some((up, item)) = moves.first().filter(|(p, _)| *p >= 1.0) {
            let noun = capital(&self.noun(item));
            lines.push(format!(
                "{noun} rose the most in the last {days} days, up {up:.0}%."
            ));
        }
        if let Some((down, item)) = moves.last().filter(|(p, _)| *p <= -1.0) {
            lines.push(format!("{} fell {:.0}%.", capital(&self.noun(item)), -down));
        }
        lines.push(format!("{} tracked.", count(metrics.len(), "number")));
        lines
    }
}

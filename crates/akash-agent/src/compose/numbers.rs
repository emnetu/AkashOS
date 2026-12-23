//! What a metric says over some days. The values come from `akash-figures`, which also
//! draws the cards, so a sentence and its card cannot disagree.

use akash_figures::{Direction, MomentKind, Now, Reading, Window};
use akash_proto::{Item, ItemBody, Metric, Rollup, Unit};

use super::text::{away, capital, count, list, stopped, uncapital};
use crate::{
    gather::{Answer, Group},
    intent::{Asks, Order, Shape, When, words::stem},
};

const DAY: i64 = 86_400_000;

/// The value over `days`, `period` such stretches back. Used to describe a metric to a
/// model, by position rather than by date.
pub(crate) fn reading(metric: &Metric, days: u16, period: usize) -> Option<f64> {
    let width = (i64::from(days) * DAY).checked_div(metric.step_ms)?.max(1) as usize;
    let end = metric
        .points
        .len()
        .checked_sub(period.checked_mul(width)?)?;
    if period > 0 && end < width {
        return None;
    }
    let points = &metric.points[end.saturating_sub(width)..end];
    let last = points.last()?;
    let sum = || points.iter().map(|p| p.value).sum::<f64>();
    Some(match metric.rollup {
        Rollup::Mean => sum() / points.len() as f64,
        Rollup::Last => last.value,
        Rollup::Sum => sum(),
    })
}

/// The days asked about: how many, how long ago they ended, and what they were called.
#[derive(Clone, Copy)]
struct Days<'a> {
    days: u16,
    ago: u16,
    when: Option<&'a When>,
}

impl Answer {
    /// How many days a number covers, and how long ago they ended.
    pub(super) fn window(&self, group: &Group, metric: &Metric) -> (u16, u16) {
        let days = self.days(group, metric);
        (days.days, days.ago)
    }

    fn days<'a>(&self, group: &'a Group, metric: &Metric) -> Days<'a> {
        let when = group.clause.when();
        if let Some((days, ago)) = when.and_then(|w| w.window) {
            return Days { days, ago, when };
        }
        let known = (metric.points.len() as i64 * metric.step_ms / DAY).clamp(1, 366) as u16;
        let sought = self.extreme(group).is_some();
        let totals = [Asks::Total, Asks::HowMany, Asks::HowMuch];
        let everything = totals.into_iter().any(|a| self.asks(a)) && metric.rollup == Rollup::Sum;
        let days = if sought || everything {
            known
        } else if metric.goal.is_some() && self.intent.shape.is_none() {
            known.min(7)
        } else {
            known.min(30)
        };
        Days {
            days,
            ago: 0,
            when: None,
        }
    }

    fn reading(&self, metric: &Metric, days: Days<'_>) -> Option<Reading> {
        let now = Now {
            ms: self.day.now,
            offset_min: self.day.offset,
        };
        Reading::of(metric, Window::last(days.days, now).ending(days.ago))
    }

    /// Whether the best or the worst was asked for.
    pub(super) fn extreme(&self, group: &Group) -> Option<bool> {
        match group.clause.order {
            Some(Order::Highest | Order::Biggest) => Some(true),
            Some(Order::Lowest | Order::Smallest) => Some(false),
            _ => None,
        }
    }

    /// "yesterday", "in the last 7 days", "last week, 14 to 20 December"
    fn over(&self, days: Days<'_>, reading: Option<&Reading>) -> String {
        let (n, ago) = (days.days, i64::from(days.ago));
        if n == 1 {
            let today = ago == 0 && reading.is_some_and(|r| r.unfinished);
            return if today {
                "so far today".into()
            } else {
                self.day.name(-ago)
            };
        }
        // "The last 90 days" is only true when there are that many.
        if let Some(r) = reading.filter(|r| r.recorded < r.asked) {
            return format!("in the {} days on record", r.recorded);
        }
        let dates = self.day.dates(1 - i64::from(n) - ago, -ago);
        match days.when.map(|w| w.said.as_str()) {
            Some(said) if said.starts_with("since") => said.into(),
            _ if ago == 0 => format!("in the last {n} days"),
            Some(said) if said.starts_with("last") => format!("{said}, {dates}"),
            _ => format!("from {dates}"),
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

    /// "214 Moth preorders", "5 h 36 min of sleep", "4.8/5"
    fn figure(&self, item: &Item, metric: &Metric, value: &str) -> String {
        let noun = self.noun(item);
        match metric.unit {
            Unit::Count => format!("{value} {noun}"),
            Unit::Rating { .. } | Unit::Percent => format!("{noun} {value}"),
            _ => format!("{value} of {noun}"),
        }
    }

    /// "214 Moth preorders in the last 30 days"
    fn measure(&self, item: &Item, metric: &Metric, days: Days<'_>, reading: &Reading) -> String {
        let value = reading.text.to_string();
        let over = self.over(days, Some(reading));
        let figure = self.figure(item, metric, &value);
        match (metric.rollup, &metric.unit) {
            (Rollup::Last, _) if days.ago == 0 => format!("{figure} now"),
            (Rollup::Mean, Unit::Hours | Unit::Minutes) if days.days > 1 => {
                format!("{figure} a {} {over}", self.beat(item))
            }
            (_, Unit::Rating { .. } | Unit::Percent) => {
                format!("{}: {value} {over}", item.title)
            }
            _ => format!("{figure} {over}"),
        }
    }

    /// "Up 38% on the 30 days before."
    fn moved(&self, reading: &Reading, days: u16) -> Option<String> {
        let change = reading.change.as_ref().ok()?;
        let before = if days == 1 {
            "the day before".into()
        } else {
            format!("the {days} days before")
        };
        Some(match change.direction {
            Direction::Level => format!("About the same as {before}."),
            _ => format!("{} on {before}.", capital(&change.to_string())),
        })
    }

    pub(super) fn metrics(&self, group: &Group, items: &[&Item]) -> Vec<String> {
        let metrics: Vec<(&Item, &Metric)> = items
            .iter()
            .filter_map(|i| match &i.body {
                ItemBody::Metric(m) => Some((*i, m)),
                _ => None,
            })
            .collect();
        match metrics.as_slice() {
            [] => vec![],
            [(item, metric)] => self.metric(group, item, metric),
            many => self.several(group, many),
        }
    }

    fn metric(&self, group: &Group, item: &Item, metric: &Metric) -> Vec<String> {
        let days = self.days(group, metric);
        let Some(reading) = self.reading(metric, days) else {
            return vec![self.unknown(item, metric, days)];
        };
        let measure = self.measure(item, metric, days, &reading);
        let moved = self.moved(&reading, days.days);
        let story = metric.story.as_deref().map(stopped);
        let mut lines = vec![];
        if let Some((above, limit)) = self.intent.bound {
            lines.push(self.passed(item, metric, days, above, limit));
        }
        if let Some(high) = self.extreme(group) {
            let best = if high == metric.higher_is_better {
                &reading.best
            } else {
                &reading.worst
            };
            if let Some(mark) = best {
                let n = self.day.distance(mark.at_ms);
                lines.push(format!(
                    "The {} {} was {}, {}, with {}.",
                    if high { "best" } else { "worst" },
                    self.beat(item),
                    self.day.date(n),
                    away(n),
                    self.figure(item, metric, &mark.text.to_string())
                ));
                lines.extend(story.clone().filter(|_| high));
            }
        }
        if self.asks(Asks::Why) {
            lines.extend(story.clone().or_else(|| self.stands_out(&reading)));
        }
        if self.asks(Asks::Trend)
            && self.intent.yes_no
            && let (Some(moved), Ok(change)) = (&moved, &reading.change)
        {
            let as_asked = match self.intent.rising {
                Some(up) => change.better == Some(up),
                None => change.better.is_some(),
            };
            lines.push(format!("{}. {moved}", if as_asked { "Yes" } else { "No" }));
        }
        match &reading.goal {
            Some(goal) if days.days > 1 => {
                let gap = match &goal.apart {
                    None => format!("right on your {} goal", goal.text),
                    Some(apart) if reading.value > goal.target => {
                        format!("{apart} over your {} goal", goal.text)
                    }
                    Some(apart) => format!("{apart} short of your {} goal", goal.text),
                };
                let answer = match (self.intent.yes_no && !self.asks(Asks::Trend), goal.met) {
                    (false, _) => "",
                    (true, true) => "Yes: ",
                    (true, false) => "Not quite: ",
                };
                lines.push(stopped(&format!("{answer}{measure}, {gap}")));
            }
            _ => lines.push(stopped(&measure)),
        }
        lines.extend(moved);
        lines.extend(story.or_else(|| self.stands_out(&reading)));
        let mut seen = vec![];
        lines.retain(|line| {
            let new = !seen.contains(line);
            seen.push(line.clone());
            new
        });
        lines
    }

    /// A period with nothing recorded in it. Never answered with another one.
    fn unknown(&self, item: &Item, metric: &Metric, days: Days<'_>) -> String {
        let first = metric.points.iter().map(|p| p.at_ms).min();
        let since = first.map(|ms| self.day.date(self.day.distance(ms)));
        let over = self.over(days, None);
        match since {
            Some(date) => format!(
                "There are no {} {over}. They start on {date}.",
                numbers_for(&self.noun(item))
            ),
            None => format!("There are no {}.", numbers_for(&self.noun(item))),
        }
    }

    /// "12 of 30 nights were above 7 h."
    fn passed(
        &self,
        item: &Item,
        metric: &Metric,
        days: Days<'_>,
        above: bool,
        limit: f64,
    ) -> String {
        let (last, first) = (
            -i64::from(days.ago),
            1 - i64::from(days.days) - i64::from(days.ago),
        );
        let points: Vec<f64> = metric
            .points
            .iter()
            .filter(|p| (first..=last).contains(&self.day.distance(p.at_ms)))
            .map(|p| p.value)
            .collect();
        let passed = |v: &&f64| if above { **v > limit } else { **v < limit };
        let limit_text = akash_figures::Written::full(limit, &metric.unit);
        format!(
            "{} of {} {}s were {} {limit_text}.",
            points.iter().filter(passed).count(),
            points.len(),
            self.beat(item),
            if above { "above" } else { "below" },
        )
    }

    /// A sudden high or low, for a metric nobody has written a story for.
    fn stands_out(&self, reading: &Reading) -> Option<String> {
        let moment = reading.moment.as_ref()?;
        let day = self.day.name(self.day.distance(moment.at_ms));
        let what = match moment.kind {
            MomentKind::Spike => "peaked",
            MomentKind::Dip => "dipped",
        };
        Some(format!(
            "It {what} {day} at {}, against about {} on the days around it.",
            moment.text, moment.usual_text
        ))
    }

    fn several(&self, group: &Group, metrics: &[(&Item, &Metric)]) -> Vec<String> {
        let days = self.days(group, metrics[0].1);
        let readings: Vec<(&Item, &Metric, Reading)> = metrics
            .iter()
            .filter_map(|(item, metric)| Some((*item, *metric, self.reading(metric, days)?)))
            .collect();
        let Some((item, metric)) = metrics.first().filter(|_| !readings.is_empty()) else {
            return vec![];
        };
        if readings.is_empty() {
            return vec![self.unknown(item, metric, days)];
        }
        if metrics.len() > 3 {
            return self.movers(&readings, days);
        }
        let values: Vec<String> = readings
            .iter()
            .map(|(item, metric, r)| self.figure(item, metric, &r.text.to_string()))
            .collect();
        let over = self.over(days, readings.first().map(|r| &r.2));
        let mut lines = vec![stopped(&format!("{} {over}", list(&values)))];
        let moves: Vec<String> = readings
            .iter()
            .filter_map(|(item, _, r)| {
                let change = r.change.as_ref().ok()?;
                Some(format!("{} {change}", self.noun(item)))
            })
            .collect();
        if moves.len() == metrics.len() {
            let before = match days.days {
                1 => "on the day before".into(),
                n => format!("on the {n} days before"),
            };
            lines.push(stopped(&format!("{} {before}", list(&moves))));
            if self.intent.shape == Some(Shape::Compare) {
                lines.swap(0, 1);
            }
        }
        lines
    }

    /// With everything on show, what moved is worth more than eight numbers.
    fn movers(&self, readings: &[(&Item, &Metric, Reading)], days: Days<'_>) -> Vec<String> {
        let mut moves: Vec<(f64, &Item, String)> = readings
            .iter()
            .filter_map(|(item, _, r)| {
                let change = r.change.as_ref().ok()?;
                let share = (change.now - change.before) / change.before.abs().max(1e-9);
                Some((share, *item, change.to_string()))
            })
            .collect();
        moves.sort_by(|a, b| b.0.total_cmp(&a.0));
        let n = days.days;
        let mut lines = vec![];
        if let Some((_, item, change)) = moves.last().filter(|(share, ..)| *share < -0.02) {
            let noun = capital(&self.noun(item));
            lines.push(format!("{noun} is {change} on the {n} days before."));
        }
        if let Some((_, item, change)) = moves.first().filter(|(share, ..)| *share > 0.02) {
            let noun = capital(&self.noun(item));
            lines.push(format!("{noun} moved the most, {change}."));
        }
        lines.push(format!("{} tracked.", count(readings.len(), "number")));
        lines
    }
}

/// "sleep numbers", "numbers for Moth preorders"
fn numbers_for(noun: &str) -> String {
    if noun.contains(' ') {
        format!("numbers for {noun}")
    } else {
        format!("{noun} numbers")
    }
}

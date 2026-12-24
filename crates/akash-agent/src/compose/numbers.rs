//! What a metric says over some days. The values come from `akash-figures`, which also
//! draws the cards, so a sentence and its card cannot disagree.

use akash_figures::{
    Change, Direction, Goal, MomentKind, NoChange, Now, Reading, Tally, Window, Written,
};
use akash_proto::{Item, ItemBody, Metric, Rollup, Unit};

use super::{
    say::Said,
    text::{away, capital, count, list, number, uncapital},
};
use crate::{
    gather::{Answer, Group, facts::Given},
    intent::{
        Asks, Clause, Order, Part, Shape, When,
        when::{Calendar, Stretch},
        words::{self, stem},
    },
};

const DAY: i64 = 86_400_000;
const HOUR: i64 = DAY / 24;
const WEEK: i64 = 7 * DAY;

/// The days asked about: how many, how long ago they ended, and what they were called.
#[derive(Clone, Copy)]
struct Days<'a> {
    days: u16,
    ago: u16,
    when: Option<&'a When>,
}

impl Days<'_> {
    fn calendar(self) -> Option<Calendar> {
        self.when?.calendar
    }

    /// Whether more days will be added to them: "in December", in December.
    fn goes_on(self) -> bool {
        self.calendar().is_some_and(|it| it.goes_on() && it.to > 0)
    }
}

/// How a metric moved, in pieces.
#[derive(Clone)]
struct Moved {
    /// "up 93%". `None` when any difference is too small to show.
    size: Option<String>,
    /// "over the six finished days", when that is not all of them.
    cover: Option<String>,
    /// "the week before", or "1 to 22 November" when not all of the month is compared. The days
    /// themselves for something that is only counted now.
    before: String,
    /// Two totals held against each other, rather than one number that grew.
    held: bool,
}

impl Moved {
    fn size(&self) -> &str {
        self.size.as_deref().unwrap_or("about the same")
    }

    /// "Over the six finished days, preorders down 7% on the same days the week before"
    fn sentence(&self, noun: &str) -> String {
        let cover = self.cover.as_ref().map(|c| format!("{c}, "));
        let noun = if noun.is_empty() {
            String::new()
        } else {
            format!("{noun} ")
        };
        let than = match (self.held, &self.size) {
            (false, _) => " ",
            (true, Some(_)) => " on ",
            // "About the same as on 1 to 22 November", but "as the week before".
            (true, None) if self.before.contains(" same ") => " as on ",
            (true, None) if self.before.starts_with(|c: char| c.is_ascii_digit()) => " as on ",
            (true, None) => " as ",
        };
        let size = self.size();
        capital(&format!(
            "{}{noun}{size}{than}{}",
            cover.unwrap_or_default(),
            self.before
        ))
    }

    /// What it was measured over, when the size is already in the headline.
    fn frame(&self) -> String {
        let cover = self.cover.as_ref().map(|c| format!("{c}, "));
        let than = if self.held { "compared with " } else { "" };
        capital(&format!(
            "{}{than}{}",
            cover.unwrap_or_default(),
            self.before
        ))
    }
}

impl Answer {
    /// The days a number covers.
    pub(super) fn window(&self, group: &Group, metric: &Metric) -> Window {
        self.over_days(self.days(group, metric))
    }

    fn days<'a>(&self, group: &'a Group, metric: &Metric) -> Days<'a> {
        let when = group.clause.when();
        if let Some((days, ago)) = when.and_then(|w| w.window) {
            return Days { days, ago, when };
        }
        let known = (metric.points.len() as i64 * metric.step_ms / DAY).clamp(1, 366) as u16;
        let sought = self.extreme(group).is_some();
        let clause = &group.clause;
        let totals = [Asks::Total, Asks::HowMany, Asks::HowMuch];
        let everything = totals.into_iter().any(|a| clause.asks(a))
            && !clause.asks(Asks::Average)
            && metric.rollup == Rollup::Sum;
        let days = if sought || everything {
            known
        } else if metric.goal.is_some() && self.shape(&group.clause).is_none() {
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

    fn over_days(&self, days: Days<'_>) -> Window {
        let now = Now {
            ms: self.day.now,
            offset_min: self.day.offset,
        };
        let window = Window::last(days.days, now).ending(days.ago);
        let asked = days.when.and_then(|when| when.over(now));
        asked.unwrap_or(window)
    }

    fn reading(&self, metric: &Metric, days: Days<'_>) -> Option<Reading> {
        Reading::of(metric, self.over_days(days))
    }

    /// Whether the best or the worst was asked for.
    pub(super) fn extreme(&self, group: &Group) -> Option<bool> {
        match group.clause.order {
            Some(Order::Highest | Order::Biggest) => Some(true),
            Some(Order::Lowest | Order::Smallest) => Some(false),
            _ => None,
        }
    }

    /// "yesterday", "in the last 7 days", "last week, 14 to 20 December", "in December"
    fn over(&self, item: &Item, days: Days<'_>, reading: Option<&Reading>) -> String {
        let (n, ago) = (days.days, i64::from(days.ago));
        if let Some(calendar) = days.calendar() {
            let (from, going_on) = (calendar.from, calendar.goes_on());
            let year = || self.day.year(from).to_string();
            let missing = reading.filter(|r| r.recorded < r.asked);
            let name = match calendar.stretch {
                Stretch::Month if going_on => self.day.month_name(from).into(),
                Stretch::Year => year(),
                _ => days.when.map_or(String::new(), |when| when.said.clone()),
            };
            match (missing, calendar.stretch) {
                (Some(r), stretch) => {
                    let start = self.day.distance(r.from_ms);
                    let end = self.day.distance(r.to_ms);
                    if end - start + 1 == r.recorded as i64 && !going_on {
                        let unit = match stretch {
                            Stretch::Week => "week",
                            Stretch::Month => "month",
                            Stretch::Quarter => "quarter",
                            Stretch::Year => "year",
                        };
                        let dates = self.day.dates(start, end);
                        return if start == end {
                            format!("on {dates}, the only day on record that {unit}")
                        } else {
                            format!("from {dates}, the only days on record that {unit}")
                        };
                    }
                    return format!("in the {} days of {name} on record", r.recorded);
                }
                (None, Stretch::Month | Stretch::Year) if going_on => return format!("in {name}"),
                (None, _) if going_on => return name,
                _ => {}
            }
        }
        if n == 1 {
            // Sleep is recorded on the morning after.
            return if ago == 0 && self.beat(item) == "night" {
                "last night".into()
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
            // "In December"
            Some(said) if ago == 0 && said.starts_with("in ") => said.into(),
            _ if ago == 0 => format!("in the last {n} days"),
            // The dates would need their years as well.
            Some(said) if said.ends_with("year") => said.into(),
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

    /// "214 Moth preorders", "5 h 36 min of sleep", "an owner rating of 4.8/5"
    fn figure(&self, item: &Item, metric: &Metric, value: &str) -> String {
        let noun = self.noun(item);
        match metric.unit {
            Unit::Count => format!("{value} {noun}"),
            Unit::Rating { .. } | Unit::Percent => format!("{noun} at {value}"),
            _ => format!("{value} of {noun}"),
        }
    }

    /// "214 Moth preorders in the last 30 days so far"
    fn measure(&self, item: &Item, metric: &Metric, days: Days<'_>, reading: &Reading) -> String {
        let over = self.over(item, days, Some(reading));
        let value = reading.text.to_string();
        let figure = self.figure(item, metric, &value);
        let going_on = days.calendar().filter(|calendar| calendar.goes_on());
        let since = match going_on {
            // On the first of a month there is only that day.
            Some(_) if days.days == 1 => match self.beat(item) {
                "night" => ", and that's only last night".to_owned(),
                _ => ", and that's only today".to_owned(),
            },
            Some(it) if it.stretch == Stretch::Quarter && reading.recorded == reading.asked => {
                format!(", since {}", self.day.date(it.from))
            }
            _ => String::new(),
        };
        let grows = reading.unfinished || days.goes_on();
        let so_far = format!("{}{since}", if grows { " so far" } else { "" });
        match (metric.rollup, &metric.unit) {
            (Rollup::Last, _) if days.ago == 0 => format!("{figure} now"),
            (Rollup::Mean, Unit::Hours | Unit::Minutes) if days.days > 1 => {
                format!("{figure} a {} {over}", self.beat(item))
            }
            (Rollup::Mean, Unit::Percent) if metric.step_ms == DAY && days.days > 1 => {
                format!(
                    "The daily average for {} was {value} {over}{so_far}",
                    item.title
                )
            }
            (_, Unit::Rating { .. } | Unit::Percent) => format!("{}: {value} {over}", item.title),
            _ => format!("{figure} {over}{so_far}"),
        }
    }

    /// "12.4 Moth preorders a day in the last 30 days". Today is left out until it is over.
    fn average(&self, item: &Item, metric: &Metric, days: Days<'_>) -> Option<String> {
        let whole = self.reading(metric, days)?;
        let (reading, over) = if whole.unfinished && days.days > 1 {
            let finished = Days {
                days: days.days - 1,
                ago: days.ago + 1,
                when: None,
            };
            let reading = self.reading(metric, finished)?;
            let over = match days.calendar() {
                _ if reading.recorded < reading.asked => {
                    format!("over the {} recorded days before today", reading.recorded)
                }
                Some(_) => format!("{}, without today", self.over(item, days, Some(&whole))),
                None => format!("over the {} days before today", finished.days),
            };
            (reading, over)
        } else {
            let over = self.over(item, days, Some(&whole));
            (whole, over)
        };
        let mean = reading.value / reading.recorded as f64;
        // Nobody sells 27.7 lamps.
        let whole = metric.unit == Unit::Count && mean >= 10.0;
        let each = Written::full(if whole { mean.round() } else { mean }, &metric.unit);
        let figure = self.figure(item, metric, &each.to_string());
        Some(format!("About {figure} a {} {over}", self.beat(item)))
    }

    /// Against the days before. A comparison that leaves out today has to say so, and it leaves
    /// out the same day before: whoever adds up the chart must get the same number.
    fn moved(
        &self,
        item: &Item,
        metric: &Metric,
        reading: &Reading,
        days: Days<'_>,
    ) -> Option<Moved> {
        let change = reading.change.as_ref().ok()?;
        let n = days.days;
        let level = change.direction == Direction::Level;
        let size = (!level).then(|| change.to_string());
        if metric.rollup == Rollup::Last {
            return Some(Moved {
                size,
                cover: None,
                before: self.over(item, days, Some(reading)),
                held: false,
            });
        }
        // One day against another two days earlier says nothing about either.
        if change.days == 1 && n > 1 && metric.step_ms == DAY && days.calendar().is_none() {
            return None;
        }
        let missing = usize::from(n) - change.days.min(n.into());
        let left_out = missing > 0 && metric.step_ms == DAY;
        let beats = match change.days {
            1 => self.beat(item).to_owned(),
            _ => format!("{}s", self.beat(item)),
        };
        // A month of the calendar can be longer than the one before it.
        let calendar = days.calendar();
        let all = calendar.is_some_and(|it| change.days as i64 == it.before);
        let compared = number(change.days);
        Some(Moved {
            size,
            cover: left_out.then(|| {
                if all && missing > usize::from(reading.unfinished) {
                    return format!("over the first {compared} {beats}");
                }
                let which = if missing == 1 && days.ago == 0 {
                    "finished"
                } else {
                    "recorded"
                };
                match change.days {
                    1 => format!("over the one {which} {beats}"),
                    _ => format!("over the {compared} {which} {beats}"),
                }
            }),
            before: match (calendar, n) {
                (Some(it), _) => self.one_before(days, it, change.days as i64, &beats),
                (None, 1) => format!("the {} before", self.beat(item)),
                (None, 7) if left_out => format!("the same {beats} the week before"),
                (None, 7) => "the week before".into(),
                (None, _) if left_out => format!("the same {beats} {n} days earlier"),
                (None, _) => format!("the {n} days before"),
            },
            held: true,
        })
    }

    /// "1 to 22 November", or "November" when all of it is compared. Where days are missing, only
    /// "the same days of November".
    fn one_before(&self, days: Days<'_>, calendar: Calendar, compared: i64, beats: &str) -> String {
        let all = compared == calendar.before;
        let first = calendar.from - calendar.before;
        let name = match calendar.stretch {
            Stretch::Week if all => return "the week before".into(),
            Stretch::Week => return format!("the same {beats} the week before"),
            Stretch::Month => self.day.month_name(first).into(),
            Stretch::Quarter => "the quarter before".into(),
            Stretch::Year => self.day.year(first).to_string(),
        };
        // Today can be left out, and nothing else.
        let unbroken = i64::from(days.days) - compared < 2;
        match (all, calendar.stretch) {
            (true, _) => name,
            (_, Stretch::Month) if unbroken => self.day.dates(first, first + compared - 1),
            _ => format!("the same {beats} of {name}"),
        }
    }

    pub(super) fn metrics(&self, group: &Group, items: &[&Item]) -> Said {
        let items = if items.len() > 3 {
            &items[..self.card(group, 0).items.len()]
        } else {
            items
        };
        let metrics: Vec<(&Item, &Metric)> = items
            .iter()
            .filter_map(|i| match &i.body {
                ItemBody::Metric(m) => Some((*i, m)),
                _ => None,
            })
            .collect();
        match metrics.as_slice() {
            [] => Said::default(),
            [(item, metric)] => self.metric(group, item, metric),
            many => self.several(group, many),
        }
    }

    /// No relationship between independent series is part of the contract.
    /// A mean of daily rates cannot supply the share over the whole period.
    pub(crate) fn missing_share(&self, group: &Group) -> bool {
        let clause = &group.clause;
        let [only] = group.items.as_slice() else {
            return false;
        };
        let ItemBody::Metric(metric) = &self.item(*only).body else {
            return false;
        };
        metric.unit == Unit::Percent
            && metric.rollup == Rollup::Mean
            && metric.step_ms == DAY
            && self.days(group, metric).days > 1
            && !clause.asks(Asks::Average)
            && clause
                .parts
                .iter()
                .any(|p| !p.not && Given::asked(&p.said) == Some(Given::Share))
    }

    fn metric(&self, group: &Group, item: &Item, metric: &Metric) -> Said {
        let clause = &group.clause;
        let days = self.days(group, metric);
        let Some(reading) = self.reading(metric, days) else {
            return Said::new(self.unknown(item, metric, days), None);
        };
        let measure = self.measure(item, metric, days, &reading);
        if self.missing_share(group) {
            return Said::new(
                "The share for the whole period can't be calculated from daily rates alone",
                measure,
            );
        }
        let moved = self.moved(item, metric, &reading, days);
        let story = metric
            .story
            .as_ref()
            .filter(|_| days.when.is_none())
            .cloned()
            .or_else(|| self.stands_out(&reading));
        let sentence = moved.as_ref().map(|m| m.sentence(""));
        let next = sentence.clone().or_else(|| story.clone());
        // "How many trial lamps are out there" is in the story, not in the figure.
        let counts = |p: &Part| {
            let at = self.world.find(&item.id);
            at.is_some_and(|at| self.world.counts(at, &p.echoes))
        };
        if days.when.is_none()
            && !clause.topics().any(counts)
            && let Some(quantity) = self.quantity_in(clause, item)
        {
            return Said::new(quantity, measure);
        }
        if let Some((above, limit)) = self.intent.bound
            && let Some(passed) = self.passed(item, metric, days, above, limit)
        {
            return Said::new(passed, measure);
        }
        if let Some(high) = self.extreme(group)
            && let Some(said) = self.best_day(item, metric, days, &reading, high)
        {
            return said;
        }
        if clause.asks(Asks::Average)
            && metric.rollup == Rollup::Sum
            && days.days > 1
            && let Some(average) = self.average(item, metric, days)
        {
            return Said::new(average, measure);
        }
        if clause.asks(Asks::Why)
            && let Some(story) = &story
        {
            return Said::new(story.clone(), measure);
        }
        let comparing =
            clause.asks(Asks::Trend) || self.shape(&group.clause) == Some(Shape::Compare);
        if comparing {
            match (&moved, &reading.change) {
                (Some(moved), Ok(change)) => {
                    return self.trend(item, moved, change, measure);
                }
                (_, Err(NoChange::TooEarly)) => {
                    return Said::new(
                        measure,
                        "Today is not over, so it's too early to compare".to_owned(),
                    );
                }
                _ => {}
            }
        }
        match &reading.goal {
            // Hours of focus still add up today. Last night's sleep is what it is.
            Some(goal) if days.days > 1 || days.ago > 0 || self.beat(item) == "night" => {
                self.against(clause, item, metric, days, &reading, goal, measure, next)
            }
            _ => Said::new(measure, next).then(sentence.and(story)),
        }
    }

    /// "The best day was 10 December, 12 days ago, with 55 Moth preorders."
    fn best_day(
        &self,
        item: &Item,
        metric: &Metric,
        days: Days<'_>,
        reading: &Reading,
        high: bool,
    ) -> Option<Said> {
        let best = if high == metric.higher_is_better {
            &reading.best
        } else {
            &reading.worst
        };
        let mark = best.as_ref()?;
        let n = self.day.distance(mark.at_ms);
        let which = if high { "best" } else { "worst" };
        let (beat, date) = (self.beat(item), self.day.date(n));
        let mut value = mark.text.to_string();
        if metric.unit == Unit::Percent && (mark.value * 100.0).fract() == 0.0 {
            value = format!("{}%", mark.value);
        }
        let figure = self.figure(item, metric, &value);
        let when = if n == 0 && beat == "night" {
            "last night".into()
        } else {
            format!("{date}, {}", away(n))
        };
        let ongoing = reading.unfinished && mark.at_ms == reading.to_ms;
        let point = if ongoing {
            format!("Today is the {which} {beat} so far, with {figure}")
        } else {
            format!("The {which} {beat} was {when}, with {figure}")
        };
        let frame = format!(
            "The {which} {beat} {}",
            self.over(item, days, Some(reading))
        );
        let measure = self.measure(item, metric, days, reading);
        let on = if n == 0 && beat == "night" {
            "last night".into()
        } else {
            format!("on {date}")
        };
        let on = if ongoing { "today so far".into() } else { on };
        Some(Said::new(point, measure).headed(format!("{figure} {on}"), frame))
    }

    /// "Yes, up 38% on the week before."
    fn trend(&self, item: &Item, moved: &Moved, change: &Change, measure: String) -> Said {
        let noun = self.noun(item);
        if !self.intent.yes_no {
            return Said::new(moved.sentence(&noun), measure).headed(
                format!("{} {}", capital(&noun), moved.size()),
                moved.frame(),
            );
        }
        let up = change.direction == Direction::Up;
        // "Getting worse" is about good and bad, whichever way that points.
        let as_asked = change.better.is_some()
            && match (self.intent.better, self.intent.rising) {
                (Some(better), _) => change.better == Some(better),
                (None, Some(rising)) => up == rising,
                (None, None) => true,
            };
        let yes = if as_asked { "Yes" } else { "No" };
        let sentence = uncapital(&moved.sentence(""));
        Said::new(format!("{yes}, {sentence}"), measure)
            .headed(format!("{yes}, {}", moved.size()), moved.frame())
    }

    /// The goal as it was set, which is for one recording: "10 a day", "7 h 30 min a night". A
    /// rating or a number of readers is the same goal on any day.
    fn goal(&self, item: &Item, metric: &Metric, goal: f64) -> String {
        let each = Written::full(goal, &metric.unit);
        let step = match metric.step_ms {
            _ if metric.rollup == Rollup::Last => None,
            _ if matches!(metric.unit, Unit::Rating { .. } | Unit::Percent) => None,
            DAY => Some(format!("a {}", self.beat(item))),
            HOUR => Some("an hour".into()),
            WEEK => Some("a week".into()),
            _ => None,
        };
        step.map_or_else(|| each.to_string(), |step| format!("{each} {step}"))
    }

    /// A value and the goal it is held against.
    #[allow(clippy::too_many_arguments)]
    fn against(
        &self,
        clause: &Clause,
        item: &Item,
        metric: &Metric,
        days: Days<'_>,
        reading: &Reading,
        goal: &Goal,
        measure: String,
        next: Option<String>,
    ) -> Said {
        let over = self.over(item, days, Some(reading));
        let set = self.goal(item, metric, metric.goal.unwrap_or(goal.target));
        // A total is held against the goal of all its days together, which nobody set.
        let aim = if metric.rollup == Rollup::Sum {
            format!("your goal of {set}")
        } else {
            format!("your {} goal", goal.text)
        };
        let gap = match &goal.apart {
            None => format!("right on {aim}"),
            Some(apart) if reading.value > goal.target => format!("{apart} over {aim}"),
            Some(apart) => format!("{apart} short of {aim}"),
        };
        // "What is my goal", "how far am I from it": the goal or the gap is the point.
        let words: Vec<String> = words::read(&self.request)
            .into_iter()
            .map(|w| w.text)
            .collect();
        let names_goal = words.iter().any(|w| w == "goal" || w == "target");
        if clause.asks(Asks::Goal) && !self.intent.yes_no && names_goal {
            let first = words.first().map_or("", String::as_str);
            let noun = self.noun(item);
            return if first == "how" {
                Said::new(format!("{gap}, {over}"), measure).headed(gap, over)
            } else {
                Said::new(
                    format!("Your {noun} goal is {set}"),
                    format!("{measure}, {gap}"),
                )
            };
        }
        // "Am I sleeping less than I should?" is a yes when the goal is missed.
        let good = self.intent.rising != Some(false);
        let answer = match (self.intent.yes_no, goal.met == good) {
            (false, _) => "",
            (true, true) => "Yes, ",
            (true, false) if good => "Not quite, ",
            (true, false) => "No, ",
        };
        let headline = measure.strip_suffix(&over).unwrap_or(&measure).trim_end();
        Said::new(format!("{answer}{measure}, {gap}"), next)
            .headed(format!("{answer}{headline}"), format!("{over}, {gap}"))
    }

    /// A period with nothing recorded in it. Never answered with another one.
    fn unknown(&self, item: &Item, metric: &Metric, days: Days<'_>) -> String {
        let first = metric.points.iter().map(|p| p.at_ms).min();
        let since = first.map(|ms| self.day.date(self.day.distance(ms)));
        let over = self.over(item, days, None);
        match since {
            Some(date) => format!(
                "There are no {} {over}. They start on {date}.",
                numbers_for(&self.noun(item))
            ),
            None => format!("There are no {}.", numbers_for(&self.noun(item))),
        }
    }

    /// "12 of 30 nights were above 7 h." A day that is not over only counts once the rest of it
    /// can't change that. `None` when there is no other day.
    fn passed(
        &self,
        item: &Item,
        metric: &Metric,
        days: Days<'_>,
        above: bool,
        limit: f64,
    ) -> Option<String> {
        let window = self.over_days(days);
        let tally = if above {
            Tally::above(metric, window, limit)
        } else {
            Tally::below(metric, window, limit)
        }?;
        Some(format!(
            "{} of {} {}s were {} {}.",
            tally.days,
            tally.out_of,
            self.beat(item),
            if above { "above" } else { "below" },
            tally.line,
        ))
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

    fn several(&self, group: &Group, metrics: &[(&Item, &Metric)]) -> Said {
        let days = self.days(group, metrics[0].1);
        let readings: Vec<(&Item, &Metric, Reading)> = metrics
            .iter()
            .filter_map(|(item, metric)| Some((*item, *metric, self.reading(metric, days)?)))
            .collect();
        let Some((lead, _, first)) = readings.first() else {
            let over = self.over(metrics[0].0, days, None);
            return Said::new(format!("No readings for these numbers {over}"), None);
        };
        if metrics.len() > 3 {
            return self.movers(&readings, days, metrics.len());
        }
        let values: Vec<String> = readings
            .iter()
            .map(|(item, metric, r)| self.figure(item, metric, &r.text.to_string()))
            .collect();
        let values = list(&values);
        let unfinished = days.goes_on() || readings.iter().any(|(.., r)| r.unfinished);
        let so_far = if unfinished { " so far" } else { "" };
        let over = format!("{}{so_far}", self.over(lead, days, Some(first)));
        // Only what was measured over the same days belongs in one sentence.
        let moves: Vec<(String, Moved)> = readings
            .iter()
            .filter_map(|(item, metric, r)| {
                Some((self.noun(item), self.moved(item, metric, r, days)?))
            })
            .collect();
        // Among others, a night is a day.
        let moves: Vec<(String, Moved)> = moves
            .into_iter()
            .map(|(noun, m)| {
                let cover = m.cover.map(|c| c.replace("night", "day"));
                let before = m.before.replace("night", "day");
                (noun, Moved { cover, before, ..m })
            })
            .collect();
        let like = moves
            .iter()
            .find(|(_, m)| m.size.is_some())
            .or(moves.first());
        let Some((_, like)) = like else {
            return Said::new(format!("{values} {over}"), None);
        };
        let same: Vec<String> = moves
            .iter()
            .filter(|(_, m)| m.cover == like.cover && m.before == like.before)
            .map(|(noun, m)| format!("{noun} {}", m.size()))
            .collect();
        let same = capital(&list(&same));
        let frame = like.frame();
        if self.shape(&group.clause) == Some(Shape::Compare) {
            Said::new(format!("{same}. {frame}"), format!("{values} {over}")).headed(same, frame)
        } else {
            let moves = format!("{same}. {frame}");
            Said::new(format!("{values} {over}"), moves.clone())
                .headed(values, format!("{}. {moves}", capital(&over)))
        }
    }

    /// Count the same changes that the rows show. Relative size is only for
    /// choosing which increases or decreases to name.
    fn movers(&self, readings: &[(&Item, &Metric, Reading)], days: Days<'_>, shown: usize) -> Said {
        let (mut up, mut down, mut level) = (0, 0, 0);
        let (mut early, mut short, mut gaps) = (0, 0, 0);
        let mut moves = vec![];
        for (item, metric, reading) in readings {
            let change = match &reading.change {
                Ok(change) => change,
                Err(why) => {
                    match why {
                        NoChange::TooEarly => early += 1,
                        NoChange::TooShort => short += 1,
                        NoChange::Gaps => gaps += 1,
                    }
                    continue;
                }
            };
            match change.direction {
                Direction::Up => up += 1,
                Direction::Down => down += 1,
                Direction::Level => {
                    level += 1;
                    continue;
                }
            }
            let delta = change.now - change.before;
            let grown = (change.before > 0.0).then(|| delta / change.before);
            let size = grown.unwrap_or_else(|| delta.signum());
            moves.push(Move {
                noun: self.noun(item),
                grown,
                direction: change.direction,
                good: if metric.higher_is_better { size } else { -size },
            });
        }
        let over = self.over(readings[0].0, days, None);
        let all = count(shown, "number");
        let mut detail = vec![];
        let compared = [(up, "up"), (down, "down"), (level, "level")];
        let mut compared = compared.into_iter().filter(|(n, _)| *n > 0).peekable();
        if let Some(&(n, _)) = compared.peek() {
            let is = if n == 1 { "is" } else { "are" };
            let counts: Vec<_> = compared
                .map(|(n, way)| format!("{} {way}", number(n)))
                .collect();
            let counts = list(&counts).replacen(' ', &format!(" {is} "), 1);
            detail.push(format!("Of the {all} {over}, {counts}"));
        }
        if early > 0 {
            detail.push(format!("It's too early to compare {}", number(early)));
        }
        if short > 0 {
            detail.push(format!(
                "There's too little history to compare {}",
                number(short)
            ));
        }
        if gaps > 0 {
            detail.push(format!("Too many gaps to compare {}", number(gaps)));
        }
        if shown > readings.len() {
            detail.push(format!("No reading for {}", number(shown - readings.len())));
        }
        if moves.is_empty() {
            let point = if level == 0 {
                format!("No comparison for the {all} {over}")
            } else {
                detail.remove(0)
            };
            return Said::new(point, (!detail.is_empty()).then(|| detail.join(". ")));
        }
        moves.sort_by(|a, b| b.good.total_cmp(&a.good));
        let first = &moves[0];
        let strong = moves
            .iter()
            .take(2)
            .filter(|it| it.good > 0.0 && it.did() == first.did());
        let names: Vec<_> = strong.map(|it| it.noun.clone()).collect();
        let point = if names.is_empty() {
            moves.last().unwrap().says()
        } else {
            let point = did(&list(&names), names.len() > 1, first.did());
            match moves.last().filter(|it| it.good < 0.0) {
                Some(worst) => format!("{point}, {}", worst.says()),
                None => point,
            }
        };
        Said::new(capital(&point), detail.join(". "))
    }
}

/// How one of many numbers moved.
struct Move {
    noun: String,
    /// 0.93 for 93% more.
    grown: Option<f64>,
    direction: Direction,
    /// The same, with less of something bad as something good.
    good: f64,
}

impl Move {
    fn did(&self) -> &'static str {
        let Some(grown) = self.grown else {
            return if self.direction == Direction::Up {
                "up"
            } else {
                "down"
            };
        };
        match grown {
            it if it > 2.2 => "more than tripled",
            it if it > 1.8 => "about tripled",
            it if it > 1.2 => "more than doubled",
            it if it > 0.8 => "about doubled",
            it if it > 0.0 => "up",
            it if it < -0.4 && it > -0.6 => "about halved",
            _ => "down",
        }
    }

    fn says(&self) -> String {
        did(&self.noun, self.noun.ends_with('s'), self.did())
    }
}

fn did(noun: &str, many: bool, what: &str) -> String {
    match (what, many || noun.ends_with('s')) {
        ("up" | "down", true) => format!("{noun} are {what}"),
        ("up" | "down", false) => format!("{noun} is {what}"),
        _ => format!("{noun} {what}"),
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

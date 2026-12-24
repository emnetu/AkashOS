//! What metrics and charts share. Words are on paper and numbers are sand, so these
//! stand straight on the wall without a sheet. The sentence about a number is the card:
//! it starts with the figure, set large, and follows whoever moves along the chart.

use akash_figures::{Direction, Goal, Line, Now, Part, Reading, TimeTick, Window, Written};
use akash_proto::{Card, DrillTarget, Item, ItemBody, Metric, Rollup};
use leptos::{ev, html, prelude::*};

use super::{
    Around, Desk, Drill,
    format::{Clock, capital, count, typeset},
    grain::Shape,
};

/// One metric, over the days its card asks for.
#[derive(Clone)]
pub struct Asked {
    pub item: Item,
    pub metric: Metric,
    pub window: Window,
    /// The moment the view was made, which its numbers are read for.
    pub clock: Clock,
    /// What the view says about it, when this is the place to say it.
    pub said: Option<String>,
    /// Whether the view says which days were compared.
    pub compared: bool,
}

impl Asked {
    pub fn all(card: &Card, around: &Around) -> Vec<Self> {
        let offset_min = Desk::expect().clock.get_untracked().offset_min;
        Self::of(card, around, offset_min)
    }

    pub fn of(card: &Card, around: &Around, offset_min: i32) -> Vec<Self> {
        let clock = Clock {
            now_ms: around.made_ms,
            offset_min,
        };
        let now = Now {
            ms: clock.now_ms,
            offset_min: clock.offset_min,
        };
        let window = Window::of(card, now);
        let said = around.said.as_ref().or(card.note.as_ref());
        let metrics = card.items.iter().filter_map(|item| match &item.body {
            ItemBody::Metric(metric) => Some(Self {
                item: item.clone(),
                metric: metric.clone(),
                window,
                clock,
                said: said.cloned(),
                compared: around.compared,
            }),
            _ => None,
        });
        metrics.collect()
    }

    pub fn name(&self) -> String {
        typeset(&self.item.title)
    }

    pub fn reading(&self) -> Option<Reading> {
        Reading::of(&self.metric, self.window)
    }

    /// The figure's own sentence, without the figure it starts with, and what still has
    /// to be said about the change.
    pub fn told(&self, reading: &Reading) -> (String, Option<String>) {
        let fairly = self.fairly(reading).filter(|_| !self.compared);
        let Some(said) = &self.said else {
            let mut told = self.measure(reading);
            for more in [aim(reading), self.moved(reading)].into_iter().flatten() {
                told = format!("{told} {more}");
            }
            return (told, fairly);
        };
        let figure = reading.text.to_string();
        let rest = said
            .strip_prefix(&figure)
            .and_then(|rest| rest.strip_prefix(' '));
        // A figure nobody mentions has to say what it is.
        let what = (!said.contains(&figure)).then(|| self.measure(reading));
        let more = [what, fairly].into_iter().flatten();
        let more = more.reduce(|a, b| format!("{a} {b}"));
        (typeset(rest.unwrap_or(said)), more)
    }

    /// "Moth preorders in the last 30 days."
    fn measure(&self, reading: &Reading) -> String {
        let (name, over) = (self.name(), self.over(reading));
        match self.metric.rollup {
            Rollup::Last if self.window.ended_days_ago == 0 => format!("{name} now."),
            Rollup::Mean if self.window.days > 1 => format!("{name}, on average {over}."),
            _ => format!("{name} {over}."),
        }
    }

    /// "in the last 7 days", "yesterday", "from 14 to 20 December".
    fn over(&self, reading: &Reading) -> String {
        let (days, ago) = (
            i64::from(self.window.days),
            i64::from(self.window.ended_days_ago),
        );
        match (days, ago) {
            (1, 0) if reading.unfinished => "so far today".into(),
            (1, _) => self.when((reading.to_ms, reading.to_ms), false),
            // Nothing was recorded before that.
            (_, 0) if self.clock.days_away(reading.from_ms) > 1 - days => {
                format!("since {}", self.clock.day(reading.from_ms))
            }
            (_, 0) => format!("in the last {days} days"),
            _ => format!("from {}", self.clock.span(reading.from_ms, reading.to_ms)),
        }
    }

    /// "yesterday", "on Thursday 22 January", "from 14 to 20 January".
    pub fn when(&self, (from_ms, to_ms): (i64, i64), unfinished: bool) -> String {
        match self.clock.days_away(to_ms) {
            _ if from_ms != to_ms => format!("from {}", self.clock.span(from_ms, to_ms)),
            0 if unfinished => "so far today".into(),
            0 => "today".into(),
            -1 => "yesterday".into(),
            _ => format!("on {}", self.date(to_ms)),
        }
    }

    /// "Today", "Thursday 22 January".
    pub fn date(&self, at_ms: i64) -> String {
        let (date, month) = self.clock.date(at_ms);
        match self.clock.days_away(at_ms) {
            -1..=0 => self.clock.named(at_ms).into(),
            _ => format!("{} {date} {month}", self.clock.weekday(at_ms)),
        }
    }

    /// Where a line starts or stops: "5 January", or "Wednesday" when that is enough.
    pub fn end(&self, at_ms: i64) -> String {
        let (date, month) = self.clock.date(at_ms);
        match self.clock.days_away(at_ms) {
            -6..=0 => self.clock.named(at_ms).into(),
            _ => format!("{date} {month}"),
        }
    }

    /// "22 Jan", or "28 Jan to 3 Feb", for the top of a chart.
    pub fn short(&self, (from_ms, to_ms): (i64, i64)) -> String {
        let brief = |at_ms: i64| {
            let (date, month) = self.clock.date(at_ms);
            format!("{date} {}", &month[..3])
        };
        if from_ms == to_ms {
            self.clock.day(to_ms)
        } else {
            format!("{} to {}", brief(from_ms), brief(to_ms))
        }
    }

    /// "Up 93% on the 30 days before."
    fn moved(&self, reading: &Reading) -> Option<String> {
        let change = reading.change.as_ref().ok()?;
        if change.over.is_some() {
            return None;
        }
        let before = match (self.window.days, self.window.against) {
            (_, Some(days)) => same_days(days),
            (1, None) => "the day before".into(),
            (days, None) => format!("the {days} days before"),
        };
        Some(match change.direction {
            Direction::Level => format!("About the same as {before}."),
            _ => format!("{} on {before}.", capital(&change.to_string())),
        })
    }

    /// Which days were compared, when that is not all of them.
    pub fn fairly(&self, reading: &Reading) -> Option<String> {
        let counting = reading.unfinished && self.window.days > 1;
        let compared = reading.change.as_ref().ok().and_then(|change| {
            let over = change.over.as_ref()?;
            let moved = capital(&change.to_string());
            Some(if reading.unfinished {
                format!(
                    "{moved} over the {} finished days.",
                    count(change.days as i64)
                )
            } else {
                format!("{moved} over the {over} that have numbers.")
            })
        });
        match (counting, compared) {
            (true, Some(compared)) => Some(format!("Today is still counting. {compared}")),
            (true, None) => Some("Today is still counting.".into()),
            (false, compared) => compared,
        }
    }

    /// A day under a chart: "Wed", or "15 Jan" when there are too many for that.
    pub fn below(&self, at_ms: i64) -> String {
        let (date, month) = self.clock.date(at_ms);
        match self.clock.days_away(at_ms) {
            0 => "Today".into(),
            _ if self.window.days <= 14 => self.clock.weekday(at_ms)[..3].into(),
            _ => format!("{date} {}", &month[..3]),
        }
    }
}

/// The days that a calendar month and the like is held against, so many days earlier.
pub fn same_days(earlier: u16) -> String {
    let before = match earlier {
        7 => "week",
        28..=31 => "month",
        89..=92 => "quarter",
        365..=366 => "year",
        _ => return format!("the same days {earlier} days earlier"),
    };
    format!("the same days the {before} before")
}

/// "1 h 20 min short of the goal of 7 h 30 min."
fn aim(reading: &Reading) -> Option<String> {
    let goal = reading.goal.as_ref()?;
    Some(match &goal.apart {
        None => format!("Right on the goal of {}.", goal.text),
        Some(apart) if reading.value > goal.target => {
            format!("{apart} over the goal of {}.", goal.text)
        }
        Some(apart) => format!("{apart} short of the goal of {}.", goal.text),
    })
}

/// "Three of seven days reached it."
pub fn reached(goal: &Goal) -> Option<String> {
    let days = count(goal.days as i64);
    match (goal.days_met, goal.days) {
        (_, 0 | 1) => None,
        (met, all) if met == all => Some(format!("All {days} days reached it.")),
        (0, _) => Some(format!("Not one of the {days} days reached it.")),
        (met, _) => Some(format!(
            "{} of {days} days reached it.",
            capital(&count(met as i64))
        )),
    }
}

/// A card about days nobody recorded.
pub fn silence(asked: &Asked) -> impl IntoView + use<> {
    let id = asked.item.id.clone();
    view! {
        <div class="reading" data-testid="item" data-item-id=id.0>
            <p class="gist">{format!("Nothing was recorded for {} then.", asked.name())}</p>
        </div>
    }
}

/// A number with its units set smaller.
pub fn figure(written: &Written) -> impl IntoView + use<> {
    let parts: Vec<_> = written
        .parts
        .iter()
        .map(|part| match part {
            Part::Digits(digits) => view! { <b>{digits.clone()}</b> }.into_any(),
            Part::Unit(unit) => {
                let sign = !unit.starts_with('/') && !unit.contains(char::is_alphabetic);
                view! { <small data-sign=sign.to_string()>{unit.clone()}</small> }.into_any()
            }
        })
        .collect();
    view! { <span class="figure">{parts}</span> }
}

/// The figure and its sentence. While somebody points at a day, they are about that day.
#[component]
pub fn Told(
    text: Written,
    said: String,
    #[prop(optional_no_strip)] more: Option<String>,
    /// Where the sentence leads, when it does.
    #[prop(optional_no_strip)]
    open: Option<DrillTarget>,
    #[prop(optional, into)] pointed: Option<Signal<Option<(Written, String)>>>,
    #[prop(optional)] node: NodeRef<html::Div>,
) -> impl IntoView {
    let pointed = move || pointed.and_then(|pointed| pointed.get());
    let all = view! {
        {figure(&text)}
        " "
        <span class="gist">{said}</span>
    };
    view! {
        <div
            class="told"
            data-pointed=move || pointed().is_some().to_string()
            node_ref=node
        >
            <h3 class="told-all">
                {match open {
                    Some(to) => view! {
                        <Drill class="told-open" to>
                            {all}
                        </Drill>
                    }
                        .into_any(),
                    None => all.into_any(),
                }}
            </h3>
            <p class="told-day" aria-hidden="true">
                {move || {
                    pointed()
                        .map(|(text, said)| {
                            view! {
                                {figure(&text)}
                                <span class="gist">{said}</span>
                            }
                        })
                }}
            </p>
            {more.map(|more| view! { <p class="told-more small">{more}</p> })}
        </div>
    }
}

/// Something to move along, by pointer or by arrow keys. A click holds the place.
#[component]
pub fn Along(
    class: &'static str,
    label: String,
    #[prop(into)] last: Signal<usize>,
    at: RwSignal<Option<usize>>,
    #[prop(into)] nearest: Callback<f64, usize>,
    /// What there is at a place, in words.
    #[prop(into)]
    tell: Callback<usize, String>,
    children: Children,
) -> impl IntoView {
    let node = NodeRef::<html::Div>::new();
    let point = move |ev: ev::PointerEvent| {
        if let Some(node) = node.get_untracked() {
            let x = f64::from(ev.client_x()) - node.get_bounding_client_rect().left();
            at.set(Some(nearest.run(x)));
        }
    };
    let leave = move |_| {
        let held = document().active_element();
        if held.as_ref() != node.get_untracked().as_deref().map(AsRef::as_ref) {
            at.set(None);
        }
    };
    let step = move |ev: ev::KeyboardEvent| {
        let last = last.get_untracked();
        let from = at.get_untracked().unwrap_or(last);
        let to = match ev.key().as_str() {
            "ArrowLeft" | "ArrowDown" => from.saturating_sub(1),
            "ArrowRight" | "ArrowUp" => from + 1,
            "PageDown" => from.saturating_sub(7),
            "PageUp" => from + 7,
            "Home" => 0,
            "End" => last,
            _ => return,
        };
        ev.prevent_default();
        at.set(Some(to.min(last)));
    };
    view! {
        <div
            class=class
            role="slider"
            tabindex="0"
            aria-label=label
            aria-valuemin="0"
            aria-valuemax=move || last.get().to_string()
            aria-valuenow=move || at.get().unwrap_or(last.get()).to_string()
            aria-valuetext=move || tell.run(at.get().unwrap_or(last.get()))
            data-at=move || at.get().is_some().to_string()
            node_ref=node
            on:pointermove=point
            on:pointerdown=point
            on:pointerleave=leave
            on:focus=move |_| at.update(|at| {
                at.get_or_insert(last.get_untracked());
            })
            on:blur=move |_| at.set(None)
            on:keydown=step
        >
            {children()}
        </div>
    }
}

/// The ground under a line, with the line on it. What came before the first day goes on
/// out of sight, and a day that is not over gives out towards its end.
pub fn hill(line: &Line, wide: f32, fade: f32) -> Vec<Shape> {
    let today = match line.spots.as_slice() {
        [.., before, last] if last.unfinished => last.x - before.x,
        _ => 0.0,
    };
    let whole = format!("{}{}", line.path, line.tail);
    vec![
        Shape::hill(&whole, line.baseline).fade(fade, (today as f32).max(24.0)),
        Shape::thread(&line.path, wide).fade(fade, 0.0),
        Shape::dashed(&line.gaps, wide),
        Shape::dashed(&line.tail, wide).fade(0.0, 12.0),
    ]
}

/// Days under a chart, each at its place.
pub fn days(asked: &Asked, ticks: Vec<TimeTick>) -> impl IntoView + use<> {
    let days: Vec<_> = ticks
        .into_iter()
        .map(|tick| (tick.x, asked.below(tick.at_ms)))
        .collect();
    days.into_iter()
        .map(|(x, day)| view! { <span style=("--x", px(x))>{day}</span> })
        .collect_view()
}

pub fn px(length: f64) -> String {
    format!("{length:.1}px")
}

/// How many CSS pixels a rem is.
pub fn rem() -> f64 {
    let root = document().document_element();
    let style = root.and_then(|root| window().get_computed_style(&root).ok().flatten());
    style
        .and_then(|style| style.get_property_value("font-size").ok())
        .and_then(|size| size.trim_end_matches("px").parse().ok())
        .unwrap_or(16.0)
}

#[cfg(test)]
mod tests {
    use akash_proto::{Point, Unit};

    use super::*;

    const DAY: i64 = 86_400_000;
    /// Tuesday 3 February 2026.
    const TODAY: i64 = 1_770_076_800_000;

    /// Two weeks of a metric that ends today, or `ago` days before.
    fn asked(rollup: Rollup, values: [f64; 14], days: u16, ago: u16) -> Asked {
        let points = values.iter().zip(-13_i64..);
        let metric = Metric {
            unit: Unit::Count,
            points: points
                .map(|(value, day)| Point {
                    at_ms: TODAY + day * DAY,
                    value: *value,
                })
                .collect(),
            step_ms: DAY,
            goal: None,
            higher_is_better: true,
            rollup,
            story: None,
        };
        let clock = Clock {
            now_ms: TODAY + 10 * 3_600_000,
            offset_min: 0,
        };
        let now = Now {
            ms: clock.now_ms,
            offset_min: 0,
        };
        Asked {
            item: Item {
                id: "lamps".into(),
                title: "Lamps sold".into(),
                created_ms: 0,
                updated_ms: 0,
                tags: Vec::new(),
                links: Vec::new(),
                sample: true,
                body: ItemBody::Metric(metric.clone()),
            },
            metric,
            window: Window::last(days, now).ending(ago),
            clock,
            said: None,
            compared: false,
        }
    }

    const EVEN: [f64; 14] = [10.0; 14];

    fn told(asked: &Asked) -> (String, Option<String>) {
        asked.told(&asked.reading().expect("there are numbers"))
    }

    #[test]
    fn a_figure_is_not_said_twice() {
        let mut asked = asked(Rollup::Sum, EVEN, 7, 0);
        asked.said = Some("70 lamps in the last 7 days. It's level.".into());
        assert_eq!(told(&asked).0, "lamps in the last 7 days. It’s level.");
        asked.said = Some("700 is what we hoped for.".into());
        assert_eq!(told(&asked).0, "700 is what we hoped for.");
        asked.said = Some("A quiet week.".into());
        let more = told(&asked).1.expect("nothing says what 70 is");
        assert!(more.starts_with("Lamps sold in the last 7 days."), "{more}");
    }

    #[test]
    fn a_card_on_its_own_says_what_was_compared() {
        let mut values = EVEN;
        values[7..13].fill(20.0);
        let (said, more) = told(&asked(Rollup::Sum, values, 7, 0));
        assert_eq!(said, "Lamps sold in the last 7 days.");
        let more = more.expect("today is not over");
        assert_eq!(
            more,
            "Today is still counting. Up 100% over the six finished days."
        );
        let (said, more) = told(&asked(Rollup::Last, values, 7, 0));
        assert!(said.starts_with("Lamps sold now."), "{said}");
        assert_eq!(more, None);
    }

    #[test]
    fn days_that_are_over_have_dates() {
        let (said, more) = told(&asked(Rollup::Sum, EVEN, 7, 2));
        assert_eq!(said, "Lamps sold from 26 January to 1 February.");
        assert_eq!(more, None);
        let (said, _) = told(&asked(Rollup::Sum, EVEN, 1, 1));
        assert!(said.starts_with("Lamps sold yesterday."), "{said}");
    }
}

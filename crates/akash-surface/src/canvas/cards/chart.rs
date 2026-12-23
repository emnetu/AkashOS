//! One number over time, as a ridge or as columns of sand. Its figure stands where the
//! sky is empty, and follows whoever moves along the days.

use akash_figures::{Bars, Frame, Line, Tick, TimeTick, Written};
use akash_proto::Card;
use leptos::{html, prelude::*};

use super::{
    Around,
    grain::{Grain, MIST, Shape},
    measure::{Along, Asked, Told, days, hill, px, reached, rem, silence},
    range::Range,
};

/// In rem: room over the ridge for what is written on its peak, over a goal for its name,
/// and at the right for the scale.
const HEAD: f64 = 2.6;
const NAME: f64 = 1.5;
const SCALE: f64 = 2.9;

pub fn draw(card: Card, around: &Around) -> impl IntoView {
    let asked = Asked::all(&card, around);
    let form = match card.variant.as_str() {
        "compare" => return view! { <Range asked compare=true /> }.into_any(),
        "bars" => Form::Columns,
        _ => Form::Ridge,
    };
    let asked = asked.into_iter().next();
    asked.map(|asked| view! { <Chart asked form /> }).into_any()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Ridge,
    Columns,
    /// Columns with something to reach.
    Goal,
}

impl Asked {
    /// Whether there is room to write every value under its column.
    fn few(&self, form: Form) -> bool {
        form == Form::Goal && self.window.days <= 7
    }
}

/// A chart, laid out in its box.
#[derive(Debug, Clone, PartialEq)]
enum Drawn {
    Ridge(Line),
    Columns(Bars),
}

/// One day of a chart, or the days a column stands for.
struct Stop {
    x: f64,
    y: f64,
    span: (i64, i64),
    value: f64,
    text: Written,
    unfinished: bool,
}

impl Drawn {
    fn of(asked: &Asked, form: Form, (width, height): (f64, f64)) -> Option<Self> {
        if width <= 0.0 {
            return None;
        }
        let rem = rem();
        // Values that are written under their columns need no scale.
        let (head, scale) = if asked.few(form) {
            (NAME, 0.0)
        } else {
            (HEAD, SCALE)
        };
        let frame = Frame::new(width, height).inset(head * rem, scale * rem, 0.0, 0.0);
        if form == Form::Ridge {
            return Line::of(&asked.metric, asked.window, frame).map(Self::Ridge);
        }
        let gap = frame.width / f64::from(asked.window.days) * 0.3;
        let gap = gap.clamp(3.0, 1.2 * rem);
        Bars::of(&asked.metric, asked.window, frame, gap).map(Self::Columns)
    }

    fn last(&self) -> usize {
        match self {
            Self::Ridge(line) => line.spots.len() - 1,
            Self::Columns(bars) => bars.bars.len() - 1,
        }
    }

    fn stop(&self, at: usize) -> Option<Stop> {
        Some(match self {
            Self::Ridge(line) => {
                let spot = line.spots.get(at)?;
                Stop {
                    x: spot.x,
                    y: spot.y,
                    span: (spot.at_ms, spot.at_ms),
                    value: spot.value,
                    text: spot.text.clone(),
                    unfinished: spot.unfinished,
                }
            }
            Self::Columns(bars) => {
                let bar = bars.bars.get(at)?;
                Stop {
                    x: bar.x + bar.width / 2.0,
                    y: bar.y,
                    span: (bar.from_ms, bar.to_ms),
                    value: bar.value,
                    text: bar.text.clone(),
                    unfinished: bar.unfinished,
                }
            }
        })
    }

    fn nearest(&self, x: f64) -> usize {
        match self {
            Self::Ridge(line) => line.nearest(x),
            Self::Columns(bars) => bars.nearest(x),
        }
    }

    fn best(&self) -> Option<usize> {
        match self {
            Self::Ridge(line) => line.best,
            Self::Columns(bars) => bars.best,
        }
    }

    /// The highest of all, where there is nothing but sky above to write on.
    fn peak(&self) -> Option<usize> {
        let heights = (0..=self.last()).filter_map(|at| Some((at, self.stop(at)?.y)));
        heights
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(at, _)| at)
    }

    fn goal(&self) -> Option<f64> {
        match self {
            Self::Ridge(line) => line.goal,
            Self::Columns(bars) => bars.goal,
        }
    }

    /// What the goal's line stands for, which is not the goal of the whole window.
    fn aim(&self, asked: &Asked) -> Option<Written> {
        match self {
            Self::Ridge(_) => {
                let goal = asked.metric.goal?;
                Some(Written::full(goal, &asked.metric.unit))
            }
            Self::Columns(bars) => bars.aim.clone(),
        }
    }

    fn baseline(&self) -> f64 {
        match self {
            Self::Ridge(line) => line.baseline,
            Self::Columns(bars) => bars.baseline,
        }
    }

    fn ticks(&self) -> Vec<Tick> {
        match self {
            Self::Ridge(line) => line.ticks(3),
            Self::Columns(bars) => bars.ticks(3),
        }
    }

    fn days(&self, most: usize) -> Vec<TimeTick> {
        match self {
            Self::Ridge(line) => line.days(most),
            Self::Columns(bars) => bars.days(most),
        }
    }

    fn shapes(&self, form: Form) -> Vec<Shape> {
        let bars = match self {
            Self::Ridge(line) => return hill(line, 1.75, 28.0),
            Self::Columns(bars) => bars,
        };
        let picked = |at: usize| match form {
            Form::Goal => bars.bars[at].met,
            _ => bars.best == Some(at),
        };
        let columns = bars.bars.iter().enumerate();
        columns
            .filter(|(_, bar)| bar.height > 0.0)
            .flat_map(|(at, bar)| {
                let (x, y, wide) = (bar.x, bar.y, bar.width);
                let level = format!(
                    "M{x} {y} C{} {y} {} {y} {} {y}",
                    x + wide / 3.0,
                    x + wide / 1.5,
                    x + wide
                );
                let (top, whole) = if bar.unfinished || bar.partial {
                    (Shape::dashed(&level, 2.0), 0.5)
                } else {
                    (Shape::thread(&level, 2.0), 1.0)
                };
                let sand = Shape::fall((x, y, wide, bar.height)).weigh(whole);
                [sand, top].map(|shape| shape.pick(picked(at)))
            })
            .collect()
    }

    /// The top of everything that is drawn, from left to right. A goal is a line all the
    /// way across, and `named` says whether its value is written on the peak.
    fn skyline(&self, named: bool) -> Vec<(f64, f64)> {
        let peak = self.peak().filter(|_| named);
        let goal = self.goal().unwrap_or(f64::INFINITY);
        (0..=self.last())
            .filter_map(|at| Some((at, self.stop(at)?)))
            .map(|(at, stop)| match self {
                _ if peak == Some(at) => (stop.x - 4.0 * MIST, stop.y - 3.8 * MIST),
                Self::Ridge(_) => (stop.x, stop.y),
                Self::Columns(bars) => (bars.bars[at].x, stop.y),
            })
            .map(|(x, y)| (x, y.min(goal)))
            .collect()
    }
}

/// How far a chart can slide up under the text at its left before the two would touch.
/// Less than nothing when what is written on its peak needs more room than there is.
fn lift(skyline: &[(f64, f64)], (width, height): (f64, f64)) -> f64 {
    const AIR: f64 = 18.0;
    let under = skyline.iter().filter(|(x, _)| *x < width + AIR);
    let highest = under.map(|(_, y)| *y).fold(f64::INFINITY, f64::min);
    (highest - AIR).clamp(-2.0 * AIR, height - AIR)
}

#[component]
pub fn Chart(asked: Asked, form: Form) -> impl IntoView {
    let Some(reading) = asked.reading() else {
        return silence(&asked).into_any();
    };
    let id = asked.item.id.clone();
    let label = format!("{} by day", asked.name());
    let (said, fairly) = asked.told(&reading);
    let goal = reading.goal.as_ref().filter(|_| form == Form::Goal);
    let more = [goal.and_then(reached), fairly];
    let more = more.into_iter().flatten().reduce(|a, b| format!("{a} {b}"));
    let few = asked.few(form);

    let asked = StoredValue::new(asked);
    let size = RwSignal::new((0.0, 0.0));
    let at = RwSignal::new(None::<usize>);
    let drawn = Memo::new(move |_| asked.with_value(|asked| Drawn::of(asked, form, size.get())));
    let shapes =
        Signal::derive(move || drawn.with(|drawn| drawn.as_ref().map(|drawn| drawn.shapes(form))));
    let shapes = Signal::derive(move || shapes.get().unwrap_or_default());

    let text = NodeRef::<html::Div>::new();
    let lifted = RwSignal::new(0.0);
    let beside = RwSignal::new(0.0);
    Effect::new(move |_| {
        let Some(text) = text.get() else { return };
        let text = (text.offset_width().into(), text.offset_height().into());
        let far = drawn.with(|drawn| drawn.as_ref().map(|drawn| lift(&drawn.skyline(!few), text)));
        lifted.set(far.unwrap_or_default());
        beside.set(text.0);
    });

    let when = move |stop: &Stop| asked.with_value(|asked| asked.when(stop.span, stop.unfinished));
    let pointed = Signal::derive(move || {
        let at = at.get()?;
        drawn.with(|drawn| {
            let drawn = drawn.as_ref()?;
            let stop = drawn.stop(at)?;
            let best = if drawn.best() == Some(at) {
                ", the best"
            } else {
                ""
            };
            let name = asked.with_value(Asked::name);
            Some((stop.text.clone(), format!("{name} {}{best}", when(&stop))))
        })
    });
    let tell = move |at: usize| {
        let stop = drawn.with(|drawn| drawn.as_ref()?.stop(at));
        stop.map_or_else(String::new, |stop| format!("{} {}", stop.text, when(&stop)))
    };
    let last = Signal::derive(move || drawn.with(|d| d.as_ref().map_or(0, Drawn::last)));
    let place = move || {
        let at = at.get()?;
        drawn.with(|drawn| {
            let drawn = drawn.as_ref()?;
            let stop = drawn.stop(at)?;
            Some((stop.x, stop.y, drawn.baseline() - stop.y))
        })
    };
    let place = Memo::new(move |before: Option<&(f64, f64, f64)>| {
        place().or(before.copied()).unwrap_or_default()
    });

    let scale = move || {
        let ticks = drawn.with(|drawn| drawn.as_ref().filter(|_| !few).map(Drawn::ticks));
        ticks
            .unwrap_or_default()
            .into_iter()
            .map(|tick| {
                // Nothing is ruled through the text.
                let from = move || {
                    let clear = tick.y > lifted.get() + 8.0;
                    px(if clear { 0.0 } else { beside.get() + 18.0 })
                };
                view! {
                    <li style=("--y", px(tick.y)) style=("--from", from)>
                        <i></i>
                        <span>{tick.text.to_string()}</span>
                    </li>
                }
            })
            .collect_view()
    };
    let target = move || {
        let line = drawn.with(|drawn| {
            let drawn = drawn.as_ref()?;
            drawn.goal().zip(asked.with_value(|asked| drawn.aim(asked)))
        });
        line.map(|(y, aim)| {
            view! {
                <p class="aim small" style=("--y", px(y))>
                    <i></i>
                    <span>{format!("Goal {aim}")}</span>
                </p>
            }
        })
    };
    let peak = move || {
        let stop = drawn.with(|drawn| {
            let drawn = drawn.as_ref()?;
            drawn.stop(drawn.peak()?)
        });
        stop.filter(|_| !few).map(|stop| {
            let day = asked.with_value(|asked| asked.short(stop.span));
            view! {
                <p class="peak small" style=("--x", px(stop.x)) style=("--y", px(stop.y))>
                    <b>{stop.text.to_string()}</b>
                    {day}
                </p>
            }
        })
    };
    let open = move || {
        let stop = drawn.with(|drawn| {
            let drawn = drawn.as_ref()?;
            drawn.stop(drawn.last())
        });
        stop.filter(|stop| stop.unfinished && form == Form::Ridge)
            .map(|stop| {
                view! {
                    <i class="dot" data-open="true" style=("--x", px(stop.x)) style=("--y", px(stop.y))></i>
                }
            })
    };
    let below = move || {
        let across = size.get().0 / rem();
        if few {
            return valued(asked, drawn, across).into_any();
        }
        let most = ((across / 4.6) as usize).clamp(2, 7);
        let ticks = drawn.with(|drawn| drawn.as_ref().map(|drawn| drawn.days(most)));
        ticks
            .map(|ticks| asked.with_value(|asked| days(asked, ticks)))
            .into_any()
    };
    let each = move || {
        let long = drawn.with(|drawn| match drawn {
            Some(Drawn::Columns(bars)) => Some(Written::length(bars.each_ms)),
            _ => None,
        });
        long.map(|long| long.to_string())
            .filter(|long| long != "1 day")
            .map(|long| view! { <p class="each small quiet">{format!("Each column is {long}.")}</p> })
    };
    view! {
        <div
            class="reading chart"
            data-testid="item"
            data-item-id=id.0
            data-form=format!("{form:?}").to_lowercase()
            data-few=few.to_string()
            style=("--lift", move || px(lifted.get()))
        >
            <Told text=reading.text said more pointed node=text />
            <Along
                class="plot"
                label
                last
                at
                nearest=move |x| {
                    drawn.with(|drawn| drawn.as_ref().map_or(0, |drawn| drawn.nearest(x)))
                }
                tell
            >
                <ul class="scale small" aria-hidden="true">
                    {scale}
                </ul>
                <Grain shapes size foot=MIST />
                {target}
                {peak}
                {open}
                <span
                    class="here"
                    aria-hidden="true"
                    style=("--x", move || px(place.get().0))
                    style=("--y", move || px(place.get().1))
                    style=("--deep", move || px(place.get().2))
                >
                    <i></i>
                </span>
            </Along>
            <p class="days small" aria-hidden="true">
                {below}
            </p>
            {each}
        </div>
    }
    .into_any()
}

/// Every day with its value, as short as `across`, the width in rem, asks for.
fn valued(
    asked: StoredValue<Asked>,
    drawn: Memo<Option<Drawn>>,
    across: f64,
) -> impl IntoView + use<> {
    let stops = drawn.with(|drawn| {
        let drawn = drawn.as_ref()?;
        Some(
            (0..=drawn.last())
                .filter_map(|at| drawn.stop(at))
                .collect::<Vec<_>>(),
        )
    });
    let stops = stops.unwrap_or_default();
    let tight = across < 4.6 * stops.len() as f64;
    let days = stops.into_iter().map(|stop| {
        let (day, value) = asked.with_value(|asked| {
            let short = Written::short(stop.value, &asked.metric.unit);
            let value = if tight { short } else { stop.text };
            (asked.below(stop.span.1), value)
        });
        view! {
            <span style=("--x", px(stop.x))>
                <b>{value.to_string()}</b>
                {day}
            </span>
        }
    });
    days.collect_view()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chart_slides_up_until_it_meets_the_text() {
        let text = (100.0, 80.0);
        let rising = [(0.0, 90.0), (60.0, 70.0), (110.0, 60.0), (200.0, 5.0)];
        assert_eq!(lift(&rising, text), 42.0);
        assert_eq!(lift(&[(0.0, 400.0), (300.0, 0.0)], text), 62.0);
        assert_eq!(lift(&[(0.0, 10.0), (300.0, 90.0)], text), -8.0);
        assert_eq!(lift(&[(300.0, 9.0)], text), 62.0);
    }
}

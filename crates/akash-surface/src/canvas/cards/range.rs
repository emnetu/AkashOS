//! Several numbers as ridges, one behind the other in the same air. A day is in the same
//! place in all of them, so what moves together can be seen to.

use akash_figures::{Compare, Frame, Line, Reading};
use akash_proto::{DrillTarget, Metric};
use leptos::prelude::*;

use super::{
    Drill,
    format::{capital, count},
    grain::{Grain, MIST, Shape},
    measure::{Along, Asked, days, figure, hill, px, rem},
};

/// How high a ridge can be, in rem, and the room at the right for the scale.
const STRIP: (f64, f64) = (4.9, 0.4);
const COMPARE: (f64, f64) = (6.6, 2.9);
/// Ridges further back have less grain.
const FAR: f32 = 0.68;

#[derive(Debug, Clone, PartialEq)]
struct Drawn {
    lines: Vec<Option<Line>>,
    compare: Compare,
}

impl Drawn {
    fn of(asked: &[Asked], size: (f64, f64), (high, scale): (f64, f64)) -> Option<Self> {
        let (width, height) = size;
        let first = asked.first().filter(|_| width > 0.0)?;
        let (rem, row) = (rem(), height / asked.len() as f64);
        let head = (row - high * rem).max(0.0) + 6.0;
        let frame = |at: usize| Frame {
            top: at as f64 * row + head,
            ..Frame::new(width, row).inset(head, scale * rem, 0.0, 0.0)
        };
        let metrics: Vec<&Metric> = asked.iter().map(|asked| &asked.metric).collect();
        let lines = asked.iter().enumerate();
        Some(Self {
            lines: lines
                .map(|(at, asked)| Line::of(&asked.metric, asked.window, frame(at)))
                .collect(),
            compare: Compare::of(&metrics, first.window, frame(0))?,
        })
    }

    fn shapes(&self) -> Vec<Shape> {
        let near = |at: usize| match self.lines.len() {
            0 | 1 => 1.0,
            all => FAR + (1.0 - FAR) * at as f32 / (all - 1) as f32,
        };
        let lines = self.lines.iter().enumerate();
        lines
            .filter_map(|(at, line)| Some((near(at), line.as_ref()?)))
            .flat_map(|(near, line)| {
                hill(line, 1.5, 20.0)
                    .into_iter()
                    .map(move |shape| shape.weigh(near))
            })
            .collect()
    }

    /// Where a metric is on one of the days, if it has anything for it.
    fn spot(&self, metric: usize, stop: usize) -> Option<&akash_figures::Spot> {
        let at = (*self.compare.stops.get(stop)?.spots.get(metric)?)?;
        self.lines.get(metric)?.as_ref()?.spots.get(at)
    }
}

/// Which days the changes are about, when today is not one of them.
fn fairly(readings: &[Option<Reading>]) -> Option<String> {
    let readings = readings
        .iter()
        .flatten()
        .filter(|reading| reading.unfinished);
    let mut days = readings.filter_map(|reading| {
        let change = reading.change.as_ref().ok()?;
        change.over.as_ref().map(|_| change.days)
    });
    days.next().map(|days| {
        format!(
            "Today is still counting. The changes are over the {} finished days.",
            count(days as i64)
        )
    })
}

#[component]
pub fn Range(asked: Vec<Asked>, compare: bool) -> impl IntoView {
    let Some(first) = asked.first().cloned() else {
        return ().into_any();
    };
    let readings: Vec<_> = asked.iter().map(Asked::reading).collect();
    let fairly = fairly(&readings).filter(|_| !first.compared);
    let ends = readings.iter().flatten().next();
    let ends = ends.map(|reading| [reading.from_ms, reading.to_ms].map(|at| first.end(at)));
    let label = "All of them, day by day".to_owned();
    let (rows, names) = (asked.len(), asked.iter().map(Asked::name));
    let names = StoredValue::new(names.collect::<Vec<_>>());

    let size = RwSignal::new((0.0, 0.0));
    let at = RwSignal::new(None::<usize>);
    let room = if compare { COMPARE } else { STRIP };
    let drawn = {
        let asked = asked.clone();
        Memo::new(move |_| Drawn::of(&asked, size.get(), room))
    };
    let shapes = Signal::derive(move || {
        drawn
            .with(|drawn| drawn.as_ref().map(Drawn::shapes))
            .unwrap_or_default()
    });
    let spot = move |metric: usize, stop: usize| {
        drawn.with(|drawn| drawn.as_ref()?.spot(metric, stop).cloned())
    };

    let row = |(metric, (asked, reading)): (usize, (Asked, Option<Reading>))| {
        let to = DrillTarget::Item {
            id: asked.item.id.clone(),
        };
        let name = asked.name();
        let whole = reading.as_ref().map(|reading| reading.text.clone());
        let change = reading.and_then(|reading| reading.change.ok());
        let shown = move || {
            let pointed = at
                .get()
                .map(|stop| spot(metric, stop).map(|spot| spot.text));
            let text = pointed.unwrap_or_else(|| whole.clone());
            text.map(|text| figure(&text))
        };
        view! {
            <li class="range-row" data-testid="item" data-item-id=asked.item.id.0>
                <Drill class="range-open" to>
                    <span class="range-name">{name}</span>
                    {shown}
                </Drill>
                {change.map(|change| {
                    view! { <p class="range-change small">{capital(&change.to_string())}</p> }
                })}
            </li>
        }
    };
    let list = view! {
        <ul class="range-rows">
            {asked.into_iter().zip(readings).enumerate().map(row).collect_view()}
        </ul>
    };

    let foot = move |ends: Option<[String; 2]>| {
        ends.map(|[from, to]| {
            view! {
                <p class="ends small quiet" aria-hidden="true">
                    <span>{from}</span>
                    <span>{to}</span>
                </p>
            }
        })
    };
    if !compare {
        return view! {
            <div class="reading range" data-form="strip" style=("--rows", rows.to_string())>
                <div class="range-body">
                    {list}
                    <div class="range-air" aria-hidden="true">
                        <Grain shapes size foot=MIST />
                    </div>
                </div>
                {foot(ends)}
                {fairly.map(|fairly| view! { <p class="range-fairly small">{fairly}</p> })}
            </div>
        }
        .into_any();
    }

    let first = StoredValue::new(first);
    let stop = move |at: usize| {
        drawn.with(|drawn| {
            let stop = drawn.as_ref()?.compare.stops.get(at)?;
            Some((stop.x, stop.at_ms))
        })
    };
    let last = Signal::derive(move || {
        drawn.with(|drawn| {
            drawn
                .as_ref()
                .map_or(0, |drawn| drawn.compare.stops.len() - 1)
        })
    });
    let tell = move |at: usize| {
        let Some((_, at_ms)) = stop(at) else {
            return String::new();
        };
        let all = names.with_value(|names| {
            let all = names.iter().enumerate();
            all.filter_map(|(metric, name)| Some(format!("{name} {}", spot(metric, at)?.text)))
                .collect::<Vec<_>>()
        });
        let day = first.with_value(|first| first.date(at_ms));
        format!("{day}: {}", all.join(", "))
    };
    let place = Memo::new(move |before: Option<&f64>| {
        let x = at.get().and_then(stop).map(|(x, _)| x);
        x.or(before.copied()).unwrap_or_default()
    });
    let dots = (0..rows)
        .map(|metric| {
            let y = move || at.get().and_then(|at| spot(metric, at)).map(|spot| spot.y);
            view! {
                <i
                    class="range-dot"
                    data-there=move || y().is_some().to_string()
                    style=("--y", move || px(y().unwrap_or_default()))
                ></i>
            }
        })
        .collect_view();
    let scale = move || {
        let ticks = drawn.with(|drawn| {
            let lines = drawn.iter().flat_map(|drawn| drawn.lines.iter().flatten());
            lines.flat_map(|line| line.ticks(2)).collect::<Vec<_>>()
        });
        ticks
            .into_iter()
            .map(|tick| {
                view! {
                    <li style=("--y", px(tick.y))>
                        <i></i>
                        <span>{tick.text.to_string()}</span>
                    </li>
                }
            })
            .collect_view()
    };
    let below = move || {
        let most = ((size.get().0 / (4.6 * rem())) as usize).clamp(2, 7);
        let ticks = drawn.with(|drawn| drawn.as_ref().map(|drawn| drawn.compare.days(most)));
        ticks.map(|ticks| first.with_value(|first| days(first, ticks)))
    };
    let day = move || {
        let day = at.get().and_then(stop);
        day.map(|(_, at_ms)| first.with_value(|first| first.date(at_ms)))
    };
    view! {
        <div class="reading range" data-form="compare" style=("--rows", rows.to_string())>
            <div class="range-body">
                {list}
                <Along
                    class="range-air"
                    label
                    last
                    at
                    nearest=move |x| {
                        drawn.with(|drawn| drawn.as_ref().map_or(0, |drawn| drawn.compare.nearest(x)))
                    }
                    tell
                >
                    <ul class="scale small" aria-hidden="true">
                        {scale}
                    </ul>
                    <Grain shapes size foot=MIST />
                    <span class="range-here" aria-hidden="true" style=("--x", move || px(place.get()))>
                        {dots}
                    </span>
                </Along>
            </div>
            <p
                class="days small"
                aria-hidden="true"
                data-at=move || at.get().is_some().to_string()
                style=("--x", move || px(place.get()))
            >
                {below}
                <b>{day}</b>
            </p>
            {fairly.map(|fairly| view! { <p class="range-fairly small">{fairly}</p> })}
        </div>
    }
    .into_any()
}

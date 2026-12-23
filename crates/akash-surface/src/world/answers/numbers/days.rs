//! One number, day by day: which form fits it, and what is said of each day.

use akash_figures::{Bars, Frame, Line, Tick, Written};
use akash_proto::{Metric, Rollup, Unit};

use super::every;
use crate::{
    canvas::cards::{
        format::{capital, count, typeset},
        measure::Asked,
    },
    world::answers::parts::{Day, Form, Mark, Named, Picture, WIDE},
};

const HEIGHT: f64 = 236.0;
/// Room above the highest day: for its value, unless that stands below it.
const TOP: [f64; 2] = [30.0, 10.0];
/// Room at both ends of a line, so that its last day isn't cut in half.
const EDGE: f64 = 12.0;
const DAY: i64 = 86_400_000;
/// Up to this many days, each has room for its value.
const ROOMY: usize = 8;
/// How wide all days are together: on a plane of their own, and beside somebody's work.
const WIDTHS: [f64; 2] = [784.0, 372.0];
/// How much of its room a pile takes. The style has the same number.
const PILE: f64 = 0.74;

/// A day before anything is said about it.
struct Spot {
    x: f64,
    y: f64,
    from: i64,
    to: i64,
    /// Nothing if there is no record.
    value: Option<f64>,
    text: String,
    open: bool,
    met: bool,
}

pub struct Drawn {
    pub picture: Picture,
    /// "The most on one day was 55, on Thursday 11 December." Where every day has its value
    /// below it, nobody needs to be told.
    pub most: Option<String>,
}

/// `None` when there are not two days to hold against each other. Then the number is all
/// there is to show.
pub fn draw(asked: &Asked, variant: &str) -> Option<Drawn> {
    let metric = &asked.metric;
    let mut window = asked.window;
    // One day says little on its own, so the six before it stand there too, but paler.
    let alone = window.days == 1;
    if alone {
        window.days = 7;
    }
    let roomy = usize::from(window.days) <= ROOMY;
    let under = HEIGHT - if roomy { 48.0 } else { 28.0 };
    let frame = Frame::new(WIDE, HEIGHT).inset(TOP[usize::from(roomy)], 0.0, HEIGHT - under, 0.0);
    let bars = Bars::of(metric, window, frame, 3.0)?;
    let standing = variant == "bars" || window.days <= 14 && metric.rollup != Rollup::Last;
    let form = piles(metric, &bars).or(standing.then_some(Form::Columns));

    let (form, spots, base, ticks, goal, grounded) = if let Some(form) = form {
        let spots = bars.bars.iter().map(|bar| Spot {
            x: (bar.x + bar.width / 2.0) / WIDE,
            y: if bar.value < 0.0 {
                bar.y + bar.height
            } else {
                bar.y
            },
            from: bar.from_ms,
            to: bar.to_ms,
            value: Some(bar.value),
            text: bar.text.to_string(),
            open: bar.unfinished,
            met: bar.met,
        });
        let (ticks, aim) = (bars.ticks(3), bars.aim.as_ref().map(ToString::to_string));
        let goal = bars.goal.zip(aim);
        (form, spots.collect(), bars.baseline, ticks, goal, true)
    } else {
        let line = Line::of(metric, window, frame.inset(0.0, EDGE, 0.0, EDGE))?;
        let spots = line.spots.iter().map(|spot| Spot {
            x: spot.x / WIDE,
            y: spot.y,
            from: spot.at_ms,
            to: spot.at_ms,
            value: Some(spot.value),
            text: spot.text.to_string(),
            open: spot.unfinished,
            met: false,
        });
        let ticks = line.ticks(3);
        let aim = metric
            .goal
            .map(|goal| Written::full(goal, &metric.unit).to_string());
        let grounded = line.scale.low <= 0.0;
        let form = Form::Line {
            path: line.path.clone(),
            area: grounded.then(|| line.area.clone()),
        };
        (
            form,
            spots.collect(),
            line.baseline,
            ticks,
            line.goal.zip(aim),
            grounded,
        )
    };
    let daily = metric.step_ms == DAY && (bars.each_ms == DAY || matches!(form, Form::Line { .. }));
    let spots: Vec<Spot> = if daily { with_gaps(spots, base) } else { spots };
    if spots.iter().filter(|spot| spot.value.is_some()).count() < 2 {
        return None;
    }

    let last = spots.len() - 1;
    let slot = (spots[last].x - spots[0].x) / last as f64;
    let highest = highest(&spots);
    let every = every(spots.len());
    let most = (!roomy).then(|| most(asked, &spots[highest]));
    // Counted from the end, because that is what somebody looks for first.
    let named = spots.iter().enumerate();
    let named = named.filter(|(at, _)| (last - at).is_multiple_of(every));
    let named = named.map(|(_, spot)| {
        let name = asked.below(spot.from);
        Named {
            x: spot.x,
            text: if roomy && spot.open {
                format!("{name} so far")
            } else {
                name
            },
            value: roomy.then(|| spot.text.clone()),
        }
    });
    let mark = |Tick { value, y, text }: Tick| Mark {
        value,
        y,
        text: text.to_string(),
    };
    let scale = ticks.into_iter().filter(|tick| !roomy && tick.value != 0.0);
    let days = spots.iter().enumerate().map(|(at, spot)| Day {
        x: spot.x,
        y: spot.y,
        value: spot.value.unwrap_or_default(),
        says: says(asked, spot, (at == highest).then_some(&spots)),
        open: spot.open,
        main: !alone || at == last,
        missing: spot.value.is_none(),
    });
    let picture = Picture {
        label: format!("{}, day by day", asked.name()),
        height: HEIGHT,
        base,
        under,
        ground: if grounded {
            stretches(&spots, slot)
        } else {
            Vec::new()
        },
        named: named.collect(),
        scale: scale.map(mark).collect(),
        goal: goal.map(|(y, text)| Mark {
            value: bars.aim.as_ref().and(metric.goal).unwrap_or_default(),
            y,
            text,
        }),
        told: if roomy {
            Vec::new()
        } else {
            told(&spots, highest, &form)
        },
        days: days.collect(),
        slot,
        form,
    };
    Some(Drawn { picture, most })
}

fn most(asked: &Asked, spot: &Spot) -> String {
    let much = most_of(asked);
    if spot.from == spot.to {
        let day = asked.when((spot.from, spot.to), spot.open);
        format!("The {much} on one day was {}, {day}.", spot.text)
    } else {
        let week = asked.clock.span(spot.from, spot.to);
        format!("The {much} in one week was {}, from {week}.", spot.text)
    }
}

/// There are more preorders on one day than on another, but a rating is higher.
fn most_of(asked: &Asked) -> &'static str {
    match (asked.metric.rollup, &asked.metric.unit) {
        (Rollup::Sum, _) | (_, Unit::Hours | Unit::Minutes) => "most",
        _ => "highest",
    }
}

/// Things that were counted, if each of them has room for a grain of its own.
fn piles(metric: &Metric, bars: &Bars) -> Option<Form> {
    let whole = |value: f64| value >= 0.0 && value.fract() == 0.0;
    let counted = metric.unit == Unit::Count && metric.rollup == Rollup::Sum;
    if !counted || !bars.bars.iter().all(|bar| whole(bar.value)) {
        return None;
    }
    let each = bars.baseline - bars.scale.y(1.0);
    // As many side by side as make them stand as far apart as they lie on each other.
    let [wide, narrow] = WIDTHS.map(|width| {
        let side = width * PILE / bars.bars.len() as f64;
        let beside = (side / each).sqrt().round().max(1.0);
        (beside, (side / beside).min(each * beside))
    });
    (wide.1 >= 3.2 && narrow.1 >= 2.2).then_some(Form::Piles {
        wide: wide.0 as u32,
        narrow: narrow.0 as u32,
        each,
    })
}

/// The days between the first and the last that nobody recorded.
fn with_gaps(spots: Vec<Spot>, base: f64) -> Vec<Spot> {
    let mut all: Vec<Spot> = Vec::with_capacity(spots.len());
    for spot in spots {
        if let Some((from, x)) = all.last().map(|before| (before.from, before.x)) {
            let apart = (spot.from - from) / DAY;
            all.extend((1..apart).map(|day| Spot {
                x: x + (spot.x - x) * day as f64 / apart as f64,
                y: base,
                from: from + day * DAY,
                to: from + day * DAY,
                value: None,
                text: "\u{2013}".into(),
                open: false,
                met: false,
            }));
        }
        all.push(spot);
    }
    all
}

fn highest(spots: &[Spot]) -> usize {
    let known = spots.iter().enumerate();
    let known = known.filter_map(|(at, spot)| Some((at, spot.value?)));
    let highest = known.max_by(|(_, a), (_, b)| a.total_cmp(b));
    highest.map_or(0, |(at, _)| at)
}

fn stretches(spots: &[Spot], slot: f64) -> Vec<(f64, f64)> {
    let runs = spots.chunk_by(|a, b| a.value.is_some() == b.value.is_some());
    let runs = runs.filter(|run| run[0].value.is_some());
    runs.map(|run| (run[0].x - slot / 2.0, run[run.len() - 1].x + slot / 2.0))
        .map(|(from, to)| (from.max(0.0), to.min(1.0)))
        .collect()
}

/// The highest and the newest value stand in the picture itself.
fn told(spots: &[Spot], highest: usize, form: &Form) -> Vec<(usize, String, bool)> {
    let last = spots.len() - 1;
    let text = |at: usize| match &spots[at] {
        spot if spot.open => format!("{} so far", spot.text),
        spot => spot.text.clone(),
    };
    let mut told = vec![(highest, text(highest), false)];
    // Closer than this, the words would lie on each other.
    if spots[last].x - spots[highest].x > 0.1 {
        let falls = spots[last].y > spots[last - 1].y;
        let below = matches!(form, Form::Line { .. }) && falls;
        told.push((last, text(last), below && spots[last].y < HEIGHT - 60.0));
    }
    told
}

/// "Thursday 11 December: 55, the most of the 30 days".
fn says(asked: &Asked, spot: &Spot, highest_of: Option<&Vec<Spot>>) -> String {
    let day = if spot.from == spot.to {
        asked.date(spot.from)
    } else {
        capital(&asked.clock.span(spot.from, spot.to))
    };
    if spot.value.is_none() {
        return format!("{day}: nothing was recorded");
    }
    let mut says = format!("{day}: {}", spot.text);
    if spot.open {
        says.push_str(" so far");
    }
    if let Some(all) = highest_of {
        let (most, all) = (most_of(asked), count(all.len() as i64));
        says = format!("{says}, the {most} of all {all}");
    }
    if spot.met {
        says.push_str(", goal reached");
    }
    typeset(&says)
}

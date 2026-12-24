//! One number, day by day: which form fits it, and what is said of each day.

use akash_figures::{Bars, Frame, Line, Tick, Written};
use akash_proto::{Metric, Rollup, Unit};

use super::{by_night, every};
use crate::{
    canvas::cards::{
        format::{capital, count, typeset},
        measure::Asked,
    },
    world::answers::parts::{Day, Form, Mark, Named, Picture, Told, WIDE, beside},
};

const HEIGHT: f64 = 236.0;
/// Room above the highest day: for its value, unless that stands below it.
const TOP: [f64; 2] = [30.0, 10.0];
/// Room at both ends of a line, so that its last day isn't cut in half.
const EDGE: f64 = 12.0;
/// Room for a value below a line.
const UNDER: f64 = 24.0;
/// About how wide a letter of a value is.
const LETTER: f64 = 8.0;
const DAY: i64 = 86_400_000;
/// Up to this many days, each has room for its value.
const ROOMY: usize = 8;
/// How wide all days are together: on a plane of their own, and beside somebody's work.
const WIDTHS: [f64; 2] = [872.0, 372.0];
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
    /// "The most was 55, on Friday 11 December.", then the same about the least.
    pub ends: Vec<(String, String)>,
    /// Whether every day has its value below it.
    pub roomy: bool,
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
    let mut bars = Bars::of(metric, window, frame, 3.0)?;
    let standing = variant == "bars" || window.days <= 14 && metric.rollup != Rollup::Last;
    let mut form = piles(metric, &bars).or(standing.then_some(Form::Columns));
    if !roomy && let Some(Form::Piles { wide, narrow, each }) = &mut form {
        // A label stands a whole row above a pile, even when its last row is full.
        // Fit the taller of the two rows and the piles together under the label.
        let row = *each * f64::from((*wide).max(*narrow));
        let extra = frame.height * row / (frame.height + row);
        bars = Bars::of(metric, window, frame.inset(extra, 0.0, 0.0, 0.0), 3.0)?;
        *each = bars.baseline - bars.scale.y(1.0);
    }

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
        let frame = frame.inset(0.0, EDGE, 0.0, EDGE);
        let mut line = Line::of(metric, window, frame)?;
        if line.scale.low > 0.0 {
            line = Line::of(metric, window, frame.inset(0.0, 0.0, UNDER, 0.0))?;
        }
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
    let ends = ends(asked, &spots, highest);
    // Counted from the end, because that is what somebody looks for first.
    let named = spots.iter().enumerate();
    let named = named.filter(|(at, _)| (last - at).is_multiple_of(every));
    let named = named.map(|(_, spot)| {
        let name = match asked.below(spot.from) {
            today if by_night(asked) => today.replace("Today", "Last night"),
            name => name,
        };
        Named {
            x: spot.x,
            text: if spot.open {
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
    let apart = |y: f64| {
        goal.as_ref()
            .is_none_or(|(goal, _)| (goal - y).abs() > 24.0)
    };
    let scale = ticks.into_iter();
    let scale = scale.filter(|tick| !roomy && tick.value != 0.0 && apart(tick.y));
    let scale: Vec<Mark> = scale.map(mark).collect();
    let goal = goal.map(|(y, text)| Mark {
        value: bars.aim.as_ref().and(metric.goal).unwrap_or_default(),
        y,
        text,
    });
    let beside = beside(scale.iter().chain(&goal));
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
        scale,
        goal,
        beside,
        told: if roomy {
            Vec::new()
        } else {
            let floor = matches!(form, Form::Line { .. }).then_some(under);
            told(&spots, highest, floor, WIDTHS.map(|width| width - beside))
        },
        days: days.collect(),
        slot,
        form,
    };
    Some(Drawn {
        picture,
        ends,
        roomy,
    })
}

/// The highest and the lowest value, each with a sentence about it.
fn ends(asked: &Asked, spots: &[Spot], highest: usize) -> Vec<(String, String)> {
    let [most, least] = ends_of(asked);
    // A day that is still counting says nothing about the least.
    let over = spots.iter().filter(|spot| !spot.open);
    let over = over.filter_map(|spot| Some((spot, spot.value?)));
    let lowest = over.min_by(|(_, a), (_, b)| a.total_cmp(b));
    let lowest = lowest.map(|(spot, _)| (spot, least));
    let ends = [Some((&spots[highest], most)), lowest];
    let ends = ends.into_iter().flatten().map(|(spot, end)| {
        let when = if spot.from != spot.to {
            format!("from {}", asked.clock.span(spot.from, spot.to))
        } else if by_night(asked) && asked.clock.days_away(spot.from) == 0 {
            "last night".into()
        } else {
            asked.when((spot.from, spot.to), spot.open)
        };
        let said = format!("The {end} was {}, {when}.", spot.text);
        (spot.text.clone(), said)
    });
    ends.collect()
}

/// There are more preorders on one day than on another, but a rating is higher.
fn ends_of(asked: &Asked) -> [&'static str; 2] {
    match (asked.metric.rollup, &asked.metric.unit) {
        (Rollup::Sum, _) | (_, Unit::Hours | Unit::Minutes) => ["most", "least"],
        _ => ["highest", "lowest"],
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

/// The highest and the newest value stand in the picture itself. Below a line there is room
/// for one down to `floor`.
fn told(spots: &[Spot], highest: usize, floor: Option<f64>, widths: [f64; 2]) -> Vec<Told> {
    let tell = |at: usize, over| Told {
        at,
        text: spots[at].text.clone(),
        over,
        near: false,
    };
    let mut told = vec![tell(highest, Some([0.0; 2]))];
    let last = spots.len() - 1;
    let newest = &spots[last];
    let long = |at: usize| spots[at].text.chars().count() as f64 * LETTER;
    let long = [long(highest) / 2.0, long(last)];
    let touch = widths.map(|width| {
        let between = (newest.x - spots[highest].x) * width;
        between < long[0] + long[1] + LETTER
    });
    if !touch[0] {
        let mut words = tell(last, None);
        words.near = touch[1];
        let long = long[1];
        // It ends at the edge, so the days before it can stand in its way.
        let beside = widths.map(|width| {
            let days = spots.iter().filter(|spot| spot.value.is_some());
            let days = days.filter(|spot| newest.x - spot.x < long / width);
            days.fold((newest.y, newest.y), |(top, low), spot| {
                (top.min(spot.y), low.max(spot.y))
            })
        });
        let over = beside.map(|(top, _)| newest.y - top);
        let clear = beside.iter().all(|(_, low)| low - newest.y < 3.0);
        let below = floor.is_some_and(|floor| clear && newest.y + UNDER <= floor);
        words.over = (over[0] < 3.0 || !below).then_some(over);
        told.push(words);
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
        let ([most, _], all) = (ends_of(asked), count(all.len() as i64));
        says = format!("{says}, the {most} of all {all}");
    }
    if spot.met {
        says.push_str(", goal reached");
    }
    typeset(&says)
}

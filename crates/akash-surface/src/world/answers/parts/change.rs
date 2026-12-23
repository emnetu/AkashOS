//! Change over time: a few values side by side, or many as grains with what they come to.

use leptos::prelude::*;

use super::{
    Head, Heading,
    plot::{Drawing, Grain, Plot, Words},
};

/// One value of a few.
#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    /// "14 Jan".
    pub name: String,
    /// How much and how that is written, or why nobody knows.
    pub value: Result<(f64, String), String>,
    /// It is an estimate, and may be as much as this.
    pub high: Option<f64>,
    /// It isn't over, so nothing leads to it: a line down to half a week would be a lie.
    pub so_far: bool,
}

/// `fits` is how many words have room side by side. Of the others, the largest and the last
/// have words, and all of them can be read.
#[component]
pub fn Few(head: Head, points: Vec<Point>, fits: usize) -> impl IntoView {
    const HEIGHT: f64 = 158.0;
    const TOP: f64 = 34.0;
    const BASE: f64 = HEIGHT - 26.0;
    let read = RwSignal::new(None::<String>);
    let count = points.len();
    let of = |point: &Point| point.value.as_ref().map(|(value, _)| *value).ok();
    let most = points
        .iter()
        .filter_map(|point| point.high.or(of(point)))
        .fold(0.0, f64::max);
    let x = |at: usize| (at as f64 + 0.5) / count as f64;
    let y = |value: f64| {
        let share = if most > 0.0 { value / most } else { 0.0 };
        BASE - (BASE - TOP) * share.clamp(0.0, 1.0)
    };
    let largest = (0..count)
        .filter(|at| of(&points[*at]).is_some())
        .max_by(|a, b| {
            of(&points[*a])
                .partial_cmp(&of(&points[*b]))
                .expect("numbers")
        });
    let every = count.div_ceil(fits.max(1));
    // Counted from the end, because the last one is the newest.
    let named = |at: usize| (count - 1 - at).is_multiple_of(every);
    let told = |at: usize| every == 1 || Some(at) == largest || at + 1 == count;

    let mut under = Drawing::default();
    let mut over = Drawing::default();
    let mut words = Vec::new();
    let mut grains = Vec::new();
    under.rule((0.0, BASE), (1.0, BASE), "hair");
    for (at, point) in points.iter().enumerate() {
        if named(at) {
            words.push(Words::new(x(at), BASE + 8.0, "", point.name.clone()));
        }
        let (value, text) = match &point.value {
            Ok((value, text)) => (*value, text),
            Err(why) => {
                words.push(Words::new(x(at), y(most * 0.62) - 8.0, "", why.clone()));
                continue;
            }
        };
        let next = points.get(at + 1);
        match point.high {
            Some(high) => {
                under.guess(at as u32 + 7, 70, |dice| {
                    let far = value + (high - value) * dice.normal() / 1.7;
                    (x(at) + 0.011 * dice.normal(), y(far))
                });
            }
            None => {
                let after = next.filter(|next| next.high.is_none() && !next.so_far);
                if let Some(after) = after.and_then(of) {
                    under.rule((x(at), y(value)), (x(at + 1), y(after)), "stroke");
                }
                over.dot(x(at), y(value), 4.0, "ink");
            }
        }
        let text = match (point.high, point.so_far) {
            (Some(_), _) => format!("about {text}"),
            (None, true) => format!("{text} so far"),
            (None, false) => text.clone(),
        };
        if told(at) {
            let top = y(point.high.unwrap_or(value)) - 27.0;
            words.push(Words::new(x(at), top, "value", text.clone()));
        }
        grains.push(Grain {
            x: x(at),
            y: y(value),
            r: 4.0,
            main: true,
            says: format!("{}: {text}", point.name),
            way: None,
        });
    }
    // Where everything has its words, there is nothing left to read.
    let all = (0..count).all(|at| named(at) && told(at));
    if all {
        grains.clear();
    }
    view! {
        <section class="part change-few" class:reading=move || read.with(Option::is_some)>
            <Heading head read=(!all).then(|| read.into()) />
            <Plot height=HEIGHT under over grains read words />
        </section>
    }
}

/// What several values come to: a stroke as long as the time they are from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    pub from: f64,
    pub to: f64,
    pub y: f64,
}

/// Many readings, each a grain, and strokes for what they come to. Nothing is drawn across a
/// gap. Whoever calls this has worked out the places, so that a scale is chosen only once.
#[component]
pub fn Many(
    head: Head,
    height: f64,
    /// Where the values begin.
    base: f64,
    readings: Vec<Grain>,
    strokes: Vec<Stroke>,
    /// What was aimed for, as a line across.
    #[prop(optional_no_strip)]
    aim: Option<f64>,
    words: Vec<Words>,
) -> impl IntoView {
    let read = RwSignal::new(None::<String>);
    let mut under = Drawing::default();
    under.rule((0.0, base), (1.0, base), "hair");
    if let Some(aim) = aim {
        under.rule((0.0, aim), (1.0, aim), "hair aim-at");
    }
    let mut over = Drawing::default();
    for Stroke { from, to, y } in strokes {
        over.rule((from, y), (to.max(from + 0.004), y), "stroke");
    }
    view! {
        <section class="part change-many" class:reading=move || read.with(Option::is_some)>
            <Heading head read=Some(read.into()) />
            <Plot height under over grains=readings read words />
        </section>
    }
}

//! Several numbers over the same days: a line for each, and a day at the same place in all.

use akash_figures::{Compare, Frame, NoChange, Reading};
use akash_proto::Metric;
use leptos::prelude::*;

use super::every;
use crate::{
    canvas::cards::{
        format::{count, typeset},
        measure::Asked,
    },
    world::answers::{
        Way,
        parts::{Head, Named, Series, Several, Shared, WIDE},
    },
};

/// How high the picture of one number is: among many, or beside one or two others.
const STRIP: f64 = 28.0;
const COMPARE: f64 = 96.0;

/// `None` when nothing was recorded for any of them.
pub fn draw(asked: &[Asked], variant: &str, head: Head) -> Option<AnyView> {
    let first = asked.first()?;
    let height = if variant == "compare" { COMPARE } else { STRIP };
    let metrics: Vec<&Metric> = asked.iter().map(|one| &one.metric).collect();
    // A day has the same width at both ends as in the middle.
    let half = WIDE / (2.0 * f64::from(first.window.days));
    let frame = Frame::new(WIDE, height).inset(5.0, half, 5.0, half);
    let compare = Compare::of(&metrics, first.window, frame)?;
    let readings: Vec<_> = asked.iter().map(Asked::reading).collect();

    let series = asked.iter().zip(&readings).enumerate();
    let series = series.map(|(at, (one, reading))| {
        let line = compare.lines[at].as_ref();
        let spots = compare.stops.iter().map(|stop| {
            let spot = line?.spots.get(stop.spots[at]?)?;
            Some((spot.y, spot.text.to_string()))
        });
        let open = line.and_then(|line| line.spots.last());
        let open = open.filter(|spot| spot.unfinished);
        Series {
            id: one.item.id.0.clone(),
            name: one.name(),
            way: Way::item(&one.item),
            value: match reading {
                Some(reading) => Ok(reading.text.to_string()),
                None => Err("not recorded".into()),
            },
            moved: reading.as_ref().map(moved).unwrap_or_default(),
            path: line.map(|line| line.path.clone()).unwrap_or_default(),
            open: open.map(|spot| (spot.x / WIDE, spot.y)),
            days: spots.collect(),
        }
    });
    let series = series.collect();

    let last = compare.stops.len() - 1;
    let every = every(compare.stops.len());
    let named = compare.stops.iter().enumerate();
    let named = named.filter(|(at, _)| (last - at).is_multiple_of(every));
    let named = named.map(|(_, stop)| Named {
        x: stop.x / WIDE,
        text: first.below(stop.at_ms),
        value: None,
    });
    let days = compare.stops.iter();
    let shared = Shared {
        days: days
            .map(|stop| (stop.x / WIDE, first.date(stop.at_ms)))
            .collect(),
        named: named.collect(),
        height,
    };
    let scales = "Each line has a scale of its own.".to_owned();
    let fairly = fairly(&readings).filter(|_| !first.compared);
    let about = [head.about, Some(scales), fairly].into_iter().flatten();
    let head = Head {
        says: head.says,
        about: about.reduce(|a, b| format!("{a} {b}")),
    };
    Some(view! { <Several head series shared /> }.into_any())
}

/// "up 93%", or why there is nothing to compare, in few words.
fn moved(reading: &Reading) -> String {
    match &reading.change {
        Ok(change) => typeset(&change.to_string()),
        Err(NoChange::TooShort) => "no earlier days".into(),
        Err(NoChange::TooEarly) => "too early".into(),
        Err(NoChange::Gaps) => "too many gaps".into(),
    }
}

/// Which days the changes are about, when today is not one of them.
fn fairly(readings: &[Option<Reading>]) -> Option<String> {
    let open = readings.iter().flatten().filter(|one| one.unfinished);
    let mut days = open.filter_map(|reading| {
        let change = reading.change.as_ref().ok()?;
        change.over.as_ref().map(|_| change.days)
    });
    let days = count(days.next()? as i64);
    Some(format!("Changes are over the {days} finished days."))
}

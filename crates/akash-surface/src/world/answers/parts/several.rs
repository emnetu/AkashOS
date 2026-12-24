//! Several numbers over the same days, one below the other. Each has a scale of its own,
//! because lamps and dollars share none, and a day stands at the same place in all of them.

use leptos::prelude::*;

use super::{
    Head, Heading,
    change::{Named, WIDE, nearest},
    plot::Walk,
};
use crate::world::answers::{Drill, Way};

/// One of the numbers.
#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    pub id: String,
    pub name: String,
    pub way: Way,
    /// How much it is, or why nobody knows.
    pub value: Result<String, String>,
    /// "up 93%", or why there is nothing to compare.
    pub moved: String,
    /// How much of the period the change covers, when it isn't all of it.
    pub over: Option<String>,
    /// The line through its values.
    pub path: String,
    /// The value of today, which can still change and stands apart.
    pub open: Option<(f64, f64)>,
    /// For each of the days, how high its value is and how it is written.
    pub days: Vec<Option<(f64, String)>>,
}

/// The days they share.
#[derive(Debug, Clone, PartialEq)]
pub struct Shared {
    /// Where each day is, and what it is called.
    pub days: Vec<(f64, String)>,
    pub named: Vec<Named>,
    /// How high the picture of one number is.
    pub height: f64,
}

#[component]
pub fn Several(head: Head, series: Vec<Series>, shared: Shared) -> impl IntoView {
    let walk = Walk::new(shared.days.len());
    let height = shared.height;
    let places: Vec<f64> = shared.days.iter().map(|(x, _)| *x).collect();
    let shown = places.clone();
    let x = move || walk.at.get().and_then(|at| shown.get(at).copied());
    let x = Signal::derive(x);
    // What is heard of a day: its name, and what each of the numbers was then.
    let heard: Vec<String> = shared
        .days
        .iter()
        .enumerate()
        .map(|(at, (_, day))| {
            let all = series.iter().filter_map(|one| {
                let (_, text) = one.days.get(at)?.as_ref()?;
                Some(format!("{} {text}", one.name))
            });
            format!("{day}: {}", all.collect::<Vec<_>>().join(", "))
        })
        .collect();
    let heard = StoredValue::new(heard);
    let heard = move |at: usize| heard.with_value(|heard| heard.get(at).cloned());
    let day = StoredValue::new(shared.days);
    let day = move || {
        let (x, name) = day.with_value(|days| days.get(walk.at.get()?).cloned())?;
        let class = match x {
            x if x > 0.88 => "at value to",
            x if x < 0.12 => "at value from",
            _ => "at value",
        };
        let place = format!("left:{:.3}%", x * 100.0);
        Some(view! { <span class=class style=place>{name}</span> })
    };
    let named = shared.named.into_iter().map(|Named { x, text, .. }| {
        let place = format!("left:{:.3}%", x * 100.0);
        view! { <span class="at" style=place>{text}</span> }
    });
    let rows = series
        .into_iter()
        .map(|one| view! { <Row one height walk x /> });
    view! {
        <section
            class="part several"
            class:reading=move || walk.at.get().is_some()
            on:pointermove=move |event| {
                let place = walk.place(&event).map(|(x, _, wide)| x / wide);
                // The names lead on, and only the pictures have days.
                let place = place.filter(|x| (-0.02..=1.02).contains(x));
                walk.go(place.and_then(|x| nearest(&places, x)));
            }
            on:pointerleave=move |_| walk.go(None)
        >
            <Heading head />
            <div class="numbers">
                <ul>{rows.collect_view()}</ul>
                <div
                    class="axis-of"
                    node_ref=walk.node
                    role="slider"
                    tabindex="0"
                    aria-label="All of them, day by day"
                    aria-valuemin="0"
                    aria-valuemax=walk.count.saturating_sub(1).to_string()
                    aria-valuenow=move || walk.heard().to_string()
                    aria-valuetext=move || heard(walk.heard())
                    on:blur=move |_| walk.go(None)
                    on:keydown=move |event| {
                        walk.step(&event);
                    }
                >
                    <div class="named">{named.collect_view()}</div>
                    {day}
                </div>
            </div>
        </section>
    }
}

#[component]
fn Row(one: Series, height: f64, walk: Walk, x: Signal<Option<f64>>) -> impl IntoView {
    let Series {
        id,
        name,
        way,
        value,
        moved,
        over,
        path,
        open,
        days,
    } = one;
    let known = value.is_ok();
    let whole = value.unwrap_or_else(|why| why);
    // The column is as wide as its longest value from the start, so nothing moves while
    // somebody goes along the days.
    let texts = days.iter().flatten().map(|(_, text)| text);
    let longest = texts
        .chain([&whole])
        .max_by_key(|text| text.chars().count());
    let longest = longest.cloned().unwrap_or_default();
    let days = StoredValue::new(days);
    let on = move |at: usize| days.with_value(|days| days.get(at).cloned().flatten());
    let value = move || match walk.at.get() {
        Some(at) => on(at).map_or_else(|| "\u{2013}".into(), |(_, text)| text),
        None => whole.clone(),
    };
    let chosen = move || {
        let (x, at) = (x.get()?, walk.at.get()?);
        let left = format!("left:{:.3}%", x * 100.0);
        let dot = on(at).map(|(y, _)| {
            view! { <i class="chosen" style=format!("{left};top:{y:.1}px")></i> }
        });
        Some(view! {
            <i class="upright" style=left></i>
            {dot}
        })
    };
    let open = open.map(|(x, y)| {
        view! { <circle cx=format!("{:.3}%", x * 100.0) cy=format!("{y:.1}") r="3" class="ink" /> }
    });
    view! {
        <li data-testid="item" data-item-id=id>
            <span class="name">
                <Drill way>{name}</Drill>
            </span>
            <b class="much" class:missing=!known>
                <span aria-hidden="true">{longest}</span>
                <span>{value}</span>
            </b>
            <div class="plot" style=format!("height:{height}px")>
                <svg
                    aria-hidden="true"
                    viewBox=format!("0 0 {WIDE} {height}")
                    preserveAspectRatio="none"
                >
                    <path class="stroke" d=path></path>
                </svg>
                <svg aria-hidden="true">{open}</svg>
                {chosen}
            </div>
            <span class="moved">{moved}{over.map(|over| view! { <br /> {over} })}</span>
        </li>
    }
}

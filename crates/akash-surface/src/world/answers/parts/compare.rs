//! Comparison: one measure for everything. Bars start at zero, and words take the place of a
//! bar nobody can draw.

use leptos::prelude::*;

use super::{Head, Heading, breakable, plot::Drawing};
use crate::world::answers::{Drill, Way};

#[derive(Debug, Clone, PartialEq)]
pub struct Bar {
    pub name: String,
    pub way: Option<Way>,
    /// How much and how that is written, or why nobody knows.
    pub value: Result<(f64, String), String>,
    /// It is an estimate, and may be as much as this.
    pub high: Option<f64>,
    pub small: Option<String>,
    /// The sentence is about it.
    pub main: bool,
}

#[component]
pub fn Compare(head: Head, bars: Vec<Bar>) -> impl IntoView {
    let values = bars.iter().filter_map(|bar| {
        let known = bar.value.as_ref().ok().map(|(value, _)| *value);
        bar.high.or(known)
    });
    let most = values.fold(0.0, f64::max);
    let share = move |value: f64| if most > 0.0 { value / most } else { 0.0 };
    let bars = bars.into_iter().map(|bar| {
        let words = breakable(&bar.name);
        let name = match bar.way {
            Some(way) => view! { <Drill way>{words}</Drill> }.into_any(),
            None => words.into_any(),
        };
        match bar.value {
            Err(why) => view! {
                <li class="missing">
                    <span class="name">{name}</span>
                    <span class="why">{why}</span>
                </li>
            }
            .into_any(),
            Ok((value, text)) => {
                let mut drawing = Drawing::default();
                let class = if bar.main { "ink" } else { "" };
                drawing.bar(0.0, share(value).max(0.004), 7.0, 8.0, class);
                if let Some(high) = bar.high {
                    drawing.guess(11, 80, |dice| {
                        let far = value + (high - value) * dice.roll().powf(1.7);
                        (share(far), 7.5 + 7.0 * dice.roll())
                    });
                }
                let about = bar.high.map(|_| "about ");
                view! {
                    <li>
                        <span class="name">{name}</span>
                        <svg aria-hidden="true" inner_html=drawing.finish()></svg>
                        <span class="value">
                            {about} {text}
                            {bar.small.map(|small| view! { <small>{small}</small> })}
                        </span>
                    </li>
                }
                .into_any()
            }
        }
    });
    view! {
        <section class="part compare">
            <Heading head />
            <ul>{bars.collect_view()}</ul>
        </section>
    }
}

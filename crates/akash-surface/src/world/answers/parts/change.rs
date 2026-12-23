//! Change over time: what every day came to. What can be counted lies there in grains, a
//! large total stands as a column or a line, and a reading is a line that says nothing
//! about zero.

use std::fmt::Write;

use leptos::prelude::*;

use super::{
    Head, Heading,
    plot::{Drawing, Walk},
};

/// One day, or a few of them together.
#[derive(Debug, Clone, PartialEq)]
pub struct Day {
    /// Its middle, as a share of the width.
    pub x: f64,
    /// Where its value is, from the top.
    pub y: f64,
    pub value: f64,
    /// What is said while somebody reads it.
    pub says: String,
    /// It isn't over. Nothing leads to it: a line down to half a day would be a lie.
    pub open: bool,
    /// It is one of those that were asked about.
    pub main: bool,
    /// Nothing was recorded. That must never look like zero, so the ground has a gap there.
    pub missing: bool,
}

/// How the days are drawn.
#[derive(Debug, Clone, PartialEq)]
pub enum Form {
    /// One grain for each thing: how many lie side by side with much room and with little,
    /// and how high one of them alone would be.
    Piles {
        wide: u32,
        narrow: u32,
        each: f64,
    },
    Columns,
    /// The line through all values, and the ground under it if it begins at zero.
    Line {
        path: String,
        area: Option<String>,
    },
}

/// Words in a picture of days, at a share of the width.
#[derive(Debug, Clone, PartialEq)]
pub struct Named {
    pub x: f64,
    pub text: String,
    /// How much it was, where every day has room for that.
    pub value: Option<String>,
}

/// A value that has its words beside the picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub value: f64,
    pub y: f64,
    pub text: String,
}

/// A value that stands in the picture itself, at its day.
#[derive(Debug, Clone, PartialEq)]
pub struct Told {
    pub at: usize,
    pub text: String,
    /// How much higher than its day it stands, in a wide and in a narrow picture, so that
    /// no other day runs through it. `None` puts it below the line.
    pub over: Option<[f64; 2]>,
}

/// A picture of days, measured before it is drawn. Heights are in pixels and places are
/// shares of the width.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    /// How it is called aloud: "Sleep, day by day".
    pub label: String,
    pub height: f64,
    /// Where the days stand.
    pub base: f64,
    /// Where their names begin. Lower than the days when some of them lie below zero.
    pub under: f64,
    /// The stretches with records, if the days stand on zero.
    pub ground: Vec<(f64, f64)>,
    pub form: Form,
    pub days: Vec<Day>,
    /// How wide a day is, as a share of the width.
    pub slot: f64,
    pub named: Vec<Named>,
    pub scale: Vec<Mark>,
    pub goal: Option<Mark>,
    /// The highest first.
    pub told: Vec<Told>,
}

/// The unit the paths are drawn in. They are as wide as the picture.
pub const WIDE: f64 = 1000.0;

#[component]
pub fn Change(head: Head, picture: Picture) -> impl IntoView {
    let walk = Walk::new(picture.days.len());
    let says = StoredValue::new(
        picture
            .days
            .iter()
            .map(|day| day.says.clone())
            .collect::<Vec<_>>(),
    );
    let says = move |at: usize| says.with_value(|says| says.get(at).cloned());
    let read = Signal::derive(move || walk.at.get().and_then(says));
    let place = {
        let places: Vec<f64> = picture.days.iter().map(|day| day.x).collect();
        move |x: f64| nearest(&places, x)
    };
    view! {
        <section class="part by-day" class:reading=move || walk.at.get().is_some()>
            <Heading head read=Some(read) />
            <div
                class="plot daily"
                style=style(&picture)
                node_ref=walk.node
                role="slider"
                tabindex="0"
                aria-label=picture.label.clone()
                aria-valuemin="0"
                aria-valuemax=walk.count.saturating_sub(1).to_string()
                aria-valuenow=move || walk.heard().to_string()
                aria-valuetext=move || says(walk.heard())
                on:pointermove=move |event| {
                    if let Some((x, _, wide)) = walk.place(&event) {
                        walk.go(place(x / wide));
                    }
                }
                on:pointerleave=move |_| walk.go(None)
                on:blur=move |_| walk.go(None)
                on:keydown=move |event| {
                    walk.step(&event);
                }
            >
                {ground(&picture)}
                {marks(&picture, walk)}
                {words(&picture)}
            </div>
        </section>
    }
}

/// The closest of some places, in order from left to right.
pub fn nearest(places: &[f64], x: f64) -> Option<usize> {
    let near = places.iter().map(|place| (place - x).abs()).enumerate();
    near.min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(at, _)| at)
}

fn style(picture: &Picture) -> String {
    let foot = picture.height - picture.base;
    let beside = picture.goal.iter().chain(&picture.scale);
    let beside = beside.map(|mark| mark.text.chars().count()).max();
    let beside = beside.map_or(0.0, |letters| letters as f64 * 7.3 + 10.0);
    let mut style = format!(
        "height:{:.0}px;--foot:{foot:.0}px;--beside:{beside:.0}px;",
        picture.height
    );
    if let Form::Piles { wide, narrow, each } = picture.form {
        let _ = write!(style, "--wide:{wide};--narrow:{narrow};--each:{each:.3}px;");
    }
    style
}

/// How far a value is above the ground.
fn above(picture: &Picture, value: f64, y: f64) -> String {
    match picture.form {
        // Whole rows of grains, so it depends on how many lie side by side.
        Form::Piles { .. } => format!("calc(var(--foot) + {value} / var(--row) * var(--up))"),
        _ => format!("{:.1}px", picture.height - y),
    }
}

/// What the days stand on, and what they are measured by.
fn ground(picture: &Picture) -> impl IntoView + use<> {
    let line = |mark: &Mark, name: Option<&'static str>| {
        let up = above(picture, mark.value, mark.y);
        view! {
            <i class="rung" class:goal=name.is_some() style=format!("bottom:{up}")>
                <span>{name.map(|name| view! { {name} " " <br /> })} {mark.text.clone()}</span>
            </i>
        }
    };
    let stretches = picture.ground.iter().map(|(from, to)| {
        let (from, wide) = (from * 100.0, (to - from) * 100.0);
        let place = format!("left:{from:.3}%;width:{wide:.3}%;bottom:var(--foot)");
        view! { <i class="rung" style=place></i> }
    });
    let scale = picture.scale.iter().map(|mark| line(mark, None));
    let goal = picture.goal.as_ref().map(|mark| line(mark, Some("Goal")));
    view! {
        <div aria-hidden="true">
            {stretches.collect_view()} {scale.collect_view()} {goal}
        </div>
    }
}

fn marks(picture: &Picture, walk: Walk) -> AnyView {
    let height = picture.height;
    let left = |day: &Day, wide: f64| {
        let wide = picture.slot * wide;
        format!(
            "left:{:.3}%;width:{:.3}%;",
            (day.x - wide / 2.0) * 100.0,
            wide * 100.0
        )
    };
    let days = picture.days.iter().enumerate();
    let days = days.filter(|(_, day)| !day.missing);
    match &picture.form {
        Form::Piles { .. } => days
            .map(|(at, day)| {
                let style = format!("{}--n:{}", left(day, 0.74), day.value);
                view! {
                    <i
                        class="pile"
                        class:main=day.main
                        class:read=move || walk.at.get() == Some(at)
                        style=style
                    ></i>
                }
            })
            .collect_view()
            .into_any(),
        Form::Columns => days
            .map(|(at, day)| {
                let (top, bottom) = (day.y.min(picture.base), day.y.max(picture.base));
                let style = format!(
                    "{}top:{top:.1}px;height:{:.1}px",
                    left(day, 0.66),
                    bottom - top
                );
                let below = day.y > picture.base;
                view! {
                    <i
                        class="column"
                        class:main=day.main
                        class:open=day.open
                        class:below=below
                        class:read=move || walk.at.get() == Some(at)
                        style=style
                    ></i>
                }
            })
            .collect_view()
            .into_any(),
        Form::Line { path, area } => {
            let mut beads = Drawing::default();
            let few = picture.days.len() <= 45;
            for (_, day) in days.filter(|(_, day)| few || day.open) {
                beads.dot(day.x, day.y, 3.4, "ink");
            }
            let place = |day: &Day| (!day.missing).then_some((day.x, day.y));
            let places: Vec<_> = picture.days.iter().map(place).collect();
            let chosen = move || {
                let (x, y) = (*places.get(walk.at.get()?)?)?;
                let place = format!("left:{:.3}%;top:{y:.1}px", x * 100.0);
                let down = format!("{place};bottom:var(--foot)");
                Some(view! {
                    <i class="upright" style=down></i>
                    <i class="chosen" style=place></i>
                })
            };
            view! {
                <svg
                    aria-hidden="true"
                    viewBox=format!("0 0 {WIDE} {height}")
                    preserveAspectRatio="none"
                >
                    {area.clone().map(|area| view! { <path class="area" d=area></path> })}
                    <path class="stroke" d=path.clone()></path>
                </svg>
                <svg aria-hidden="true" inner_html=beads.finish()></svg>
                {chosen}
            }
            .into_any()
        }
    }
}

fn words(picture: &Picture) -> impl IntoView + use<> {
    let under = picture.under;
    // Beside somebody's work a day can be too narrow for its value. It is still read there.
    let longest = picture
        .named
        .iter()
        .filter_map(|named| named.value.as_ref());
    let longest = longest.map(|value| value.chars().count()).max();
    let longest = longest.unwrap_or_default();
    let roomy = (longest * picture.named.len()) as f64 * 7.8 > 372.0;
    let long = longest > 7;
    let named = picture.named.iter().map(|named| {
        let place = format!("left:{:.3}%;top:{:.0}px", named.x * 100.0, under + 7.0);
        let value = named.value.clone();
        view! {
            <span class="at" style=place>
                {value.map(|value| view! { <b class:roomy=roomy class:long=long>{value}</b> })}
                {named.text.clone()}
            </span>
        }
    });
    let highest = picture.told.first();
    let highest = highest.and_then(|told| Some(picture.days.get(told.at)?.x));
    let told = picture.told.iter().filter_map(|told| {
        let day = picture.days.get(told.at)?;
        // Beside somebody's work these words would touch.
        let apart = (day.x - highest?).abs();
        let near = apart > 0.0 && apart < 0.25;
        let class = match day.x {
            x if x > 0.93 => "at value to",
            x if x < 0.04 => "at value from",
            _ => "at value",
        };
        let x = day.x
            + if day.x > 0.93 {
                picture.slot / 2.0
            } else {
                0.0
            };
        let place = if let Some([wide, narrow]) = told.over {
            let row = match picture.form {
                Form::Piles { .. } => "var(--up)",
                _ => "7px",
            };
            let up = above(picture, day.value, day.y);
            format!(
                "left:{:.3}%;--wide:{wide:.0}px;--narrow:{narrow:.0}px;bottom:calc({up} + {row} + var(--over))",
                x * 100.0
            )
        } else {
            format!("left:{:.3}%;top:{:.1}px", x * 100.0, day.y + 7.0)
        };
        Some(view! {
            <span class=class class:near=near style=place>
                {told.text.clone()}
            </span>
        })
    });
    view! {
        <div aria-hidden="true">{named.collect_view()} {told.collect_view()}</div>
    }
}

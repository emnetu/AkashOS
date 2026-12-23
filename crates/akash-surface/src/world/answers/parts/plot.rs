//! A picture made of grains, strokes and words, and how somebody reads it.

use std::fmt::Write;

use leptos::{ev, html, prelude::*};

use crate::world::answers::{Here, Way};

/// How close the pointer has to be to a grain to read it.
const REACH: f64 = 34.0;

/// Always the same chances, so a picture looks the same each time it is drawn.
pub struct Dice(u32);

impl Dice {
    pub fn new(seed: u32) -> Self {
        Self(seed)
    }

    /// From 0 to 1.
    pub fn roll(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6D2B_79F5);
        let mut t = (self.0 ^ (self.0 >> 15)).wrapping_mul(1 | self.0);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }

    /// Around 0, and mostly less than 1 away from it.
    pub fn normal(&mut self) -> f64 {
        let far = (-2.0 * (1.0 - self.roll()).ln()).sqrt();
        far * (std::f64::consts::TAU * self.roll()).cos()
    }
}

/// One record in a picture. `x` is a share of the width, `y` is in pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Grain {
    pub x: f64,
    pub y: f64,
    pub r: f64,
    /// It is one of those the sentence is about.
    pub main: bool,
    /// What it says while somebody reads it.
    pub says: String,
    /// The record it stands for, if that can be opened.
    pub way: Option<Way>,
}

/// Marks that are drawn once. They are written as markup because there can be hundreds, and
/// only ever from numbers and names of our own.
#[derive(Default)]
pub struct Drawing(String);

impl Drawing {
    pub fn dot(&mut self, x: f64, y: f64, r: f64, class: &str) -> &mut Self {
        let x = x * 100.0;
        self.add(format_args!(
            r#"<circle cx="{x:.3}%" cy="{y:.1}" r="{r:.2}" class="{class}"/>"#
        ))
    }

    pub fn bar(&mut self, x: f64, width: f64, y: f64, height: f64, class: &str) -> &mut Self {
        let (x, width) = (x * 100.0, width * 100.0);
        self.add(format_args!(
            r#"<rect x="{x:.3}%" width="{width:.3}%" y="{y}" height="{height}" rx="2.5" class="{class}"/>"#
        ))
    }

    pub fn rule(&mut self, from: (f64, f64), to: (f64, f64), class: &str) -> &mut Self {
        let ((x1, y1), (x2, y2)) = ((from.0 * 100.0, from.1), (to.0 * 100.0, to.1));
        self.add(format_args!(
            r#"<line x1="{x1:.3}%" y1="{y1:.1}" x2="{x2:.3}%" y2="{y2:.1}" class="{class}"/>"#
        ))
    }

    /// An estimate: grains that lie where the value may be, thinner towards the ends.
    pub fn guess(
        &mut self,
        seed: u32,
        grains: usize,
        mut place: impl FnMut(&mut Dice) -> (f64, f64),
    ) -> &mut Self {
        let mut dice = Dice::new(seed);
        self.0.push_str(r#"<g class="guess">"#);
        for _ in 0..grains {
            let (x, y) = place(&mut dice);
            let r = 0.65 + 0.75 * dice.roll();
            self.dot(x, y, r, "");
        }
        self.0.push_str("</g>");
        self
    }

    fn grains(&mut self, grains: &[Grain]) -> &mut Self {
        self.0.push_str(r#"<g class="grains">"#);
        for Grain { x, y, r, main, .. } in grains {
            self.dot(*x, *y, *r, if *main { "main" } else { "" });
        }
        self.0.push_str("</g>");
        self
    }

    fn add(&mut self, mark: std::fmt::Arguments) -> &mut Self {
        // Writing to a String can't fail.
        let _ = self.0.write_fmt(mark);
        self
    }

    pub fn finish(self) -> String {
        self.0
    }
}

/// Words at a place in a picture. `class` says which way they stand: `from` it, up `to` it,
/// or around it.
#[derive(Debug, Clone, PartialEq)]
pub struct Words {
    pub x: f64,
    pub y: f64,
    pub class: &'static str,
    pub text: String,
}

impl Words {
    pub fn new(x: f64, y: f64, class: &'static str, text: impl Into<String>) -> Self {
        Self {
            x,
            y,
            class,
            text: text.into(),
        }
    }
}

/// How somebody goes along a picture: with the pointer, or from place to place with keys.
/// Left and down go back, right and up go on, as they do along time.
#[derive(Clone, Copy)]
pub struct Walk {
    pub count: usize,
    pub at: RwSignal<Option<usize>>,
    pub node: NodeRef<html::Div>,
}

impl Walk {
    pub fn new(count: usize) -> Self {
        Self {
            count,
            at: RwSignal::new(None),
            node: NodeRef::new(),
        }
    }

    pub fn go(self, to: Option<usize>) {
        if self.at.get_untracked() != to {
            self.at.set(to);
        }
    }

    /// Where the pointer is, from the left and from the top, and how wide the picture is.
    pub fn place(self, event: &ev::PointerEvent) -> Option<(f64, f64, f64)> {
        let node = self.node.get_untracked()?;
        let shown = node.get_bounding_client_rect();
        let (wide, high) = (
            f64::from(node.offset_width()),
            f64::from(node.offset_height()),
        );
        // The world can be drawn smaller than it is.
        let x = (f64::from(event.client_x()) - shown.left()) / shown.width() * wide;
        let y = (f64::from(event.client_y()) - shown.top()) / shown.height() * high;
        Some((x, y, wide))
    }

    /// Whether the key belongs to the picture.
    pub fn step(self, event: &ev::KeyboardEvent) -> bool {
        if event.ctrl_key() || event.alt_key() || event.meta_key() || self.count == 0 {
            return false;
        }
        let last = self.count - 1;
        let at = self.at.get_untracked();
        let to = match event.key().as_str() {
            "ArrowLeft" | "ArrowDown" => at.map_or(last, |at| at.saturating_sub(1)),
            "ArrowRight" | "ArrowUp" => at.map_or(0, |at| (at + 1).min(last)),
            "PageDown" => at.unwrap_or(last).saturating_sub(7),
            "PageUp" => (at.unwrap_or(last) + 7).min(last),
            "Home" => 0,
            "End" => last,
            // It leads out of the picture first, and only then out of the answer.
            "Escape" if at.is_some() => {
                event.prevent_default();
                self.go(None);
                return true;
            }
            _ => return false,
        };
        event.prevent_default();
        self.go(Some(to));
        true
    }

    /// Which place somebody who hears the picture is at. Before the first step, the newest.
    pub fn heard(self) -> usize {
        self.at.get().unwrap_or(self.count.saturating_sub(1))
    }
}

/// A picture. With grains it can be read: the pointer or the arrow keys choose the nearest
/// one, and `read` gets its words. A press opens the record it stands for.
#[component]
pub fn Plot(
    height: f64,
    /// What lies under the grains, and what lies over them.
    under: Drawing,
    #[prop(optional)] over: Drawing,
    #[prop(optional)] grains: Vec<Grain>,
    #[prop(optional)] read: RwSignal<Option<String>>,
    words: Vec<Words>,
) -> impl IntoView {
    let here = Here::expect();
    let mut drawn = under;
    drawn.grains(&grains);
    drawn.0.push_str(&over.finish());
    let walk = Walk::new(grains.len());
    let opens = grains.iter().any(|grain| grain.way.is_some());
    let label = (walk.count > 1).then(|| {
        let enter = if opens { ", Enter opens it" } else { "" };
        format!(
            "{} values. Left and right go from one to the next{enter}.",
            walk.count
        )
    });
    let grains = StoredValue::new(grains);
    let chosen = walk.at;
    let choose = move |next: Option<usize>| walk.go(next);
    Effect::new(move |_| {
        let says = |at: usize| grains.with_value(|grains| Some(grains.get(at)?.says.clone()));
        read.set(chosen.get().and_then(says));
    });
    let nearest = move |event: &ev::PointerEvent| {
        let (x, y, wide) = walk.place(event)?;
        grains.with_value(|grains| {
            let far = |grain: &Grain| (grain.x * wide - x).hypot(grain.y - y);
            let near = grains.iter().map(far).enumerate();
            let near = near.min_by(|(_, a), (_, b)| a.total_cmp(b));
            near.filter(|(_, far)| *far < REACH).map(|(at, _)| at)
        })
    };
    let press = move || {
        let way = |at: usize| grains.with_value(|grains| grains.get(at)?.way.clone());
        if let Some(way) = chosen.get_untracked().and_then(way) {
            here.follow(way);
        }
    };
    let step = move |event: ev::KeyboardEvent| {
        if event.key() == "Enter" && chosen.get_untracked().is_some() {
            event.prevent_default();
            press();
        } else if walk.count > 1 {
            walk.step(&event);
        }
    };
    let mark = move || {
        let grain = |at: usize| grains.with_value(|grains| grains.get(at).cloned());
        let Grain { x, y, r, .. } = chosen.get().and_then(grain)?;
        let x = format!("{:.3}%", x * 100.0);
        Some(view! { <circle class="chosen" cx=x cy=y.to_string() r=r.to_string()></circle> })
    };
    let words = words
        .into_iter()
        .map(|Words { x, y, class, text }| {
            let place = format!("left:{:.3}%;top:{y:.1}px", x * 100.0);
            view! {
                <span class=format!("at {class}") style=place>
                    {text}
                </span>
            }
        })
        .collect_view();
    view! {
        <div
            class="plot"
            node_ref=walk.node
            style=format!("height:{height}px")
            data-reads=opens
            tabindex=label.is_some().then_some("0")
            role=label.is_some().then_some("group")
            aria-label=label
            on:pointermove=move |event| choose(nearest(&event))
            on:pointerleave=move |_| choose(None)
            on:blur=move |_| choose(None)
            on:click=move |_| press()
            on:keydown=step
        >
            <svg aria-hidden="true" inner_html=drawn.finish()></svg>
            <svg aria-hidden="true">
                <g class="grains">{mark}</g>
            </svg>
            {words}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_drawn_the_same_every_time() {
        let draw = || {
            let mut drawing = Drawing::default();
            drawing.guess(4, 30, |dice| (dice.roll(), 10.0 + dice.normal()));
            drawing.finish()
        };
        assert_eq!(draw(), draw());
        let mut dice = Dice::new(1);
        let rolls: Vec<f64> = (0..1000).map(|_| dice.roll()).collect();
        assert!(rolls.iter().all(|roll| (0.0..1.0).contains(roll)));
        let middle = rolls.iter().sum::<f64>() / 1000.0;
        assert!((0.45..0.55).contains(&middle), "{middle}");
    }
}

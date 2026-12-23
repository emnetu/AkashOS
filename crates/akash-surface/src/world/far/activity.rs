//! A small still picture beside a project where something is going on.

use std::f64::consts::{PI, TAU};

use leptos::{html, prelude::*};
use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement};

use crate::light::Dye;

const WIDE: f64 = 116.0;
const HIGH: f64 = 24.0;
const GRAINS: u32 = 145;
/// Sharp on a screen with twice as many pixels.
const DENSE: f64 = 2.0;

/// Every seed has its own picture, and it is the same whenever it is drawn.
#[component]
pub fn Activity(seed: u32) -> impl IntoView {
    let dye = Dye::expect();
    let canvas = NodeRef::<html::Canvas>::new();
    Effect::new(move |_| {
        dye.0.track();
        if let Some(canvas) = canvas.get() {
            draw(&canvas, seed);
        }
    });
    view! {
        <canvas
            class="activity"
            node_ref=canvas
            width=(WIDE * DENSE).to_string()
            height=(HIGH * DENSE).to_string()
            aria-hidden="true"
        ></canvas>
    }
}

fn draw(canvas: &HtmlCanvasElement, seed: u32) -> Option<()> {
    let pen: CanvasRenderingContext2d = canvas.get_context("2d").ok()??.unchecked_into();
    let style = window().get_computed_style(canvas).ok()??;
    let colour = style.get_property_value("color").ok()?;
    pen.set_transform(DENSE, 0.0, 0.0, DENSE, 0.0, 0.0).ok()?;
    pen.clear_rect(0.0, 0.0, WIDE, HIGH);
    pen.set_fill_style_str(&colour);
    let mut next = shares(seed);
    for _ in 0..GRAINS {
        let along = next();
        let loose = (PI * along).sin();
        let bend = 4.0 * (along * 7.0 + f64::from(seed)).sin();
        let y = HIGH / 2.0 + bend + (next() - 0.5) * (2.0 + 15.0 * loose);
        let size = 0.4 + next() * 1.05;
        pen.set_global_alpha(0.23 + 0.61 * next());
        pen.begin_path();
        pen.arc(4.0 + 108.0 * along, y, size, 0.0, TAU).ok()?;
        pen.fill();
    }
    Some(())
}

/// Numbers from 0 to 1 that look like chance and are always the same for one seed.
fn shares(seed: u32) -> impl FnMut() -> f64 {
    let mut state = seed.wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995;
    move || {
        state = state.wrapping_add(0x6d2b_79f5);
        let mut mixed = (state ^ (state >> 15)).wrapping_mul(1 | state);
        mixed ^= mixed.wrapping_add((mixed ^ (mixed >> 7)).wrapping_mul(61 | mixed));
        f64::from(mixed ^ (mixed >> 14)) / f64::from(u32::MAX)
    }
}

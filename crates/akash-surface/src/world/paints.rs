//! Every kind of paint, prepared while nobody waits.
//!
//! The first time the browser draws something of a new kind (a gradient in a rounded box, a
//! soft shadow, a layer that fades), it builds a small program for the graphics card. Until
//! that's done nothing in the window moves: 20 to 290 ms for each. Later sessions find it on
//! the disk. So right after its first picture the window draws one small element of every kind,
//! too faint to change a single pixel. Whoever does something meanwhile comes first.
//!
//! What counts is the kind, not the color: how something is filled, whether it's rounded, cut
//! off or blurred, and whether it fades or changes its size as a layer. Something that looks
//! new in this way belongs into `paints.html`.

use std::time::Duration;

use leptos::prelude::*;
use wasm_bindgen::{JsCast, prelude::Closure};
use web_sys::HtmlElement;

use super::state::World;

/// One piece on every line, in the order in which someone is likely to need them. Whoever does
/// something meanwhile waits for one of them at most.
const PIECES: &str = include_str!("paints.html");

/// Someone who did nothing for this long isn't in the middle of something.
const QUIET: Duration = Duration::from_millis(400);

/// How many frames a piece stays, so that it's really drawn.
const FRAMES: u8 = 2;

/// What somebody does. The preparation hears it first, whoever else takes it.
const HANDS: [&str; 3] = ["keydown", "pointerdown", "wheel"];

/// Begins once the world has been drawn for the first time.
pub fn prepare(world: World) {
    let begun = StoredValue::new(false);
    Effect::new(move |_| {
        if world.ready.get() && !begun.get_value() {
            begun.set_value(true);
            after(2, begin);
        }
    });
}

fn begin() {
    let Some(stage) = document()
        .create_element("div")
        .ok()
        .and_then(|made| made.dyn_into::<HtmlElement>().ok())
    else {
        return;
    };
    stage.set_class_name("w-paints");
    let _ = stage.set_attribute("aria-hidden", "true");
    let _ = document().body().map(|body| body.append_child(&stage));
    let touched = StoredValue::new(f64::NEG_INFINITY);
    let touch = Closure::<dyn Fn()>::new(move || touched.set_value(now()));
    let hear = |name| {
        let call = touch.as_ref().unchecked_ref();
        let _ = window().add_event_listener_with_callback_and_bool(name, call, true);
    };
    HANDS.into_iter().for_each(hear);
    let pieces = PIECES
        .lines()
        .filter(|line| line.starts_with("<i") || line.starts_with("<svg"));
    next(pieces, stage, touched, move || {
        for name in HANDS {
            let call = touch.as_ref().unchecked_ref();
            let _ = window().remove_event_listener_with_callback_and_bool(name, call, true);
        }
    });
}

fn next(
    mut left: impl Iterator<Item = &'static str> + Clone + 'static,
    stage: HtmlElement,
    touched: StoredValue<f64>,
    done: impl FnOnce() + 'static,
) {
    if now() - touched.get_value() < QUIET.as_secs_f64() * 1000.0 {
        stage.set_inner_html("");
        set_timeout(move || next(left, stage, touched, done), QUIET);
        return;
    }
    let Some(piece) = left.next() else {
        stage.remove();
        done();
        return;
    };
    stage.set_inner_html(piece);
    after(FRAMES, move || next(left, stage, touched, done));
}

/// Calls back when this many more frames have begun.
fn after(frames: u8, then: impl FnOnce() + 'static) {
    let then: Box<dyn FnOnce()> = Box::new(then);
    match frames {
        0 => then(),
        _ => request_animation_frame(move || after(frames - 1, then)),
    }
}

fn now() -> f64 {
    window().performance().map_or(0.0, |clock| clock.now())
}

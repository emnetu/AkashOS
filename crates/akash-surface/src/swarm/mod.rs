//! The same numbered grains turn in the air, move out and settle into paper.

mod gpu;
mod score;

use leptos::{ev, prelude::*};
use wasm_bindgen::{JsCast, prelude::Closure};
use web_sys::HtmlCanvasElement;

use crate::{
    motion::{Rect, Spring},
    shell::{Shell, media_query},
};
use gpu::Gpu;
use score::Performance;

const AWAY: [f32; 2] = [-512.0, -512.0];

#[component]
pub fn Swarm() -> impl IntoView {
    let shell = Shell::expect();
    let node = NodeRef::<leptos::html::Canvas>::new();
    let lost = RwSignal::new(false);
    let renderer = RwSignal::new("starting");
    let dark = media_query("(prefers-color-scheme: dark)");

    Effect::new(move |_| {
        let Some(canvas) = node.get() else { return };
        shell.motion.gpu.set(false);
        if lost.get() {
            renderer.set("still");
            return;
        }
        match Gpu::new(&canvas) {
            Ok(gpu) => {
                renderer.set("webgl2");
                animate(shell, canvas, gpu, dark);
            }
            Err(message) => {
                leptos::logging::warn!("Using a still engraving: {message}");
                renderer.set("still");
            }
        }
    });

    view! {
        <canvas class="swarm" node_ref=node aria-hidden="true"
            data-testid="swarm" data-renderer=move || renderer.get() />
    }
    .into_inner()
    .on(
        ev::Custom::new("webglcontextlost"),
        move |event: web_sys::Event| {
            event.prevent_default();
            lost.set(true);
        },
    )
    .on(
        ev::Custom::new("webglcontextrestored"),
        move |_: web_sys::Event| lost.set(false),
    )
}

fn animate(shell: Shell, canvas: HtmlCanvasElement, gpu: Gpu, dark: RwSignal<bool>) {
    let callback = StoredValue::new_local(None::<Closure<dyn FnMut(f64)>>);
    let pending = StoredValue::new(None::<i32>);
    let dirty = StoredValue::new(true);
    let pointer = StoredValue::new(AWAY);
    let request = move || {
        if pending.get_value().is_none() {
            callback.with_value(|slot| {
                if let Some(cb) = slot {
                    match window().request_animation_frame(cb.as_ref().unchecked_ref()) {
                        Ok(id) => pending.set_value(Some(id)),
                        Err(_) => {
                            shell.motion.gpu.set(false);
                            leptos::logging::warn!("The browser could not schedule a swarm frame");
                        }
                    }
                }
            });
        }
    };
    let invalidate = move || {
        dirty.set_value(true);
        request();
    };

    let mut performance = Performance::default();
    let mut home = Spring::at([0.0; 3]);
    let mut hand = Spring::at(AWAY);
    let mut goal = home.position;
    let mut screen = [0.0; 4];
    let mut last = None;
    let mut drawn = ("", "");
    callback.set_value(Some(Closure::new(move |now: f64| {
        pending.set_value(None);
        let calm = shell.motion.calm.get_untracked();
        let cues = shell.motion.drain();
        if dirty.get_value() || !cues.is_empty() {
            if dirty.get_value() {
                screen = size(&canvas, &gpu);
                palette(&canvas, &gpu);
                dirty.set_value(false);
            }
            goal = anchor(screen);
            if last.is_none() || calm {
                home = Spring::at(goal);
            }
        }
        let seconds = ((now - last.unwrap_or(now)) * 0.001) as f32;
        last = Some(now);
        home.follow(goal, 15.0, seconds);
        hand.follow(pointer.get_value(), 28.0, seconds);
        screen[3] = if calm { 4.2 } else { (now * 0.001) as f32 };
        gpu.begin(screen, if calm { AWAY } else { hand.position });
        let state = if calm {
            performance = Performance::default();
            gpu.air(home.position, 0.0, 1.0, 0.0);
            ("idle", "idle")
        } else {
            for cue in cues {
                performance.cue(cue, now, home.position, shell, &gpu);
            }
            performance.draw(&gpu, home.position, now)
        };
        // The measurement hook belongs to the draw, never to the network callback.
        if drawn.0 != state.0 {
            let _ = canvas.set_attribute("data-phase", state.0);
        }
        if drawn.1 != state.1 {
            let _ = canvas.set_attribute("data-state", state.1);
        }
        drawn = state;
        if !shell.motion.gpu.get_untracked() {
            shell.motion.gpu.set(true);
        }
        if !calm {
            request();
        }
    })));
    Effect::new(move |_| {
        dark.track();
        shell.now_ms.track();
        shell.settings.track();
        shell.booted.track();
        shell.phase.track();
        shell.launcher.track();
        shell.preferences.track();
        shell.motion.calm.track();
        shell.motion.home_changed.track();
        invalidate();
    });
    let resize = window_event_listener(ev::resize, move |_| invalidate());
    let moved = window_event_listener(ev::pointermove, move |e| {
        pointer.set_value([e.client_x() as f32, e.client_y() as f32]);
    });
    let leave = window_event_listener(ev::pointerout, move |e| {
        if e.related_target().is_none() {
            pointer.set_value(AWAY);
        }
    });
    on_cleanup(move || {
        resize.remove();
        moved.remove();
        leave.remove();
        if let Some(id) = pending.try_get_value().flatten() {
            let _ = window().cancel_animation_frame(id);
        }
    });
}

fn size(canvas: &HtmlCanvasElement, gpu: &Gpu) -> [f32; 4] {
    let w = canvas.client_width().max(1) as f32;
    let h = canvas.client_height().max(1) as f32;
    let scale = (window().device_pixel_ratio() as f32)
        .min(2.0)
        .min((4_000_000.0 / (w * h)).sqrt());
    gpu.resize(
        canvas,
        (w * scale).round() as u32,
        (h * scale).round() as u32,
    );
    [w, h, scale, 0.0]
}

fn anchor([w, h, ..]: [f32; 4]) -> [f32; 3] {
    if let Ok(Some(node)) = document().query_selector("[data-swarm-home]") {
        let rect = Rect::of(&node);
        let (x, y) = rect.centre();
        if rect.h > 0.0 {
            return [x, y, rect.h / 2.0];
        }
    }
    [0.5 * w, 0.43 * h, (h * 0.135).min(136.0)]
}

fn palette(canvas: &HtmlCanvasElement, gpu: &Gpu) {
    let style = window().get_computed_style(canvas).ok().flatten();
    let color = |name| {
        let value = style.as_ref()?.get_property_value(name).ok()?;
        let hex = u32::from_str_radix(value.trim().strip_prefix('#')?, 16).ok()?;
        Some([16, 8, 0].map(|bits| ((hex >> bits) & 255u32) as f32 / 255.0))
    };
    let lean = style
        .as_ref()
        .and_then(|s| s.get_property_value("--lean").ok())
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(-0.4);
    let lamp = document()
        .document_element()
        .and_then(|root| root.get_attribute("data-mode"))
        .is_some_and(|m| m == "dark");
    gpu.palette(
        color("--swarm-ink").unwrap_or([0.10, 0.18, 0.165]),
        color("--swarm-glint").unwrap_or([0.68, 0.30, 0.07]),
        [lean, if lamp { 0.42 } else { -0.42 }],
    );
}

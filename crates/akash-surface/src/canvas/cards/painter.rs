//! What grain is, and the one place it is drawn from. Drawings wait their turn here. Each
//! is made out of sight, so that nobody sees it half done, and a little in every frame, so
//! that nothing that moves ever has to wait for it.

use std::{cell::RefCell, collections::VecDeque, ops::Range, time::Duration};

use leptos::{html, prelude::*};
use wasm_bindgen::{Clamped, JsCast, closure::Closure};
use web_sys::{
    CanvasRenderingContext2d, CssStyleDeclaration, HtmlCanvasElement, ImageData, ResizeObserver,
};

const TILE: usize = 128;
/// The order in which grains land: blue noise from `design/textures/build.py`.
static ORDER: &[u8; TILE * TILE] = include_bytes!("scatter.bin");
/// A very large drawing on a dense screen gets coarser grain rather than a late first frame.
const MOST_GRAINS: f32 = 2.0e6;
/// How long drawing may hold up one frame, and how many rows it does at a time.
const SLICE_MS: f64 = 5.0;
const BAND: usize = 48;

/// Gives the pixels of some rows. None at all means it was still getting ready.
pub type Rows = Box<dyn FnMut(Range<usize>) -> Vec<u8>>;

struct Painting {
    canvas: HtmlCanvasElement,
    draft: HtmlCanvasElement,
    pen: CanvasRenderingContext2d,
    rows: Rows,
    done: usize,
}

thread_local! {
    static WAITING: RefCell<VecDeque<Painting>> = const { RefCell::new(VecDeque::new()) };
}

/// Draws on a canvas as soon as there is time. `plan` is told how many pixels a row has
/// and how wide one is in CSS pixels.
pub fn paint(
    canvas: &HtmlCanvasElement,
    (width, height): (f32, f32),
    plan: impl FnOnce(usize, f32) -> Rows,
) {
    let dense = window().device_pixel_ratio().clamp(1.0, 3.0) as f32;
    let dense = dense.min((MOST_GRAINS / (width * height)).sqrt());
    let columns = (width * dense) as usize;
    let Some((draft, pen)) = draft(columns as u32, (height * dense) as u32) else {
        return;
    };
    let painting = Painting {
        canvas: canvas.clone(),
        draft,
        pen,
        rows: plan(columns, 1.0 / dense),
        done: 0,
    };
    let idle = WAITING.with_borrow_mut(|waiting| {
        let idle = waiting.is_empty();
        match waiting.iter_mut().find(|other| other.canvas == *canvas) {
            Some(older) => *older = painting,
            None => waiting.push_back(painting),
        }
        idle
    });
    if idle {
        request_animation_frame(work);
    }
}

fn draft(columns: u32, rows: u32) -> Option<(HtmlCanvasElement, CanvasRenderingContext2d)> {
    let canvas: HtmlCanvasElement = document().create_element("canvas").ok()?.unchecked_into();
    canvas.set_width(columns.max(1));
    canvas.set_height(rows.max(1));
    let pen = pen(&canvas)?;
    Some((canvas, pen))
}

fn pen(canvas: &HtmlCanvasElement) -> Option<CanvasRenderingContext2d> {
    Some(canvas.get_context("2d").ok()??.unchecked_into())
}

fn work() {
    let now = || window().performance().map_or(0.0, |clock| clock.now());
    let started = now();
    let more = WAITING.with_borrow_mut(|waiting| {
        while let Some(painting) = waiting.front_mut() {
            if !painting.canvas.is_connected() || painting.advance().is_none() {
                waiting.pop_front();
            }
            if now() - started > SLICE_MS {
                break;
            }
        }
        !waiting.is_empty()
    });
    if more {
        request_animation_frame(work);
    }
}

impl Painting {
    /// Does one step, or returns `None` once it is hung up.
    fn advance(&mut self) -> Option<()> {
        let (columns, rows) = (self.draft.width(), self.draft.height());
        let band = self.done..(self.done + BAND).min(rows as usize);
        if !band.is_empty() {
            let pixels = (self.rows)(band.clone());
            if !pixels.is_empty() {
                let image = ImageData::new_with_u8_clamped_array(Clamped(&pixels), columns).ok()?;
                let top = self.done as f64;
                self.pen.put_image_data(&image, 0.0, top).ok()?;
                self.done = band.end;
            }
            return Some(());
        }
        self.canvas.set_width(columns);
        self.canvas.set_height(rows);
        pen(&self.canvas)?
            .draw_image_with_html_canvas_element(&self.draft, 0.0, 0.0)
            .ok()?;
        let _ = self.canvas.set_attribute("data-drawn", "");
        None
    }
}

/// The size a canvas has in the layout, whatever a transform does to it. The first one
/// comes at once, because the first look must be right. After that it waits until the
/// size has stopped changing.
pub fn measured(node: NodeRef<html::Canvas>) -> ReadSignal<Option<(f32, f32)>> {
    let (size, set_size) = signal(None);
    let watch = StoredValue::new_local(None::<(ResizeObserver, Closure<dyn FnMut()>)>);
    let waiting = StoredValue::new(None::<TimeoutHandle>);
    let measure = move || {
        if let Some(canvas) = node.try_get_untracked().flatten() {
            let found = (canvas.offset_width() as f32, canvas.offset_height() as f32);
            set_size.set(Some(found));
        }
    };
    Effect::new(move |_| {
        let Some(canvas) = node.get() else { return };
        let mut known = false;
        let resized = Closure::<dyn FnMut()>::new(move || {
            if !std::mem::replace(&mut known, true) {
                return measure();
            }
            let later = set_timeout_with_handle(measure, Duration::from_millis(140)).ok();
            waiting.update_value(|timer| {
                if let Some(timer) = std::mem::replace(timer, later) {
                    timer.clear();
                }
            });
        });
        if let Ok(observer) = ResizeObserver::new(resized.as_ref().unchecked_ref()) {
            observer.observe(&canvas);
            watch.set_value(Some((observer, resized)));
        }
    });
    on_cleanup(move || {
        if let Some(timer) = waiting.try_update_value(Option::take).flatten() {
            timer.clear();
        }
        if let Some((observer, _)) = watch.try_update_value(Option::take).flatten() {
            observer.disconnect();
        }
    });
    size
}

pub fn is_dark() -> bool {
    let root = document().document_element();
    root.and_then(|root| root.get_attribute("data-mode"))
        .as_deref()
        == Some("dark")
}

/// -1 when the light is on the left, 1 on the right.
pub fn lean(style: &CssStyleDeclaration) -> f32 {
    let lean = style.get_property_value("--lean").ok();
    lean.and_then(|lean| lean.trim().parse().ok())
        .unwrap_or(-0.5)
}

pub fn ink(style: &CssStyleDeclaration, name: &str) -> Option<[f32; 3]> {
    hex(&style.get_property_value(name).ok()?)
}

/// Reads `#1c1a2e`, the only way `palette.css` writes a colour.
fn hex(text: &str) -> Option<[f32; 3]> {
    let digits = text.trim().strip_prefix('#')?;
    let [_, red, green, blue] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    (digits.len() == 6).then(|| [red, green, blue].map(f32::from))
}

/// The turns grains take along one row, from 0 to 1. Another `layer` is another throw.
pub struct Turns {
    row: &'static [u8],
    along: usize,
}

impl Turns {
    pub fn on(row: usize, seed: usize, layer: usize) -> Self {
        let (down, along) = [(0, 0), (29, 53), (71, 17)][layer];
        Self {
            row: &ORDER[(row + down + seed) % TILE * TILE..][..TILE],
            along: along + seed,
        }
    }

    pub fn at(&self, column: usize) -> f32 {
        f32::from(self.row[(column + self.along) % TILE]) * (1.0 / 255.0)
    }
}

/// How much of one grain is there. Never simply all or nothing: that would read as spray
/// paint. `apart` is how far single grains stand out from each other.
pub fn settle(amount: f32, turn: f32, apart: f32) -> f32 {
    ((amount - turn) * apart + amount).clamp(0.0, 1.0)
}

pub fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn blend<const N: usize>(from: [f32; N], to: [f32; N], share: f32) -> [f32; N] {
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * share)
}

/// Slow, smooth unevenness from -1 to 1.
pub fn wander(x: f32, y: f32, seed: u32) -> f32 {
    let (left, top) = (x.floor(), y.floor());
    let (u, v) = (ease(x - left), ease(y - top));
    let knot = |dx: f32, dy: f32| {
        let mut h = ((left + dx) as i32 as u32).wrapping_mul(0x9e37_79b1)
            ^ ((top + dy) as i32 as u32).wrapping_mul(0x85eb_ca77)
            ^ seed.wrapping_mul(0xc2b2_ae3d);
        h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
        (h ^ (h >> 13)) as f32 / u32::MAX as f32 * 2.0 - 1.0
    };
    let upper = knot(0.0, 0.0) + (knot(1.0, 0.0) - knot(0.0, 0.0)) * u;
    let lower = knot(0.0, 1.0) + (knot(1.0, 1.0) - knot(0.0, 1.0)) * u;
    upper + (lower - upper) * v
}

/// A running mean along one axis of a mesh. `step` moves along it, `next` to the line
/// beside it.
pub fn soften(
    from: &[f32],
    columns: usize,
    rows: usize,
    step: usize,
    next: usize,
    radius: usize,
) -> Vec<f32> {
    let (length, lines) = if step == 1 {
        (columns, rows)
    } else {
        (rows, columns)
    };
    let mut to = vec![0.0; from.len()];
    let share = 1.0 / (2 * radius + 1) as f32;
    for line in 0..lines {
        let at = |i: usize| from[line * next + i * step];
        let mut sum: f32 = (0..radius.min(length)).map(at).sum();
        for i in 0..length {
            sum += if i + radius < length {
                at(i + radius)
            } else {
                0.0
            };
            to[line * next + i * step] = sum * share;
            if i >= radius {
                sum -= at(i - radius);
            }
        }
    }
    to
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_read_from_the_palette() {
        assert_eq!(hex(" #0cc807"), Some([12.0, 200.0, 7.0]));
        assert_eq!(hex("rgb(12, 200, 7)"), None);
        assert_eq!(hex("#fff"), None);
    }
}

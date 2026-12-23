//! What a loose sheet is made of. By day it is washi: white behind the writing, thinner
//! where there is none, with an uneven edge and a few flecks in it. After dark it is dust
//! that has caught the light around the words, and the wall shows through. Either way it
//! is drawn from what is written on it, so no two sheets are alike.

use std::{cell::RefCell, collections::VecDeque, ops::Range};

use leptos::{html, prelude::*};
use wasm_bindgen::{Clamped, JsCast, closure::Closure};
use web_sys::{
    CanvasRenderingContext2d, CssStyleDeclaration, Element, HtmlCanvasElement, ImageData,
    ResizeObserver,
};

use crate::{light::Dye, motion::Rect};

/// How far the drawing reaches past the sheet, for its shadow and its uneven edge.
const REACH: f32 = 36.0;
/// A sheet changes slowly, so its density is worked out on a coarse mesh of this size.
const MESH: f32 = 6.0;
const TILE: usize = 128;
/// The order in which grains land: blue noise from `design/textures/build.py`.
static ORDER: &[u8; TILE * TILE] = include_bytes!("scatter.bin");
/// A very large sheet on a dense screen gets coarser grain rather than a late first frame.
const MOST_GRAINS: f32 = 2.0e6;
/// How long drawing may hold up one frame, and how many rows it does at a time.
const SLICE_MS: f64 = 5.0;
const BAND: usize = 48;

/// The numbers were chosen by eye, on the wall, with real mail on the sheet.
struct Stuff {
    /// How much of it lies where nothing is written, and the most of the wall it hides.
    thin: f32,
    cover: f32,
    /// How far single grains stand out from each other.
    grain: f32,
    /// How many pixels the rim takes to give out, and how far it wanders.
    give: f32,
    wobble: f32,
    cloud: f32,
    /// How far it reaches from a line of writing, across and down, in steps of the mesh.
    spread: (usize, usize),
    shade: f32,
    blur: f32,
    /// How many flecks there are, and how strongly they keep to the thin parts.
    flecks: f32,
    rimmed: f32,
    warmth: f32,
}

const WASHI: Stuff = Stuff {
    thin: 0.53,
    cover: 0.8,
    grain: 0.85,
    give: 22.0,
    wobble: 7.0,
    cloud: 0.12,
    spread: (6, 5),
    shade: 0.5,
    blur: 40.0,
    flecks: 0.05,
    rimmed: 2.6,
    warmth: 0.0,
};

const HAZE: Stuff = Stuff {
    thin: 0.16,
    cover: 0.2,
    grain: 3.0,
    give: 28.0,
    wobble: 9.0,
    cloud: 0.2,
    spread: (7, 6),
    shade: 0.4,
    blur: 44.0,
    flecks: 0.05,
    rimmed: 2.0,
    warmth: 0.35,
};

struct Sheet {
    width: f32,
    height: f32,
    /// Everything there is to read or look at, measured from the sheet's own corner.
    words: Vec<Rect>,
    /// Size of the corner that is turned down.
    turn: f32,
    /// -1 when the light is on the left, 1 on the right.
    lean: f32,
    stuff: &'static Stuff,
    seed: u32,
}

/// What lies at each point of the mesh: paper, shadow and warm light, each from 0 to 1.
struct Density {
    columns: usize,
    points: Vec<[f32; 3]>,
}

struct Inks {
    dust: [f32; 3],
    shade: [f32; 3],
    glint: [f32; 3],
}

impl Sheet {
    fn density(&self) -> Density {
        let stuff = self.stuff;
        let columns = ((self.width + 2.0 * REACH) / MESH) as usize + 3;
        let rows = ((self.height + 2.0 * REACH) / MESH) as usize + 3;
        let written = self.written(columns, rows);
        let mut points = Vec::with_capacity(columns * rows);
        for row in 0..rows {
            let y = row as f32 * MESH - REACH;
            for column in 0..columns {
                let x = column as f32 * MESH - REACH;
                let drift = 0.68 * wander(x / 92.0, y / 92.0, self.seed)
                    + 0.32 * wander(x / 26.0, y / 26.0, self.seed ^ 0x51);
                let across = (2.0 * x / self.width - 1.0).clamp(-1.0, 1.0).powi(3);
                let down = (2.0 * y / self.height - 1.0).clamp(-1.0, 1.0).powi(3);
                let lit = (across * self.lean - down * 0.55).clamp(-1.0, 1.0);

                let give = stuff.give + 11.0 * lit;
                let inside = self.inside(x, y);
                let rim = ease((inside + drift * (stuff.wobble + 5.0 * lit) + 0.4 * give) / give);
                let body = stuff.thin + (0.98 - stuff.thin) * written[row * columns + column];
                let paper = rim * body * (1.0 + stuff.cloud * drift);

                // The shadow falls away from the light, and never under the sheet itself,
                // where it would only dirty the paper.
                let under = self.inside(x + self.lean * 9.0, y - 14.0);
                let beyond = 1.0 - ease((inside + 14.0) / 18.0);
                let shade = stuff.shade
                    * ease(under / stuff.blur + 0.6).powf(1.6)
                    * beyond
                    * (1.0 + 0.25 * drift);
                points.push([
                    paper.min(1.0),
                    shade.min(1.0),
                    stuff.warmth * lit.max(0.0) * rim,
                ]);
            }
        }
        Density { columns, points }
    }

    /// Distance to the nearest edge, positive on the sheet.
    fn inside(&self, x: f32, y: f32) -> f32 {
        let (half_w, half_h) = (self.width / 2.0, self.height / 2.0);
        let radius = 7.0_f32.min(half_w).min(half_h);
        let qx = (x - half_w).abs() - half_w + radius;
        let qy = (y - half_h).abs() - half_h + radius;
        let edge = radius - qx.max(0.0).hypot(qy.max(0.0)) - qx.max(qy).min(0.0);
        if self.turn == 0.0 {
            return edge;
        }
        let fold = (y - (x - self.width + self.turn)) * std::f32::consts::FRAC_1_SQRT_2;
        edge.min(fold)
    }

    /// How close each point is to something worth reading, from 0 to 1.
    fn written(&self, columns: usize, rows: usize) -> Vec<f32> {
        let mut near = vec![0.0; columns * rows];
        for word in &self.words {
            let (left, top) = ((word.x + REACH) / MESH, (word.y + REACH) / MESH);
            let (right, bottom) = (left + word.w / MESH, top + word.h / MESH);
            for row in top.max(0.0) as usize..(bottom.ceil() as usize).min(rows) {
                let tall = bottom.min(row as f32 + 1.0) - top.max(row as f32);
                for column in left.max(0.0) as usize..(right.ceil() as usize).min(columns) {
                    let wide = right.min(column as f32 + 1.0) - left.max(column as f32);
                    near[row * columns + column] += (tall * wide).max(0.0);
                }
            }
        }
        near.iter_mut().for_each(|value| *value = value.min(1.0));
        let (across, down) = self.stuff.spread;
        for _ in 0..3 {
            near = soften(&near, columns, rows, 1, columns, across);
            near = soften(&near, columns, rows, columns, 1, down);
        }
        near.iter().map(|value| ease(value * 1.7)).collect()
    }
}

/// A running mean along one axis of the mesh. `step` moves along it, `next` to the
/// line beside it.
fn soften(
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

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Slow, smooth unevenness from -1 to 1.
fn wander(x: f32, y: f32, seed: u32) -> f32 {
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

fn blend<const N: usize>(from: [f32; N], to: [f32; N], share: f32) -> [f32; N] {
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * share)
}

/// Lets the grain fall on some rows of a drawing, one to each pixel. `size` is a pixel's
/// width in CSS pixels. A grain is never simply there or not: that would read as spray paint.
fn scatter(
    density: &Density,
    columns: usize,
    rows: Range<usize>,
    size: f32,
    seed: usize,
    stuff: &Stuff,
    inks: &Inks,
) -> Vec<u8> {
    const NOTHING: f32 = 0.004;
    let settle =
        |amount: f32, order: f32, grain: f32| ((amount - order) * grain + amount).clamp(0.0, 1.0);
    let mesh = density.columns;
    let mut line = vec![[0.0; 3]; mesh];
    let mut out = vec![0; columns * rows.len() * 4];
    for (row, pixels) in rows.zip(out.chunks_exact_mut(columns * 4)) {
        let y = (row as f32 + 0.5) * size / MESH;
        let above = &density.points[y as usize * mesh..][..2 * mesh];
        for (column, value) in line.iter_mut().enumerate() {
            *value = blend(above[column], above[mesh + column], y.fract());
        }
        let order_at = |down: usize| &ORDER[(row + down + seed) % TILE * TILE..][..TILE];
        let orders = [(order_at(0), 0), (order_at(29), 53), (order_at(71), 17)];
        for (column, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = (column as f32 + 0.5) * size / MESH;
            let [paper, shade, warm] = blend(line[x as usize], line[x as usize + 1], x.fract());
            if paper < NOTHING && shade < NOTHING {
                continue;
            }
            let order = |which: usize| {
                let (tile, along) = orders[which];
                f32::from(tile[(column + along + seed) % TILE]) * (1.0 / 255.0)
            };
            let sheet = if paper < NOTHING {
                0.0
            } else {
                settle(paper, order(0), stuff.grain) * stuff.cover
            };
            let shadow = if shade < NOTHING {
                0.0
            } else {
                settle(shade, order(1), 0.7) * 0.5 * (1.0 - sheet)
            };
            let alpha = sheet + shadow;
            if alpha < NOTHING {
                continue;
            }
            let (bare, chance) = (1.0 - paper, order(2));
            let ink = if bare > 0.25
                && chance < stuff.flecks
                && chance < stuff.flecks * bare.powf(stuff.rimmed)
            {
                inks.glint
            } else {
                blend(inks.dust, inks.glint, warm)
            };
            let colour = blend(inks.shade, ink, sheet / alpha);
            for (channel, value) in pixel.iter_mut().zip(colour) {
                *channel = value as u8;
            }
            pixel[3] = (alpha * 255.0) as u8;
        }
    }
    out
}

/// A sheet on its way to the wall. It is drawn out of sight, so that nobody sees it half
/// done, and a little in each frame, so that the swarm never stumbles over it.
struct Painting {
    canvas: HtmlCanvasElement,
    draft: HtmlCanvasElement,
    pen: CanvasRenderingContext2d,
    sheet: Sheet,
    inks: Inks,
    density: Option<Density>,
    size: f32,
    done: usize,
}

thread_local! {
    static WAITING: RefCell<VecDeque<Painting>> = const { RefCell::new(VecDeque::new()) };
}

fn paint(canvas: &HtmlCanvasElement) {
    let Some(painting) = Painting::of(canvas) else {
        return;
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
    fn of(canvas: &HtmlCanvasElement) -> Option<Self> {
        let (sheet, inks) = read(canvas)?;
        let (full_w, full_h) = (sheet.width + 2.0 * REACH, sheet.height + 2.0 * REACH);
        let dense = window().device_pixel_ratio().clamp(1.0, 3.0) as f32;
        let dense = dense.min((MOST_GRAINS / (full_w * full_h)).sqrt());
        let draft = document()
            .create_element("canvas")
            .ok()?
            .unchecked_into::<HtmlCanvasElement>();
        draft.set_width((full_w * dense) as u32);
        draft.set_height((full_h * dense) as u32);
        Some(Self {
            canvas: canvas.clone(),
            pen: pen(&draft)?,
            draft,
            sheet,
            inks,
            density: None,
            size: 1.0 / dense,
            done: 0,
        })
    }

    /// Does one step, or returns `None` once it is hung up.
    fn advance(&mut self) -> Option<()> {
        let Some(density) = &self.density else {
            self.density = Some(self.sheet.density());
            return Some(());
        };
        let (columns, rows) = (self.draft.width(), self.draft.height());
        let band = self.done..(self.done + BAND).min(rows as usize);
        if !band.is_empty() {
            let pixels = scatter(
                density,
                columns as usize,
                band.clone(),
                self.size,
                self.sheet.seed as usize % 9_973,
                self.sheet.stuff,
                &self.inks,
            );
            let image = ImageData::new_with_u8_clamped_array(Clamped(&pixels), columns).ok()?;
            self.pen
                .put_image_data(&image, 0.0, self.done as f64)
                .ok()?;
            self.done = band.end;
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

fn pen(canvas: &HtmlCanvasElement) -> Option<CanvasRenderingContext2d> {
    Some(canvas.get_context("2d").ok()??.unchecked_into())
}

/// Everything the page knows about a sheet, read in one go.
fn read(canvas: &HtmlCanvasElement) -> Option<(Sheet, Inks)> {
    let sheet = canvas.parent_element()?;
    let bounds = Rect::of(&sheet);
    // Layout sizes, so a view caught mid-transform is still drawn at its real size.
    let (full_w, full_h) = (canvas.offset_width() as f32, canvas.offset_height() as f32);
    let (width, height) = (full_w - 2.0 * REACH, full_h - 2.0 * REACH);
    if width < 8.0 || height < 8.0 || bounds.w < 1.0 {
        return None;
    }
    let zoom = width / bounds.w;
    let style = window().get_computed_style(canvas).ok()??;
    let inks = Inks {
        dust: ink(&style, "--dust")?,
        shade: ink(&style, "--shade")?,
        glint: ink(&style, "--swarm-glint")?,
    };
    let root = document().document_element()?;
    let dark = root.get_attribute("data-mode").as_deref() == Some("dark");
    let mut words = words(&sheet, bounds, zoom);
    let turned = sheet
        .query_selector(":scope > .turned, :scope > button > .turned")
        .ok()?
        .map(|corner| Rect::of(&corner).w * zoom);
    if let Some(turn) = turned {
        // Something has to be there to be turned down.
        words.push(Rect {
            x: width - turn - 14.0,
            y: 0.0,
            w: turn + 14.0,
            h: turn + 14.0,
        });
    }
    let name = sheet
        .get_attribute("data-item-id")
        .unwrap_or_else(|| format!("{width}{height}"));
    let sheet = Sheet {
        width,
        height,
        words,
        turn: turned.unwrap_or(0.0),
        lean: style
            .get_property_value("--lean")
            .ok()
            .and_then(|lean| lean.trim().parse().ok())
            .unwrap_or(-0.5),
        stuff: if dark { &HAZE } else { &WASHI },
        seed: name.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
        }),
    };
    Some((sheet, inks))
}

/// Where the lines of writing are, and anything marked `data-ink`.
fn words(sheet: &Element, bounds: Rect, zoom: f32) -> Vec<Rect> {
    const TEXT: u32 = 4;
    let mut found = Vec::new();
    let mut keep = |rect: web_sys::DomRect| {
        found.push(Rect {
            x: (rect.x() as f32 - bounds.x) * zoom,
            y: (rect.y() as f32 - bounds.y) * zoom,
            w: rect.width() as f32 * zoom,
            h: rect.height() as f32 * zoom,
        });
    };
    if let Ok(marked) = sheet.query_selector_all("[data-ink]") {
        for i in 0..marked.length() {
            if let Some(element) = marked.item(i).and_then(|n| n.dyn_into::<Element>().ok()) {
                keep(element.get_bounding_client_rect());
            }
        }
    }
    let Ok(walk) = document().create_tree_walker_with_what_to_show(sheet, TEXT) else {
        return found;
    };
    let Ok(range) = document().create_range() else {
        return found;
    };
    while let Ok(Some(text)) = walk.next_node() {
        if range.select_node(&text).is_err() {
            continue;
        }
        if let Some(lines) = range.get_client_rects() {
            for i in 0..lines.length() {
                if let Some(line) = lines.item(i).filter(|line| line.width() > 2.0) {
                    keep(line);
                }
            }
        }
    }
    found
}

fn ink(style: &CssStyleDeclaration, name: &str) -> Option<[f32; 3]> {
    hex(&style.get_property_value(name).ok()?)
}

/// Reads `#1c1a2e`, the only way `palette.css` writes a colour.
fn hex(text: &str) -> Option<[f32; 3]> {
    let digits = text.trim().strip_prefix('#')?;
    let [_, red, green, blue] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    (digits.len() == 6).then(|| [red, green, blue].map(f32::from))
}

#[component]
pub fn Ground() -> impl IntoView {
    let node = NodeRef::<html::Canvas>::new();
    let dye = Dye::expect();
    let watch = StoredValue::new_local(None::<(ResizeObserver, Closure<dyn FnMut()>)>);
    let waiting = StoredValue::new(None::<TimeoutHandle>);
    let again = move || {
        waiting.update_value(|timer| {
            if let Some(timer) = timer.take() {
                timer.clear();
            }
        });
        if let Some(canvas) = node.get_untracked() {
            paint(&canvas);
        }
    };
    Effect::new(move |_| {
        let Some(canvas) = node.get() else { return };
        let mut drawn = false;
        let resized = Closure::<dyn FnMut()>::new(move || {
            // The first look must be right. After that, wait until it stops changing.
            if !std::mem::replace(&mut drawn, true) {
                return again();
            }
            let later = set_timeout_with_handle(again, std::time::Duration::from_millis(140)).ok();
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
    Effect::new(move |drawn_before: Option<()>| {
        dye.0.track();
        if drawn_before.is_some() {
            again();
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
    view! { <canvas class="ground" aria-hidden="true" node_ref=node></canvas> }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(words: Vec<Rect>, stuff: &'static Stuff) -> Sheet {
        Sheet {
            width: 400.0,
            height: 300.0,
            words,
            turn: 0.0,
            lean: -0.5,
            stuff,
            seed: 7,
        }
    }

    fn lines() -> Vec<Rect> {
        (2..7)
            .map(|i| Rect {
                x: 40.0,
                y: i as f32 * 24.0,
                w: 320.0,
                h: 18.0,
            })
            .collect()
    }

    fn at(density: &Density, x: f32, y: f32) -> [f32; 3] {
        let (column, row) = ((x + REACH) / MESH, (y + REACH) / MESH);
        density.points[row as usize * density.columns + column as usize]
    }

    #[test]
    fn a_sheet_is_thickest_behind_words_and_gone_past_its_edge() {
        for stuff in [&WASHI, &HAZE] {
            let density = sheet(lines(), stuff).density();
            assert!(at(&density, 200.0, 100.0)[0] > 0.8);
            assert!(at(&density, 200.0, 260.0)[0] < 0.7);
            assert_eq!(at(&density, -30.0, 150.0)[0], 0.0);
            assert!(
                density
                    .points
                    .iter()
                    .flatten()
                    .all(|d| (0.0..=1.0).contains(d))
            );
        }
    }

    #[test]
    fn a_turned_corner_leaves_the_wall_bare() {
        let mut turned = sheet(Vec::new(), &WASHI);
        turned.turn = 40.0;
        assert!(turned.inside(392.0, 8.0) < 0.0);
        assert!(turned.inside(340.0, 8.0) > 0.0);
        assert!(sheet(Vec::new(), &WASHI).inside(392.0, 8.0) > 0.0);
    }

    #[test]
    fn after_dark_the_wall_shows_through_the_words() {
        let inks = Inks {
            dust: [200.0; 3],
            shade: [0.0; 3],
            glint: [250.0; 3],
        };
        let density = sheet(lines(), &HAZE).density();
        let pixels = scatter(&density, 472, 0..372, 1.0, 3, &HAZE, &inks);
        let behind = &pixels[(136 * 472 + 236) * 4..][..4];
        assert!(behind[0] > 190 && (30..=51).contains(&behind[3]));
        assert_eq!(pixels[3], 0);
    }

    #[test]
    fn colours_are_read_from_the_palette() {
        assert_eq!(hex(" #0cc807"), Some([12.0, 200.0, 7.0]));
        assert_eq!(hex("rgb(12, 200, 7)"), None);
        assert_eq!(hex("#fff"), None);
    }
}

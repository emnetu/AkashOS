//! Shapes filled with grain: the ground under a line, a column, a cord. They are lit from
//! the same side as the room. By day grain is ink, so it gathers in the shade. After dark
//! it is dust, so it gathers where the light falls.

use std::{f32::consts::TAU, ops::Range};

use leptos::{html, prelude::*};
use web_sys::HtmlCanvasElement;

use super::painter::{Turns, ease, ink, is_dark, lean, measured, paint, settle, soften, wander};
use crate::{light::Dye, motion::Rect};

/// How far a hill reaches below its baseline before the last of it is gone.
pub const MIST: f64 = 14.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    form: Form,
    /// How much grain there is, from 0 to 1.
    weight: f32,
    /// In `--picked` and not in `--grain`.
    picked: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum Form {
    /// The ground under a line, written the way `akash_figures` writes a path.
    Hill { line: String, foot: f32 },
    /// Round and upright. The lowest part of it, up to `mist` of its height, gives out.
    Column { place: Rect, round: f32, mist: f32 },
}

impl Shape {
    pub fn hill(line: &str, baseline: f64) -> Self {
        Self::new(Form::Hill {
            line: line.into(),
            foot: (baseline + MIST) as f32,
        })
    }

    pub fn column((x, y, w, h): (f64, f64, f64, f64), round: f32, mist: f32) -> Self {
        let [x, y, w, h] = [x, y, w, h].map(|n| n as f32);
        Self::new(Form::Column {
            place: Rect { x, y, w, h },
            round,
            mist,
        })
    }

    fn new(form: Form) -> Self {
        Self {
            form,
            weight: 1.0,
            picked: false,
        }
    }

    pub fn weigh(self, weight: f32) -> Self {
        Self { weight, ..self }
    }

    #[expect(dead_code, reason = "columns of a chart are next")]
    pub fn pick(self, picked: bool) -> Self {
        Self { picked, ..self }
    }
}

/// A canvas that fills the box it is in.
#[component]
pub fn Grain(
    #[prop(into)] shapes: Signal<Vec<Shape>>,
    /// Told the width and height of the box, in CSS pixels.
    size: RwSignal<(f64, f64)>,
    /// How far the canvas goes on below the box.
    #[prop(optional)]
    foot: f64,
) -> impl IntoView {
    let node = NodeRef::<html::Canvas>::new();
    let dye = Dye::expect();
    let full = measured(node);
    Effect::new(move |_| {
        if let Some((width, height)) = full.get() {
            size.set((width.into(), f64::from(height) - foot));
        }
    });
    Effect::new(move |_| {
        dye.0.track();
        let (shapes, full) = (shapes.get(), full.get());
        if let (Some(full), Some(canvas)) = (full, node.get_untracked())
            && !shapes.is_empty()
        {
            draw(&canvas, full, &shapes);
        }
    });
    view! {
        <canvas
            class="grain"
            aria-hidden="true"
            node_ref=node
            style=("--foot", format!("{foot}px"))
        ></canvas>
    }
}

fn draw(canvas: &HtmlCanvasElement, full: (f32, f32), shapes: &[Shape]) {
    let Ok(Some(style)) = window().get_computed_style(canvas) else {
        return;
    };
    let (Some(plain), Some(picked)) = (ink(&style, "--grain"), ink(&style, "--picked")) else {
        return;
    };
    let light = Light {
        lean: lean(&style),
        dark: is_dark(),
    };
    paint(canvas, full, |columns, size| {
        let lumps: Vec<Lump> = shapes
            .iter()
            .enumerate()
            .filter_map(|(place, shape)| {
                let colour = if shape.picked { picked } else { plain };
                Lump::of(shape, place, colour, columns, size, light)
            })
            .collect();
        Box::new(move |rows| fall(&lumps, columns, rows, size, light))
    });
}

#[derive(Debug, Clone, Copy)]
struct Light {
    lean: f32,
    dark: bool,
}

/// The least and the most grain, from the bare side of a shape to the full side.
const LEAST: f32 = 0.2;
const MOST: f32 = 0.86;
/// How soon a slope counts as steep.
const STEEP: f32 = 1.5;
/// Shorter hills than this keep some body anyway.
const LOW: f32 = 26.0;

/// A shape as the painter needs it: one entry for every column of pixels it covers.
struct Lump {
    first: usize,
    top: Vec<f32>,
    foot: Vec<f32>,
    /// How much grain the light leaves there, from 0 to 1.
    full: Vec<f32>,
    highest: f32,
    mist: f32,
    /// What changes with depth, one entry for every row below the top.
    depth: Vec<Depth>,
    weight: f32,
    colour: [f32; 3],
    seed: usize,
}

#[derive(Debug, Clone, Copy)]
struct Depth {
    /// Light skims the top itself.
    crest: f32,
    /// Faint layers, like sand that has been raked.
    raked: f32,
    /// How much of the light and shade is left this far down.
    clear: f32,
    /// Folds run down along the light. In columns of pixels.
    along: f32,
}

impl Lump {
    fn of(
        shape: &Shape,
        place: usize,
        colour: [f32; 3],
        columns: usize,
        size: f32,
        light: Light,
    ) -> Option<Self> {
        let (first, top, foot, full, mist) = match &shape.form {
            Form::Hill { line, foot } => {
                let (first, top, apart) = ridge(line, columns, size)?;
                let full = shaded(&top, (apart * 1.3).clamp(8.0, 24.0), size, light);
                let foot = vec![*foot; top.len()];
                (first, top, foot, full, 0.8)
            }
            Form::Column { place, round, mist } => {
                let column = |x: f32| ((x / size - 0.5).ceil().max(0.0) as usize).min(columns);
                let (from, to) = (column(place.x), column(place.x + place.w));
                let across: Vec<f32> = (from..to)
                    .map(|i| (i as f32 + 0.5) * size - place.x)
                    .collect();
                let round = round.min(place.w / 2.0).min(place.h / 2.0);
                let corner = |x: &f32| {
                    let inside = (round - x.min(place.w - x)).max(0.0);
                    round - (round * round - inside * inside).sqrt()
                };
                let foot = if *mist > 0.0 { 0.0 } else { 1.0 };
                (
                    from,
                    across.iter().map(|x| place.y + corner(x)).collect(),
                    across
                        .iter()
                        .map(|x| place.y + place.h - corner(x) * foot)
                        .collect(),
                    across.iter().map(|x| rounded(x / place.w, light)).collect(),
                    *mist,
                )
            }
        };
        let highest = top.iter().copied().fold(f32::INFINITY, f32::min);
        let high = foot.first()? - highest;
        let hill = matches!(shape.form, Form::Hill { .. });
        let raked = 0.2 * ease((high - 60.0) / 100.0);
        let depth = (0..(high / size) as usize + 2)
            .map(|row| {
                let deep = row as f32 * size;
                if !hill {
                    return Depth {
                        crest: 0.0,
                        raked: 1.0,
                        clear: 1.0,
                        along: 0.0,
                    };
                }
                Depth {
                    crest: 0.18 * (-deep / 5.0).exp(),
                    raked: 1.0 + raked * (deep / 15.0 * TAU).cos() * (-deep / 75.0).exp(),
                    clear: 0.35 + 0.65 * (1.0 - ease(deep / (1.1 * high))),
                    along: deep.min(60.0) * light.lean * 0.35 / size,
                }
            })
            .collect();
        Some(Self {
            first,
            top,
            foot,
            full,
            highest,
            mist,
            depth,
            weight: shape.weight,
            colour,
            seed: place * 31 + 7,
        })
    }

    /// How much grain one row of the shape holds, from its first column on.
    fn row(&self, y: f32, size: f32) -> impl Iterator<Item = f32> {
        const CLOUD: usize = 8;
        let clouds: Vec<f32> = (0..self.top.len() / CLOUD + 2)
            .map(|i| {
                let x = (self.first + i * CLOUD) as f32 * size;
                1.0 + 0.3 * wander(x / 60.0, y / 34.0, self.seed as u32)
            })
            .collect();
        let last = self.top.len().saturating_sub(1) as f32;
        let tops = self.top.iter().zip(&self.foot);
        tops.enumerate().map(move |(i, (top, foot))| {
            let deep = (y - top) / size;
            let edge = (deep + 0.5).min((foot - y) / size + 0.5).clamp(0.0, 1.0);
            if edge == 0.0 {
                return 0.0;
            }
            let depth = self.depth[(deep.max(0.0) as usize).min(self.depth.len() - 1)];
            let full = self.full[(i as f32 + depth.along).clamp(0.0, last) as usize];
            let full = 0.5 + (full - 0.5) * depth.clear;
            let body = (foot - top).max(LOW) * self.mist;
            let mist = if body > 0.0 {
                1.0 - 0.94 * ease((y - foot + body) / body)
            } else {
                1.0
            };
            let (left, on) = (i / CLOUD, (i % CLOUD) as f32 / CLOUD as f32);
            let cloud = clouds[left] + (clouds[left + 1] - clouds[left]) * on;
            let amount = LEAST + (MOST - LEAST) * full * (0.85 + 0.15 * full) + depth.crest;
            (amount * mist * depth.raked * cloud * self.weight).clamp(0.0, 1.0) * edge
        })
    }
}

/// Lets the grain fall on some rows, one to each pixel.
fn fall(lumps: &[Lump], columns: usize, rows: Range<usize>, size: f32, light: Light) -> Vec<u8> {
    let cover = if light.dark { 0.7 } else { 0.82 };
    let mut pixels = vec![0; columns * rows.len() * 4];
    for (row, line) in rows.zip(pixels.chunks_exact_mut(columns * 4)) {
        let y = (row as f32 + 0.5) * size;
        for lump in lumps.iter().filter(|lump| y > lump.highest - size) {
            let turns = Turns::on(row, lump.seed, 0);
            let [red, green, blue] = lump.colour.map(|part| part as u8);
            let (grains, _) = line[lump.first * 4..].as_chunks_mut::<4>();
            for (i, (grain, amount)) in grains.iter_mut().zip(lump.row(y, size)).enumerate() {
                let there = settle(amount, turns.at(lump.first + i), 1.1) * cover;
                if amount > 0.0 && there > 0.004 {
                    *grain = [red, green, blue, (there * 255.0) as u8];
                }
            }
        }
    }
    pixels
}

/// How high a path is at every column of pixels it crosses: the first column, the heights,
/// and how far its points are apart. The handles of its curves are a third of the way
/// along, so x runs evenly.
fn ridge(path: &str, columns: usize, size: f32) -> Option<(usize, Vec<f32>, f32)> {
    let (mut first, mut top) = (None, Vec::new());
    let (mut x, mut y, mut start, mut pieces) = (0.0_f32, 0.0_f32, None, 0);
    let mut rest = path;
    while let Some(command) = rest.chars().next() {
        let body = &rest[1..];
        let end = body.find(|c: char| c.is_ascii_alphabetic());
        let (numbers, after) = body.split_at(end.unwrap_or(body.len()));
        let numbers: Vec<f32> = numbers
            .split_whitespace()
            .filter_map(|n| n.parse().ok())
            .collect();
        match (command, numbers.as_slice()) {
            ('M', &[to_x, to_y]) => (x, y) = (to_x, to_y),
            ('C', &[_, y1, _, y2, to_x, to_y]) if to_x > x => {
                let column = |x: f32| ((x / size - 0.5).ceil().max(0.0) as usize).min(columns);
                let (from, to) = (column(x), column(to_x));
                let first = *first.get_or_insert(from);
                // Nothing was recorded on the way here.
                top.resize(from.saturating_sub(first), f32::INFINITY);
                top.extend((from..to).map(|i| {
                    let t = ((i as f32 + 0.5) * size - x) / (to_x - x);
                    let s = 1.0 - t;
                    s * s * s * y + 3.0 * s * t * (s * y1 + t * y2) + t * t * t * to_y
                }));
                start.get_or_insert(x);
                (x, y) = (to_x, to_y);
                pieces += 1;
            }
            _ => {}
        }
        rest = after;
    }
    let apart = (x - start?) / pieces as f32;
    (!top.is_empty()).then_some((first?, top, apart))
}

/// Turns the slope of a ridge into grain. Smoothed, so that single days read as folds.
fn shaded(top: &[f32], apart: f32, size: f32, light: Light) -> Vec<f32> {
    let (count, soft) = (top.len(), (apart / size) as usize);
    let slopes: Vec<f32> = (0..count)
        .map(|i| {
            let rise = top[(i + soft).min(count - 1)] - top[i.saturating_sub(soft)];
            if rise.is_finite() {
                rise / (2 * soft) as f32 / size
            } else {
                0.0
            }
        })
        .collect();
    let slopes = soften(&slopes, count, 1, 1, count, soft);
    let slopes = soften(&slopes, count, 1, 1, count, soft);
    slopes
        .into_iter()
        .map(|falls| {
            let shade = 0.5 - 0.5 * (light.lean.signum() * falls * STEEP).tanh();
            if light.dark { 1.0 - shade } else { shade }
        })
        .collect()
}

/// The same for something round, `along` its width from 0 to 1.
fn rounded(along: f32, light: Light) -> f32 {
    let away = if light.lean < 0.0 { along } else { 1.0 - along };
    let shade = 0.12 + 0.88 * away.clamp(0.0, 1.0).powf(1.3);
    if light.dark { 1.08 - shade } else { shade }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Light = Light {
        lean: -0.5,
        dark: false,
    };
    const NIGHT: Light = Light {
        lean: -0.5,
        dark: true,
    };

    #[test]
    fn a_ridge_follows_its_line() {
        let (first, top, apart) = ridge("M4 10 C14 10 24 40 34 40 C44 40 54 0 64 0", 100, 1.0)
            .expect("the line has a ridge");
        assert_eq!((first, top.len(), apart), (4, 60, 30.0));
        assert!((top[15] - 25.0).abs() < 1.6 && top[59] < 0.5);
        let (_, gap, _) = ridge("M0 9 C1 9 2 9 3 9 M6 9 C7 9 8 9 9 9", 100, 1.0).expect("both");
        assert_eq!((gap.len(), gap[4], gap[7]), (9, f32::INFINITY, 9.0));
        assert_eq!(ridge("M4 10 h0", 100, 1.0), None);
    }

    /// The grain left and right of a peak in the middle of a small hill.
    fn sides(light: Light) -> (u32, u32) {
        let shape = Shape::hill("M0 80 C20 80 40 10 60 10 C80 10 100 80 120 80", 80.0);
        let lump = Lump::of(&shape, 0, [9.0; 3], 120, 1.0, light).expect("a hill");
        let pixels = fall(&[lump], 120, 0..94, 1.0, light);
        let (rows, _) = pixels.as_chunks::<4>();
        assert!(rows[..9 * 120].iter().all(|grain| grain[3] == 0));
        let sum = |from: usize, to: usize| {
            let (rows, _) = rows.as_chunks::<120>();
            rows.iter()
                .flat_map(|row| &row[from..to])
                .map(|grain| u32::from(grain[3]))
                .sum()
        };
        (sum(0, 60), sum(60, 120))
    }

    #[test]
    fn grain_gathers_in_the_shade_by_day_and_in_the_light_after_dark() {
        let (lit, shaded) = sides(DAY);
        assert!(shaded > lit * 3 / 2, "{lit} {shaded}");
        let (lit, shaded) = sides(NIGHT);
        assert!(lit > shaded * 3 / 2, "{lit} {shaded}");
    }

    #[test]
    fn a_column_stays_in_its_place() {
        let shape = Shape::column((10.0, 5.0, 12.0, 30.0), 6.0, 0.0);
        let lump = Lump::of(&shape, 0, [9.0; 3], 40, 1.0, DAY).expect("a column");
        let pixels = fall(&[lump], 40, 0..40, 1.0, DAY);
        let (grains, _) = pixels.as_chunks::<4>();
        let there = |x: usize, y: usize| grains[y * 40 + x][3] > 0;
        assert!((10..22).any(|x| there(x, 20)));
        let outside = (0..40).flat_map(|y| (0..40).map(move |x| (x, y)));
        let mut outside = outside.filter(|(x, y)| !(10..22).contains(x) || !(5..35).contains(y));
        assert!(!outside.any(|(x, y)| there(x, y)));
        assert!(!there(10, 5) && !there(21, 34));
    }
}

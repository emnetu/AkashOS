//! How the swarm and the cards stay in step.
//!
//! It works like a score. The canvas writes cues, the swarm reads them on its next
//! frame, and both play from the same numbers. Neither waits for the other, so a
//! machine without a GPU still shows every view.

use std::time::Duration;

use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement};

/// When things happen. `style/tokens.css` repeats these for CSS.
pub mod score {
    /// From `Gather` to the first card turning solid.
    pub const GATHER_MS: f32 = 420.0;
    /// Between one card and the next, in reading order. Stops growing after the fourth.
    pub const STAGGER_MS: f32 = 60.0;
    pub const STAGGER_BEATS: usize = 4;
    /// A card going from grain to sheet, and the swarm letting go of it.
    pub const BLOOM_MS: f32 = 380.0;
    /// A sketch fading back into grain.
    pub const RELEASE_MS: f32 = 260.0;
    /// The whole change when motion is calm.
    pub const CALM_MS: f32 = 160.0;
}

/// CSS pixels, measured from the top left of the window.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn of(element: &web_sys::Element) -> Self {
        let rect = element.get_bounding_client_rect();
        Self {
            x: rect.x() as f32,
            y: rect.y() as f32,
            w: rect.width() as f32,
            h: rect.height() as f32,
        }
    }

    pub fn centre(&self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    fn visible(self, width: f32, height: f32) -> Option<Self> {
        let x = self.x.max(0.0);
        let y = self.y.max(0.0);
        let w = (self.x + self.w).min(width) - x;
        let h = (self.y + self.h).min(height) - y;
        (w > 0.0 && h > 0.0).then_some(Self { x, y, w, h })
    }
}

/// One piece of a view, as the swarm sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cell {
    pub rect: Rect,
    pub radius: f32,
    /// Share of the grain this piece draws in. A hero is about 1, a quiet card about 0.3.
    pub weight: f32,
    /// When it should read as solid, counted from the cue.
    pub due_ms: f32,
}

// A digest is one card but several slips. Keep the DOM's reading order, and
// spend neither a beat nor a share of the grain on paper outside the window.
fn measure(root: &Element) -> Vec<(HtmlElement, Cell)> {
    let pieces = root
        .query_selector_all(".card .sheet:not(.sheet .sheet), .card:not(:has(.sheet))")
        .expect("valid paper selector");
    let viewport = root.parent_element().expect("a sketch hangs on the canvas");
    let width = viewport.client_width() as f32;
    let height = viewport.client_height() as f32;
    (0..pieces.length())
        .filter_map(|i| {
            let piece = pieces.item(i)?.dyn_into::<HtmlElement>().ok()?;
            let rect = Rect::of(&piece).visible(width, height)?;
            let card = piece.closest(".card").ok()??;
            let mut weight = match card.get_attribute("data-emphasis").as_deref() {
                Some("hero") => 1.0,
                Some("quiet") => 0.35,
                _ => 0.72,
            };
            if piece.get_attribute("data-lead").as_deref() == Some("false") {
                weight *= 0.72;
            }
            Some((piece, rect, weight))
        })
        .enumerate()
        .map(|(i, (piece, rect, weight))| {
            let beat = i.min(score::STAGGER_BEATS - 1) as f32;
            let cell = Cell {
                rect,
                radius: 8.0,
                weight,
                due_ms: score::GATHER_MS + beat * score::STAGGER_MS,
            };
            (piece, cell)
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub enum Cue {
    /// A request left. Move at once, from here if it came from somewhere.
    Stir { from: Option<Rect> },
    /// The person interrupted an unfinished request.
    Cancel,
    /// A view landed and is laid out, but not painted yet.
    Gather {
        view: String,
        cells: Vec<Cell>,
        from: Option<Rect>,
    },
    /// A sketch let go. Its grain goes back to the field.
    Release { cells: Vec<Cell> },
    /// Pinned: the piece came to rest on the wall.
    Set { rect: Rect },
    /// Unpinned: it floats again.
    Lift { rect: Rect },
    /// There is nothing to draw. The notice sits here.
    Scatter { at: Rect },
}

#[derive(Clone, Copy)]
pub struct Motion {
    cues: StoredValue<Vec<Cue>>,
    /// The invitation or the line the fold is signing changed position.
    pub home_changed: Trigger,
    /// True when the person, or their system, asked for less motion.
    pub calm: Signal<bool>,
    /// True once the swarm has drawn a frame. Until then views simply dissolve in.
    pub gpu: RwSignal<bool>,
}

impl Motion {
    pub fn new(calm: Signal<bool>) -> Self {
        Self {
            cues: StoredValue::new(Vec::new()),
            home_changed: Trigger::new(),
            calm,
            gpu: RwSignal::new(false),
        }
    }

    /// Whether to play the full score, or dissolve.
    pub fn choreographed(&self) -> bool {
        self.gpu.get_untracked() && !self.calm.get_untracked()
    }

    pub fn gather(&self, root: &HtmlElement, view: &str, from: Option<Rect>) {
        self.home_changed.notify();
        if !self.choreographed() {
            let _ = root.set_attribute("data-arrival", "calm");
            return;
        }
        // Finish every layout read before setting a single animation delay.
        let pieces = measure(root);
        for (piece, cell) in &pieces {
            let _ = piece
                .style()
                .set_property("--due", &format!("{}ms", cell.due_ms));
            let _ = piece.set_attribute("data-grain", "");
        }
        if let Some((_, last)) = pieces.last() {
            let _ = root
                .style()
                .set_property("--last", &format!("{}ms", last.due_ms));
        }
        let _ = root.set_attribute("data-arrival", "grain");
        self.cue(Cue::Gather {
            view: view.into(),
            cells: pieces.into_iter().map(|(_, cell)| cell).collect(),
            from,
        });
    }

    pub fn release(&self, root: &Element) -> Duration {
        let duration = if self.choreographed() {
            let cells = measure(root).into_iter().map(|(_, cell)| cell).collect();
            self.cue(Cue::Release { cells });
            score::RELEASE_MS
        } else {
            score::CALM_MS
        };
        let _ = root.set_attribute("data-releasing", "");
        Duration::from_millis(duration as u64)
    }

    pub fn cue(&self, cue: Cue) {
        if self.choreographed() {
            self.cues.update_value(|cues| cues.push(cue));
        }
    }

    /// Everything since the last frame, oldest first.
    pub fn drain(&self) -> Vec<Cue> {
        self.cues
            .try_update_value(std::mem::take)
            .unwrap_or_default()
    }
}

/// Exact critically damped motion; a long frame can't make the spring overshoot.
pub struct Spring<const N: usize> {
    pub position: [f32; N],
    velocity: [f32; N],
}

impl<const N: usize> Spring<N> {
    pub fn at(position: [f32; N]) -> Self {
        Self {
            position,
            velocity: [0.0; N],
        }
    }

    pub fn follow(&mut self, target: [f32; N], frequency: f32, seconds: f32) {
        let decay = (-frequency * seconds).exp();
        for (i, goal) in target.into_iter().enumerate() {
            let delta = self.position[i] - goal;
            let step = (self.velocity[i] + frequency * delta) * seconds;
            self.position[i] = goal + (delta + step) * decay;
            self.velocity[i] = (self.velocity[i] - frequency * step) * decay;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Rect, Spring};

    #[test]
    fn only_visible_paper_draws_in_grain() {
        let slip = Rect {
            x: -20.0,
            y: 420.0,
            w: 360.0,
            h: 240.0,
        };
        assert!(slip.visible(320.0, 420.0).is_none());
        let clipped = slip.visible(320.0, 500.0).unwrap();
        assert_eq!(clipped.centre(), (160.0, 460.0));
        assert_eq!((clipped.w, clipped.h), (320.0, 80.0));
    }

    #[test]
    fn spring_tracks_time_not_frame_count() {
        let mut smooth = Spring::at([40.0]);
        let mut stalled = Spring::at([40.0]);
        for _ in 0..12 {
            smooth.follow([0.0], 15.0, 1.0 / 60.0);
        }
        stalled.follow([0.0], 15.0, 0.2);
        assert!(stalled.position[0] > 0.0 && stalled.position[0] < 10.0);
        assert!((smooth.position[0] - stalled.position[0]).abs() < 0.001);
    }
}

//! How the swarm and the cards stay in step.
//!
//! It works like a score. The canvas writes cues, the swarm reads them on its next
//! frame, and both play from the same numbers. Neither waits for the other, so a
//! machine without a GPU still shows every view.

use leptos::prelude::*;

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

#[derive(Debug, Clone, PartialEq)]
pub enum Cue {
    /// A request left. Move at once, from here if it came from somewhere.
    Stir { from: Option<Rect> },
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
    /// Something is being dragged through the field. Velocity is in pixels per second.
    Wake { rect: Rect, velocity: (f32, f32) },
    /// There is nothing to draw. The notice sits here.
    Scatter { at: Rect },
}

#[derive(Clone, Copy)]
pub struct Motion {
    cues: StoredValue<Vec<Cue>>,
    /// True when the person, or their system, asked for less motion.
    pub calm: Signal<bool>,
    /// True once the swarm has drawn a frame. Until then views simply dissolve in.
    pub gpu: RwSignal<bool>,
}

impl Motion {
    pub fn new(calm: Signal<bool>) -> Self {
        Self {
            cues: StoredValue::new(Vec::new()),
            calm,
            gpu: RwSignal::new(false),
        }
    }

    /// Whether to play the full score, or dissolve.
    pub fn choreographed(&self) -> bool {
        self.gpu.get_untracked() && !self.calm.get_untracked()
    }

    pub fn cue(&self, cue: Cue) {
        self.cues.update_value(|cues| cues.push(cue));
    }

    /// Everything since the last frame, oldest first.
    pub fn drain(&self) -> Vec<Cue> {
        self.cues
            .try_update_value(std::mem::take)
            .unwrap_or_default()
    }
}

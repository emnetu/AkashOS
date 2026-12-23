//! Generated views: arriving, moving, staying and leaving.

use akash_proto::{Notice, Placement, ViewSpec};
use leptos::prelude::*;

use crate::motion::{Motion, Rect};

#[derive(Clone, Copy)]
pub struct Canvas {
    #[allow(dead_code)]
    motion: Motion,
}

impl Canvas {
    pub fn new(motion: Motion) -> Self {
        Self { motion }
    }

    /// Checks a view and lets it form. `from` is where the request came from.
    pub fn present(&self, _view: ViewSpec, _from: Option<Rect>) {}

    /// Shows the calm state for a request that has no view.
    pub fn decline(&self, _notice: Notice, _request: String) {}

    pub fn restore(&self, _placements: Vec<Placement>) {}

    /// Pinned views on screen, so the grain can flow around them.
    pub fn stones(&self) -> Vec<Rect> {
        Vec::new()
    }
}

#[component]
pub fn CanvasLayer() -> impl IntoView {
    view! { <main class="canvas" data-testid="canvas"></main> }
}

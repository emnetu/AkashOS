//! What every part of the surface shares.

use akash_proto::{Boot, MotionPreference, ProviderStatus, Settings, Stage};
use leptos::prelude::*;
use wasm_bindgen::{JsCast, prelude::Closure};

use crate::{canvas::Canvas, motion::Motion};

/// What the agent is doing, as the person should understand it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Resting,
    /// The launcher is open.
    Listening,
    Thinking(Stage),
    Presenting,
}

#[derive(Clone, Copy)]
pub struct Shell {
    /// Set once the first answer from the service has been applied.
    pub booted: RwSignal<bool>,
    pub settings: RwSignal<Settings>,
    pub providers: RwSignal<Vec<ProviderStatus>>,
    /// The service's clock, moved along by the surface.
    pub now_ms: RwSignal<i64>,
    /// Minutes to add to UTC for the person's local time.
    pub offset_min: i32,
    pub phase: RwSignal<Phase>,
    pub launcher: RwSignal<bool>,
    pub preferences: RwSignal<bool>,
    pub motion: Motion,
    pub canvas: Canvas,
}

impl Shell {
    pub fn new() -> Self {
        let settings = RwSignal::new(Settings::default());
        let system_calm = media_query("(prefers-reduced-motion: reduce)");
        let calm = Memo::new(move |_| match settings.with(|s| s.motion) {
            MotionPreference::Auto => system_calm.get(),
            MotionPreference::Full => false,
            MotionPreference::Calm => true,
        });
        let motion = Motion::new(calm.into());
        Self {
            booted: RwSignal::new(false),
            settings,
            providers: RwSignal::new(Vec::new()),
            now_ms: RwSignal::new(0),
            offset_min: -(js_sys::Date::new_0().get_timezone_offset() as i32),
            phase: RwSignal::new(Phase::Resting),
            launcher: RwSignal::new(false),
            preferences: RwSignal::new(false),
            motion,
            canvas: Canvas::new(motion),
        }
    }

    pub fn expect() -> Self {
        expect_context::<Self>()
    }

    pub fn apply_boot(&self, boot: Boot) {
        self.now_ms.set(boot.now_ms);
        self.settings.set(boot.settings);
        self.providers.set(boot.providers);
        self.canvas.restore(boot.canvas);
        self.booted.set(true);
    }
}

/// A media query as a signal. Lives as long as the page.
pub fn media_query(query: &str) -> RwSignal<bool> {
    let list = window().match_media(query).ok().flatten();
    let matches = RwSignal::new(list.as_ref().is_some_and(|l| l.matches()));
    if let Some(list) = list {
        let watched = list.clone();
        let changed = Closure::<dyn FnMut()>::new(move || matches.set(watched.matches()));
        list.set_onchange(Some(changed.as_ref().unchecked_ref()));
        changed.forget();
    }
    matches
}

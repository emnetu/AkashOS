//! What every part of the surface shares.

use std::time::Duration;

use akash_proto::{
    Boot, MotionPreference, Placement, ProviderStatus, Settings, Stage, TerminalSession,
};
use leptos::prelude::*;
use wasm_bindgen::{JsCast, prelude::Closure};

use crate::{canvas::Canvas, live::Connection, motion::Motion};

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
    pub connection: Connection,
    pub settings: RwSignal<Settings>,
    pub providers: RwSignal<Vec<ProviderStatus>>,
    /// Terminals that were already running when this window opened.
    pub terminals: RwSignal<Vec<TerminalSession>>,
    /// The service's clock, moved along by the surface.
    pub now_ms: RwSignal<i64>,
    /// Minutes to add to UTC for the person's local time.
    pub offset_min: i32,
    pub phase: RwSignal<Phase>,
    pub launcher: RwSignal<bool>,
    pub first_question: RwSignal<bool>,
    pub preferences: RwSignal<bool>,
    pub motion: Motion,
    pub canvas: Canvas,
    /// What was kept when the window opened, for the world to stand again.
    pub kept: StoredValue<Vec<Placement>>,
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
        let shell = Self {
            booted: RwSignal::new(false),
            connection: Connection::new(),
            settings,
            providers: RwSignal::new(Vec::new()),
            terminals: RwSignal::new(Vec::new()),
            now_ms: RwSignal::new(0),
            offset_min: if crate::live::preview() {
                0
            } else {
                -(js_sys::Date::new_0().get_timezone_offset() as i32)
            },
            phase: RwSignal::new(Phase::Resting),
            launcher: RwSignal::new(false),
            first_question: RwSignal::new(false),
            preferences: RwSignal::new(false),
            motion,
            canvas: Canvas::new(motion),
            kept: StoredValue::new(Vec::new()),
        };
        Effect::new(move |_| {
            if !shell.booted.get() {
                return;
            }
            // The service supplies the date. Measure only elapsed browser time, so a
            // throttled background tab catches up without counting missed ticks.
            let Some(timer) = window().performance() else {
                leptos::logging::warn!("The browser can't advance the service clock");
                return;
            };
            let base = shell.now_ms.get_untracked();
            let start = timer.now();
            match set_interval_with_handle(
                move || {
                    shell
                        .now_ms
                        .set(base.saturating_add((timer.now() - start) as i64))
                },
                Duration::from_secs(30),
            ) {
                Ok(tick) => on_cleanup(move || tick.clear()),
                Err(_) => leptos::logging::warn!("The browser couldn't schedule clock updates"),
            }
        });
        shell
    }

    pub fn expect() -> Self {
        expect_context::<Self>()
    }

    pub fn apply_boot(&self, boot: Boot) {
        self.now_ms.set(boot.now_ms);
        self.settings.set(boot.settings);
        self.providers.set(boot.providers);
        self.kept.set_value(boot.canvas.clone());
        self.terminals.set(boot.live.terminals);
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

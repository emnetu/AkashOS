//! When someone was away from their work.
//!
//! After 15 minutes without a key, a click or a turn of the wheel they are away, from that
//! last moment to the next one. All windows of this browser count as one, and the moment is
//! kept, so that it also holds after a restart.

use std::time::Duration;

use leptos::prelude::*;
use wasm_bindgen::{JsCast, prelude::Closure};
use web_sys::{Event, EventTarget, KeyboardEvent};

use super::{
    super::state::{Key, World},
    kept::{read, write},
    state::Area,
};

const BREAK_MS: i64 = 15 * 60 * 1_000;
/// How often someone looks at the clock.
const LOOK: Duration = Duration::from_secs(15);
/// A sign of life is written down at most this often.
const NOTE_MS: i64 = 5_000;
const SLOT: &str = "akash.here";

/// Someone's last sign of life, and the first one after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Break {
    pub left_ms: i64,
    /// Missing for as long as they are away.
    pub came_ms: Option<i64>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Watch {
    last_ms: i64,
    gone: Option<Break>,
}

#[derive(Clone, Copy)]
pub struct Away {
    pub gone: RwSignal<Option<Break>>,
    /// The project whose code they were in. What was somewhere else says for itself how it
    /// stands.
    pub from: RwSignal<Option<Key>>,
    watch: StoredValue<Watch>,
    noted: StoredValue<i64>,
    /// The key that woke the screen is still held down.
    waking: StoredValue<bool>,
}

impl Watch {
    fn look(&mut self, now_ms: i64) {
        let is_away = now_ms - self.last_ms >= BREAK_MS;
        match self.gone {
            // Meanwhile they were in another window.
            Some(Break { came_ms: None, .. }) if !is_away => self.gone = None,
            _ if is_away => {
                self.gone = Some(Break {
                    left_ms: self.last_ms,
                    came_ms: None,
                });
            }
            _ => {}
        }
    }

    /// Whether this sign ends a break. After a sleep it can be the first to notice one.
    fn sign(&mut self, now_ms: i64) -> bool {
        self.look(now_ms);
        self.last_ms = now_ms;
        match &mut self.gone {
            Some(gone) if gone.came_ms.is_none() => {
                gone.came_ms = Some(now_ms);
                true
            }
            _ => false,
        }
    }
}

impl Away {
    pub fn new() -> Self {
        Self {
            gone: RwSignal::new(None),
            from: RwSignal::new(None),
            watch: StoredValue::new(Watch::default()),
            noted: StoredValue::new(0),
            waking: StoredValue::new(false),
        }
    }

    pub fn is_away(&self) -> bool {
        self.gone
            .with(|gone| gone.is_some_and(|gone| gone.came_ms.is_none()))
    }

    /// Watches from now on, for as long as the window is there.
    pub fn begin(self, area: Area) {
        let world = area.world;
        if world.sample {
            return;
        }
        let last_ms = read::<i64>(SLOT).unwrap_or(i64::MAX).min(now());
        self.watch.set_value(Watch {
            last_ms,
            gone: None,
        });
        self.look();
        Effect::new(move |_| {
            if world.sample_day.get().is_some() {
                self.from.set(None);
                return;
            }
            let from = left_in(area);
            if self.is_away() {
                self.from.set(from);
            }
        });

        set_interval(move || self.look(), LOOK);
        let page = document();
        hear(&page, "visibilitychange", move |_| self.look());
        for name in ["pointerdown", "wheel"] {
            hear(&window(), name, move |_| {
                self.sign(area);
            });
        }
        hear(&window(), "keydown", move |event| {
            let event: KeyboardEvent = event.unchecked_into();
            let ends = self.sign(area);
            let wakes = match event.repeat() {
                true => self.waking.get_value(),
                false => ends && only_wakes(&event),
            };
            self.waking.set_value(wakes);
            if wakes {
                event.prevent_default();
                event.stop_propagation();
            }
        });
        hear(&window(), "pagehide", move |_| {
            if world.sample_day.get_untracked().is_none() {
                write(SLOT, &self.watch.get_value().last_ms);
            }
        });
    }

    fn look(&self) {
        let now = now();
        self.ask_others(now);
        self.watch.update_value(|watch| watch.look(now));
        self.tell();
    }

    fn sign(&self, area: Area) -> bool {
        // Nobody is back before there is something to come back to.
        if !area.world.ready.get_untracked() || area.world.sample_day.get_untracked().is_some() {
            return false;
        }
        let now = now();
        if now - self.noted.get_value() >= NOTE_MS {
            self.ask_others(now);
            write(SLOT, &now);
            self.noted.set_value(now);
        }
        let ends = self.watch.try_update_value(|watch| watch.sign(now)) == Some(true);
        if ends && !untrack(|| self.is_away()) {
            self.from.set(untrack(|| left_in(area)));
        }
        self.tell();
        ends
    }

    /// Another window of this browser may have been used since.
    fn ask_others(&self, now: i64) {
        let last = read::<i64>(SLOT).unwrap_or_default().min(now);
        self.watch
            .update_value(|watch| watch.last_ms = watch.last_ms.max(last));
    }

    fn tell(&self) {
        let gone = self.watch.with_value(|watch| watch.gone);
        if self.gone.get_untracked() != gone {
            self.gone.set(gone);
        }
    }
}

/// The project whose code someone is in, or what stands beside it for them.
fn left_in(area: Area) -> Option<Key> {
    let World { at, inside, .. } = area.world;
    let (at, is_near) = (at.get(), inside.get());
    let place = at.place.and_then(|key| area.world.place(key));
    let place = place.filter(|place| is_near && place.project.with(Option::is_some))?;
    place.things.track();
    let code = area.work(place).thing()?;
    (at.thing == Some(code.key) || area.needed.is_at(at.thing)).then_some(place.key)
}

/// People press these to wake a screen, and mean nothing else by it.
fn only_wakes(event: &KeyboardEvent) -> bool {
    let is_plain = !(event.ctrl_key() || event.alt_key() || event.meta_key() || event.shift_key());
    let moves = |key: &str| {
        key.starts_with("Arrow") || matches!(key, "Home" | "End" | "PageUp" | "PageDown" | "Tab")
    };
    let key = event.key();
    is_plain
        && (moves(&key)
            || matches!(
                key.as_str(),
                " " | "Enter" | "Backspace" | "Delete" | "Escape"
            ))
}

fn hear(on: &EventTarget, name: &str, act: impl Fn(Event) + 'static) {
    let heard = Closure::<dyn Fn(Event)>::new(act);
    let call = heard.as_ref().unchecked_ref();
    let _ = on.add_event_listener_with_callback_and_bool(name, call, true);
    heard.forget();
}

pub fn now() -> i64 {
    js_sys::Date::now() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: i64 = 60_000;

    fn at(last_min: i64) -> Watch {
        Watch {
            last_ms: last_min * MINUTE,
            gone: None,
        }
    }

    fn gone(watch: &Watch) -> Option<(i64, Option<i64>)> {
        let gone = watch.gone?;
        Some((gone.left_ms / MINUTE, gone.came_ms.map(|ms| ms / MINUTE)))
    }

    #[test]
    fn a_break_lasts_from_the_last_sign_to_the_next() {
        let mut watch = at(100);
        watch.look(114 * MINUTE);
        assert_eq!(gone(&watch), None);
        watch.look(115 * MINUTE);
        watch.look(300 * MINUTE);
        assert_eq!(gone(&watch), Some((100, None)));
        assert!(watch.sign(320 * MINUTE));
        assert!(!watch.sign(321 * MINUTE));
        watch.look(330 * MINUTE);
        assert_eq!(gone(&watch), Some((100, Some(320))));
        watch.look(336 * MINUTE);
        assert_eq!(gone(&watch), Some((321, None)));
    }

    #[test]
    fn a_key_can_be_the_first_to_notice() {
        let mut watch = at(100);
        assert!(watch.sign(600 * MINUTE));
        assert_eq!(gone(&watch), Some((100, Some(600))));
    }

    #[test]
    fn who_was_in_another_window_was_not_away() {
        let mut watch = at(100);
        watch.look(120 * MINUTE);
        watch.last_ms = 118 * MINUTE;
        watch.look(121 * MINUTE);
        assert_eq!(gone(&watch), None);
        assert!(!watch.sign(122 * MINUTE));
    }
}

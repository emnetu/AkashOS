//! Only the brass pin is a handle. The writing underneath stays selectable.

use leptos::{html, prelude::*};
use wasm_bindgen_futures::spawn_local;
use web_sys::{Element, KeyboardEvent, PointerEvent};

use super::{Canvas, Place};
use crate::motion::Rect;

#[derive(Clone, Copy)]
struct Press {
    pointer: i32,
    x: i32,
    y: i32,
    start: Place,
}

#[derive(Clone, Copy)]
pub(super) struct Grip {
    canvas: Canvas,
    root: NodeRef<html::Div>,
    id: StoredValue<String>,
    saved: Memo<Option<Place>>,
    press: StoredValue<Option<Press>>,
    draft: RwSignal<Option<Place>>,
    dragged: StoredValue<bool>,
}

impl Grip {
    pub fn new(
        canvas: Canvas,
        root: NodeRef<html::Div>,
        id: StoredValue<String>,
        saved: Memo<Option<Place>>,
    ) -> Self {
        Self {
            canvas,
            root,
            id,
            saved,
            press: StoredValue::new(None),
            draft: RwSignal::new(None),
            dragged: StoredValue::new(false),
        }
    }

    pub fn style(self) -> Option<String> {
        let p = self.draft.get().or_else(|| self.saved.get())?;
        Some(format!("--x:{}px;--y:{}px;--width:{}px", p.x, p.y, p.width))
    }

    pub fn moving(self) -> bool {
        self.draft.get().is_some()
    }

    fn here(self) -> Option<(Rect, Place)> {
        let node = self.root.get_untracked()?;
        let wall = self.canvas.wall.get_untracked()?;
        let frame = node
            .query_selector(".view")
            .expect("valid frame selector")?;
        let rect = Rect::of(&frame);
        let place = Place {
            x: f64::from(rect.x),
            y: f64::from(rect.y) + f64::from(wall.scroll_top()),
            // A narrow window can make the page smaller without changing its saved size.
            width: self
                .saved
                .get_untracked()
                .map_or(f64::from(rect.w), |p| p.width),
            z: self.canvas.sheets.with_untracked(|all| {
                all.iter()
                    .filter_map(|s| s.place.map(|p| p.z))
                    .max()
                    .unwrap_or(0)
                    .saturating_add(1)
            }),
        };
        Some((rect, place))
    }

    fn save(self, keep: bool) {
        let Some((rect, place)) = self.here() else {
            return;
        };
        if self
            .saved
            .get_untracked()
            .is_some_and(|p| keep && p.x == place.x && p.y == place.y)
        {
            self.draft.set(None);
            return;
        }
        let id = self.id.get_value();
        spawn_local(async move {
            self.canvas.persist(id, keep.then_some(place), rect).await;
            self.draft.try_set(None);
        });
    }

    pub fn toggle(self) {
        // Pointer capture also sends the click following a drag to the pin.
        if self.dragged.get_value() {
            self.dragged.set_value(false);
        } else if self.draft.get_untracked().is_none() {
            self.save(self.saved.get_untracked().is_none());
        }
    }

    fn ready(self, event: &web_sys::Event) -> Option<Element> {
        if self.saved.get_untracked().is_none()
            || self.canvas.saving.with_untracked(Option::is_some)
        {
            return None;
        }
        event_target::<Element>(event)
            .closest(".pin")
            .expect("valid pin selector")
    }

    pub fn down(self, event: PointerEvent) {
        if !event.is_primary() || event.button() != 0 {
            return;
        }
        self.dragged.set_value(false);
        let Some(button) = self.ready(&event) else {
            return;
        };
        let Some((_, start)) = self.here() else {
            return;
        };
        let pointer = event.pointer_id();
        if button.set_pointer_capture(pointer).is_err() {
            self.canvas.trouble(
                "The pin couldn't be held",
                "Focus the pin and use the arrow keys instead.".into(),
            );
            return;
        }
        self.press.set_value(Some(Press {
            pointer,
            start,
            x: event.client_x(),
            y: event.client_y(),
        }));
    }

    pub fn drag(self, event: PointerEvent) {
        let Some(press) = self
            .press
            .get_value()
            .filter(|p| p.pointer == event.pointer_id())
        else {
            return;
        };
        let dx = event.client_x() - press.x;
        let dy = event.client_y() - press.y;
        if !self.dragged.get_value() && dx.abs().max(dy.abs()) < 4 {
            return;
        }
        self.dragged.set_value(true);
        self.shift(press.start, dx, dy);
    }

    fn shift(self, start: Place, dx: i32, dy: i32) {
        let Some(wall) = self.canvas.wall.get_untracked() else {
            return;
        };
        let top = f64::from(wall.scroll_top());
        let room = f64::from((wall.client_height() - 48).max(0));
        // CSS clamps the sides using the same margins as every sketch. Keep the
        // pin in reach vertically even when the sheet is taller than the wall.
        self.draft.set(Some(Place {
            x: start.x + f64::from(dx),
            y: (start.y + f64::from(dy)).clamp(top + room.min(48.0), top + room),
            ..start
        }));
    }

    pub fn up(self, event: PointerEvent, cancelled: bool) {
        if self
            .press
            .get_value()
            .is_some_and(|p| p.pointer == event.pointer_id())
        {
            self.press.set_value(None);
            if cancelled {
                self.draft.set(None);
            } else if self.dragged.get_value() {
                self.save(true);
            }
        }
    }

    pub fn key(self, event: KeyboardEvent) {
        if event.default_prevented() || event.is_composing() || self.ready(&event).is_none() {
            return;
        }
        if event.key() == "Escape"
            && (self.press.get_value().is_some() || self.draft.get_untracked().is_some())
        {
            event.prevent_default();
            self.dragged.set_value(self.press.get_value().is_some());
            self.press.set_value(None);
            self.draft.set(None);
            return;
        }
        if self.press.get_value().is_some()
            || event.ctrl_key()
            || event.meta_key()
            || event.alt_key()
        {
            return;
        }
        self.dragged.set_value(false);
        let step = if event.shift_key() { 48 } else { 12 };
        let (dx, dy) = match event.key().as_str() {
            "ArrowLeft" => (-step, 0),
            "ArrowRight" => (step, 0),
            "ArrowUp" => (0, -step),
            "ArrowDown" => (0, step),
            _ => return,
        };
        event.prevent_default();
        if let Some((_, start)) = self.here() {
            self.shift(start, dx, dy);
        }
    }

    pub fn finish_keys(self) {
        if self.press.get_value().is_none()
            && self.draft.get_untracked().is_some()
            && self.canvas.saving.with_untracked(Option::is_none)
        {
            self.save(true);
        }
    }
}

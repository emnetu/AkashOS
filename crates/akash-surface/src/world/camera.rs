//! The view: where it is, how it gets somewhere else, and the one layer it moves.
//!
//! While it moves, only the layer's transform changes. What is drawn on it changes twice
//! at most: in the middle of a flight and when the view rests.

use std::{rc::Rc, time::Duration};

use akash_space::{Camera, Flight, Point, Rect, Size};
use leptos::{leptos_dom::helpers::TimeoutHandle, prelude::*};
use wasm_bindgen::JsValue;
use web_sys::HtmlElement;

use super::{
    layout::{FAR, NEAR},
    seen::Seen,
};

/// After the last turn of a wheel, this long until text is drawn sharp again.
const REST: Duration = Duration::from_millis(105);
/// By now a flight is closer to where it goes than to where it came from.
const CROSSING: f64 = 0.54;
/// A frame that took longer than this makes a flight later, not jumpier.
const LONGEST_FRAME_MS: f64 = 34.0;
/// While the view moves, the layer stays as large as it was last drawn, because drawing it for
/// every frame would be slow. Once it's this many times too large or too small, it's drawn
/// again. Otherwise stepping back from a letter to everything takes a thousand tiles and half
/// a gigabyte.
const TOO_LARGE: f64 = 3.0;
/// A hand can come close enough to read a small letter, and step back to everything.
const LIMITS: std::ops::RangeInclusive<f64> = FAR..=8.0;

#[derive(Clone, Copy)]
pub struct View {
    hand: StoredValue<Hand, LocalStorage>,
    /// Where a flight is going, as soon as it starts. What is needed there gets ready.
    pub ahead: RwSignal<Camera>,
    /// The view that what is on the layer is drawn for.
    pub drawn: RwSignal<Camera>,
    /// Counts the times the view came to rest.
    pub rests: RwSignal<u32>,
    pub moving: RwSignal<bool>,
    /// The size of the window onto the world.
    pub sky: RwSignal<Size>,
    calm: Signal<bool>,
    crossing: StoredValue<Option<Told>, LocalStorage>,
    between: StoredValue<Option<Told>, LocalStorage>,
}

type Told = Rc<dyn Fn(bool)>;

struct Hand {
    camera: Camera,
    layer: Option<HtmlElement>,
    flight: Option<Flying>,
    /// A frame has been asked for and hasn't come yet.
    ticking: bool,
    rest: Option<TimeoutHandle>,
    /// The last turn of the hand went closer.
    closer: bool,
    /// A finger is still on it, so it hasn't let go however still it is.
    held: bool,
    window: Window,
    /// The view someone had chosen when the window last changed, until they choose another.
    chosen: Option<Seen>,
    /// What was in sight, and around it, when the layer was last drawn.
    drawn: Rect,
    /// How large the layer was when it was last drawn.
    sharp: f64,
    /// In this frame it's drawn again although the view moves.
    anew: bool,
}

/// The size of the browser's window and of the text in it. While that stays, only the line
/// at the bottom grows and shrinks.
pub type Window = (f64, f64, u8);

struct Flying {
    path: Flight,
    to: Camera,
    lasts_ms: f64,
    past_ms: f64,
    last: Option<f64>,
    /// It started while the view was already moving, so it doesn't pick up speed again.
    under_way: bool,
    crossed: bool,
}

impl Flying {
    /// Goes on from somewhere else to somewhere else, in the time that is left.
    fn turn(&mut self, from: Camera, to: Camera, screen: Size) {
        self.path = Flight::new(from, to, screen);
        self.to = to;
        self.lasts_ms = (self.lasts_ms - self.past_ms).max(1.0);
        self.past_ms = 0.0;
        self.under_way = true;
    }
}

impl View {
    pub fn new(calm: Signal<bool>) -> Self {
        let start = Camera {
            x: 0.0,
            y: 0.0,
            zoom: FAR,
        };
        Self {
            hand: StoredValue::new_local(Hand {
                camera: start,
                layer: None,
                flight: None,
                ticking: false,
                rest: None,
                closer: false,
                held: false,
                window: (0.0, 0.0, 0),
                chosen: None,
                drawn: Rect::default(),
                sharp: start.zoom,
                anew: false,
            }),
            ahead: RwSignal::new(start),
            drawn: RwSignal::new(start),
            rests: RwSignal::new(0),
            moving: RwSignal::new(false),
            sky: RwSignal::new(Size {
                w: 1440.0,
                h: 780.0,
            }),
            calm,
            crossing: StoredValue::new_local(None),
            between: StoredValue::new_local(None),
        }
    }

    pub fn carry(&self, layer: HtmlElement) {
        self.hand.update_value(|hand| hand.layer = Some(layer));
        self.draw();
    }

    pub fn camera(&self) -> Camera {
        self.hand.with_value(|hand| hand.camera)
    }

    /// Where it will rest: the end of the flight, or where it is.
    pub fn goal(&self) -> Camera {
        self.hand
            .with_value(|hand| hand.flight.as_ref().map_or(hand.camera, |flight| flight.to))
    }

    pub fn screen(&self) -> Size {
        self.sky.get_untracked()
    }

    pub fn window(&self) -> Window {
        self.hand.with_value(|hand| hand.window)
    }

    /// The view someone had chosen when the window changed, if they haven't chosen another
    /// since.
    pub fn chosen(&self) -> Option<Seen> {
        self.hand.with_value(|hand| hand.chosen.clone())
    }

    pub fn eye(&self) -> Rect {
        self.camera().eye(self.screen())
    }

    /// Goes there. Whatever was under way continues from where it has got to.
    pub fn fly(&self, to: Camera) {
        let to = self.settled(to);
        self.stop_rest_timer();
        self.choose(None);
        let screen = self.screen();
        if self.calm.get_untracked() {
            self.jump(to);
            return;
        }
        if same(self.goal(), to) {
            if self.hand.with_value(|hand| hand.flight.is_none()) {
                self.jump(to);
            }
            return;
        }
        self.hand.update_value(|hand| {
            let path = Flight::new(hand.camera, to, screen);
            hand.flight = Some(Flying {
                lasts_ms: (260.0 + 130.0 * path.length()).clamp(385.0, 740.0),
                path,
                to,
                past_ms: 0.0,
                last: None,
                under_way: self.moving.get_untracked(),
                crossed: false,
            });
        });
        self.moving.set(true);
        self.ahead.set(to);
        self.ask_for_a_frame();
    }

    /// Is there, without travelling.
    pub fn jump(&self, to: Camera) {
        let to = self.settled(to);
        self.stop_rest_timer();
        self.choose(None);
        self.hand.update_value(|hand| {
            hand.flight = None;
            hand.camera = to;
        });
        self.draw();
        self.rest();
    }

    /// Follows a hand. It takes over from a flight at once.
    pub fn nudge(&self, by: impl FnOnce(Camera) -> Camera) {
        self.hand.update_value(|hand| {
            hand.flight = None;
            hand.chosen = None;
            hand.camera = by(hand.camera);
        });
        if !self.moving.get_untracked() {
            self.moving.set(true);
        }
        self.ask_for_a_frame();
        self.rest_soon();
    }

    /// Goes along with the window. What was chosen before it changed isn't forgotten, so
    /// the old view is back as soon as the window has its old size.
    pub fn follow(&self, to: Camera, chosen: Seen) {
        if self.is_flying() {
            self.fly(to);
        } else {
            self.jump(to);
        }
        self.choose(Some(chosen));
    }

    fn choose(&self, chosen: Option<Seen>) {
        self.hand.update_value(|hand| hand.chosen = chosen);
    }

    /// A finger has taken hold of the view, or has let go of it.
    pub fn hold(&self, held: bool) {
        let was = self
            .hand
            .try_update_value(|hand| std::mem::replace(&mut hand.held, held));
        if was == Some(true) && !held {
            self.rest_soon();
        }
    }

    pub fn zoom_about(&self, pointer: Point, factor: f64) {
        let screen = self.screen();
        self.hand.update_value(|hand| hand.closer = factor > 1.0);
        self.nudge(|camera| camera.zoomed_about(pointer, factor, &LIMITS, screen));
    }

    /// What is seen lies somewhere else in the world now, and the view goes along with it.
    pub fn shift(&self, by: Point) {
        let screen = self.screen();
        let along = |camera: Camera| Camera {
            x: camera.x + by.x,
            y: camera.y + by.y,
            ..camera
        };
        self.hand.update_value(|hand| {
            hand.chosen = None;
            hand.camera = along(hand.camera);
            if let Some(flight) = &mut hand.flight {
                flight.turn(hand.camera, along(flight.to), screen);
            }
        });
        self.draw();
        self.look();
    }

    /// The window onto the world has another size. What is at the top left stays there.
    /// Tells whether the browser's window or the size of its text changed too.
    pub fn resized(&self, to: Size, text: u8) -> bool {
        let was = self.screen();
        if was == to || to.w < 1.0 || to.h < 1.0 {
            return false;
        }
        let side = |side: Result<JsValue, JsValue>| side.ok().and_then(|side| side.as_f64());
        let window = (
            side(window().inner_width()).unwrap_or_default(),
            side(window().inner_height()).unwrap_or_default(),
            text,
        );
        let keep = |camera: Camera| {
            let corner = Corner::of(camera, was);
            corner.camera(to)
        };
        let changed = self.hand.try_update_value(|hand| {
            hand.camera = keep(hand.camera);
            if let Some(flight) = &mut hand.flight {
                flight.turn(hand.camera, keep(flight.to), to);
            }
            std::mem::replace(&mut hand.window, window) != window
        });
        self.sky.set(to);
        self.draw();
        self.look();
        changed.unwrap_or_default()
    }

    /// Whether this is what the view shows, or will once it has arrived.
    pub fn is_at(&self, camera: Camera) -> bool {
        same(self.goal(), self.settled(camera))
    }

    pub fn is_flying(&self) -> bool {
        self.hand.with_value(|hand| hand.flight.is_some())
    }

    /// Calls `crossing` when a hand has moved the view into the places or out of them,
    /// before anything else knows. A flight doesn't: whoever starts it knows where it goes.
    pub fn when_crossing(&self, crossing: impl Fn(bool) + 'static) {
        self.crossing.set_value(Some(Rc::new(crossing)));
    }

    /// Calls `between` when a hand has let go so far away that only the sheet shows. There is
    /// nothing to look at between everything and one place, so somebody has to say where the
    /// view goes. It tells whether the hand was going closer.
    pub fn when_left_between(&self, between: impl Fn(bool) + 'static) {
        self.between.set_value(Some(Rc::new(between)));
    }

    fn settled(&self, to: Camera) -> Camera {
        to.settled(self.screen(), window().device_pixel_ratio().max(0.5))
    }

    fn ask_for_a_frame(&self) {
        let view = *self;
        let first = self
            .hand
            .try_update_value(|hand| !std::mem::replace(&mut hand.ticking, true));
        if first == Some(true) {
            request_animation_frame(move || view.frame());
        }
    }

    fn frame(self) {
        let now = window()
            .performance()
            .map_or(0.0, |performance| performance.now());
        let step = self.hand.try_update_value(|hand| {
            hand.ticking = false;
            let flight = hand.flight.as_mut()?;
            let passed = flight.last.map_or(8.0, |last| now - last);
            flight.last = Some(now);
            flight.past_ms += passed.clamp(0.0, LONGEST_FRAME_MS);
            let share = (flight.past_ms / flight.lasts_ms).min(1.0);
            let eased = if flight.under_way {
                1.0 - (1.0 - share).powi(3)
            } else {
                share * share * (3.0 - 2.0 * share)
            };
            hand.camera = flight.path.at(eased);
            let crossing = !flight.crossed && eased >= CROSSING;
            flight.crossed |= crossing;
            Some((crossing.then_some(flight.to), share >= 1.0))
        });
        self.draw();
        match step.flatten() {
            Some((crossing, landed)) => {
                if let Some(to) = crossing {
                    self.look_at(to);
                }
                if landed {
                    self.hand.update_value(|hand| hand.flight = None);
                    self.rest();
                } else {
                    self.ask_for_a_frame();
                }
            }
            None => self.look_if_needed(),
        }
    }

    fn draw(&self) {
        let screen = self.screen();
        self.hand.update_value(|hand| {
            let zoom = hand.camera.zoom;
            let anew = !(hand.sharp / TOO_LARGE..=hand.sharp * TOO_LARGE).contains(&zoom);
            if anew {
                hand.sharp = zoom;
            }
            let Some(layer) = &hand.layer else { return };
            if std::mem::replace(&mut hand.anew, anew) != anew {
                let _ = layer.toggle_attribute_with_force("data-anew", anew);
            }
            let at = hand.camera.to_screen(Point::default(), screen);
            let _ = layer.style().set_property(
                "transform",
                &format!(
                    "translate3d({:.3}px,{:.3}px,0) scale({:.6})",
                    at.x, at.y, zoom
                ),
            );
        });
    }

    fn look(&self) {
        let camera = self.camera();
        if !self.is_flying() && self.ahead.get_untracked() != camera {
            self.ahead.set(camera);
        }
        self.look_at(camera);
    }

    fn look_at(&self, camera: Camera) {
        let eye = camera.eye(self.screen());
        self.hand
            .update_value(|hand| hand.drawn = eye.grown(eye.w * 0.25));
        if self.drawn.get_untracked() != camera {
            self.drawn.set(camera);
        }
    }

    /// A hand has gone past what was drawn, or closer or farther than it was drawn for.
    fn look_if_needed(&self) {
        let camera = self.camera();
        let was = self.drawn.get_untracked().zoom;
        let inside = camera.zoom > NEAR;
        if inside != (was > NEAR) {
            if let Some(crossing) = self.crossing.get_value() {
                crossing(inside);
            }
            self.look();
        } else if !self.hand.with_value(|hand| hand.drawn.holds(&self.eye())) {
            self.look();
        }
    }

    fn rest_soon(&self) {
        let view = *self;
        self.stop_rest_timer();
        let timer = set_timeout_with_handle(
            move || {
                let camera = view.settled(view.camera());
                view.hand.update_value(|hand| {
                    hand.camera = camera;
                    hand.rest = None;
                });
                view.draw();
                if camera.zoom <= NEAR && view.hand.with_value(|hand| hand.held) {
                    return;
                }
                let closer = view
                    .hand
                    .try_update_value(|hand| std::mem::take(&mut hand.closer))
                    .unwrap_or_default();
                match view.between.get_value().filter(|_| camera.zoom <= NEAR) {
                    Some(between) => between(closer),
                    None => view.rest(),
                }
            },
            REST,
        );
        self.hand.update_value(|hand| hand.rest = timer.ok());
    }

    fn stop_rest_timer(&self) {
        self.hand.update_value(|hand| {
            if let Some(timer) = hand.rest.take() {
                timer.clear();
            }
        });
    }

    fn rest(&self) {
        self.hand.update_value(|hand| hand.sharp = hand.camera.zoom);
        self.look();
        if self.moving.get_untracked() {
            self.moving.set(false);
        }
        self.rests.update(|rests| *rests += 1);
    }
}

/// Closer than anyone could see.
fn same(a: Camera, b: Camera) -> bool {
    (a.x - b.x).abs().max((a.y - b.y).abs()) * b.zoom < 0.01 && (a.zoom / b.zoom - 1.0).abs() < 1e-6
}

/// A view by its top left corner, which doesn't depend on how large the window is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Corner {
    pub at: Point,
    pub zoom: f64,
}

impl Corner {
    pub fn of(camera: Camera, screen: Size) -> Self {
        let eye = camera.eye(screen);
        Self {
            at: Point { x: eye.x, y: eye.y },
            zoom: camera.zoom,
        }
    }

    pub fn camera(self, screen: Size) -> Camera {
        Camera {
            x: self.at.x + screen.w / 2.0 / self.zoom,
            y: self.at.y + screen.h / 2.0 / self.zoom,
            zoom: self.zoom,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_kept_by_its_corner_survives_any_change_of_the_window() {
        let camera = Camera {
            x: 4120.5,
            y: 933.25,
            zoom: 0.92,
        };
        let tall = Size {
            w: 1440.0,
            h: 780.0,
        };
        let short = Size {
            w: 1440.0,
            h: 520.0,
        };
        let corner = Corner::of(camera, tall);
        let meanwhile = corner.camera(short);
        assert_eq!(meanwhile.eye(short).y, camera.eye(tall).y);
        let back = Corner::of(meanwhile, short).camera(tall);
        assert!((back.x - camera.x).abs() < 1e-9 && (back.y - camera.y).abs() < 1e-9);
    }
}

//! Hands and keys.
//!
//! A hand on the ground moves the world, and a hand on what stands there uses it. Keys go
//! to whatever has the focus, and the world takes only those nobody else wants. The few
//! that lead out of anything, even out of a terminal, are the exception.

use akash_space::{Direction, Point};
use leptos::prelude::*;
use wasm_bindgen::{JsCast, prelude::Closure};
use web_sys::{
    AddEventListenerOptions, Element, Event, FocusEvent, HtmlElement, KeyboardEvent, MouseEvent,
    PointerEvent, WheelEvent,
};

use super::{
    agents, areas, flag, focus,
    focus::Why,
    hand::Hand,
    help, keys,
    state::{At, Thing, World},
    thing::{is_ground, scrolls},
};

/// A hand that moved less than this pressed something.
const SLACK: f64 = 5.0;
/// How much closer one pixel of a wheel with Ctrl leads. A pinch on a touchpad arrives as
/// one too, in small steps, and the click of a mouse wheel counts as [`CLICK`] pixels.
const PINCH: f64 = 0.008;
const CLICK: f64 = 24.0;
/// A turn of the wheel that began in a text stays there this long after its last step.
const SAME_TURN_MS: f64 = 300.0;

/// A key for the areas: one with Ctrl or Alt, or a function key, that neither what has the
/// focus nor the frame wanted. Plain letters are never here, because they begin a question.
pub struct Pressed<'a> {
    pub event: &'a KeyboardEvent,
    /// The caret is in a text. What people expect there, like `Ctrl+C`, should stay.
    pub writing: bool,
    /// The thing someone is at.
    pub thing: Option<Thing>,
}

impl Pressed<'_> {
    /// Whether it is this key, by the name it has in the code: `key.is("Ctrl Shift F")`.
    /// On a Mac that can be another one, see [`keys`](super::keys).
    pub fn is(&self, name: &str) -> bool {
        keys::pressed(name, self.event)
    }

    /// The same as `key.is("Ctrl P")`: `key.ctrl("p")`.
    pub fn ctrl(&self, key: &str) -> bool {
        self.is(&format!("Ctrl {}", key.to_uppercase()))
    }

    /// The same with Shift as well.
    pub fn ctrl_shift(&self, key: &str) -> bool {
        self.is(&format!("Ctrl Shift {}", key.to_uppercase()))
    }
}

#[derive(Default)]
struct Hands {
    fingers: Vec<(i32, Point)>,
    /// Where a drag may begin, and with which finger.
    from: Option<(i32, Point)>,
    dragging: bool,
    /// The click that ends a drag presses nothing.
    spent: bool,
    space: bool,
    wheel: Turn,
}

/// One turn of the wheel, or one stroke on a touchpad: many small steps.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Turn {
    /// It scrolls something's text. Otherwise it moves the world.
    in_text: bool,
    /// The next step still belongs to it.
    until: f64,
    pointer: Point,
    along: Point,
}

impl Turn {
    /// The turn the next step belongs to. Whoever goes back the way the world has just come
    /// isn't held up by a text that lies under the pointer since then.
    fn step(self, pointer: Point, by: Point, now: f64, is_text: impl FnOnce() -> bool) -> Self {
        let goes_on = now < self.until;
        let rests = (pointer.x - self.pointer.x).hypot(pointer.y - self.pointer.y) < SLACK;
        let leads_back = self.along.x * by.x + self.along.y * by.y < 0.0;
        let in_text = if goes_on {
            self.in_text
        } else {
            !(rests && leads_back && !self.in_text) && is_text()
        };
        let before = if goes_on {
            self.along
        } else {
            Point::default()
        };
        Self {
            in_text,
            until: now + SAME_TURN_MS,
            pointer,
            along: Point {
                x: before.x + by.x,
                y: before.y + by.y,
            },
        }
    }
}

pub fn listen(world: World, sky: HtmlElement) {
    let hands = StoredValue::new_local(Hands::default());
    let hand = Hand::new(world, sky.clone());
    pointer(world, hand, &sky, hands);
    wheel(world, hand, &sky, hands);
    keys(world, hand, hands);

    let entered = move |event: Event| {
        let Some(element) = target(&event) else {
            return;
        };
        world.trail.left(world, None);
        if world.trail.is_own() {
            return;
        }
        world.trail.taken();
        let at = focus::at_of(&element, world);
        if at == At::default() {
            return;
        }
        if world.at.get_untracked() != at {
            focus::remember(world);
            world.at.set(at);
            if at.thing.is_some() {
                world.begun(at.place);
            }
        }
        if !world.trail.by_hand.get_value() {
            bring_into_sight(world, at);
        }
    };
    on(&sky, "focusin", false, entered);
    on(&sky, "focusout", false, move |event: FocusEvent| {
        let Some(element) = target(&event).and_then(|element| element.dyn_into().ok()) else {
            return;
        };
        focus::was_in(world, HtmlElement::clone(&element));
        let stays = event
            .related_target()
            .and_then(|next| next.dyn_into::<Element>().ok())
            .is_some_and(|next| next.closest(".w-world").ok().flatten().is_some());
        if !stays {
            world.trail.left(world, Some(element));
        }
    });
}

/// Somebody does something in the contents of a thing. If it is out of sight, it comes
/// back, so nobody writes where they can't see it.
fn works(world: World, element: &Element, writes: bool) {
    if element.closest(".w-body").ok().flatten().is_none() {
        return;
    }
    let Some(thing) = focus::at_of(element, world).thing else {
        return;
    };
    world.trail.works_in(world, thing);
    world.begun(world.thing(thing).and_then(|thing| thing.place));
    if writes && let Some(thing) = world.thing(thing) {
        let rect = world.rect(thing);
        let view = world.view;
        let most = rect.grown(-0.35 * rect.w.min(rect.h));
        if !view.goal().eye(view.screen()).touches(&most) {
            world.show(rect);
        }
    }
}

/// The view follows a caret that has gone somewhere it can't be seen.
fn bring_into_sight(world: World, at: At) {
    if !world.inside.get_untracked() {
        world.view.fly(world.far.view(world, at.place));
        return;
    }
    let rect = match (at.thing.and_then(|key| world.thing(key)), at.place) {
        (Some(thing), _) => world.rect(thing),
        (None, Some(place)) => {
            let Some(place) = world.place(place) else {
                return;
            };
            world.frame(place)
        }
        _ => return,
    };
    world.show(rect);
}

fn on<E: JsCast + 'static>(
    element: &web_sys::EventTarget,
    name: &str,
    capture: bool,
    f: impl Fn(E) + 'static,
) {
    let heard = Closure::<dyn Fn(Event)>::new(move |event: Event| f(event.unchecked_into()));
    let options = AddEventListenerOptions::new();
    options.set_capture(capture);
    options.set_passive(false);
    let added = element.add_event_listener_with_callback_and_add_event_listener_options(
        name,
        heard.as_ref().unchecked_ref(),
        &options,
    );
    if added.is_err() {
        leptos::logging::warn!("The world can't hear {name}");
    }
    // The world lives as long as its window.
    heard.forget();
}

fn target(event: &Event) -> Option<Element> {
    event.target()?.dyn_into().ok()
}

fn now() -> f64 {
    window()
        .performance()
        .map_or(0.0, |performance| performance.now())
}

fn local(sky: &HtmlElement, event: &web_sys::MouseEvent) -> Point {
    let bounds = sky.get_bounding_client_rect();
    Point {
        x: f64::from(event.client_x()) - bounds.x(),
        y: f64::from(event.client_y()) - bounds.y(),
    }
}

fn pointer(world: World, hand: Hand, sky: &HtmlElement, hands: StoredValue<Hands, LocalStorage>) {
    let own = sky.clone();
    on(sky, "pointerdown", false, move |event: PointerEvent| {
        world.trail.by_hand.set_value(true);
        let Some(element) = target(&event) else {
            return;
        };
        works(world, &element, false);
        let at = local(&own, &event);
        hands.update_value(|hands| {
            hands.spent = false;
            hands.fingers.push((event.pointer_id(), at));
            let anywhere = event.button() == 1 || hands.space;
            if hands.fingers.len() == 2 {
                hands.dragging = true;
                for (finger, _) in &hands.fingers {
                    let _ = own.set_pointer_capture(*finger);
                }
            } else if anywhere || (event.button() == 0 && is_ground(&element)) {
                hands.from = Some((event.pointer_id(), at));
            }
            if anywhere {
                event.prevent_default();
            }
        });
    });

    // A hand that moves the world doesn't take the caret out of a text.
    on(sky, "mousedown", false, move |event: MouseEvent| {
        let anywhere = event.button() == 1 || hands.with_value(|hands| hands.space);
        if anywhere || target(&event).is_some_and(|element| is_ground(&element)) {
            event.prevent_default();
        }
    });
    // Neither does one that presses something on the lines around it.
    if let Some(window) = sky.parent_element() {
        on(&window, "mousedown", false, move |event: MouseEvent| {
            let lines = ":is(.w-rail, .w-foot) button";
            if target(&event).is_some_and(|at| at.closest(lines).ok().flatten().is_some()) {
                event.prevent_default();
            }
        });
    }
    on(sky, "click", false, move |event: MouseEvent| {
        let Some(element) = target(&event).filter(is_ground) else {
            return;
        };
        let pressed = element.closest("button").ok().flatten().is_some();
        let thing = focus::at_of(&element, world).thing;
        if let Some(thing) = thing.filter(|_| !pressed).and_then(|key| world.thing(key)) {
            focus::clicked(thing);
        }
    });

    let own = sky.clone();
    on(sky, "pointermove", false, move |event: PointerEvent| {
        let to = local(&own, &event);
        let moved = hands.try_update_value(|hands| {
            let at = hands
                .fingers
                .iter()
                .position(|(finger, _)| *finger == event.pointer_id())?;
            let was = std::mem::replace(&mut hands.fingers[at].1, to);
            if let [(_, a), (_, b)] = hands.fingers[..] {
                let other = if at == 0 { b } else { a };
                let (before, after) = (was.distance(other).max(1.0), to.distance(other).max(1.0));
                let middle = Point {
                    x: (to.x + other.x) / 2.0,
                    y: (to.y + other.y) / 2.0,
                };
                let by = ((to.x - was.x) / 2.0, (to.y - was.y) / 2.0);
                return Some((by, Some((middle, after / before))));
            }
            let (finger, from) = hands.from?;
            if finger != event.pointer_id() {
                return None;
            }
            if !hands.dragging {
                if from.distance(to) < SLACK {
                    return None;
                }
                hands.dragging = true;
                let _ = own.set_pointer_capture(finger);
                let _ = own.class_list().add_1("w-held");
                return Some(((to.x - from.x, to.y - from.y), None));
            }
            Some(((to.x - was.x, to.y - was.y), None))
        });
        if let Some(((dx, dy), pinch)) = moved.flatten() {
            hand.moves(dx, dy);
            if let Some((middle, factor)) = pinch {
                hand.zooms(middle, factor);
            }
        }
    });

    let own = sky.clone();
    let let_go = move |event: PointerEvent| {
        hands.update_value(|hands| {
            hands
                .fingers
                .retain(|(finger, _)| *finger != event.pointer_id());
            if hands.fingers.is_empty() {
                hands.spent = std::mem::take(&mut hands.dragging);
                hands.from = None;
                let _ = own.class_list().remove_1("w-held");
            }
        });
        // A drag that ended over nothing has no click to spend.
        set_timeout(
            move || {
                hands.try_update_value(|hands| hands.spent = false);
            },
            std::time::Duration::ZERO,
        );
    };
    on(sky, "pointerup", false, let_go.clone());
    on(sky, "pointercancel", false, let_go);
    on(sky, "click", true, move |event: Event| {
        if hands.with_value(|hands| hands.spent) {
            event.stop_propagation();
            event.prevent_default();
        }
    });
}

/// A wheel moves the world, as it does on a map one works on, and with Ctrl it goes closer.
/// Over a text that scrolls, it scrolls the text.
fn wheel(world: World, hand: Hand, sky: &HtmlElement, hands: StoredValue<Hands, LocalStorage>) {
    let own = sky.clone();
    on(sky, "wheel", false, move |event: WheelEvent| {
        let unit = match event.delta_mode() {
            WheelEvent::DOM_DELTA_LINE => 32.0,
            WheelEvent::DOM_DELTA_PAGE => world.view.screen().h,
            _ => 1.0,
        };
        let (across, down) = (event.delta_x() * unit, event.delta_y() * unit);
        let pointer = local(&own, &event);
        if !event.ctrl_key() {
            let by = Point { x: across, y: down };
            let is_text = || target(&event).is_some_and(|element| scrolls(&element, across, down));
            let turn = hands.with_value(|hands| hands.wheel.step(pointer, by, now(), is_text));
            hands.update_value(|hands| hands.wheel = turn);
            if turn.in_text {
                return;
            }
        }
        event.prevent_default();
        if event.ctrl_key() {
            hand.zooms(pointer, (-down.clamp(-CLICK, CLICK) * PINCH).exp());
        } else if event.shift_key() && across == 0.0 {
            hand.moves(-down, 0.0);
        } else {
            hand.moves(-across, -down);
        }
    });
}

fn keys(world: World, hand: Hand, hands: StoredValue<Hands, LocalStorage>) {
    // A key that only builds a letter belongs to whoever builds it.
    let builds = |event: &KeyboardEvent| event.is_composing() || event.key_code() == 229;
    on(&window(), "keydown", true, move |event: KeyboardEvent| {
        if builds(&event) {
            return;
        }
        world.trail.by_hand.set_value(false);
        if leads_out(world, &event) {
            event.prevent_default();
            event.stop_propagation();
        }
    });
    // By now everything around the focus has had the key.
    on(&window(), "keydown", false, move |event: KeyboardEvent| {
        if !builds(&event) && !event.default_prevented() && press(world, hand, hands, &event) {
            event.prevent_default();
        }
    });
    on(&window(), "keyup", true, move |event: KeyboardEvent| {
        if event.key() == " " {
            hands.update_value(|hands| hands.space = false);
        }
    });
    on(&window(), "blur", false, move |_: Event| {
        hands.update_value(|hands| *hands = Hands::default());
    });
    // The names of the keys on the screen follow the caret into a terminal and out again.
    let at_the_caret = move |element: Option<Element>| {
        let is = is_in_terminal(element);
        if world.in_terminal.get_untracked() != is {
            world.in_terminal.set(is);
        }
    };
    on(&window(), "focusin", true, move |event: FocusEvent| {
        at_the_caret(target(&event));
    });
    on(&window(), "focusout", true, move |event: FocusEvent| {
        // Another window took the keys if the focus is still here.
        if event.related_target().is_none() {
            at_the_caret(document().active_element());
        }
    });
}

const TEXTS: &str = "input, textarea, select, [contenteditable='true']";

/// Whether the focus is in something that wants every key, like a terminal.
fn keeps_keys(event: &KeyboardEvent) -> bool {
    target(event)
        .and_then(|element| element.closest("[data-keys='own']").ok().flatten())
        .is_some()
}

/// Whether the program in a terminal gets the keys.
fn is_in_terminal(element: Option<Element>) -> bool {
    element
        .and_then(|element| element.closest("[data-terminal]").ok().flatten())
        .is_some()
}

/// The keys that work wherever the focus is. Only a terminal handles its own ways out:
/// plain `Ctrl K`, `F8` and `Esc` go to the program.
fn leads_out(world: World, event: &KeyboardEvent) -> bool {
    if is_in_terminal(target(event)) {
        return false;
    }
    let is = |name| keys::pressed(name, event);
    let act: fn(World) = if is("F8") {
        |world| flag::next(world, false)
    } else if is("Shift F8") {
        |world| flag::next(world, true)
    } else if is("Ctrl K") {
        if agents::address(world, event) {
            return true;
        }
        |world| world.asking.begin_again(world)
    } else if is("Shift Esc") {
        |world| world.escape()
    } else {
        let key = event.key();
        let holds = ["Escape", "Shift", "Control", "Alt", "Meta"].contains(&key.as_str());
        if let Some(element) = target(event).filter(|_| !holds) {
            let changes = key.chars().count() == 1
                || matches!(key.as_str(), "Enter" | "Backspace" | "Delete");
            let writing = element.closest(TEXTS).ok().flatten().is_some();
            let commands = (event.ctrl_key() || event.meta_key()) && !event.alt_key();
            works(world, &element, writing && changes && !commands);
        }
        return false;
    };
    // Once per press. Held down it would run through everything.
    if !event.repeat() {
        act(world);
    }
    true
}

/// Whether the world took a key that nobody else wanted.
fn press(
    world: World,
    hand: Hand,
    hands: StoredValue<Hands, LocalStorage>,
    event: &KeyboardEvent,
) -> bool {
    let key = event.key();
    let element = target(event);
    let inside = |selector: &str| {
        element
            .as_ref()
            .and_then(|element| element.closest(selector).ok().flatten())
            .is_some()
    };
    if keeps_keys(event) {
        return false;
    }
    let command = event.ctrl_key() || event.meta_key();
    let writing = inside(TEXTS);
    match key.as_str() {
        "Escape" => {
            if !world.flag.back_to_draft(world) {
                world.escape();
            }
            return true;
        }
        // In a text, Ctrl+Z takes back what was typed.
        "z" | "Z" if !event.shift_key() && (event.alt_key() != command) => {
            if event.alt_key() || !writing {
                // On the sample day World::undo checks the agent order itself.
                if event.alt_key()
                    || world.sample_day.get_untracked().is_some()
                    || !agents::take_back(world)
                {
                    world.undo();
                }
                return true;
            }
            return false;
        }
        "F1" => {
            help::turn(world);
            return true;
        }
        _ => {}
    }
    let function = key
        .strip_prefix('F')
        .is_some_and(|number| number.parse::<u8>().is_ok());
    if command || event.alt_key() || function {
        let thing = world.at.get_untracked().thing;
        let pressed = Pressed {
            event,
            writing,
            thing: thing.and_then(|key| world.thing(key)),
        };
        return areas::press(world, &pressed);
    }
    if writing {
        return false;
    }
    let pressable = inside("button, a, summary, [role='button']");
    let in_contents = inside(".w-body");
    let arrow = match key.as_str() {
        "ArrowLeft" => Some(Direction::Left),
        "ArrowRight" => Some(Direction::Right),
        "ArrowUp" => Some(Direction::Up),
        "ArrowDown" => Some(Direction::Down),
        _ => None,
    };
    if let Some(direction) = arrow {
        if in_contents {
            return false;
        }
        world.arrow(direction);
        return true;
    }
    // From far away a key goes closer to the card that is chosen.
    let chosen = world.at.get_untracked().place;
    let card = chosen
        .filter(|_| !world.near.get_untracked())
        .and_then(|key| world.far.on_screen(world, key));
    let middle = card.unwrap_or(Point {
        x: world.view.screen().w / 2.0,
        y: world.view.screen().h / 2.0,
    });
    match key.as_str() {
        "Enter" if !pressable && !in_contents => {
            world.enter();
            true
        }
        " " if !pressable => {
            hands.update_value(|hands| hands.space = true);
            !in_contents
        }
        "0" => {
            world.look_around();
            true
        }
        "+" | "=" => {
            hand.zooms(middle, 1.25);
            true
        }
        "-" => {
            hand.zooms(middle, 0.8);
            true
        }
        number if matches!(number.as_bytes(), [b'1'..=b'9']) => {
            // The active pair still owns its digits while the record regains focus.
            if agents::picture_key(world, event) {
                return true;
            }
            let at = usize::from(number.as_bytes()[0] - b'1');
            let place = world.places.with_untracked(|places| {
                places.iter().filter(|place| !place.desk).nth(at).copied()
            });
            if let Some(place) = place {
                world.go(place);
            }
            true
        }
        "?" => {
            help::turn(world);
            true
        }
        "/" => {
            world.asking.begin(world);
            true
        }
        // Whoever starts to write wants to ask. The letter itself goes into the field.
        letter if letter.chars().count() == 1 && letter != " " => {
            world.asking.begin(world);
            false
        }
        _ => false,
    }
}

impl World {
    /// A look at everything, with a way back to where someone was.
    pub fn look_out(&self) {
        if self.inside.get_untracked() {
            self.trail.interrupt(*self, Why::Around);
        }
        self.everything();
    }

    /// The same key leads there and back.
    pub fn look_around(&self) {
        if !(self.trail.is(Why::Around) && self.trail.back(*self)) {
            self.look_out();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_under_the_pointer_holds_nobody_up_who_goes_back() {
        let pointer = Point { x: 40.0, y: 300.0 };
        let elsewhere = Point { x: 400.0, y: 300.0 };
        let (on, back) = (Point { x: 120.0, y: 0.0 }, Point { x: -120.0, y: 0.0 });
        let later = 10.0 * SAME_TURN_MS;
        let moved = Turn::default().step(pointer, on, 1.0, || false);
        assert!(!moved.step(pointer, back, later, || true).in_text);
        assert!(moved.step(pointer, on, later, || true).in_text);
        assert!(moved.step(elsewhere, back, later, || true).in_text);
        assert!(!moved.step(elsewhere, on, SAME_TURN_MS, || true).in_text);
        let read = Turn::default().step(pointer, on, 1.0, || true);
        assert!(read.step(pointer, back, later, || true).in_text);
    }
}

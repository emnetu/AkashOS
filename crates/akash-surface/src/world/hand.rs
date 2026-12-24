//! What a hand does to the view. It moves it, goes closer and steps back, with a wheel, with
//! fingers or with keys, and the view stays where the hand leaves it. Wherever that is, there
//! is something to see.

use akash_space::{Camera, Point, Rect, Size};
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{DomRect, Element, HtmlElement, Node, Range};

use super::{
    layout::{FAR, NEAR},
    state::World,
};

/// From here a letter is twice as large as it is read.
const CLOSEST: f64 = 2.0;
/// As much of a text or a picture stays on the screen when a hand moves away from it: a whole
/// line of it, also from as close as one gets.
const KEEPS: Size = Size { w: 120.0, h: 48.0 };
/// When a hand goes closer, something to read still reaches this far into the window, or it
/// is right beside the pointer. At the very edge it wouldn't be found.
const REACHES: f64 = 0.25;
const MOST_ASKED: u32 = 4000;
const ANYWHERE: Rect = Rect {
    x: -1e7,
    y: -1e7,
    w: 2e7,
    h: 2e7,
};
/// What draws something without any text in it.
const PICTURES: [&str; 8] = [
    "IMG", "svg", "CANVAS", "VIDEO", "IFRAME", "INPUT", "TEXTAREA", "SELECT",
];

#[derive(Clone, Copy)]
pub struct Hand {
    world: World,
    sky: StoredValue<HtmlElement, LocalStorage>,
    seen: StoredValue<Option<Seen>, LocalStorage>,
}

/// Everything that said something when the view was last drawn, in the world.
struct Seen {
    rests: u32,
    drawn: Camera,
    near: bool,
    all: Vec<Rect>,
}

impl Hand {
    pub fn new(world: World, sky: HtmlElement) -> Self {
        Self {
            world,
            sky: StoredValue::new_local(sky),
            seen: StoredValue::new_local(None),
        }
    }

    /// The hand has gone this far, and what it moves with it.
    pub fn moves(self, dx: f64, dy: f64) {
        let Self { world, .. } = self;
        world.asking.sent.arrive();
        let (screen, there) = (world.view.screen(), self.sees());
        let along = |camera: Camera| {
            camera
                .dragged(dx, dy)
                .with_one_in_sight(there, screen, KEEPS)
        };
        world.view.nudge(along);
        if !self.is_near() {
            world.far.left_by_hand(world);
        }
    }

    /// Goes closer to what the hand points at, or farther from it.
    pub fn zooms(self, pointer: Point, factor: f64) {
        let view = self.world.view;
        self.world.asking.sent.arrive();
        if view.is_flying() {
            // From where the flight has got to.
            view.zoom_about(pointer, |camera| camera);
        }
        if factor > 1.0 {
            self.closer(pointer, factor);
        } else {
            self.back(pointer, factor);
        }
    }

    fn closer(self, pointer: Point, factor: f64) {
        let Self { world, .. } = self;
        let (view, screen) = (world.view, world.view.screen());
        if !self.is_near() {
            if let Some((place, ..)) = world.far.pointed(world, pointer) {
                if view.camera().zoom * factor > NEAR {
                    world.draw_place(place);
                } else {
                    world.slices.add(move || world.draw_place(place));
                }
            }
            world.far.reach(world, pointer);
        }
        let camera = view.camera();
        let most = camera.closest_about(pointer, self.sees(), screen, inside(pointer, screen));
        let limits = FAR..=most.min(CLOSEST).max(camera.zoom);
        view.zoom_about(pointer, |camera| {
            camera.zoomed_about(pointer, factor, &limits, screen)
        });
    }

    fn back(self, pointer: Point, factor: f64) {
        let Self { world, .. } = self;
        let (view, screen) = (world.view, world.view.screen());
        let to = view.camera().zoom * factor;
        let left = self.is_near();
        if left {
            let zoom = to.max(NEAR);
            view.zoom_about(pointer, |camera| {
                camera.zoomed_about(pointer, zoom / camera.zoom, &(zoom..=zoom), screen)
            });
        }
        if to <= NEAR {
            // The card of the project one comes out of is in sight in the end.
            let card = world.far.held(world).filter(|_| left);
            let home = world.far.view(world, card.map(|place| place.key));
            view.zoom_about(pointer, |camera| {
                camera.stepping_back(home, pointer, to / camera.zoom, screen)
            });
        }
    }

    /// Whether the last thing drawn was the inside of a project.
    fn is_near(self) -> bool {
        self.world.view.drawn.get_untracked().zoom > NEAR
    }

    /// Everything that says something, also what is just beside the screen. This asks the
    /// page, once for as long as a hand keeps going.
    fn sees(self) -> Vec<Rect> {
        let Self { world, .. } = self;
        let rests = world.view.rests.get_untracked();
        let drawn = world.view.drawn.get_untracked();
        let near = self.is_near();
        let known = self.seen.with_value(|seen| {
            let seen = seen.as_ref()?;
            let same = seen.rests == rests && seen.drawn == drawn && seen.near == near;
            same.then(|| seen.all.clone())
        });
        let all = known.unwrap_or_else(|| {
            let all = self.looks(near);
            self.seen.set_value(Some(Seen {
                rests,
                drawn,
                near,
                all: all.clone(),
            }));
            all
        });
        if all.is_empty() {
            world.there_is()
        } else {
            all
        }
    }

    fn looks(self, near: bool) -> Vec<Rect> {
        let sky = self.sky.get_value();
        let bounds = rect(&sky.get_bounding_client_rect());
        let scene = sky.query_selector(if near { ".w-near" } else { ".w-far" });
        let (Ok(Some(scene)), Ok(range)) = (scene, document().create_range()) else {
            return Vec::new();
        };
        let mut look = Look {
            range,
            left: MOST_ASKED,
            found: Vec::new(),
        };
        look.through(ANYWHERE, &scene);
        let shown = self.world.view.shown();
        let in_world = |on_screen: Rect| {
            let corner = Point {
                x: on_screen.x - bounds.x,
                y: on_screen.y - bounds.y,
            };
            let Point { x, y } = shown.to_world(corner, self.world.view.screen());
            Rect::new(x, y, on_screen.w / shown.zoom, on_screen.h / shown.zoom)
        };
        let found = look.found.into_iter().map(in_world);
        // The sheet has its proper size from far away, and a project from close by.
        let proper = if near { 1.0 } else { FAR };
        found.filter(|line| counts(line, proper)).collect()
    }
}

/// The part of the window where something that can be read is found.
fn inside(pointer: Point, screen: Size) -> Rect {
    let along = |at: f64, length: f64, keeps: f64| {
        let first = (at - keeps).max(keeps).min(length * REACHES);
        let last = (at + keeps).min(length - keeps);
        (first, last.max(length * (1.0 - REACHES)))
    };
    let (left, right) = along(pointer.x, screen.w, KEEPS.w);
    let (top, bottom) = along(pointer.y, screen.h, KEEPS.h);
    Rect::new(left, top, right - left, bottom - top)
}

fn rect(of: &DomRect) -> Rect {
    Rect::new(of.x(), of.y(), of.width(), of.height())
}

/// Looks for every line of text and every picture that can be seen.
struct Look {
    range: Range,
    /// How many more parts of the page it asks about, so a hand never waits for it.
    left: u32,
    found: Vec<Rect>,
}

impl Look {
    fn through(&mut self, opening: Rect, node: &Node) {
        let mut next = node.first_child();
        while let Some(child) = next.filter(|_| self.left > 0) {
            next = child.next_sibling();
            self.left -= 1;
            if child.node_type() == Node::TEXT_NODE {
                self.lines(opening, &child);
            } else if let Some(element) = child.dyn_ref::<Element>()
                && is_shown(element)
            {
                self.element(opening, element);
            }
        }
    }

    fn lines(&mut self, opening: Rect, text: &Node) {
        let says = text
            .text_content()
            .is_some_and(|text| !text.trim().is_empty());
        if !says || self.range.select_node_contents(text).is_err() {
            return;
        }
        let Some(lines) = self.range.get_client_rects() else {
            return;
        };
        let lines = (0..lines.length()).filter_map(|at| lines.item(at));
        let seen = lines.filter_map(|line| opening.shared(&rect(&line)));
        self.found.extend(seen);
    }

    fn element(&mut self, opening: Rect, element: &Element) {
        let bounds = rect(&element.get_bounding_client_rect());
        let shared = opening.shared(&bounds);
        // One without a size of its own can still have something in it.
        if shared.is_none() && bounds.w >= 1.0 && bounds.h >= 1.0 {
            return;
        }
        if PICTURES.contains(&element.tag_name().as_str()) {
            self.found.extend(shared);
            return;
        }
        let opening = shared.filter(|_| cuts_off(element)).unwrap_or(opening);
        self.through(opening, element);
    }
}

/// Whether some of what is in it can't be seen: the rest of a text that scrolls, or of a
/// line that is too long.
fn cuts_off(element: &Element) -> bool {
    let (w, h) = (element.client_width(), element.client_height());
    let is_more = element.scroll_width() > w + 1 || element.scroll_height() > h + 1;
    let shows_all = || {
        let style = window().get_computed_style(element).ok().flatten();
        let overflow = style.and_then(|style| style.get_property_value("overflow").ok());
        overflow.is_none_or(|overflow| overflow == "visible")
    };
    w > 0 && h > 0 && is_more && !shows_all()
}

/// A bracket on a line of its own is nothing to go by, and neither is what only a screen
/// reader finds.
fn counts(line: &Rect, proper: f64) -> bool {
    line.w * proper >= 40.0 && line.h * proper >= 8.0
}

/// What a place or a thing doesn't draw at this distance isn't asked for anything, because
/// the page would lay it out for that.
fn is_shown(element: &Element) -> bool {
    let is = |name: &str| element.class_list().contains(name);
    let near = || {
        element
            .parent_element()
            .is_some_and(|thing| thing.has_attribute("data-near"))
    };
    if is("w-place") {
        element.has_attribute("data-sight")
    } else if is("w-full") {
        near()
    } else {
        !is("w-short") || !near()
    }
}

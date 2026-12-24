//! What a hand does to the view. It moves it, goes closer and steps back, with a wheel, with
//! fingers or with keys, and the view stays where the hand leaves it. Wherever that is, there
//! is something to see.

use akash_space::{Camera, Point, Rect, Size};
use js_sys::{Object, Reflect};
use leptos::prelude::*;
use wasm_bindgen::{JsCast, prelude::wasm_bindgen};
use web_sys::{DomRect, Element, HtmlElement, HtmlTextAreaElement, Node, Range};

use super::{
    layout::{FAR, NEAR, Room},
    state::World,
};

/// From here a letter is twice as large as it is read.
const CLOSEST: f64 = 2.0;
/// When a hand goes closer, something to read still reaches this far into the window, or it
/// is right beside the pointer. At the very edge it wouldn't be found.
const REACHES: f64 = 0.25;
/// What is this near is beside the pointer. It is a few words of a line, also from as close
/// as one gets.
const BESIDE: Size = Size { w: 120.0, h: 48.0 };
const MOST_ASKED: u32 = 4000;
const ANYWHERE: Rect = Rect {
    x: -1e7,
    y: -1e7,
    w: 2e7,
    h: 2e7,
};
/// What draws something without any text in it.
const PICTURES: [&str; 5] = ["IMG", "svg", "CANVAS", "VIDEO", "IFRAME"];
/// What shows a line of text that isn't in the page.
const FIELDS: [&str; 2] = ["INPUT", "SELECT"];
/// At its proper size a line is at least this large. A bracket on a line of its own is
/// nothing to go by, and neither is what only a screen reader finds.
const LINE: Size = Size { w: 40.0, h: 8.0 };
/// And a picture. A sign or a small drawing beside a name isn't one.
const PICTURE: Size = Size { w: 100.0, h: 60.0 };
/// How wide a letter is at least, on average, for its size.
const LETTER: f64 = 0.45;
/// What is told only while somebody points at it. It's gone when the hand has moved on.
const POINTED: &str = ".quiet :is(small, time), kbd";

#[wasm_bindgen]
extern "C" {
    type Checked;
    /// `web_sys` doesn't know this one yet.
    #[wasm_bindgen(method, js_name = checkVisibility)]
    fn check_visibility(this: &Checked, how: &Object) -> bool;
}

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
        let things = world.there_is();
        // What stays keeps clear of the edge of the window, as everything does.
        let (screen, margin) = (world.view.screen(), world.room.with_untracked(Room::margin));
        let clear = Size {
            w: screen.w - 2.0 * margin.w,
            h: screen.h - 2.0 * margin.h,
        };
        let marks = self.marks(&things, clear);
        world.view.nudge(|camera| {
            let to = camera.as_far_as(camera.dragged(dx, dy), things, clear);
            camera.as_far_as(to, marks, clear)
        });
        if !self.is_near() {
            world.far.left_by_hand(world);
        }
    }

    /// Goes closer to what the hand points at, or farther from it.
    pub fn zooms(self, pointer: Point, factor: f64) {
        let view = self.world.view;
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

    /// What someone finds their way by in `things`, apart from the things themselves: from
    /// far away the names of projects, and otherwise whatever says something.
    fn marks(self, things: &[Rect], clear: Size) -> Vec<Rect> {
        let zoom = self.world.view.goal().zoom;
        let share = |thing: &Rect| (thing.w * zoom / clear.w).max(thing.h * zoom / clear.h);
        match things.iter().map(share).reduce(f64::max) {
            // All of one stays, and its name with it.
            Some(largest) if !self.is_near() && largest <= 1.0 / 3.0 => Vec::new(),
            // With its name in the window, all of one can be seen.
            Some(largest) if !self.is_near() && largest <= 1.0 => self.names(),
            _ => self.sees(),
        }
    }

    fn names(self) -> Vec<Rect> {
        let sky = self.sky.get_value();
        let names = sky.query_selector_all(".w-far .project-name");
        let (Ok(names), Ok(range)) = (names, document().create_range()) else {
            return Vec::new();
        };
        let in_world = self.in_world();
        let written = |at: u32| {
            range.select_node_contents(&names.item(at)?).ok()?;
            Some(in_world(rect(&range.get_bounding_client_rect())))
        };
        (0..names.length())
            .filter_map(written)
            .filter(|name| name.w > 0.0)
            .collect()
    }

    /// Where something on the screen is in the world.
    fn in_world(self) -> impl Fn(Rect) -> Rect {
        let bounds = rect(&self.sky.get_value().get_bounding_client_rect());
        let (shown, screen) = (self.world.view.shown(), self.world.view.screen());
        move |on_screen| {
            let corner = Point {
                x: on_screen.x - bounds.x,
                y: on_screen.y - bounds.y,
            };
            let Point { x, y } = shown.to_world(corner, screen);
            Rect::new(x, y, on_screen.w / shown.zoom, on_screen.h / shown.zoom)
        }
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
        let scene = sky.query_selector(if near { ".w-near" } else { ".w-far" });
        let (Ok(Some(scene)), Ok(range)) = (scene, document().create_range()) else {
            return Vec::new();
        };
        let mut look = Look {
            range,
            how: Object::new(),
            left: MOST_ASKED,
            lines: Vec::new(),
            pictures: Vec::new(),
        };
        for part in ["opacityProperty", "visibilityProperty"] {
            let _ = Reflect::set(&look.how, &part.into(), &true.into());
        }
        look.through(ANYWHERE, &scene);
        let in_world = self.in_world();
        // The sheet has its proper size from far away, and a project from close by.
        let proper = if near { 1.0 } else { FAR };
        let counts = |least: Size| {
            move |part: &Rect| part.w * proper >= least.w && part.h * proper >= least.h
        };
        let lines = look.lines.into_iter().map(&in_world);
        let pictures = look.pictures.into_iter().map(&in_world);
        lines
            .filter(counts(LINE))
            .chain(pictures.filter(counts(PICTURE)))
            .collect()
    }
}

/// The part of the window where something that can be read is found.
fn inside(pointer: Point, screen: Size) -> Rect {
    let along = |at: f64, length: f64, beside: f64| {
        let first = (at - beside).max(beside).min(length * REACHES);
        let last = (at + beside).min(length - beside);
        (first, last.max(length * (1.0 - REACHES)))
    };
    let (left, right) = along(pointer.x, screen.w, BESIDE.w);
    let (top, bottom) = along(pointer.y, screen.h, BESIDE.h);
    Rect::new(left, top, right - left, bottom - top)
}

fn rect(of: &DomRect) -> Rect {
    Rect::new(of.x(), of.y(), of.width(), of.height())
}

/// Looks for every line of text and every picture that can be seen.
struct Look {
    range: Range,
    /// What it takes to be seen.
    how: Object,
    /// How many more parts of the page it asks about, so a hand never waits for it.
    left: u32,
    lines: Vec<Rect>,
    pictures: Vec<Rect>,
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
        let is_seen = || {
            text.parent_element()
                .is_some_and(|around| self.is_seen(&around))
        };
        if !says || !is_seen() || self.range.select_node_contents(text).is_err() {
            return;
        }
        let Some(lines) = self.range.get_client_rects() else {
            return;
        };
        let lines = (0..lines.length()).filter_map(|at| lines.item(at));
        let seen = lines.filter_map(|line| opening.shared(&rect(&line)));
        self.lines.extend(seen);
    }

    fn element(&mut self, opening: Rect, element: &Element) {
        let bounds = rect(&element.get_bounding_client_rect());
        let shared = opening.shared(&bounds);
        // One without a size of its own can still have something in it.
        if shared.is_none() && bounds.w >= 1.0 && bounds.h >= 1.0 {
            return;
        }
        if let Some(field) = element.dyn_ref::<HtmlTextAreaElement>() {
            if let Some(opening) = shared.filter(|_| self.is_seen(element)) {
                let lines = written_in(field, bounds).into_iter();
                self.lines
                    .extend(lines.filter_map(|line| opening.shared(&line)));
            }
            return;
        }
        let name = element.tag_name();
        if PICTURES.contains(&name.as_str()) {
            self.pictures
                .extend(shared.filter(|_| self.is_seen(element)));
            return;
        }
        if FIELDS.contains(&name.as_str()) {
            self.lines.extend(shared.filter(|_| self.is_seen(element)));
            return;
        }
        let opening = shared.filter(|_| cuts_off(element)).unwrap_or(opening);
        self.through(opening, element);
    }

    fn is_seen(&self, element: &Element) -> bool {
        let is_pointed = || element.closest(POINTED).is_ok_and(|told| told.is_some());
        let checked = element.unchecked_ref::<Checked>();
        checked.check_visibility(&self.how) && !is_pointed()
    }
}

/// One line somebody has written: the row it begins in, how many rows it takes, how many
/// letters in it begins and how many it has.
#[derive(Debug, PartialEq)]
struct Written {
    row: usize,
    rows: usize,
    from: usize,
    letters: usize,
}

/// The lines in a text with something in them. A line longer than `across` goes on in the
/// next row.
fn written(text: &str, across: Option<usize>) -> Vec<Written> {
    let mut row = 0;
    let lines = text.lines().filter_map(|line| {
        let from = line.chars().take_while(|sign| sign.is_whitespace()).count();
        let letters = line.trim().chars().count();
        let rows = across.map_or(1, |across| (from + letters).div_ceil(across.max(1)).max(1));
        let begins = row;
        row += rows;
        (letters > 0).then_some(Written {
            row: begins,
            rows,
            from: if rows > 1 { 0 } else { from },
            letters: across.map_or(letters, |across| letters.min(across)),
        })
    });
    lines.collect()
}

/// Where the lines in a field are. The page only says where the field is, and that can be
/// much larger than what is written in it.
fn written_in(field: &HtmlTextAreaElement, bounds: Rect) -> Vec<Rect> {
    let style = window().get_computed_style(field).ok().flatten();
    let size = |name: &str| {
        let style = style.as_ref()?;
        let value = style.get_property_value(name).ok()?;
        value.strip_suffix("px")?.parse::<f64>().ok()
    };
    let (above, before) = (size("padding-top"), size("padding-left"));
    let (Some(above), Some(before), Some(letter)) = (above, before, size("font-size")) else {
        return vec![bounds];
    };
    let (high, letter) = (size("line-height").unwrap_or(letter * 1.2), letter * LETTER);
    let drawn = bounds.w / f64::from(field.offset_width().max(1));
    let room = f64::from(field.client_width()) - 2.0 * before;
    let across = (field.wrap() != "off").then_some((room / letter).max(1.0) as usize);
    let text = match field.value() {
        text if text.is_empty() => field.placeholder(),
        text => text,
    };
    let (gone, past) = (
        f64::from(field.scroll_top()),
        f64::from(field.scroll_left()),
    );
    let rect = |line: Written| {
        let x = before + line.from as f64 * letter - past;
        let y = above + line.row as f64 * high - gone;
        let (w, h) = (line.letters as f64 * letter, line.rows as f64 * high);
        Rect::new(
            bounds.x + x * drawn,
            bounds.y + y * drawn,
            w * drawn,
            h * drawn,
        )
    };
    written(&text, across).into_iter().map(rect).collect()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_says_something_only_where_somebody_has_written() {
        let line = |row, rows, from, letters| Written {
            row,
            rows,
            from,
            letters,
        };
        let code = "import json\n\n\n    digest: str\n  \n";
        assert_eq!(written(code, None), [line(0, 1, 0, 11), line(3, 1, 4, 11)]);
        let note = "A first line that is too long.\n\nThe next.";
        assert_eq!(
            written(note, Some(12)),
            [line(0, 3, 0, 12), line(4, 1, 0, 9)]
        );
        assert_eq!(written("  \n\n", Some(12)), []);
        assert_eq!(written("", None), []);
    }
}

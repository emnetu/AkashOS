//! Everything from far away: one sheet with every project on it.
//!
//! The browser lays it out like a page, in screen pixels, so what needs someone gets as much
//! room as it takes. It lies in the world and has its proper size from `FAR` away.
//!
//! The projects themselves don't stand where their cards are. So the sheet is always laid
//! down with one card on its own project: the one somebody leaves, or the one they go to.
//! That way a flight ends on the card of the project it came from, and a hand that zooms
//! into a card arrives in what the card is about.

mod activity;
mod rows;
mod share;
mod sheet;
mod tile;

use akash_space::{Camera, Direction, Point, Rect, toward};
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlElement};

pub use rows::Rows;
pub use sheet::Everything;

use super::{
    camera::Corner,
    layout::{self, FAR, GAP},
    state::{Key, Place, World},
};

#[derive(Clone, Copy)]
pub struct Sheet {
    node: StoredValue<Option<HtmlElement>, LocalStorage>,
    /// Its top left corner in the world.
    corner: StoredValue<Point>,
    /// The project whose card lies where the project stands.
    held: StoredValue<Option<Key>>,
    /// Remember which surface the pointer entered so reversing the zoom uses the same bounds.
    from_preview: StoredValue<Option<Key>>,
    left: StoredValue<Left>,
    pub rows: RwSignal<Rows>,
}

/// Where the window begins on the sheet, in its own pixels.
#[derive(Clone, Copy, Default)]
struct Left {
    at: Point,
    /// A hand moved it there. Otherwise it fills the window from side to side.
    by_hand: bool,
}

impl Sheet {
    pub fn new() -> Self {
        Self {
            node: StoredValue::new_local(None),
            corner: StoredValue::new(Point::default()),
            held: StoredValue::new(None),
            from_preview: StoredValue::new(None),
            left: StoredValue::new(Left::default()),
            rows: RwSignal::new(Rows::default()),
        }
    }

    pub fn carry(self, node: HtmlElement) {
        self.node.set_value(Some(node));
        self.draw();
    }

    fn draw(self) {
        let Point { x, y } = self.corner.get_value();
        self.node.with_value(|node| {
            if let Some(node) = node {
                let transform = format!("translate({x}px,{y}px) scale({})", 1.0 / FAR);
                let _ = node.style().set_property("transform", &transform);
            }
        });
    }

    /// Where every card lies on the sheet, in the order one reads them. This asks the page,
    /// so it is for the moment when a hand or a key has to know.
    pub fn cards(self) -> Vec<(Key, Rect)> {
        let Some(node) = self.node.get_value() else {
            return Vec::new();
        };
        let Ok(cards) = node.query_selector_all("[id^='card-']") else {
            return Vec::new();
        };
        let lies = lies_on(&node);
        (0..cards.length())
            .filter_map(|at| {
                let card: Element = cards.item(at)?.dyn_into().ok()?;
                let key = card.id().strip_prefix("card-")?.parse().ok()?;
                let rect = lies(&card);
                (rect.w > 0.0).then_some((key, rect))
            })
            .collect()
    }

    /// Where the name on a card ends, with the line below it.
    fn named(self, card: Key) -> Option<f64> {
        let node = self.node.get_value()?;
        let name = format!("#card-{card} .w-way-in");
        let name = node.query_selector(&name).ok().flatten()?;
        Some(lies_on(&node)(&name).bottom())
    }

    /// The sides of a card and those of what stands in its project, across and down. The
    /// name on the card is the name there, and what is below it is what is below it there.
    fn sides(self, world: World, place: Place, card: Rect) -> ((Side, Side), (Side, Side)) {
        let (there, head) = (world.contents(place), world.heading(place));
        let named = self
            .named(place.key)
            .unwrap_or(card.bottom())
            .clamp(card.y, card.bottom());
        let across = |rect: Rect| [rect.x, rect.x, rect.right()];
        // A card with only a name says nothing about what is below it.
        let is_more = card.bottom() - named > GAP;
        let down = |rect: Rect, named: f64| {
            let end = if is_more { rect.bottom() } else { named };
            [rect.y, named, end]
        };
        let on_card = if is_more { named } else { card.bottom() };
        (
            (across(card), down(card, on_card)),
            (across(there), down(there, head.bottom())),
        )
    }

    pub fn first(self) -> Option<Key> {
        self.cards().first().map(|(key, _)| *key)
    }

    /// The card one step away from this one.
    pub fn beside(self, from: Key, direction: Direction) -> Option<Key> {
        let cards = self.cards();
        let Some((_, from)) = cards.iter().find(|(key, _)| *key == from) else {
            return self.first();
        };
        let middle = from.center();
        let rects: Vec<Rect> = cards.iter().map(|(_, rect)| *rect).collect();
        toward(middle, direction, &rects).map(|at| cards[at].0)
    }

    /// Where the middle of a card is in the window.
    pub fn on_screen(self, world: World, card: Key) -> Option<Point> {
        let (_, card) = self.cards().into_iter().find(|(key, _)| *key == card)?;
        let Point { x, y } = card.center();
        let corner = self.corner.get_value();
        let at = Point {
            x: corner.x + x / FAR,
            y: corner.y + y / FAR,
        };
        Some(world.view.camera().to_screen(at, world.view.screen()))
    }

    /// Lays the sheet so that the card of a place is where the place stands.
    pub fn hold(self, world: World, place: Place) {
        self.from_preview.set_value(None);
        let card = self.cards().into_iter().find(|(key, _)| *key == place.key);
        let on_sheet = match card {
            Some((_, card)) => Point {
                x: card.x,
                y: card.y,
            },
            // The desk has no card as long as it is empty.
            None => {
                let margin = world.room.get_untracked().margin();
                Point {
                    x: margin.w,
                    y: self.left.get_value().at.y + margin.h,
                }
            }
        };
        let stands = layout::corner(place.spot.get_untracked());
        self.lay(world, place.key, on_sheet, stands);
    }

    /// A hand is about to go closer. What it points at is the project it arrives in, and
    /// what it points at there is the same spot of it.
    pub fn reach(self, world: World, pointer: Point) {
        let Some((place, card, at)) = self.pointed(world, pointer) else {
            return;
        };
        let preview = self
            .preview()
            .filter(|(_, rect)| *rect == card)
            .map(|(key, _)| key);
        self.from_preview.set_value(preview);
        let (on_card, there) = self.sides(world, place, card);
        let in_world = Point {
            x: same_spot(at.x, on_card.0, there.0, 1.0 / FAR),
            y: same_spot(at.y, on_card.1, there.1, 1.0 / FAR),
        };
        self.lay(world, place.key, at, in_world);
    }

    /// The repository pane sits outside the index row's box.
    fn preview(self) -> Option<(Key, Rect)> {
        let node = self.node.get_value()?;
        let row = node.query_selector(".w-card[data-preview]").ok()??;
        let pane = row.query_selector(".w-nearby").ok()??;
        let heading = pane.query_selector(".w-preview").ok()??;
        if heading.get_bounding_client_rect().width() == 0.0 {
            return None;
        }
        let key = row.id().strip_prefix("card-")?.parse().ok()?;
        Some((key, lies_on(&node)(&pane)))
    }

    /// The project whose card is under the pointer or closest to it, the card, and the spot
    /// on the sheet.
    pub fn pointed(self, world: World, pointer: Point) -> Option<(Place, Rect, Point)> {
        let at = world.view.camera().to_world(pointer, world.view.screen());
        let corner = self.corner.get_value();
        let at = Point {
            x: (at.x - corner.x) * FAR,
            y: (at.y - corner.y) * FAR,
        };
        let from = |card: &Rect| {
            let across = (card.x - at.x).max(at.x - card.right()).max(0.0);
            let down = (card.y - at.y).max(at.y - card.bottom()).max(0.0);
            across.hypot(down)
        };
        if let Some((key, pane)) = self.preview().filter(|(_, pane)| from(pane) == 0.0) {
            return Some((world.place(key)?, pane, at));
        }
        let cards = self.cards().into_iter();
        let (key, card) = cards.min_by(|(_, a), (_, b)| from(a).total_cmp(&from(b)))?;
        Some((world.place(key)?, card, at))
    }

    /// A hand has stepped back out of a project. Its card lies around the spot the hand
    /// points at, as the project did.
    pub fn leave(self, world: World, place: Place, pointer: Point) {
        let card = self.cards().into_iter().find(|(key, _)| *key == place.key);
        let preview = self
            .preview()
            .filter(|(key, _)| *key == place.key && self.from_preview.get_value() == Some(*key));
        let Some((_, card)) = preview.or(card) else {
            return self.hold(world, place);
        };
        let (on_card, there) = self.sides(world, place, card);
        let at = world.view.camera().to_world(pointer, world.view.screen());
        let on_sheet = Point {
            x: same_spot(at.x, there.0, on_card.0, FAR),
            y: same_spot(at.y, there.1, on_card.1, FAR),
        };
        self.lay(world, place.key, on_sheet, at);
    }

    /// Lays one point of the sheet on one of the world. When the sheet is what one sees, the
    /// view goes along, so nothing moves in front of anybody.
    fn lay(self, world: World, held: Key, on_sheet: Point, in_world: Point) {
        // Whole pixels, so its text stays sharp.
        let whole = |at: f64| (at * FAR).round() / FAR;
        let to = Point {
            x: whole(in_world.x - on_sheet.x / FAR),
            y: whole(in_world.y - on_sheet.y / FAR),
        };
        let was = self.corner.get_value();
        self.held.set_value(Some(held));
        if to == was {
            return;
        }
        self.corner.set_value(to);
        self.draw();
        if !world.near.get_untracked() {
            world.view.shift(Point {
                x: to.x - was.x,
                y: to.y - was.y,
            });
        }
    }

    /// The project somebody who goes closer now arrives in.
    pub fn held(self, world: World) -> Option<Place> {
        world.place(self.held.get_value()?)
    }

    /// Where every card lies in the world now.
    pub fn stands(self) -> Vec<Rect> {
        let Point { x, y } = self.corner.get_value();
        let in_world = |card: Rect| {
            let (w, h) = (card.w / FAR, card.h / FAR);
            Rect::new(x + card.x / FAR, y + card.y / FAR, w, h)
        };
        let cards = self.cards().into_iter();
        cards.map(|(_, card)| in_world(card)).collect()
    }

    /// The view of everything, as it was left. A card that is out of sight there comes in
    /// with as little movement as that takes.
    pub fn view(self, world: World, show: Option<Key>) -> Camera {
        let sky = world.view.screen();
        let cards = self.cards();
        let least = (sky.h * 0.1).min(80.0);
        let end = cards.iter().map(|(_, card)| card.bottom());
        let most = (end.fold(0.0, f64::max) + least - sky.h).max(0.0);
        let mut left = self.left.get_value();
        if !left.by_hand {
            left.at.x = 0.0;
        }
        if let Some((_, card)) = cards.iter().find(|(key, _)| Some(*key) == show) {
            if card.x < left.at.x || card.right() > left.at.x + sky.w {
                left.at.x = 0.0;
            }
            let (low, high) = (card.bottom() + GAP - sky.h, card.y - GAP);
            left.at.y = left.at.y.max(low.min(most)).min(high.max(0.0));
        }
        if !left.by_hand {
            left.at.y = left.at.y.clamp(0.0, most).round();
        }
        self.left.set_value(left);
        let corner = self.corner.get_value();
        let at = Point {
            x: corner.x + left.at.x / FAR,
            y: corner.y + left.at.y / FAR,
        };
        Corner { at, zoom: FAR }.camera(sky)
    }

    /// A hand has moved it, and that is where it is found again.
    pub fn left_by_hand(self, world: World) {
        let camera = world.view.camera();
        if camera.zoom != FAR {
            return;
        }
        let eye = camera.eye(world.view.screen());
        let corner = self.corner.get_value();
        self.left.set_value(Left {
            at: Point {
                x: (eye.x - corner.x) * FAR,
                y: (eye.y - corner.y) * FAR,
            },
            by_hand: true,
        });
    }

    /// The next time it is seen from its top.
    pub fn begin(self) {
        self.left.set_value(Left::default());
    }

    /// It fills the window again the next time, wherever a hand has moved it.
    pub fn align(self) {
        self.left.update_value(|left| left.by_hand = false);
    }
}

/// Where one side begins, where the name on it ends, and where all of it ends.
type Side = [f64; 3];

/// Tells where a part of the sheet lies on it, in its own pixels.
fn lies_on(sheet: &HtmlElement) -> impl Fn(&Element) -> Rect + use<> {
    let all = sheet.get_bounding_client_rect();
    let drawn = all.width() / f64::from(sheet.offset_width().max(1));
    move |part| {
        let part = part.get_bounding_client_rect();
        Rect::new(
            (part.x() - all.x()) / drawn,
            (part.y() - all.y()) / drawn,
            part.width() / drawn,
            part.height() / drawn,
        )
    }
}

/// The spot on one side that is as far along another one. Beyond its ends the distance
/// counts instead, which is `scale` times as much on the other.
fn same_spot(at: f64, on: Side, other: Side, scale: f64) -> f64 {
    let along = |from: usize| {
        let share = (at - on[from]) / (on[from + 1] - on[from]).max(1.0);
        share.clamp(0.0, 1.0) * (other[from + 1] - other[from])
    };
    let beyond = at - at.clamp(on[0], on[2].max(on[0]));
    other[0] + along(0) + along(1) + beyond * scale
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spot_on_a_card_and_in_its_project_are_the_same_both_ways() {
        let (card, project) = ([40.0, 120.0, 340.0], [900.0, 1060.0, 1900.0]);
        for at in [-200.0, 40.0, 41.5, 119.0, 190.0, 340.0, 700.0] {
            let there = same_spot(at, card, project, 4.0);
            assert!((same_spot(there, project, card, 0.25) - at).abs() < 1e-9);
        }
        assert_eq!(same_spot(80.0, card, project, 4.0), 980.0, "on the name");
        assert_eq!(same_spot(230.0, card, project, 4.0), 1480.0, "below it");
        assert_eq!(same_spot(350.0, card, project, 4.0), 1940.0, "past it");
        let (card, project) = ([40.0, 120.0, 120.0], [900.0, 1060.0, 1060.0]);
        assert_eq!(same_spot(130.0, card, project, 4.0), 1100.0, "only a name");
    }
}

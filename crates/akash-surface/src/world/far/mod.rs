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
use web_sys::HtmlElement;

pub use rows::Rows;
pub use sheet::Everything;

use super::{
    camera::Corner,
    focus::Why,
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
    /// How far down one looks where the sheet is taller than the window, in its own pixels.
    down: StoredValue<f64>,
    pub rows: RwSignal<Rows>,
}

impl Sheet {
    pub fn new() -> Self {
        Self {
            node: StoredValue::new_local(None),
            corner: StoredValue::new(Point::default()),
            held: StoredValue::new(None),
            down: StoredValue::new(0.0),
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
        let sheet = node.get_bounding_client_rect();
        let drawn = sheet.width() / f64::from(node.offset_width().max(1));
        (0..cards.length())
            .filter_map(|at| {
                let card: HtmlElement = cards.item(at)?.dyn_into().ok()?;
                let key = card.id().strip_prefix("card-")?.parse().ok()?;
                let rect = card.get_bounding_client_rect();
                let rect = Rect::new(
                    (rect.x() - sheet.x()) / drawn,
                    (rect.y() - sheet.y()) / drawn,
                    rect.width() / drawn,
                    rect.height() / drawn,
                );
                (rect.w > 0.0).then_some((key, rect))
            })
            .collect()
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
        let card = self.cards().into_iter().find(|(key, _)| *key == place.key);
        let on_sheet = match card {
            Some((_, card)) => Point {
                x: card.x,
                y: card.y,
            },
            // The desk has no card as long as it is empty.
            None => {
                let (sky, frame) = (world.view.screen(), world.frame(place));
                Point {
                    x: (sky.w - frame.w * FAR) / 2.0,
                    y: self.down.get_value() + (sky.h - frame.h * FAR) / 2.0,
                }
            }
        };
        let stands = layout::corner(place.spot.get_untracked());
        self.lay(world, place.key, on_sheet, stands);
    }

    /// A hand is about to go closer. What it points at is the project it arrives in, and
    /// what it points at there is the same spot of it.
    pub fn reach(self, world: World, pointer: Point) {
        let camera = world.view.camera();
        let was = self.corner.get_value();
        let at = camera.to_world(pointer, world.view.screen());
        let at = Point {
            x: (at.x - was.x) * FAR,
            y: (at.y - was.y) * FAR,
        };
        let from = |card: &Rect| {
            let across = (card.x - at.x).max(at.x - card.x - card.w).max(0.0);
            let down = (card.y - at.y).max(at.y - card.y - card.h).max(0.0);
            across.hypot(down)
        };
        let Some((key, card)) = self
            .cards()
            .into_iter()
            .min_by(|(_, a), (_, b)| from(a).total_cmp(&from(b)))
        else {
            return;
        };
        let Some(place) = world.place(key) else {
            return;
        };
        let stands = world.frame(place);
        let share = |at: f64, from: f64, size: f64| ((at - from) / size).clamp(0.0, 1.0);
        let in_world = Point {
            x: stands.x + share(at.x, card.x, card.w) * stands.w,
            y: stands.y + share(at.y, card.y, card.h) * stands.h,
        };
        self.lay(world, key, at, in_world);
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

    /// The view of everything. Where the sheet is taller than the window, it goes down or up
    /// just enough to have this card in sight.
    pub fn view(self, world: World, show: Option<Key>) -> Camera {
        let sky = world.view.screen();
        let cards = self.cards();
        let least = (sky.h * 0.1).min(80.0);
        let end = cards.iter().map(|(_, card)| card.y + card.h);
        let most = (end.fold(0.0, f64::max) + least - sky.h).max(0.0);
        let mut down = self.down.get_value();
        if let Some((_, card)) = cards.iter().find(|(key, _)| Some(*key) == show) {
            down = down.max(card.y + card.h + GAP - sky.h).min(card.y - GAP);
        }
        let down = down.clamp(0.0, most).round();
        self.down.set_value(down);
        let corner = self.corner.get_value();
        let at = Point {
            y: corner.y + down / FAR,
            ..corner
        };
        Corner { at, zoom: FAR }.camera(sky)
    }

    /// Whether there is more of the sheet than the window shows.
    pub fn is_long(self, world: World) -> bool {
        let sky = world.view.screen();
        let end = self.cards().into_iter().map(|(_, card)| card.y + card.h);
        end.fold(0.0, f64::max) > sky.h
    }

    /// Goes down the sheet like down a page.
    pub fn turn(self, world: World, by: f64) {
        self.down.update_value(|down| *down += by);
        let to = self.view(world, None);
        world.view.nudge(|_| to);
    }

    /// A hand has let go. One that was going closer goes on into the project it pointed at,
    /// and otherwise everything is in view again.
    pub fn let_go(self, world: World, closer: bool) {
        let goal = world.view.goal();
        if closer
            && goal.zoom > FAR * 1.1
            && let Some(place) = self.held(world)
        {
            if !world.trail.back_into(world, Why::Around, place.key) {
                world.go(place);
            }
            return;
        }
        let top = Corner::of(goal, world.view.screen()).at.y;
        self.down.set_value((top - self.corner.get_value().y) * FAR);
        world.view.fly(self.view(world, None));
    }
}

//! Everything the world knows, in one handle that fits into any handler.
//!
//! This is what the areas build on. [`World::open`] stands something new beside what it is
//! about, [`World::close`] takes it away, and [`World::run`] carries out a deed. Each of
//! them brings the person back to where they were, so an area never has to think about it.

use std::cmp::Reverse;

use akash_proto::{Pace, PlaceId, ProjectId, SampleDay, Standing};
use akash_space::{Camera, Direction, Point, Rect, Size, Slot, Table, Wanted, clear_spot, toward};
use leptos::prelude::*;

use super::{
    answers::Answers,
    areas::{self, Body},
    ask::Asking,
    camera::{Corner, View},
    deeds::Said,
    far::Sheet,
    flag::Flag,
    focus::{self, Field, Trail, Why},
    layout::{self, ASIDE, COLUMN_GAP, GAP, NEAR, READING, Room, Takes},
    slices::Slices,
    stream::Stream,
};
use crate::shell::Shell;

pub type Key = u32;

/// No project can have this id: the service makes theirs from a folder.
const DESK: &str = "desk";
/// A flight and a moment to look. Until then nobody has begun to work in a place, unless
/// they have gone into something there.
const COMING_MS: f64 = 900.0;
/// How long it takes at most until the browser has said how high a heading is.
const MEASURING_MS: f64 = 300.0;

/// Where someone is: nowhere in particular, in a place, or at one thing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct At {
    pub place: Option<Key>,
    pub thing: Option<Key>,
}

#[derive(Clone, Copy)]
pub struct World {
    pub shell: Shell,
    pub view: View,
    /// What one sees from far away.
    pub far: Sheet,
    pub trail: Trail,
    pub asking: Asking,
    pub flag: Flag,
    pub stream: Stream,
    pub slices: Slices,
    pub answers: Answers,
    /// The window everything is laid out for.
    pub room: RwSignal<Room>,
    pub places: RwSignal<Vec<Place>>,
    /// What was opened beside the work: answers, settings, files. The oldest first.
    pub loose: RwSignal<Vec<Thing>>,
    pub at: RwSignal<At>,
    /// Places show their contents, rather than their short forms.
    pub near: RwSignal<bool>,
    /// The focus belongs into the places, rather than onto their short forms. This changes
    /// when a flight starts, long before what is drawn does.
    pub inside: Memo<bool>,
    /// The places whose contents have been drawn. They stay, so nothing in them is lost.
    pub drawn: RwSignal<Vec<Place>>,
    /// What was just done, and the way back.
    pub said: RwSignal<Option<Said>>,
    /// The caret is in a terminal, where keys belong to the program.
    pub in_terminal: RwSignal<bool>,
    /// The places are there.
    pub ready: RwSignal<bool>,
    /// The static #next/fixture has its own places and things.
    pub sample: bool,
    /// A dedicated sample day still uses the service's projects, needs and stream.
    pub sample_day: RwSignal<Option<SampleDay>>,
    owner: StoredValue<Owner>,
    keys: StoredValue<Key>,
}

/// A project, or the desk, where answers stand that belong to no project.
#[derive(Clone, Copy)]
pub struct Place {
    pub key: Key,
    pub id: StoredValue<PlaceId>,
    pub name: RwSignal<String>,
    /// The folder it lies in, while another place has the same name.
    pub hint: RwSignal<Option<String>>,
    pub project: RwSignal<Option<ProjectId>>,
    pub standing: RwSignal<Standing>,
    /// The middle of its ground.
    pub spot: RwSignal<Point>,
    pub things: RwSignal<Vec<Thing>>,
    /// What its heading and its questions take, as they are now.
    pub takes: RwSignal<Takes>,
    /// What its things stand around. It follows when nobody is here whose work would move.
    pub table: RwSignal<Table>,
    /// The things that share what is seen at once, in the order of their columns. What came
    /// while somebody was working here waits below everything.
    sharing: StoredValue<Vec<Key>>,
    /// The ones that have done their part. They stand small at the foot and take no column.
    resting: StoredValue<Vec<Key>>,
    /// One column can borrow the whole table without changing the order above.
    wide: RwSignal<Option<Key>>,
    /// When it was last drawn, came into sight, or had someone come to it, until they do
    /// something there.
    came: StoredValue<f64>,
    /// When it was last laid out for this window and its letters.
    laid: StoredValue<f64>,
    pub desk: bool,
    pub in_sight: RwSignal<bool>,
    /// What the sample stands here once somebody comes near.
    waiting: StoredValue<Vec<New>, LocalStorage>,
    /// The thing that was used here last.
    pub last: StoredValue<Option<Key>>,
}

/// A place that is to stand in the world.
pub struct NewPlace {
    pub id: PlaceId,
    pub name: String,
    pub hint: Option<String>,
    pub project: Option<ProjectId>,
    pub standing: Standing,
    pub things: Vec<New>,
}

impl PartialEq for Place {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl Place {
    pub fn named(&self, id: &str) -> Option<Thing> {
        self.things.with_untracked(|things| {
            things
                .iter()
                .find(|thing| thing.id.with_value(|own| own == id))
                .copied()
        })
    }

    /// Its name as nobody can mistake it, for where it is only text.
    pub fn called(&self) -> String {
        let name = self.name.get();
        match self.hint.get() {
            Some(hint) => format!("{name} in {hint}"),
            None => name,
        }
    }

    /// The id, the name and the line of everything that stands in it, whether or not anybody
    /// has been near it yet.
    pub fn contents(&self) -> Vec<(String, String, String)> {
        let stands = self.things.with(|things| {
            let told = |thing: &Thing| (thing.id.get_value(), thing.title.get(), thing.line.get());
            things.iter().map(told).collect::<Vec<_>>()
        });
        if !stands.is_empty() {
            return stands;
        }
        self.waiting.with_value(|waiting| {
            let told = |new: &New| (new.id.clone(), new.title.clone(), new.line.clone());
            waiting.iter().map(told).collect()
        })
    }

    /// Where its questions begin, from its top: right below the work, where room was made
    /// for them, or else below everything.
    pub fn foot(&self) -> f64 {
        let table = self.table.get();
        if table.foot > 0.0 || self.takes.get().needs == 0.0 {
            return table.front + GAP;
        }
        let slots: Vec<Slot> = self
            .things
            .with(|things| things.iter().map(|thing| thing.slot.get()).collect());
        table.extent(&slots).h + GAP
    }
}

#[derive(Clone, Copy)]
pub struct Thing {
    pub key: Key,
    /// The same after a restart.
    pub id: StoredValue<String>,
    pub place: Option<Key>,
    pub title: RwSignal<String>,
    /// What it says from far away, in one line.
    pub line: RwSignal<String>,
    pub body: StoredValue<Body, LocalStorage>,
    /// Measured from the corner of its place, or in the world if it is loose.
    pub slot: RwSignal<Slot>,
    /// Stands on its own, outside the table of a place.
    pub loose: bool,
    /// How wide its contents want to be, which can change with what they show.
    across: RwSignal<f64>,
    /// It has become something else and finds its place again.
    anew: StoredValue<bool>,
    /// How tall its contents are, also where only a part of them is in sight.
    tall: StoredValue<f64>,
    /// The last thing somebody opened or came back to has the highest.
    opened: StoredValue<Key>,
    pub about: Option<Key>,
    /// An answer that somebody keeps. `Esc` leads out of it and leaves it.
    pub kept: RwSignal<bool>,
    /// It is close enough to show its contents.
    pub near: RwSignal<bool>,
    /// Its contents have been made. They are kept, whether or not they show.
    pub filled: RwSignal<bool>,
    /// A loose thing is measured before it gets its spot.
    pub placed: RwSignal<bool>,
    /// Where the caret was when someone left.
    pub last: StoredValue<Option<Field>, LocalStorage>,
}

impl PartialEq for Thing {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

impl Thing {
    /// How large its contents want to be. A height of 0 means as tall as they turn out.
    pub fn size(&self) -> Size {
        Size {
            w: self.across.get_untracked(),
            ..self.body.with_value(Body::size)
        }
    }

    /// Narrow enough to stand beside the work, which gives way to it as long as it is open.
    pub fn is_narrow(&self) -> bool {
        self.loose && self.across.get_untracked() <= ASIDE
    }

    fn stands_aside(&self) -> bool {
        self.is_narrow() && self.placed.get_untracked() && !self.kept.get_untracked()
    }
}

/// Something that is to stand somewhere.
#[derive(Clone)]
pub struct New {
    pub id: String,
    pub title: String,
    pub line: String,
    pub body: Body,
}

impl World {
    pub fn new(shell: Shell, sample: bool) -> Self {
        let view = View::new(shell.motion.calm);
        Self {
            shell,
            view,
            far: Sheet::new(),
            inside: Memo::new(move |_| view.ahead.get().zoom > NEAR),
            trail: Trail::new(),
            asking: Asking::new(),
            flag: Flag::new(),
            stream: Stream::new(),
            slices: Slices::new(),
            answers: Answers::new(),
            room: RwSignal::new(Room {
                sky: view.screen(),
                code_size: 15.0,
            }),
            places: RwSignal::new(Vec::new()),
            loose: RwSignal::new(Vec::new()),
            at: RwSignal::new(At::default()),
            near: RwSignal::new(false),
            drawn: RwSignal::new(Vec::new()),
            said: RwSignal::new(None),
            in_terminal: RwSignal::new(false),
            ready: RwSignal::new(false),
            sample,
            sample_day: RwSignal::new(None),
            owner: StoredValue::new(Owner::current().expect("the world is made by its root")),
            keys: StoredValue::new(0),
        }
    }

    pub fn expect() -> Self {
        expect_context()
    }

    /// Runs `f` so that the signals it makes live as long as the window, whichever
    /// component asked for them.
    pub fn lasting<T>(&self, f: impl FnOnce() -> T) -> T {
        self.owner.with_value(|owner| owner.with(f))
    }

    pub fn key(&self) -> Key {
        self.keys
            .try_update_value(|key| {
                *key += 1;
                *key
            })
            .unwrap_or_default()
    }

    pub fn place(&self, key: Key) -> Option<Place> {
        self.places
            .with_untracked(|places| places.iter().find(|place| place.key == key).copied())
    }

    /// Where a project stands, if its folder is open.
    pub fn place_of(&self, project: &ProjectId) -> Option<Place> {
        let is_its = |place: &&Place| {
            place
                .project
                .with_untracked(|own| own.as_ref() == Some(project))
        };
        self.places
            .with_untracked(|places| places.iter().find(is_its).copied())
    }

    /// The place someone is in, or the one an open thing belongs to.
    pub fn here(&self) -> Option<Place> {
        let at = self.at.get_untracked();
        at.place.and_then(|key| self.place(key))
    }

    pub fn desk(&self) -> Option<Place> {
        self.places
            .with_untracked(|places| places.iter().find(|place| place.desk).copied())
    }

    pub fn thing(&self, key: Key) -> Option<Thing> {
        let loose = self
            .loose
            .with_untracked(|loose| loose.iter().find(|thing| thing.key == key).copied());
        loose.or_else(|| {
            self.drawn.with_untracked(|places| {
                places.iter().find_map(|place| {
                    place
                        .things
                        .with_untracked(|things| things.iter().find(|t| t.key == key).copied())
                })
            })
        })
    }

    /// What is seen of a place when you go to it.
    pub fn frame(&self, place: Place) -> Rect {
        let spot = place.spot.get_untracked();
        self.room.with_untracked(|room| room.frame(spot))
    }

    /// The part of it below the heading.
    fn below_heading(&self, place: Place) -> Rect {
        let Rect { x, y, w, h } = self.frame(place);
        let head = place.table.with_untracked(|table| table.head);
        Rect::new(x, y + head, w, h - head)
    }

    /// How wide something new may be where someone is: as the column that is still clear, if
    /// one can read in that, and otherwise as the place.
    pub fn widest(&self) -> f64 {
        let all = self.room.with_untracked(|room| room.size().w);
        let all = all.min(self.sky().w - 2.0 * GAP);
        let Some(place) = self.here() else {
            return all;
        };
        let work = self.below_heading(place);
        let taken = self.taken(|_| true).into_iter();
        let until = taken
            .filter(|rect| rect.touches(&work))
            .map(|rect| rect.right() + COLUMN_GAP)
            .fold(work.x, f64::max);
        let clear = work.right() - until;
        if clear >= READING { clear } else { all }
    }

    /// Where a thing stands in the world.
    pub fn rect(&self, thing: Thing) -> Rect {
        let rect = thing.slot.get_untracked().rect;
        match thing.place.filter(|_| !thing.loose) {
            Some(place) => {
                let corner = self
                    .place(place)
                    .map(|place| layout::corner(place.spot.get_untracked()))
                    .unwrap_or_default();
                Rect::new(rect.x + corner.x, rect.y + corner.y, rect.w, rect.h)
            }
            None => rect,
        }
    }

    pub fn new_place(&self, new: NewPlace, spot: Point) -> Place {
        let key = self.key();
        self.lasting(|| Place {
            key,
            desk: new.id.0 == DESK,
            id: StoredValue::new(new.id),
            name: RwSignal::new(new.name),
            hint: RwSignal::new(new.hint),
            project: RwSignal::new(new.project),
            standing: RwSignal::new(new.standing),
            spot: RwSignal::new(spot),
            things: RwSignal::new(Vec::new()),
            takes: RwSignal::new(Takes::GUESS),
            table: RwSignal::new(self.room.get_untracked().table(Takes::GUESS, 0)),
            sharing: StoredValue::new(Vec::new()),
            resting: StoredValue::new(Vec::new()),
            wide: RwSignal::new(None),
            came: StoredValue::new(f64::NEG_INFINITY),
            laid: StoredValue::new(f64::NEG_INFINITY),
            in_sight: RwSignal::new(false),
            waiting: StoredValue::new_local(new.things),
            last: StoredValue::new(None),
        })
    }

    /// Where answers stand that belong to no project.
    pub fn new_desk(&self, spot: Point) -> Place {
        let new = NewPlace {
            id: PlaceId(DESK.into()),
            name: "Desk".into(),
            hint: None,
            project: None,
            standing: Standing {
                line: String::new(),
                since_ms: None,
                pace: Pace::Quiet,
                needs: Vec::new(),
            },
            things: Vec::new(),
        };
        self.new_place(new, spot)
    }

    fn new_thing(&self, new: New, place: Option<Key>, about: Option<Key>, loose: bool) -> Thing {
        let key = self.key();
        self.lasting(|| Thing {
            key,
            across: RwSignal::new(new.body.size().w),
            anew: StoredValue::new(false),
            opened: StoredValue::new(key),
            tall: StoredValue::new(0.0),
            id: StoredValue::new(new.id),
            place,
            title: RwSignal::new(new.title),
            line: RwSignal::new(new.line),
            body: StoredValue::new_local(new.body),
            slot: RwSignal::new(Slot {
                rect: Rect::default(),
                scale: 1.0,
            }),
            loose,
            about,
            kept: RwSignal::new(false),
            near: RwSignal::new(loose),
            filled: RwSignal::new(loose),
            placed: RwSignal::new(!loose),
            last: StoredValue::new_local(None),
        })
    }

    /// Draws what is in a place, if nobody has been near it yet.
    pub fn draw_place(&self, place: Place) {
        if self.drawn.with_untracked(|drawn| drawn.contains(&place)) {
            return;
        }
        let things = if self.sample {
            place
                .waiting
                .try_update_value(std::mem::take)
                .unwrap_or_default()
        } else {
            self.things_in(place)
        };
        place.came.set_value(now());
        place.laid.set_value(now());
        self.furnish(place, things);
        self.drawn.update(|drawn| drawn.push(place));
    }

    /// What the areas stand in a place.
    pub fn things_in(&self, place: Place) -> Vec<New> {
        self.lasting(|| untrack(|| areas::things_in(*self, place)))
    }

    /// Adds things to a place. What already stands there stays as it is.
    pub fn furnish(&self, place: Place, new: Vec<New>) {
        let more: Vec<Thing> = new
            .into_iter()
            .filter(|new| place.named(&new.id).is_none())
            .map(|new| self.new_thing(new, Some(place.key), None, false))
            .collect();
        let things: Vec<Thing> = place
            .things
            .get_untracked()
            .into_iter()
            .chain(more)
            .collect();
        place.things.set(things);
        self.arrange(place);
    }

    /// Makes room immediately beside the work, without moving the focus.
    pub fn beside(&self, place: Place, new: New) -> Thing {
        self.beside_after(place, new, "")
    }

    /// The same right behind the thing with this id, if it is there. What came by itself
    /// before moves to that column.
    pub fn beside_after(&self, place: Place, new: New, after: &str) -> Thing {
        self.draw_place(place);
        let before = place.named(after);
        if let Some(thing) = place.named(&new.id) {
            place
                .sharing
                .update_value(|sharing| sharing.retain(|key| *key != thing.key));
            self.let_in(place, thing.key, before.map(|thing| thing.key));
            return thing;
        }
        let thing = self.new_thing(new, Some(place.key), None, false);
        let at = place.things.with_untracked(|things| {
            let at = things.iter().position(|thing| Some(*thing) == before);
            at.map_or(1.min(things.len()), |at| at + 1)
        });
        place.things.update(|things| things.insert(at, thing));
        self.let_in(place, thing.key, before.map(|thing| thing.key));
        thing
    }

    /// Somebody wants to see this thing beside the work, or beside another one, so the work
    /// gives it the room that it needs, and so does what has done its part.
    fn let_in(&self, place: Place, thing: Key, after: Option<Key>) {
        if place.sharing.with_value(|sharing| sharing.contains(&thing)) {
            return;
        }
        let mut resting = self.at_rest(place);
        resting.retain(|key| *key != thing);
        place.sharing.update_value(|sharing| {
            sharing.retain(|key| !resting.contains(key));
            let at = sharing.iter().position(|key| Some(*key) == after);
            sharing.insert(at.map_or(1.min(sharing.len()), |at| at + 1), thing);
        });
        place.resting.set_value(resting);
        self.arrange(place);
    }

    /// What has done its part in a place and needs nobody, except where someone is.
    fn at_rest(&self, place: Place) -> Vec<Key> {
        let in_hand = self.at.get_untracked().thing;
        let rests = |thing: &&Thing| {
            let done = |body: &Body| untrack(|| areas::rests(*self, body));
            Some(thing.key) != in_hand && thing.body.with_value(done)
        };
        place
            .things
            .with_untracked(|things| things.iter().filter(rests).map(|t| t.key).collect())
    }

    /// Someone is on their way to a place, and what has changed there gets its room before
    /// they see it.
    pub fn come(&self, place: Place) {
        place.came.set_value(now());
        self.arrange(place);
    }

    /// Someone does something in a place, so nothing there moves any more for what comes.
    pub fn begun(&self, place: Option<Key>) {
        if let Some(place) = place.and_then(|key| self.place(key)) {
            place.came.set_value(f64::NEG_INFINITY);
        }
    }

    /// The letters have another size, so what a place says about itself is about to have
    /// another height. Its things follow at once, also where someone is.
    pub fn measure_again(&self) {
        for place in self.drawn.get_untracked() {
            place.laid.set_value(now());
            self.arrange(place);
        }
    }

    /// A place has come into sight or has left it.
    pub fn see(&self, place: Place, sight: bool) {
        if place.in_sight.get_untracked() != sight {
            place.in_sight.set(sight);
            if sight {
                self.come(place);
            }
        }
    }

    /// The heading of a place or its questions have another height.
    pub fn takes(&self, place: Place, change: impl FnOnce(&mut Takes)) {
        let was = place.takes.get_untracked();
        let mut takes = was;
        change(&mut takes);
        if takes != was {
            let level = self.level().filter(|_| self.is_in(place));
            place.takes.set(takes);
            self.arrange(place);
            if self.trail.is(Why::Needs) && self.is_in(place) {
                self.show(self.needs(place));
            } else if let Some(level) = level {
                self.go_back_to(level);
            }
        }
    }

    /// Makes room for everything a place has. Nobody's work moves for that: what comes
    /// while someone is here stands below everything until they come again.
    fn arrange(&self, place: Place) {
        let nobody = !self.inside.get_untracked() || !place.in_sight.get_untracked();
        let coming = now() - place.came.get_value() < COMING_MS;
        let measuring = now() - place.laid.get_value() < MEASURING_MS;
        let mut table = place.table.get_untracked();
        let bare = table.front < table.head;
        if bare || measuring || (nobody || coming) && !self.trail.leads_to(place.key) {
            self.lay_anew(place);
        } else {
            if table.foot > 0.0 {
                table.foot = table.foot.max(place.takes.get_untracked().needs.ceil());
                place.table.set(table);
            }
            self.let_in_what_fits(place);
        }
        self.lay(place, None);
    }

    /// A new table, for everything that is there now. The columns somebody has made stay in
    /// their order.
    fn lay_anew(&self, place: Place) {
        let resting = self.at_rest(place);
        let mut things: Vec<Key> = place
            .things
            .with_untracked(|things| things.iter().map(|thing| thing.key).collect());
        let (room, takes) = (self.room.get_untracked(), place.takes.get_untracked());
        place.table.set(room.table(takes, things.len()));
        things.retain(|key| !resting.contains(key));
        let was = place.sharing.get_value();
        things.sort_by_key(|key| was.iter().position(|was| was == key).unwrap_or(was.len()));
        place.sharing.set_value(things);
        place.resting.set_value(resting);
    }

    /// What came by itself gets its share as soon as nobody has to give any for it. What has
    /// done its part stands at the foot at once, unless that is where someone is.
    fn let_in_what_fits(&self, place: Place) {
        let table = place.table.get_untracked();
        let frame = self.frame(place);
        let is_free = self.loose.with_untracked(|loose| {
            let stands =
                |thing: &Thing| thing.placed.get_untracked() && self.rect(*thing).touches(&frame);
            !loose.iter().any(stands)
        });
        let things = place.things.get_untracked();
        let mut resting = self.at_rest(place);
        let in_hand = self.at.get_untracked().thing;
        place.sharing.update_value(|sharing| {
            sharing.retain(|key| things.iter().any(|thing| thing.key == *key));
            for thing in things {
                let waits = !sharing.contains(&thing.key) && !resting.contains(&thing.key);
                if waits && is_free && table.has_room(sharing.len()) {
                    sharing.push(thing.key);
                }
            }
            resting.retain(|key| !sharing.contains(key));
            if sharing.len() < 2 || sharing.last().copied() != in_hand {
                place.resting.set_value(resting);
            }
        });
    }

    /// The window has another size, or code in it has. Every place is laid out for that,
    /// also the one where someone is, and what is open there finds its spot once more in
    /// the order it was opened. Where the view goes is up to who calls this.
    pub fn lay_out(&self, room: Room) {
        self.room.set(room);
        let places = self.drawn.get_untracked();
        for place in &places {
            self.lay_anew(*place);
            place.laid.set_value(now());
            self.fill_table(*place);
        }
        let grounds = self.taken(|_| false);
        let is_clear = |thing: &Thing| {
            let rect = self.rect(*thing);
            !grounds.iter().any(|ground| ground.touches(&rect))
        };
        let mut loose = self.loose.get_untracked();
        loose.retain(|thing| !thing.stands_aside());
        let (mut stand, open): (Vec<Thing>, Vec<Thing>) = loose.into_iter().partition(|thing| {
            !thing.placed.get_untracked() || thing.kept.get_untracked() && is_clear(thing)
        });
        for thing in open {
            let taken = self.taken(|other| stand.contains(other));
            let Rect { w, h, .. } = self.rect(thing);
            let eye = thing.place.and_then(|key| self.place(key));
            let eye = eye.map_or(self.goal(), |place| self.own_view(place));
            let rect = self.clear(&taken, Size { w, h }, thing.about, thing.place, eye);
            thing.slot.update(|slot| slot.rect = rect);
            stand.push(thing);
        }
        for place in places {
            self.stand_aside(place);
        }
    }

    /// Stands the things of a place where its table has room for them, and what is open
    /// around them. The view goes along with the one someone is in, so for them it stays
    /// where it is. What was just `opened` comes into view by itself.
    fn lay(&self, place: Place, opened: Option<Thing>) {
        let in_hand = self.at.get_untracked().thing;
        let in_hand = in_hand.and_then(|key| self.thing(key));
        let in_hand = in_hand.filter(|thing| Some(*thing) != opened);
        let was = in_hand.map(|thing| self.rect(thing));
        self.fill_table(place);
        self.make_way(place);
        self.stand_aside(place);
        if let (Some(thing), Some(was)) = (in_hand, was.filter(|was| was.w > 0.0)) {
            let now = self.rect(thing);
            if (now.x, now.y) != (was.x, was.y) {
                self.go_along(now.x - was.x, now.y - was.y);
            }
        }
    }

    pub fn is_wide(&self, thing: Thing) -> bool {
        thing
            .place
            .and_then(|key| self.place(key))
            .is_some_and(|place| place.wide.get() == Some(thing.key))
    }

    /// Give a column the width of its project, or restore the shared columns.
    pub fn set_wide(&self, thing: Thing, wide: bool) {
        let Some(place) = thing.place.and_then(|key| self.place(key)) else {
            return;
        };
        let column = wide.then_some(thing.key);
        if thing.loose || place.wide.get_untracked() == column {
            return;
        }
        place.wide.set(column);
        self.lay(place, Some(thing));
        // The view can stay still while the other columns become small sheets or return.
        place.things.notify();
    }

    fn fill_table(&self, place: Place) {
        let table = place.table.get_untracked();
        let wide = place.wide.get_untracked();
        let (sharing, resting) = (place.sharing.get_value(), place.resting.get_value());
        let turn = |thing: &Thing| sharing.iter().position(|key| *key == thing.key);
        let rests = |thing: &Thing| resting.iter().position(|key| *key == thing.key);
        let mut things = place.things.get_untracked();
        things.sort_by_key(|thing| {
            (
                Some(thing.key) != wide,
                turn(thing).unwrap_or(sharing.len()),
                rests(thing).unwrap_or(resting.len()),
            )
        });
        let mut sizes: Vec<Size> = things.iter().map(Thing::size).collect();
        let share = if things.first().is_some_and(|thing| Some(thing.key) == wide) {
            sizes[0].w = table.width;
            1
        } else {
            things.iter().filter(|thing| turn(thing).is_some()).count()
        };
        let open = self.aside(place).first().copied();
        let open = open.map(|thing| self.size_beside(place, thing));
        let rest = things.iter().filter(|thing| rests(thing).is_some());
        let slots = table.arrange_all(&sizes, share, rest.count(), open);
        for (thing, slot) in things.into_iter().zip(slots) {
            if thing.slot.get_untracked() != slot {
                thing.slot.set(slot);
            }
        }
    }

    /// What is open beside the work of a place, the last one that was opened first.
    fn aside(&self, place: Place) -> Vec<Thing> {
        let mut aside = self.loose.get_untracked();
        aside.retain(|thing| thing.place == Some(place.key) && thing.stands_aside());
        aside.sort_by_key(|thing| Reverse(thing.opened.get_value()));
        aside
    }

    /// Stands what is open beside the work, the last one that was opened at the top.
    fn stand_aside(&self, place: Place) {
        let aside = self.aside(place);
        let eye = self.own_view(place);
        for (at, thing) in aside.iter().enumerate() {
            let taken = self.taken(|other| !aside[at..].contains(other));
            let size = self.size_beside(place, *thing);
            let rect = self.clear(&taken, size, thing.about, thing.place, eye);
            if rect != self.rect(*thing) {
                thing.slot.update(|slot| slot.rect = rect);
            }
        }
    }

    /// How large something stands beside the work: no taller than the work, so what is left
    /// of it scrolls.
    fn size_beside(&self, place: Place, thing: Thing) -> Size {
        let Table { head, front, .. } = place.table.get_untracked();
        let low = if front > head {
            front
        } else {
            self.frame(place).h
        };
        Size {
            w: thing.size().w.min(ASIDE),
            h: thing.tall.get_value().min(low - head),
        }
    }

    fn go_along(&self, x: f64, y: f64) {
        let goal = self.view.goal();
        let to = Camera {
            x: goal.x + x,
            y: goal.y + y,
            ..goal
        };
        if self.view.is_flying() {
            self.view.fly(to);
        } else {
            self.view.jump(to);
        }
    }

    /// What was opened in a place before its things came gives way to them.
    fn make_way(&self, place: Place) {
        let covers = self.covers(place);
        for thing in self.loose.get_untracked() {
            let was = self.rect(thing);
            let is_clear = !covers.iter().any(|rect| rect.touches(&was));
            if is_clear || !thing.placed.get_untracked() || thing.stands_aside() {
                continue;
            }
            let taken = self.taken(|other| *other != thing && !other.stands_aside());
            let size = Size { w: was.w, h: was.h };
            let eye = self.vantage(thing.place);
            let rect = self.clear(&taken, size, thing.about, thing.place, eye);
            thing.slot.update(|slot| slot.rect = rect);
        }
    }

    // Going somewhere on purpose.

    pub fn everything(&self) {
        focus::remember(*self);
        let last = self
            .at
            .get_untracked()
            .place
            .or_else(|| focus::on_card(*self));
        // Whoever asks for everything on the sheet itself wants to see it from the top.
        if !self.near.get_untracked() {
            self.far.begin();
        }
        self.travel_out(last);
        self.at.set(At {
            place: last,
            thing: None,
        });
        focus::to_card(*self, last);
    }

    /// Flies to a view of where someone is now. From far away, that begins on the card of
    /// the place it leads to.
    pub fn travel(&self, to: Camera) {
        if !self.near.get_untracked()
            && to.zoom > layout::NEAR
            && let Some(place) = self.here()
        {
            self.far.hold(*self, place);
        }
        self.view.fly(to);
    }

    /// Flies out until everything is in view, and ends on the card of the place that was.
    /// This card is in sight then.
    pub fn travel_out(&self, show: Option<Key>) {
        if self.near.get_untracked()
            && let Some(place) = self.in_view()
        {
            self.far.hold(*self, place);
        }
        self.view.fly(self.far.view(*self, show));
    }

    /// The place someone sees now, which a hand may have moved away from the one they are in.
    pub fn in_view(&self) -> Option<Place> {
        let eye = self.view.eye();
        let seen = |place: &Place| self.frame(*place).touches(&eye);
        self.here().filter(seen).or_else(|| self.nearest_place())
    }

    /// To a place, by choice. There is nothing left to come back from.
    pub fn go(&self, place: Place) {
        self.trail.moved_on();
        self.visit(place);
    }

    /// To a place, as a step on a way that leads back.
    pub fn visit(&self, place: Place) {
        focus::remember(*self);
        self.draw_place(place);
        if !self.is_in(place) {
            self.come(place);
        }
        let at = At {
            place: Some(place.key),
            thing: None,
        };
        self.at.set(at);
        self.travel(self.camera_for(at));
        focus::to_place(*self, place);
    }

    /// Whether someone is in this place already, however close.
    pub fn is_in(&self, place: Place) -> bool {
        self.inside.get_untracked() && self.at.get_untracked().place == Some(place.key)
    }

    /// Close to one thing, with the caret where it was the last time.
    pub fn approach(&self, thing: Thing) {
        focus::remember(*self);
        if let Some(place) = thing.place.and_then(|key| self.place(key))
            && !self.is_in(place)
        {
            self.come(place);
        } else if !self.view.is_flying() {
            self.begun(thing.place);
        }
        if let Some(place) = thing.place.and_then(|key| self.place(key))
            && !thing.loose
        {
            self.let_in(place, thing.key, None);
        }
        let at = At {
            place: thing.place,
            thing: Some(thing.key),
        };
        self.at.set(at);
        self.fill(thing);
        self.look_into(thing);
        focus::into(*self, thing);
    }

    /// Moves the view only if it doesn't show all of a thing yet, as large as it is read.
    pub fn look_into(&self, thing: Thing) {
        if !thing.loose && !untrack(|| self.is_wide(thing)) {
            self.set_wide(thing, false);
        }
        let (goal, scale) = (self.goal(), thing.slot.get_untracked().scale);
        let eye = goal.eye(self.sky());
        if goal.zoom * scale < 0.999 || !eye.holds(&self.rect(thing)) {
            self.travel(self.camera_for(At {
                place: thing.place,
                thing: Some(thing.key),
            }));
        }
    }

    /// Straight to something in a place.
    pub fn go_to(&self, place: Place, id: &str) {
        self.go(place);
        if let Some(thing) = place.named(id) {
            self.approach(thing);
        }
    }

    /// In: to the place whose short form is chosen, or into the thing.
    pub fn enter(&self) {
        let At { place, thing } = self.at.get_untracked();
        if let Some(thing) = thing.and_then(|key| self.thing(key)) {
            self.approach(thing);
        } else if let Some(place) = place.and_then(|key| self.place(key)) {
            let near = self.inside.get_untracked();
            let next = place.last.get_value().and_then(|key| self.thing(key));
            let first = place
                .things
                .with_untracked(|things| things.first().copied());
            match next.or(first).filter(|_| near) {
                Some(thing) => self.approach(thing),
                None => self.go(place),
            }
        } else {
            let next = if self.inside.get_untracked() {
                self.nearest_place()
            } else {
                self.far.first().and_then(|key| self.place(key))
            };
            if let Some(place) = next {
                self.go(place);
            }
        }
    }

    /// Out: from a thing to its place, and from a place to everything.
    pub fn leave(&self) {
        let At { place, thing } = self.at.get_untracked();
        match (thing, place.and_then(|key| self.place(key))) {
            (Some(_), Some(place)) => self.visit(place),
            _ => self.everything(),
        }
    }

    /// Back: ends what interrupted, or goes one step out.
    pub fn escape(&self) {
        if self.asking.is_open() || self.trail.is(Why::Asked) {
            return self.asking.end(*self);
        }
        let thing = self.at.get_untracked().thing;
        match thing.and_then(|key| self.thing(key)) {
            Some(thing) if thing.loose && !thing.kept.get_untracked() => self.close(thing),
            Some(thing) if untrack(|| self.is_wide(thing)) => {
                self.set_wide(thing, false);
                self.look_into(thing);
            }
            // Someone went into this on their way through what needs them, so they first
            // come out of it again.
            Some(_) if self.trail.is(Why::Needs) => self.leave(),
            _ if self.trail.back(*self) => {}
            _ => self.leave(),
        }
    }

    pub fn arrow(&self, direction: Direction) {
        let At { place, thing } = self.at.get_untracked();
        if !self.inside.get_untracked() {
            let from = place.or_else(|| focus::on_card(*self));
            let next = match from {
                Some(from) => self.far.beside(from, direction),
                None => self.far.first(),
            };
            if let Some(next) = next {
                self.at.set(At {
                    place: Some(next),
                    thing: None,
                });
                self.view.fly(self.far.view(*self, Some(next)));
                focus::to_card(*self, Some(next));
            }
            return;
        }
        let near: Vec<Thing> = self.around();
        let rects: Vec<Rect> = near.iter().map(|thing| self.rect(*thing)).collect();
        let from = match thing.and_then(|key| self.thing(key)) {
            Some(thing) => self.rect(thing).center(),
            None => {
                let first = place
                    .and_then(|key| self.place(key))
                    .and_then(|place| place.things.with_untracked(|t| t.first().copied()));
                if let Some(first) = first {
                    self.choose(first);
                }
                return;
            }
        };
        if let Some(index) = toward(from, direction, &rects) {
            self.choose(near[index]);
        }
    }

    /// Stands at a thing without going into it.
    fn choose(&self, thing: Thing) {
        focus::remember(*self);
        self.at.set(At {
            place: thing.place,
            thing: Some(thing.key),
        });
        self.show(self.rect(thing));
        focus::to_thing(*self, thing);
    }

    /// Everything that can be reached with an arrow from where someone is.
    fn around(&self) -> Vec<Thing> {
        let here = self.at.get_untracked().place;
        self.drawn
            .get_untracked()
            .into_iter()
            .filter(|place| place.in_sight.get_untracked() || Some(place.key) == here)
            .flat_map(|place| place.things.get_untracked())
            .chain(self.loose.get_untracked())
            .collect()
    }

    /// The one in the middle of the window.
    pub fn nearest_place(&self) -> Option<Place> {
        let Camera { x, y, .. } = self.view.goal();
        self.nearest_to(Point { x, y })
    }

    pub fn nearest_to(&self, spot: Point) -> Option<Place> {
        let far = |place: &Place| self.frame(*place).center().distance(spot);
        self.places.with_untracked(|places| {
            places
                .iter()
                .min_by(|a, b| far(a).total_cmp(&far(b)))
                .copied()
        })
    }

    /// The view for a level: everything, one place, one thing.
    pub fn camera_for(&self, at: At) -> Camera {
        if let Some(thing) = at.thing.and_then(|key| self.thing(key)) {
            return self.as_now(self.thing_view(thing));
        }
        match at.place.and_then(|key| self.place(key)) {
            Some(place) => self.as_now(self.own_view(place)),
            None => self.far.view(*self, None),
        }
    }

    /// From where one sees a whole place.
    pub fn own_view(&self, place: Place) -> Camera {
        let frame = self.frame(place);
        let whole = Rect::around([frame, self.head(place)]).unwrap_or(frame);
        self.room.with_untracked(|room| room.around(whole))
    }

    /// From where one sees a whole thing at its real size. In its place that is mostly the
    /// view of the place, so nothing moves and nothing grows when somebody goes into it.
    fn thing_view(&self, thing: Thing) -> Camera {
        let room = self.room.get_untracked();
        let (rect, scale) = (self.rect(thing), thing.slot.get_untracked().scale);
        let place = thing.place.and_then(|key| self.place(key));
        let Some(place) = place.filter(|_| scale == 1.0) else {
            return room.sheet(rect, scale);
        };
        let own = self.own_view(place);
        if own.zoom == 1.0 && own.eye(room.sky).holds(&rect) {
            own
        } else if thing.loose {
            self.with_room_for(thing, own)
        } else {
            Camera { zoom: 1.0, ..own }.showing(rect, room.sky, room.margin(), 1.0)
        }
    }

    // The line at the bottom grows while it says something, and while it lists answers. It
    // covers the lowest part of what one sees then, and nothing moves for that. So a view
    // is worked out for the window without that, and only then for the window as it is.

    /// The view someone has, or is on the way to.
    fn goal(&self) -> Camera {
        Corner::of(self.view.goal(), self.view.screen()).camera(self.sky())
    }

    pub fn as_now(&self, view: Camera) -> Camera {
        Corner::of(view, self.sky()).camera(self.view.screen())
    }

    fn sky(&self) -> Size {
        self.room.with_untracked(|room| room.sky)
    }

    fn margin(&self) -> Size {
        self.room.with_untracked(Room::margin)
    }

    /// Keep a fitted place or review fitted after the heading wraps. Following the
    /// review's vertical shift alone would turn it into a custom view on the next
    /// resize. Other things keep the spot the person was reading.
    fn go_back_to(&self, level: At) {
        if self.at.get_untracked() != level {
            return;
        }
        if let Some(key) = level.thing
            && !self.thing(key).is_some_and(|thing| {
                thing
                    .body
                    .with_value(|body| matches!(body, Body::Work(super::work::Body::Pulls(_))))
            })
        {
            return;
        }
        let to = self.camera_for(level);
        if !self.view.is_at(to) {
            self.view.fly(to);
        }
    }

    /// Moves the view just enough to have this in sight.
    pub fn show(&self, rect: Rect) {
        let (goal, sky) = (self.goal(), self.sky());
        if !goal.eye(sky).holds(&rect) {
            let least = layout::READABLE.min(goal.zoom);
            let to = goal.showing(rect, sky, self.margin(), least);
            self.view.fly(self.as_now(to));
        }
    }

    // Opening something beside what it is about.

    /// Stands something new beside what it is about: a thing, or else the one someone is
    /// at. If it is open already, goes to it.
    pub fn open(&self, new: New, about: Option<Key>) -> Thing {
        let about = about.or(self.at.get_untracked().thing);
        let place = about
            .and_then(|key| self.thing(key)?.place)
            .and_then(|key| self.place(key))
            .or_else(|| self.here())
            .or_else(|| self.desk());
        self.open_at(place, new, about)
    }

    /// The same in a place that nobody has to be in. The view goes there, and `Esc` leads
    /// back.
    pub fn open_in(&self, place: Place, new: New, about: Option<Key>) -> Thing {
        self.open_at(Some(place), new, about)
    }

    fn open_at(&self, place: Option<Place>, new: New, about: Option<Key>) -> Thing {
        if let Some(place) = place {
            self.draw_place(place);
        }
        let open = self.loose.with_untracked(|loose| {
            loose
                .iter()
                .find(|thing| thing.id.with_value(|id| *id == new.id))
                .copied()
        });
        if let Some(thing) = open {
            self.trail.interrupt(*self, Why::Opened(thing.key));
            self.at.set(At {
                place: thing.place,
                thing: Some(thing.key),
            });
            thing.opened.set_value(self.key());
            if let Some(place) = place.filter(|_| thing.stands_aside()) {
                self.lay(place, Some(thing));
            }
            let to = self.with_room_for(thing, self.vantage(thing.place));
            self.travel(self.as_now(to));
            focus::into(*self, thing);
            return thing;
        }
        let place = place.map(|place| place.key);
        let thing = self.new_thing(new, place, about, true);
        self.trail.interrupt(*self, Why::Opened(thing.key));
        self.at.set(At {
            place,
            thing: Some(thing.key),
        });
        let mut size = thing.size();
        size.h = size.h.max(1.0);
        let eye = self.vantage(place);
        thing.slot.set(Slot {
            rect: self.clear(&self.taken(|_| true), size, about, place, eye),
            scale: 1.0,
        });
        self.loose.update(|loose| loose.push(thing));
        if self.asking.is_ahead_of(thing) {
            // They will be in the answer when they are done, and not where they were before.
            self.trail.left(*self, None);
        } else {
            focus::into(*self, thing);
        }
        thing
    }

    /// Stands something that was kept where it stood, or at the desk if that isn't free any
    /// more. Nobody goes there, and it is made once somebody comes near.
    pub fn stand_again(
        &self,
        new: New,
        corner: Option<Point>,
        height: f64,
        tops: &[Rect],
    ) -> Thing {
        let desk = self.desk();
        if let Some(desk) = desk {
            self.draw_place(desk);
        }
        let mut size = new.body.size();
        // An answer's height is a guess until it is drawn. The next saved
        // answer below it bounds that guess. Keep room for the heading so a
        // collision at the corner still takes the usual way out. Once measured,
        // stand() checks the full contents against the other things again.
        size.h = match corner {
            Some(Point { x, y }) => tops
                .iter()
                .filter(|top| top.x < x + size.w && top.right() > x)
                .map(|top| top.y - y - GAP)
                .filter(|room| *room >= Takes::GUESS.head)
                .fold(height, f64::min),
            None => height,
        };
        let places = self.places.get_untracked();
        let loose = self.loose.get_untracked();
        let taken: Vec<Rect> = places
            .iter()
            .map(|place| self.head(*place))
            .chain(loose.into_iter().map(|thing| self.rect(thing)))
            .collect();
        let desk = desk.map(|desk| desk.key);
        let rect = corner
            .map(|Point { x, y }| Rect::new(x, y, size.w, size.h))
            .filter(|rect| !taken.iter().any(|other| other.touches(rect)))
            .unwrap_or_else(|| {
                let taken = self.taken(|_| true);
                self.clear(&taken, size, None, desk, self.vantage(desk))
            });
        let spot = Rect::new(rect.x, rect.y, 1.0, 1.0);
        let place = places
            .iter()
            .find(|place| layout::cell(place.spot.get_untracked()).touches(&spot))
            .map(|place| place.key);
        let thing = self.new_thing(new, place.or(desk), None, true);
        thing.slot.set(Slot { rect, scale: 1.0 });
        thing.kept.set(true);
        thing.near.set(false);
        thing.filled.set(false);
        thing.placed.set(true);
        self.loose.update(|loose| loose.push(thing));
        thing
    }

    /// What a thing shows has become something else, which wants another width. Something open
    /// finds its place again once that has its height: narrow as it may be now, it stands beside
    /// the work, and the work is in view with it. A column has its new width at once, and keeps
    /// its left edge.
    pub fn becomes(&self, thing: Thing, width: f64) {
        if thing.across.get_untracked() == width {
            return;
        }
        thing.across.set(width);
        if thing.loose {
            thing.anew.set_value(true);
            thing.slot.update(|slot| slot.rect.w = width);
        } else if let Some(place) = thing.place.and_then(|key| self.place(key)) {
            self.lay(place, None);
        }
    }

    /// Gives an open thing its place once its contents have a height, and moves the view
    /// just enough to have it in sight together with what it is about.
    pub fn stand(&self, thing: Thing, height: f64) {
        let place = thing.place.and_then(|key| self.place(key));
        let was = thing.slot.get_untracked().rect;
        let anew = thing.anew.try_update_value(std::mem::take);
        let first = !thing.placed.get_untracked() || anew == Some(true);
        let mut size = thing.size();
        size.h = height;
        thing.tall.set_value(height);
        let beside = place.filter(|_| thing.is_narrow() && !thing.kept.get_untracked());
        if let Some(place) = beside {
            size = self.size_beside(place, thing);
        }
        if !first && (was.h - size.h).abs() < 1.0 {
            return;
        }
        // It keeps its corner while that is clear, so an answer doesn't jump away from the
        // question it was asked with.
        let same = Rect::new(was.x, was.y, size.w, size.h);
        let from = self.vantage(thing.place);
        if let Some(place) = beside {
            thing.slot.set(Slot {
                rect: same,
                scale: 1.0,
            });
            thing.placed.set(true);
            self.lay(place, Some(thing));
        } else {
            let taken = self.taken(|other| *other != thing);
            let near = same.grown(GAP - 0.1);
            let rect = if !first && !taken.iter().any(|other| other.touches(&near)) {
                same
            } else {
                self.clear(&taken, size, thing.about, thing.place, from)
            };
            thing.slot.set(Slot { rect, scale: 1.0 });
            thing.placed.set(true);
        }
        let rect = self.rect(thing);
        // While somebody writes, a replacement gets its place without taking
        // the view along. Escape will find it where it stands then.
        if self.at.get_untracked().thing == Some(thing.key)
            && !(anew == Some(true) && self.trail.is(Why::Asked))
        {
            // Whoever sees all of it already is reading, and so is whoever is somewhere along
            // something taller than the window. Nothing may move under their eyes.
            let eye = self.goal().eye(self.sky());
            let stays = !first && (rect.x, rect.y) == (was.x, was.y);
            // Below the project's frame, `from` can be the view of the project even
            // while the person sees the whole answer where it already stands.
            let visible = stays && eye.holds(&rect);
            let along = stays && was.h.min(rect.h) > eye.h && eye.touches(&rect);
            if first || !(visible || along || from.eye(self.sky()).holds(&rect)) {
                let to = self.as_now(self.with_room_for(thing, from));
                // What was just asked is there at once, also for someone who saw everything.
                if first && self.asking.sent.waits.get_untracked() && !self.near.get_untracked() {
                    self.view.jump(to);
                } else {
                    self.travel(to);
                }
            }
        }
    }

    /// The nearest view from here with all of an open thing, and with what it is about or
    /// the heading if there is room for both. Text gets no smaller for that. Only something
    /// that would be cut off otherwise is seen from further away, unless its text has to
    /// keep its size.
    fn with_room_for(&self, thing: Thing, from: Camera) -> Camera {
        let (sky, margin) = (self.sky(), self.margin());
        let rect = self.rect(thing);
        let about = thing.about.and_then(|key| self.thing(key));
        let about = about.map(|about| self.rect(about)).or_else(|| {
            let place = self.place(thing.place?)?;
            untrack(|| self.has_heading(place)).then(|| self.heading(place))
        });
        let both = about.and_then(|about| Rect::around([about, rect]));
        let holds = |view: &Camera| view.eye(sky).holds(&both.unwrap_or(rect));
        if holds(&from) {
            return from;
        }
        // Beside the work it is seen like the work, with all of the place in sight.
        let place = thing.place.and_then(|key| self.place(key));
        let own = place.map(|place| self.own_view(place));
        if let Some(own) = own.filter(|own| own.zoom <= from.zoom && holds(own)) {
            return own;
        }
        let to = both
            .map(|both| from.showing(both, sky, margin, from.zoom))
            .filter(|to| both.is_some_and(|both| to.eye(sky).holds(&both)))
            .unwrap_or_else(|| {
                let least = if thing.body.with_value(Body::keeps_size) {
                    from.zoom
                } else {
                    (layout::READABLE + 0.08).min(from.zoom)
                };
                from.showing(rect, sky, margin, least)
            });
        self.with_heading(to, thing.place, about.into_iter().chain([rect]))
    }

    /// The same view with the whole heading of a place, where it was cut at an edge and
    /// everything that `seen` tells of stays whole.
    fn with_heading(
        &self,
        view: Camera,
        place: Option<Key>,
        seen: impl IntoIterator<Item = Rect>,
    ) -> Camera {
        let place = place.and_then(|key| self.place(key));
        let Some(place) = place.filter(|place| untrack(|| self.has_heading(*place))) else {
            return view;
        };
        let sky = self.sky();
        let (heading, eye) = (self.heading(place), view.eye(sky));
        if !eye.touches(&heading) || eye.holds(&heading) {
            return view;
        }
        let seen = seen.into_iter().filter(|rect| eye.holds(rect));
        let all = Rect::around(seen.chain([heading])).unwrap_or(heading);
        let mut nearer = [self.margin(), Size { w: 1.0, h: 1.0 }]
            .map(|margin| view.showing(all, sky, margin, view.zoom))
            .into_iter();
        nearer.find(|to| to.eye(sky).holds(&all)).unwrap_or(view)
    }

    /// Where to look from when something opens in a place: the view someone has, unless
    /// they are far away or somewhere else.
    fn vantage(&self, place: Option<Key>) -> Camera {
        let goal = self.goal();
        let Some(place) = place.and_then(|key| self.place(key)) else {
            return goal;
        };
        if self.inside.get_untracked() && self.frame(place).touches(&goal.eye(self.sky())) {
            goal
        } else {
            self.own_view(place)
        }
    }

    /// Where something new can stand: in the highest row of its place that has room for it,
    /// at first next to what it is about. That may be below everything. What is wider than
    /// a place stands outside, as near as it gets and seen best from here.
    fn clear(
        &self,
        taken: &[Rect],
        size: Size,
        about: Option<Key>,
        place: Option<Key>,
        from: Camera,
    ) -> Rect {
        let within = place.and_then(|key| self.place(key));
        let about = about.and_then(|key| self.thing(key));
        let about = about.map(|about| self.rect(about));
        let inside = within.and_then(|place| {
            let ground = layout::cell(place.spot.get_untracked());
            let work = self.below_heading(place);
            let work = Rect {
                h: ground.bottom() - GAP - work.y,
                ..work
            };
            layout::spot_in(work, taken, size, about)
        });
        inside.unwrap_or_else(|| {
            let wanted = Wanted {
                size,
                beside: about.or(within.map(|place| self.ground(place))),
                eye: from.eye(self.sky()),
                gap: GAP,
            };
            clear_spot(wanted, taken)
        })
    }

    /// The desk is only called that once something stands there to stay. Its heading keeps
    /// its room, so nothing moves when it appears.
    pub fn has_heading(&self, place: Place) -> bool {
        let stays = |thing: &Thing| thing.place == Some(place.key) && thing.kept.get();
        !place.desk || self.loose.with(|loose| loose.iter().any(stays))
    }

    /// Whether it says itself where someone is. A place without a heading has nothing to say.
    pub fn sees_heading(&self, place: Place) -> bool {
        !self.has_heading(place) || self.view.eye().holds(&self.heading(place))
    }

    /// The part of a heading that is above the work itself.
    pub fn heading(&self, place: Place) -> Rect {
        Rect {
            w: place.table.with_untracked(Table::lead),
            ..self.head(place)
        }
    }

    /// What a place says about itself. If it got longer while someone was working below,
    /// it reaches up out of the place.
    fn head(&self, place: Place) -> Rect {
        let Point { x, y } = layout::corner(place.spot.get_untracked());
        let table = place.table.get_untracked();
        let room = table.head - GAP;
        let height = place.takes.get_untracked().head.ceil().max(room);
        Rect::new(x, y + room - height, table.width, height)
    }

    /// What a place needs from someone.
    pub fn needs(&self, place: Place) -> Rect {
        let Point { x, y } = layout::corner(place.spot.get_untracked());
        let takes = place.takes.get_untracked();
        let top = untrack(|| place.foot());
        let across = self
            .room
            .get_untracked()
            .asks_across(&place.table.get_untracked());
        Rect::new(x, y + top, across, takes.needs)
    }

    /// What a place covers now: its heading, its questions and its things. One that nobody
    /// has been near yet can still fill its whole frame.
    fn covers(&self, place: Place) -> Vec<Rect> {
        if !self.drawn.with_untracked(|drawn| drawn.contains(&place)) {
            return vec![self.frame(place)];
        }
        let needs = Some(self.needs(place)).filter(|needs| needs.h > 0.0);
        let things = place.things.get_untracked().into_iter();
        [self.head(place)]
            .into_iter()
            .chain(needs)
            .chain(things.map(|thing| self.rect(thing)))
            .collect()
    }

    /// What there is to see of a place: what it says about itself, what it needs and what
    /// stands in it.
    fn parts(&self, place: Place) -> Vec<Rect> {
        let heading = untrack(|| self.has_heading(place)).then(|| self.heading(place));
        let needs = Some(self.needs(place)).filter(|needs| needs.h > 0.0);
        let things = place.things.get_untracked().into_iter();
        let things = things.map(|thing| self.rect(thing));
        heading.into_iter().chain(needs).chain(things).collect()
    }

    /// The box around all of that. A place nobody has been near yet fills its frame.
    pub fn contents(&self, place: Place) -> Rect {
        let drawn = self.drawn.with_untracked(|drawn| drawn.contains(&place));
        let all = Rect::around(self.parts(place)).filter(|_| drawn);
        all.unwrap_or_else(|| self.frame(place))
    }

    /// Everything there is to see, from as far away as someone is now.
    pub fn there_is(&self) -> Vec<Rect> {
        if !self.near.get_untracked() {
            return self.far.stands();
        }
        let open = self.loose.get_untracked().into_iter();
        let open = open.filter(|thing| thing.placed.get_untracked());
        let places = self.drawn.get_untracked().into_iter();
        places
            .flat_map(|place| self.parts(place))
            .chain(open.map(|thing| self.rect(thing)))
            .collect()
    }

    /// As much of the world as a place takes now.
    pub fn ground(&self, place: Place) -> Rect {
        Rect::around(self.covers(place)).unwrap_or_else(|| self.frame(place))
    }

    /// Everything that a new thing may not cover, with these of the open things.
    fn taken(&self, among: impl Fn(&Thing) -> bool) -> Vec<Rect> {
        let places = self.places.get_untracked().into_iter();
        let open = self.loose.get_untracked().into_iter();
        let open = open.filter(|thing| thing.placed.get_untracked() && among(thing));
        places
            .flat_map(|place| self.covers(place))
            .chain(open.map(|thing| self.rect(thing)))
            .collect()
    }

    /// Takes an open thing away. If someone is in it, they are back where they came from.
    pub fn close(&self, thing: Thing) {
        let inside = self.at.get_untracked().thing == Some(thing.key);
        let place = thing.place.and_then(|key| self.place(key));
        if thing.loose {
            self.loose
                .update(|loose| loose.retain(|open| *open != thing));
        } else if let Some(place) = place {
            if place.wide.get_untracked() == Some(thing.key) {
                place.wide.set(None);
            }
            place
                .things
                .update(|things| things.retain(|open| *open != thing));
            if place.last.get_value() == Some(thing.key) {
                place.last.set_value(None);
            }
        }
        // The work has its whole width again before anyone is back in it.
        let is_drawn = |place: &Place| self.drawn.with_untracked(|drawn| drawn.contains(place));
        if let Some(place) = place.filter(is_drawn) {
            self.arrange(place);
        }
        let back = self.trail.forget(Why::Opened(thing.key));
        if inside && !back.is_some_and(|moment| moment.restore(*self, Why::Opened(thing.key))) {
            self.leave();
        }
    }

    /// Makes the contents of a thing, if nobody has been near it yet.
    pub fn fill(&self, thing: Thing) {
        if !thing.filled.get_untracked() {
            thing.filled.set(true);
        }
        if !thing.near.get_untracked() {
            thing.near.set(true);
        }
    }
}

fn now() -> f64 {
    window()
        .performance()
        .map_or(0.0, |performance| performance.now())
}

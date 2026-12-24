//! Which list of the sheet a project stands in.
//!
//! That is decided when it arrives, and then it stays there. What needs someone later gets
//! more room where it is, and nothing moves across the window while somebody looks.

use akash_proto::Pace;
use leptos::prelude::*;

use super::{
    super::{
        flag,
        layout::Room,
        state::{Place, World},
    },
    share::{self, Shares},
};

/// From this many on, a quiet project is only its name.
pub const MANY: usize = 10;
/// As many of them one below the other before a second column starts.
const LEAST_ROWS: usize = 4;
const MOST_WORKING: usize = 8;

#[derive(Clone, Default, PartialEq)]
pub struct Rows {
    /// What needed someone, the most urgent first.
    pub needs: Vec<Place>,
    /// What was going on, in columns.
    pub working: Vec<Vec<Place>>,
    /// Everything else, in columns. The desk is the last of them.
    pub quiet: Vec<Vec<Place>>,
    /// So many columns of projects with a sentence fit in the window. A quiet one takes half.
    pub across: usize,
    /// The window has room for what goes on in those that aren't quiet.
    pub is_told: bool,
}

/// What they share, and how large its text is.
pub type Window = (Room, f64);

pub fn window(world: World) -> Window {
    let text = world.shell.settings.with(|settings| settings.text_size);
    (world.room.get(), text.into())
}

impl Rows {
    /// Takes in what is new and lets go of what has left.
    pub fn follow(&mut self, world: World) {
        let places = world.places.get_untracked();
        self.needs.retain(|place| places.contains(place));
        for column in self.working.iter_mut().chain(&mut self.quiet) {
            column.retain(|place| places.contains(place));
        }
        let first = self.all().next().is_none();
        let known: Vec<Place> = self.all().collect();
        let is_new = |place: &Place| !known.contains(place);
        for (_, key) in untrack(|| flag::needs(world)) {
            let place = places.iter().find(|place| place.key == key);
            if let Some(place) = place.filter(|place| is_new(place) && !self.needs.contains(place))
            {
                self.needs.push(*place);
            }
        }
        let new = places
            .into_iter()
            .filter(|place| is_new(place) && !self.needs.contains(place));
        let (desk, new): (Vec<_>, Vec<_>) = new.partition(|place| place.desk);
        let (working, quiet): (Vec<_>, Vec<_>) = new.into_iter().partition(|place| {
            place
                .standing
                .with_untracked(|now| now.pace != Pace::Quiet || !now.needs.is_empty())
        });
        add(&mut self.working, working);
        add(&mut self.quiet, quiet);
        add(&mut self.quiet, desk);
        if let Some(last) = self.quiet.last_mut() {
            last.sort_by_key(|place| place.desk);
        }
        if first {
            self.deal(untrack(|| window(world)));
        }
    }

    /// Spreads them over the window. Says whether that changed anything, which takes another
    /// window or other projects.
    pub fn deal(&mut self, window: Window) -> bool {
        let across = share::across(&window.0, window.1);
        let is_told = self.shares(window).is_some();
        if (self.across, self.is_told) == (across, is_told) {
            return false;
        }
        (self.across, self.is_told) = (across, is_told);
        self.working = columns(self.working.concat(), across - 1, MOST_WORKING);
        let quiet = self.quiet.concat().into_iter();
        let (desk, quiet) = quiet.partition(|place| place.desk);
        let rows = if is_told { 1 } else { LEAST_ROWS };
        self.quiet = columns(quiet, self.quiet_across(), rows);
        add(&mut self.quiet, desk);
        true
    }

    /// What each that isn't quiet gets of a window with room for all of them.
    pub fn shares(&self, (room, text): Window) -> Option<Shares> {
        let names = self.quiet.iter().flatten().filter(|place| !place.desk);
        let names = names.count().div_ceil(2 * share::across(&room, text));
        Shares::above(names, self.now().count(), &room, text)
    }

    /// Those that aren't quiet.
    pub fn now(&self) -> impl Iterator<Item = Place> {
        self.needs
            .iter()
            .chain(self.working.iter().flatten())
            .copied()
    }

    /// The columns with a sentence for each. Nobody needs them where more is told.
    pub fn told(&self) -> &[Vec<Place>] {
        if self.is_told { &[] } else { &self.working }
    }

    /// How many quiet columns fit beside those with sentences.
    pub fn quiet_across(&self) -> usize {
        2 * (self.across - self.told().len())
    }

    /// In the order one reads them.
    pub fn all(&self) -> impl Iterator<Item = Place> {
        self.now().chain(self.quiet.iter().flatten().copied())
    }
}

/// At most so many columns, each filled before the next one starts. They get longer than
/// `rows` only when there is no other way.
fn columns(places: Vec<Place>, most: usize, rows: usize) -> Vec<Vec<Place>> {
    let rows = places.len().div_ceil(most).max(rows);
    places.chunks(rows).map(<[Place]>::to_vec).collect()
}

fn add(columns: &mut Vec<Vec<Place>>, places: Vec<Place>) {
    if places.is_empty() {
        return;
    }
    match columns.last_mut() {
        Some(last) => last.extend(places),
        None => columns.push(places),
    }
}

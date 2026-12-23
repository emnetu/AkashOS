//! Which list of the sheet a project stands in.
//!
//! That is decided when it arrives, and then it stays there. What needs someone later gets
//! more room where it is, and nothing moves across the window while somebody looks.

use akash_proto::Pace;
use leptos::prelude::*;

use super::{
    super::{
        flag,
        state::{Place, World},
    },
    share,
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
    across: usize,
}

/// How many projects with a sentence stand side by side in this window.
pub fn across(world: World) -> usize {
    let text = world.shell.settings.with(|settings| settings.text_size);
    share::across(&world.room.get(), text.into())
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
            self.deal(untrack(|| across(world)));
        }
    }

    /// Spreads them over a window that is so many columns wide. Says whether that changed
    /// anything, which only another window can do.
    pub fn deal(&mut self, across: usize) -> bool {
        if self.across == across {
            return false;
        }
        self.across = across;
        self.working = columns(self.working.concat(), across - 1, MOST_WORKING);
        let quiet = self.quiet.concat().into_iter();
        let (desk, quiet) = quiet.partition(|place| place.desk);
        self.quiet = columns(quiet, self.quiet_across(), LEAST_ROWS);
        add(&mut self.quiet, desk);
        true
    }

    /// How many quiet columns fit beside those with sentences.
    pub fn quiet_across(&self) -> usize {
        2 * self.across - 2 * self.working.len()
    }

    /// In the order one reads them.
    pub fn all(&self) -> impl Iterator<Item = Place> {
        let columns = self.working.iter().chain(&self.quiet).flatten();
        self.needs.iter().chain(columns).copied()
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

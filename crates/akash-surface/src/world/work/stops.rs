//! What is open in a project, in the order `F6` goes through it: the files, and then what
//! runs beside them.

use leptos::prelude::*;

use super::{
    super::{areas, state::Thing},
    Body,
    find::FILE,
    state::{Area, File, Work},
};

/// Whether `F6` goes to what stands beside the files.
fn is_stop(body: &areas::Body) -> bool {
    matches!(body, areas::Body::Work(Body::Page(_)))
}

impl Area {
    /// To the next open thing of a project, or to the one before.
    pub fn turn(&self, by: isize) {
        if !self.searched().is_some_and(|work| work.turn(by)) {
            self.ask(FILE);
        }
    }
}

impl Work {
    /// The open files, and what else is open beside them.
    fn stops(&self) -> (Vec<File>, Vec<Thing>) {
        let mut beside = self.place.things.get();
        beside.retain(|thing| thing.body.with_value(is_stop));
        (self.files.get(), beside)
    }

    /// What the button is called that leads on, if there is anything else to go to.
    pub fn onward(&self) -> Option<&'static str> {
        let (files, beside) = self.stops();
        let called = match beside.is_empty() {
            true => "Next file ",
            false => "Next ",
        };
        (files.len() + beside.len() > 1).then_some(called)
    }

    /// False if nothing is open.
    pub fn turn(&self, by: isize) -> bool {
        let world = self.area.world;
        world.draw_place(self.place);
        let (files, beside) = untrack(|| self.stops());
        let at = world.at.get_untracked().thing;
        let at = at.and_then(|key| world.thing(key));
        let current = self.current.get_untracked();
        // Anywhere else in the project it goes on from the file that shows.
        let here = match beside.iter().position(|thing| at == Some(*thing)) {
            Some(here) => Some(files.len() + here),
            None => files.iter().position(|file| current == Some(*file)),
        };
        let Some(goal) = next(files.len() + beside.len(), here, by) else {
            return false;
        };
        if let Some(file) = files.get(goal) {
            if current != Some(*file) || at != self.thing() {
                self.step();
            }
            self.current.set(Some(*file));
            self.go_in();
        } else {
            let thing = beside[goal - files.len()];
            if at != Some(thing) {
                self.step();
            }
            world.approach(thing);
        }
        true
    }
}

/// Around the end to the other one. From nowhere it goes to the first or the last.
fn next(count: usize, here: Option<usize>, by: isize) -> Option<usize> {
    let from = here.map_or(if by < 0 { 0 } else { -1 }, |here| here as isize);
    (count > 0).then(|| (from + by).rem_euclid(count as isize) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_open_goes_around() {
        assert_eq!(next(3, Some(0), 1), Some(1));
        assert_eq!(next(3, Some(2), 1), Some(0));
        assert_eq!(next(3, Some(0), -1), Some(2));
        assert_eq!(next(1, Some(0), 1), Some(0));
        assert_eq!(next(3, None, 1), Some(0));
        assert_eq!(next(3, None, -1), Some(2));
        assert_eq!(next(0, None, 1), None);
    }
}

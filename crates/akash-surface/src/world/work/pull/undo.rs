//! What stays after a decision: its row says so, and as long as it can be taken back, the way
//! back stands somewhere. After closing one that is "Undo" above the field, for as long as its
//! place is held free.

use akash_proto::{Deed, PullAction};
use leptos::{
    prelude::*,
    task::{spawn_local, tick},
};

use super::{
    FIELD, Pulls,
    places::field,
    rows::{Did, Done, Which},
};
use crate::world::{
    deeds::Said,
    focus,
    work::{service, state::Work},
};

impl Pulls {
    /// It can't be taken back any more.
    pub fn stays(&self, number: u64) {
        self.did.update(|all| {
            if let Some(did) = all.iter_mut().find(|did| did.number == number) {
                did.back = None;
            }
        });
    }
}

impl Work {
    pub fn decided(&self, did: Did) {
        let (world, pulls) = (self.area.world, self.pulls);
        let (number, at_ms) = (did.number, did.at_ms);
        let until = did.back.as_ref().and_then(|back| back.until_ms);
        let was_at_it = is_at_the_buttons();
        let sample = world.sample_day.get_untracked().is_some();
        let context = if sample { " in the sample day" } else { "" };
        match did.what {
            Done::Closed => world.say(format!("{number} is closed{context}."), self.undo(&did)),
            Done::Reopened => world.say(format!("{number} is open again{context}."), None),
            Done::Answered => {
                self.is_published(number);
                if sample {
                    world.say(
                        "Answered in the sample day. Nothing was sent to GitHub.",
                        None,
                    );
                }
            }
            Done::Merged if sample => {
                world.say(format!("{number} was merged in the sample day."), None)
            }
            Done::TakenBack if sample => {
                world.say("A new sample pull request will take it back.", None)
            }
            _ => {}
        }
        pulls.did.update(|all| {
            all.retain(|one| one.number != number);
            all.push(did);
        });
        let work = *self;
        if was_at_it {
            spawn_local(async move {
                tick().await;
                work.go_to_row(number);
            });
        }
        if let Some(until) = until {
            spawn_local(async move {
                let left = until as f64 - js_sys::Date::now();
                service::wait(left.clamp(0.0, f64::from(i32::MAX)) as i32).await;
                let is_it = |did: &Did| (did.number, did.at_ms) == (number, at_ms);
                let is_there = pulls.did.try_with_untracked(|all| all.iter().any(is_it));
                if is_there == Some(true) {
                    work.is_too_late(number);
                }
            });
        }
    }

    /// Only what nobody else has read yet has an undo. Everything else has a button that says
    /// what it does.
    fn undo(&self, did: &Did) -> Option<Deed> {
        let back = did.back.as_ref()?;
        let project = self.pull_project()?;
        let number = did.number;
        (back.does == PullAction::Reopen).then_some(Deed::ReopenPull { project, number })
    }

    /// "Undo" above the field.
    pub fn undo_closing(&self, number: u64) {
        if untrack(|| self.pulls.did(number)).is_some_and(|did| did.back.is_some()) {
            self.area.world.say(opening(number), None);
            self.undo_decision(number);
        }
    }

    /// Whether the line above the field is about undoing this one.
    pub fn is_told_above(&self, number: u64) -> bool {
        let is_it = |said: &Said| {
            if said.text == opening(number) {
                return true;
            }
            let Some(Deed::ReopenPull {
                project,
                number: of,
            }) = &said.undo
            else {
                return false;
            };
            *of == number && self.pull_project().as_ref() == Some(project)
        };
        let said = self.area.world.said;
        said.with(|said| said.as_ref().is_some_and(is_it))
    }

    /// Somebody else may have its place from now on.
    fn is_too_late(&self, number: u64) {
        self.pulls.stays(number);
        if untrack(|| self.is_told_above(number)) {
            self.area.world.said.update(|said| {
                if let Some(said) = said {
                    said.undo = None;
                }
            });
        }
    }

    /// The buttons are gone. Whoever pressed one with the keyboard goes on from its row.
    fn go_to_row(&self, number: u64) {
        let is_lost = !document().active_element().is_some_and(|at| {
            at.closest(".w-work-one, .w-work-pulls")
                .ok()
                .flatten()
                .is_some()
        });
        if let Some(thing) = self.thing().filter(|_| is_lost) {
            let is_closer = self.pulls.open.with_untracked(Option::is_some);
            let to = match is_closer {
                true => FIELD.to_owned(),
                false if untrack(|| self.review_alone()) => "pull-back".to_owned(),
                false => field(&Which::Pull(number)),
            };
            focus::to_field(self.area.world, thing, to);
        }
    }
}

fn opening(number: u64) -> String {
    format!("Opening {number} again …")
}

fn is_at_the_buttons() -> bool {
    let at = document().active_element();
    at.is_some_and(|at| {
        at.closest(".w-work-acts, .w-work-comment")
            .ok()
            .flatten()
            .is_some()
    })
}

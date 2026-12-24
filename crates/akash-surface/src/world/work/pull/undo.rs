//! What stays after a decision: its row says so, and as long as it can be taken back, the way
//! back stands somewhere. After closing one that is "Undo" above the field, for as long as its
//! place is held free.

use akash_proto::{Deed, ProjectId, PullAction};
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
    agents,
    deeds::Said,
    focus,
    work::{service, state::Work},
};

/// What Ctrl Z can do now, and what to say once the shared line is gone.
struct Undo {
    on_line: Option<Deed>,
    how: String,
}

impl Did {
    fn undo(&self, project: Option<ProjectId>, name: &str) -> Option<Undo> {
        let number = self.number;
        let pull = format!("pull request {number} in {name}");
        let back = self.back.as_ref().map(|back| &back.does);
        let mut on_line = None;
        let how = match self.what {
            // Crew already recorded the message and knows whether it can be withdrawn.
            Done::SentBack => return None,
            Done::Closed if back == Some(&PullAction::Reopen) => {
                on_line = project.map(|project| Deed::ReopenPull { project, number });
                format!("For {pull}, choose “Open it again” if it’s still available.")
            }
            Done::Closed => format!("Closing {pull} can’t be undone here."),
            Done::Reopened => format!("To close {pull} again, choose “Close {number}”."),
            Done::Answered => format!("The answer on {pull} can’t be withdrawn."),
            Done::Merged if back == Some(&PullAction::Revert) => {
                format!("On {pull}, “Take it back” creates a second pull request.")
            }
            Done::Merged => format!("The merge of {pull} can’t be undone here."),
            Done::TakenBack => {
                format!("Taking back {pull} created a new pull request. Review it in {name}.")
            }
        };
        Some(Undo { on_line, how })
    }
}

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
        let undo = did.undo(self.pull_project(), &self.place.name.get_untracked());
        let on_line = undo.and_then(|Undo { on_line, how }| {
            match &on_line {
                Some(deed) => agents::undo_on_the_line(world, deed.clone(), how),
                None => agents::undo_elsewhere(world, how),
            }
            on_line
        });
        match did.what {
            Done::Closed => world.say(format!("{number} is closed{context}."), on_line),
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

#[cfg(test)]
mod tests {
    use super::*;
    use akash_proto::PullBack;

    fn undo(what: Done, back: Option<PullAction>) -> Option<Undo> {
        Did {
            number: 31,
            head: String::new(),
            what,
            at_ms: 0,
            back: back.map(|does| PullBack {
                seen: String::new(),
                does,
                says: String::new(),
                until_ms: None,
            }),
        }
        .undo(Some(ProjectId("boat".into())), "Boat")
    }

    #[test]
    fn only_a_reversible_close_can_be_undone_on_the_line() {
        let closed = undo(Done::Closed, Some(PullAction::Reopen)).unwrap();
        assert_eq!(
            closed.on_line,
            Some(Deed::ReopenPull {
                project: ProjectId("boat".into()),
                number: 31,
            })
        );
        assert!(closed.how.contains("Open it again"));
        let merged = undo(Done::Merged, Some(PullAction::Revert)).unwrap();
        assert!(merged.on_line.is_none());
        assert!(merged.how.contains("Take it back"));
    }

    #[test]
    fn decisions_without_a_way_back_stop_undo_and_crew_handles_private_mail() {
        for what in [
            Done::Closed,
            Done::Reopened,
            Done::Merged,
            Done::TakenBack,
            Done::Answered,
        ] {
            let undo = undo(what, None).unwrap();
            assert!(undo.on_line.is_none());
            assert!(undo.how.contains("31 in Boat"));
        }
        assert!(undo(Done::SentBack, None).is_none());
    }
}

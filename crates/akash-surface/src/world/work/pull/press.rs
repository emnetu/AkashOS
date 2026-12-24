//! A press on one of the buttons. It says yes to exactly what stands under it, once, and
//! nothing counts as done before GitHub has confirmed it.

use akash_proto::{DoPull, PullAction, PullDone, PullRequest};
use leptos::{prelude::*, task::spawn_local};
use wasm_bindgen::JsCast;
use web_sys::{Element, KeyboardEvent};

use super::{
    LIST, Pulls,
    acts::Does,
    offer::{Can, Offer, Went},
    rows::{Did, Done, Row, Which},
};
use crate::{
    live::Refused,
    world::{
        agents, keys,
        work::{service, state::Work},
    },
};

const DO: &str = "/api/live/pulls/do";
/// After so long it says who is waited for.
const SLOW_MS: i32 = 400;
/// News can put another button under the finger. Whoever presses one this new meant the last.
const NEW_MS: f64 = 300.0;

fn done(did: &PullAction) -> Done {
    match did {
        PullAction::Merge { .. } => Done::Merged,
        PullAction::Close { .. } => Done::Closed,
        PullAction::Answer { .. } => Done::Answered,
        PullAction::Reopen => Done::Reopened,
        PullAction::Revert => Done::TakenBack,
    }
}

impl Pulls {
    /// Remembers when the buttons of a pull request got another meaning. Choosing another row
    /// is no such news.
    pub fn watch_meaning(&self) {
        let pulls = *self;
        let means = Memo::new(move |_| {
            let number = pulls.chosen.with(|row| Some(row.as_ref()?.pull.number));
            let does = pulls.offers().into_iter().map(|offer| offer.does);
            (number, does.collect::<Vec<_>>())
        });
        Effect::new(move |was: Option<(Option<u64>, Vec<Does>)>| {
            let now = means.get();
            if was.is_some_and(|was| was.0 == now.0 && was.1 != now.1) {
                pulls.new_since.set_value(js_sys::Date::now());
            }
            now
        });
    }
}

impl Work {
    pub fn act(&self, does: Does) {
        if self.pull_project().is_none() {
            return;
        }
        let pulls = self.pulls;
        let is_new = js_sys::Date::now() - pulls.new_since.get_value() < NEW_MS;
        let Some(Row { pull, .. }) = untrack(|| pulls.at_hand()).filter(|_| !is_new) else {
            return;
        };
        let is_it = |offer: &Offer| offer.does == does && offer.can == Can::Now;
        let can = untrack(|| pulls.offers().iter().chain(&pulls.way_back()).any(is_it));
        if !can {
            return;
        }
        match does {
            Does::Merge(_) | Does::Close => {
                if let Some(seen) = pulls.seen(pull.number, does) {
                    self.say_yes(pull.number, pull.head, does, seen);
                }
            }
            Does::TakeBack => self.undo_decision(pull.number),
            Does::SendBack => self.send_back(pull),
            Does::Answer => self.comment_on(pull.number),
        }
    }

    /// `Ctrl Enter` is the first button, wherever someone is on this page except in a text.
    /// Where nobody can have read yet what that does, it shows it.
    pub fn hears_yes(&self, key: &KeyboardEvent) {
        if key.default_prevented() || !keys::pressed("Ctrl Enter", key) || is_in_text(key) {
            return;
        }
        let pulls = self.pulls;
        let is_closer = pulls.open.with_untracked(Option::is_some);
        let chosen = pulls
            .chosen
            .with_untracked(|row| Some(row.as_ref()?.pull.number));
        let Some(number) = chosen.filter(|_| !untrack(|| self.is_covered())) else {
            return;
        };
        key.prevent_default();
        if key.repeat() || !key.is_trusted() {
            return;
        }
        if !is_closer && !self.has_room_beside() && !untrack(|| self.review_alone()) {
            return self.show_pull(Which::Pull(number));
        }
        let offers = untrack(|| pulls.offers());
        if untrack(|| pulls.leads(&offers)) {
            self.act(offers[0].does);
        }
    }

    /// A file or a comparison is in front of it.
    pub fn is_covered(&self) -> bool {
        self.current.get().is_some() || self.reading.open.get()
    }

    pub fn undo_decision(&self, number: u64) {
        let did = untrack(|| self.pulls.did(number));
        let Some((head, back)) = did.and_then(|did| Some((did.head, did.back?))) else {
            return;
        };
        self.say_yes(number, head, Does::TakeBack, back.seen);
    }

    /// The words go to its agent from the field, and nothing is sent before they are written.
    fn send_back(&self, pull: PullRequest) {
        let Some(agent) = pull.agent else { return };
        let (work, world, number) = (*self, self.area.world, pull.number);
        let said = agents::say_to(world, agent.run_id, number);
        world.lasting(|| {
            Effect::new(move |was: Option<bool>| {
                let is_said = said.with(Option::is_some);
                if is_said && was != Some(true) {
                    work.decided(Did {
                        number,
                        head: pull.head.clone(),
                        what: Done::SentBack,
                        at_ms: js_sys::Date::now() as i64,
                        back: None,
                    });
                }
                is_said
            })
        });
    }

    pub fn say_yes(&self, number: u64, head: String, does: Does, seen: String) {
        let (work, pulls) = (*self, self.pulls);
        let is_on_its_way = matches!(
            untrack(|| pulls.went(number, does)),
            Some(Went::Sent | Went::Slowly)
        );
        let Some(project_id) = self.pull_project().filter(|_| !is_on_its_way) else {
            return;
        };
        pulls.tell(number, does, Some(Went::Sent));
        spawn_local(async move {
            let question = DoPull { project_id, seen };
            let answer = service::ask::<PullDone>(DO, &question, None).await;
            pulls.use_up(number, does);
            if work.pull_project().as_ref() != Some(&question.project_id) {
                pulls.tell(number, does, None);
                return;
            }
            match answer {
                Ok(PullDone {
                    did, at_ms, back, ..
                }) => {
                    pulls.tell(number, does, None);
                    let what = done(&did);
                    work.decided(Did {
                        number,
                        head,
                        what,
                        at_ms,
                        back,
                    });
                }
                Err(refused) => work.was_refused(number, does, refused),
            }
        });
        spawn_local(async move {
            service::wait(SLOW_MS).await;
            if untrack(|| pulls.went(number, does)) == Some(Went::Sent) {
                pulls.tell(number, does, Some(Went::Slowly));
            }
        });
    }

    pub fn was_refused(&self, number: u64, does: Does, refused: Refused) {
        let is_unknown = refused.status.is_none();
        let why = match is_unknown {
            true => "Nobody knows yet whether that went through.".to_owned(),
            false => refused.message,
        };
        if does == Does::TakeBack {
            // Its button is there only while it can be taken back.
            self.pulls.tell(number, does, None);
            if !is_unknown {
                self.pulls.stays(number);
            }
            self.area.world.trouble(why);
        } else {
            // Whoever has put the words away wouldn't learn of it.
            if does == Does::Answer && !untrack(|| self.is_commented(number)) {
                self.area.world.trouble(why.clone());
            }
            self.pulls.tell(number, does, Some(Went::Refused(why)));
        }
        match is_unknown {
            true => self.ask_github(),
            false => self.read_pulls(LIST),
        }
    }
}

fn is_in_text(key: &KeyboardEvent) -> bool {
    let at = key.target().and_then(|at| at.dyn_into::<Element>().ok());
    let text = "input, textarea, [contenteditable]";
    at.is_some_and(|at| at.closest(text).ok().flatten().is_some())
}

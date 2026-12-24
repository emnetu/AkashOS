//! The pull requests of a project, and the one that is open in its column.
//!
//! AkashOS keeps what it last read from GitHub, so all of it is there at once, and the stream
//! says when there is something newer. What a pull request changes is read before anybody
//! opens it. Facts about it follow by themselves, but the lines someone reads stay.

use std::sync::Arc;

use akash_proto::{
    AllowGitHub, ProjectRef, PullFiles, PullRequest, PullRequests, PullTurn, PullWaiting,
    ReadPullFiles,
};
use leptos::{prelude::*, task::spawn_local};
use serde::{Deserialize, Serialize};

mod acts;
mod acts_view;
mod by_file;
mod change;
mod comment;
mod decide;
mod facts;
mod offer;
pub mod page;
mod paths;
pub mod places;
mod press;
pub mod rows;
#[cfg(test)]
mod samples;
mod says;
mod sides;
mod speaks;
mod talk;
mod trouble;
mod undo;
pub mod words;

pub use self::{
    change::Change,
    comment::{Comment, Comments},
    places::{Places, tells},
};
use self::{
    decide::Tried,
    offer::Plan,
    rows::{Did, Row, Which, find},
};
use super::{
    super::state::{Place, Thing, World},
    SIZE, service,
    state::Work,
};

/// What the focus finds the page of one by, and the rows of all.
pub const FIELD: &str = "pull";
pub const ROWS: &str = "pulls";
/// Answers at once, with what was kept.
const LIST: &str = "/api/live/pulls";
/// The same, and AkashOS asks GitHub in any case.
const AGAIN: &str = "/api/live/pulls/again";
const ALLOW: &str = "/api/live/pulls/allow";
/// From this width on, the chosen one stands beside the rows. `work.css` knows it too.
const BESIDE: f64 = 860.0;
/// So much width the rows and the chosen one take, where there is as much.
pub(super) const WIDE: f64 = 2_320.0;
/// This many are read beforehand, unless they change more lines than that.
const AHEAD: usize = 4;
const LINES: u32 = 3_000;

#[derive(Clone, Copy)]
pub struct Pulls {
    /// As the service last told them. `None`: it hasn't yet.
    pub now: RwSignal<Option<PullRequests>>,
    /// Every one of them, in the order someone sees them.
    pub rows: Memo<Vec<Row>>,
    /// What stands beside the rows. As long as there is something to choose, one is chosen.
    pub which: Memo<Option<Which>>,
    /// The chosen one, if GitHub has it already, and if not.
    pub chosen: Memo<Option<Row>>,
    pub waiting: Memo<Option<PullWaiting>>,
    pub picked: RwSignal<Option<Which>>,
    /// Somebody is in this project.
    is_here: Memo<bool>,
    /// The service doesn't answer.
    is_down: Memo<bool>,
    /// What was decided here, until GitHub's list says the same.
    pub did: RwSignal<Vec<Did>>,
    plans: RwSignal<Vec<Plan>>,
    tried: RwSignal<Vec<Tried>>,
    is_planning: StoredValue<bool>,
    /// Since when the buttons mean what they mean now.
    new_since: StoredValue<f64>,
    /// The one whose lines are in the column. A file can be in front of it.
    pub open: RwSignal<Option<Seen>>,
    /// What is known about that one. It stays when it isn't in the list any more.
    pub shown: Memo<Option<PullRequest>>,
    all: StoredValue<Vec<Changes>>,
    asked: StoredValue<u32>,
    /// A question for the list is on its way.
    asking: StoredValue<bool>,
    /// The version the stream told of last, until a list came after it.
    heard: StoredValue<Option<u64>>,
    /// A successful retry may retire only its own earlier refusal.
    refusal: StoredValue<Option<(u64, String)>>,
}

/// A pull request, and the commit of it whose lines show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    pub number: u64,
    /// Empty until the list is there.
    pub head: String,
}

/// What one commit of a pull request changes.
#[derive(Clone, Copy, PartialEq)]
pub struct Changes {
    of: StoredValue<Seen>,
    pub files: RwSignal<Files>,
    /// The file someone reads, and how far they are in it. Whoever comes back finds both.
    pub at: RwSignal<usize>,
    pub depth: StoredValue<Option<i32>>,
}

#[derive(Clone)]
pub enum Files {
    Unasked,
    Asking,
    Here(Arc<PullFiles>),
    /// Whoever keeps the list doesn't know them.
    Missing,
    Refused(String),
}

impl Pulls {
    pub fn new(world: World, place: Place) -> Self {
        let now = RwSignal::new(None::<PullRequests>);
        let picked = RwSignal::new(None);
        let is_here = Memo::new(move |_| world.at.with(|at| at.place == Some(place.key)));
        let rows = Memo::new(move |was: Option<&Vec<Row>>| {
            let was = was.map(Vec::as_slice).unwrap_or_default();
            let is_here = is_here.get();
            let after = |now: &PullRequests| rows::after(was, now, is_here);
            now.with(|now| now.as_ref().map(after).unwrap_or_default())
        });
        let which = Memo::new(move |_| {
            let picked = picked.get();
            let next = now.with(|now| now.as_ref().map(|now| now.next.clone()));
            let next = next.unwrap_or_default();
            rows.with(|rows| rows::chosen(rows, &next, picked.as_ref()))
        });
        let chosen = Memo::new(move |_| {
            let Some(Which::Pull(number)) = which.get() else {
                return None;
            };
            let is_it = |row: &&Row| row.pull.number == number;
            rows.with(|rows| rows.iter().find(is_it).cloned())
        });
        let waiting = Memo::new(move |_| {
            let Some(Which::Next(run)) = which.get() else {
                return None;
            };
            let is_it = |next: &&PullWaiting| next.run.run_id == run;
            now.with(|now| now.as_ref()?.next.iter().find(is_it).cloned())
        });
        let open = RwSignal::new(None::<Seen>);
        let shown = Memo::new(move |was: Option<&Option<PullRequest>>| {
            let number = open.with(|open| open.as_ref().map(|open| open.number))?;
            let known = now.with(|now| find(now.as_ref()?, number).cloned());
            known.or_else(|| was.cloned().flatten().filter(|was| was.number == number))
        });
        Self {
            now,
            rows,
            which,
            chosen,
            waiting,
            picked,
            is_here,
            is_down: Memo::new(move |_| world.stream.is_down()),
            did: RwSignal::new(Vec::new()),
            plans: RwSignal::new(Vec::new()),
            tried: RwSignal::new(Vec::new()),
            is_planning: StoredValue::new(false),
            new_since: StoredValue::new(0.0),
            open,
            shown,
            all: StoredValue::new(Vec::new()),
            asked: StoredValue::new(0),
            asking: StoredValue::new(false),
            heard: StoredValue::new(None),
            refusal: StoredValue::new(None),
        }
    }

    pub fn did(&self, number: u64) -> Option<Did> {
        let is_it = |did: &&Did| did.number == number;
        self.did.with(|did| did.iter().find(is_it).cloned())
    }

    /// GitHub confirmed a list without the open one.
    pub fn is_gone(&self) -> bool {
        let number = self.open.with(|open| open.as_ref().map(|open| open.number));
        let lacks = |now: &PullRequests, number| {
            now.as_of_ms.is_some() && now.left_out == 0 && find(now, number).is_none()
        };
        number.is_some_and(|number| {
            self.now
                .with(|now| now.as_ref().is_some_and(|now| lacks(now, number)))
        })
    }

    /// Someone reads the lines of a commit that isn't the newest one.
    pub fn is_older(&self) -> bool {
        let newest = self.shown.with(|pull| pull.as_ref().map(seen));
        self.open.with(|open| {
            open.as_ref()
                .is_some_and(|open| !open.head.is_empty() && newest.is_some_and(|new| new != *open))
        })
    }

    /// Takes over a newer list. Whoever has no lines of the open one yet goes on to its
    /// newest commit.
    fn take(&self, list: PullRequests) {
        let newest = self.open.with_untracked(|open| {
            let open = open.as_ref()?;
            let newest = seen(find(&list, open.number)?);
            (newest != *open && !self.has_lines(open)).then_some(newest)
        });
        let is_news = self
            .did
            .with_untracked(|did| did.iter().any(|did| !did.stands(&list)));
        if is_news {
            self.did.update(|did| did.retain(|did| did.stands(&list)));
        }
        self.now.set(Some(list));
        if newest.is_some() {
            self.open.set(newest);
        }
    }

    fn known(&self, of: &Seen) -> Option<Changes> {
        self.all.with_value(|all| {
            let is_it = |changes: &&Changes| changes.of.with_value(|own| own == of);
            all.iter().find(is_it).copied()
        })
    }

    fn has_lines(&self, of: &Seen) -> bool {
        self.known(of)
            .is_some_and(|changes| matches!(changes.files.get_untracked(), Files::Here(_)))
    }

    /// Whether there is anything one step closer. A size alone opens nothing.
    pub fn can_show_lines(&self, pull: &PullRequest) -> bool {
        let is_missing = |files: &Files| matches!(files, Files::Missing);
        let changes = self.known(&seen(pull));
        !changes.is_some_and(|changes| changes.files.with_untracked(is_missing))
    }

    /// What shows, and what someone is likely to open next.
    fn ahead(&self) -> Vec<Seen> {
        let mut ahead: Vec<Seen> = self.open.get_untracked().into_iter().collect();
        let chosen = self
            .chosen
            .with_untracked(|row| Some(seen(&row.as_ref()?.pull)));
        ahead.extend(chosen.filter(|chosen| !ahead.contains(chosen)));
        let is_next = |pull: &&PullRequest| {
            pull.standing.turn == PullTurn::Yours && pull.size.added + pull.size.removed <= LINES
        };
        self.now.with_untracked(|now| {
            let all = now
                .iter()
                .flat_map(|now| now.mine.iter().chain(&now.to_review));
            for next in all.filter(is_next).take(AHEAD).map(seen) {
                if !ahead.contains(&next) {
                    ahead.push(next);
                }
            }
        });
        ahead
    }

    /// Lets go of what older commits changed.
    fn clear(&self) {
        let open = self.open.get_untracked();
        let is_wanted = |changes: &Changes| {
            changes.of.with_value(|of| {
                let has_it = |rows: &Vec<Row>| rows.iter().any(|row| seen(&row.pull) == *of);
                open.as_ref() == Some(of) || self.rows.with_untracked(has_it)
            })
        };
        self.all.update_value(|all| {
            all.retain(|changes| {
                let is_wanted = is_wanted(changes);
                if !is_wanted {
                    changes.files.dispose();
                    changes.at.dispose();
                    changes.depth.dispose();
                }
                is_wanted
            });
        });
    }
}

impl Changes {
    fn new(of: Seen) -> Self {
        Self {
            of: StoredValue::new(of),
            files: RwSignal::new(Files::Unasked),
            at: RwSignal::new(0),
            depth: StoredValue::new(None),
        }
    }
}

fn seen(pull: &PullRequest) -> Seen {
    Seen {
        number: pull.number,
        head: pull.head.clone(),
    }
}

impl Work {
    // Steps. `Esc` leads back from each of them.

    /// To one of the rows, with what it changes beside it. From wherever someone is.
    pub fn open_pull(&self, number: u64) -> bool {
        let world = self.area.world;
        let pulls = self.pulls;
        let available = pulls.now.with_untracked(|list| {
            rows::check_link(
                list.as_ref(),
                self.pull_project().as_ref(),
                pulls.heard.get_value(),
                number,
            )
        });
        if let Err(reason) = available {
            pulls.refusal.set_value(Some((number, reason.clone())));
            world.trouble(reason);
            return false;
        }
        if let Some((_, reason)) = pulls.refusal.get_value().filter(|(n, _)| *n == number) {
            pulls.refusal.set_value(None);
            if world
                .said
                .with_untracked(|said| said.as_ref().is_some_and(|s| s.wrong && s.text == reason))
            {
                world.said.set(None);
            }
        }
        // Even when the right row was already selected, the visit can be
        // coming from another project, a question or the team list.
        self.step();
        world.draw_place(self.place);
        self.current.set(None);
        self.reading.open.set(false);
        pulls.open.set(None);
        // A scoped visit lands on the exact row. In a narrow window Enter
        // opens its detail, and Esc goes back to the row first.
        if untrack(|| self.one_pane()) {
            if let Some(thing) = self.thing() {
                world.set_wide(thing, false);
            }
            self.pick_pull(Which::Pull(number));
        } else {
            self.show_pull(Which::Pull(number));
        }
        self.go_in();
        true
    }

    /// The same for whoever is at the rows already. Where the project shares its width, the
    /// other things make room, and `Esc` gives them theirs back.
    pub fn show_pull(&self, which: Which) {
        self.pick_pull(which);
        if let Some(thing) = self.thing().filter(|_| !self.has_room_beside()) {
            self.area.world.set_wide(thing, true);
            if untrack(|| self.one_pane()) {
                crate::world::focus::to_field(self.area.world, thing, "pull-back".into());
            }
        }
    }

    pub fn review_width(&self) -> f64 {
        self.area
            .world
            .room
            .with(|room| (room.sky.w - 2.0 * room.margin().w).floor().max(1.0))
    }

    /// The work container has a one-pixel border on each side.
    fn one_pane(&self) -> bool {
        self.area.world.sample_day.get().is_some() && self.review_width() - 2.0 < BESIDE
    }

    pub fn review_alone(&self) -> bool {
        self.one_pane()
            && self
                .thing()
                .is_some_and(|thing| self.area.world.is_wide(thing))
    }

    pub fn back_to_pulls(&self) {
        let world = self.area.world;
        if let Some(thing) = self.thing() {
            world.set_wide(thing, false);
            if let Some(which) = self.pulls.which.get_untracked() {
                crate::world::focus::to_field(world, thing, places::field(&which));
            }
        }
    }

    pub fn has_room_beside(&self) -> bool {
        let is_wide = |thing: Thing| thing.slot.with_untracked(|slot| slot.rect.w >= BESIDE);
        !untrack(|| self.one_pane()) && self.thing().is_some_and(is_wide)
    }

    /// Another row. Nothing else changes, so `Esc` doesn't lead back through all of them.
    pub fn pick_pull(&self, which: Which) {
        self.pulls.forget_refusals();
        self.pulls.forget_failures();
        self.pulls.picked.set(Some(which));
        self.read_ahead();
    }

    /// One step closer: every line it changes. What somebody can do there is the same, so it is
    /// the chosen one as well.
    pub fn open_lines(&self, number: u64) {
        if self.area.world.sample_day.get_untracked().is_some() {
            return;
        }
        self.area.world.draw_place(self.place);
        let pulls = self.pulls;
        let is_it = |open: &Option<Seen>| open.as_ref().is_some_and(|open| open.number == number);
        let is_open = self.current.get_untracked().is_none() && pulls.open.with_untracked(is_it);
        if !is_open {
            self.step();
            self.current.set(None);
            self.reading.open.set(false);
            let newest = pulls
                .now
                .with_untracked(|now| find(now.as_ref()?, number).map(seen));
            pulls.open.set(Some(newest.unwrap_or(Seen {
                number,
                head: String::new(),
            })));
            // What it goes back to is the row someone came from.
            pulls.picked.set(Some(Which::Pull(number)));
            self.read_ahead();
        }
        self.go_in();
    }

    /// Shows the one that was open at an earlier step, on the commit it was read at.
    pub fn put_pull_back(&self, was: Option<Seen>) {
        if self.pulls.open.with_untracked(|open| *open != was) {
            self.pulls.open.set(was);
            self.read_ahead();
        }
    }

    /// What the column calls itself while one is open.
    pub fn pull_named(&self) -> (String, String) {
        let number = self
            .pulls
            .open
            .with(|open| open.as_ref().map(|open| open.number));
        let line = self.pulls.shown.with(|pull| {
            let line = pull.as_ref().map(|pull| pull.standing.line.clone());
            line.unwrap_or_default()
        });
        (words::named(number.unwrap_or_default()), line)
    }

    /// Goes on to the lines of the newest commit.
    pub fn show_newest(&self) {
        let newest = self
            .pulls
            .shown
            .with_untracked(|pull| pull.as_ref().map(seen));
        if newest.is_some() {
            self.pulls.open.set(newest);
            self.read_ahead();
        }
        self.go_in();
    }

    // What the service says.

    /// The shared stream announces the first list as well as every later one.
    /// Only projects on that stream have pull requests to ask for.
    pub fn begin_pulls(&self) {
        if !self.area.world.sample {
            self.take_width();
            self.follow_reviews();
            self.plan_ahead();
            self.pulls.watch_meaning();
            if self.area.world.sample_day.get_untracked().is_none() {
                self.pulls.see_ahead();
            }
        }
    }

    /// A project's list can arrive after the project itself. Add only a
    /// populated review panel, without moving the reader into it.
    fn follow_reviews(&self) {
        let (world, place, pulls) = (self.area.world, self.place, self.pulls);
        Effect::new(move |_| {
            let day = world.sample_day.get().is_some();
            if !day && pulls.now.with_untracked(Option::is_some) {
                pulls.now.set(None);
            }
            if !world.drawn.with(|all| all.contains(&place)) {
                return;
            }
            if !day {
                if let Some(panel) = place.named(ROWS) {
                    world.close(panel);
                }
                if place.named(super::THING).is_none() && place.project.with(Option::is_some) {
                    world.furnish(place, super::things_in(world, place));
                }
                return;
            }
            if let Some(code) = place.named(super::THING) {
                world.close(code);
            }
            let preview = place.things.with_untracked(|things| {
                things
                    .iter()
                    .find(|thing| {
                        thing.body.with_value(|body| {
                            matches!(body, super::areas::Body::Work(super::Body::Page(_)))
                        })
                    })
                    .copied()
            });
            if let Some(preview) = preview {
                world.close(preview);
            }
            let has_rows = pulls.which.with(Option::is_some);
            match (place.named(ROWS), has_rows) {
                (None, true) => world.furnish(place, vec![super::review(place)]),
                (Some(panel), false) => world.close(panel),
                _ => {}
            }
        });
    }

    /// The chosen one stands beside the rows, so a wide window gives them more of its width.
    fn take_width(&self) {
        let work = *self;
        Effect::new(move |_| {
            let has_both = work.is_empty() && work.pulls.which.with(Option::is_some);
            let width = if has_both { WIDE } else { SIZE.w };
            if let Some(thing) = work.thing() {
                untrack(|| work.area.world.becomes(thing, width));
            }
        });
    }

    /// The stream says how far the service is. The list is only read again for another version.
    pub fn hear_pulls(&self, version: u64, as_of_ms: Option<i64>, looking: bool) {
        let now = self.pulls.now;
        self.pulls.heard.set_value(Some(version));
        let known = now.with_untracked(|now| {
            let now = now.as_ref().filter(|now| now.version == version)?;
            Some((now.as_of_ms, now.looking))
        });
        match known {
            // The answer on its way is most likely this version, or a later one.
            None if self.pulls.asking.get_value() => {}
            None => self.read_pulls(LIST),
            Some(known) if known == (as_of_ms, looking) => {}
            Some(_) => now.update(|now| {
                if let Some(now) = now {
                    now.as_of_ms = as_of_ms;
                    now.looking = looking;
                }
            }),
        }
    }

    /// Asks GitHub now.
    pub fn ask_github(&self) {
        self.read_pulls(AGAIN);
    }

    /// The person's yes to AkashOS reading from GitHub.
    pub fn allow_github(&self) {
        if self.area.world.sample_day.get_untracked().is_some() {
            return;
        }
        if let Some(project_id) = self.project() {
            let read = true;
            self.ask_for_pulls(ALLOW, AllowGitHub { project_id, read });
        }
    }

    fn read_pulls(&self, path: &'static str) {
        if let Some(project_id) = self.pull_project() {
            self.ask_for_pulls(path, ProjectRef { project_id });
        }
    }

    fn ask_for_pulls(&self, path: &'static str, question: impl Serialize + 'static) {
        let work = *self;
        let asked = self.pulls.asked;
        let turn = asked.get_value().wrapping_add(1);
        asked.set_value(turn);
        self.pulls.asking.set_value(true);
        spawn_local(async move {
            let answer = service::ask::<PullRequests>(path, &question, None).await;
            // A later question has taken over.
            if asked.try_get_value() != Some(turn) {
                return;
            }
            work.pulls.asking.set_value(false);
            let heard = work.pulls.heard.try_update_value(Option::take).flatten();
            match answer {
                Ok(list)
                    if path != ALLOW && work.pull_project().as_ref() != Some(&list.project_id) => {}
                Ok(list) => {
                    let is_old = heard.is_some_and(|heard| heard > list.version);
                    if is_old {
                        work.pulls.heard.set_value(heard);
                        work.read_pulls(LIST);
                    } else {
                        work.pulls.take(list);
                        work.pulls.clear();
                        work.read_ahead();
                    }
                }
                // Nobody asked for it, and the stream tells of it again once it is back.
                Err(_) if path == LIST => {}
                Err(refused) => work.area.world.trouble(&refused.message),
            }
        });
    }

    /// What this commit of a pull request changes, as far as it is known.
    pub fn changes(&self, of: &Seen) -> Changes {
        self.pulls.known(of).unwrap_or_else(|| {
            let world = self.area.world;
            let changes = world.lasting(|| Changes::new(of.clone()));
            self.pulls.all.update_value(|all| all.push(changes));
            changes
        })
    }

    /// Reads what shows and what may show next, one after the other.
    fn read_ahead(&self) {
        if self.area.world.sample_day.get_untracked().is_some() {
            return;
        }
        let work = *self;
        let ahead = self.pulls.ahead();
        spawn_local(async move {
            for next in ahead {
                work.read_changes(next).await;
            }
        });
    }

    pub fn try_changes_again(&self, changes: Changes) {
        changes.files.set(Files::Unasked);
        let work = *self;
        spawn_local(async move { work.read_changes(changes.of.get_value()).await });
    }

    async fn read_changes(self, of: Seen) {
        let Some(project_id) = self.project().filter(|_| !of.head.is_empty()) else {
            return;
        };
        let files = self.changes(&of).files;
        if !matches!(files.try_get_untracked(), Some(Files::Unasked)) {
            return;
        }
        files.set(Files::Asking);
        let question = ReadPullFiles {
            project_id,
            number: of.number,
            head: of.head,
        };
        let answer = service::ask::<PullFiles>("/api/live/pulls/files", &question, None).await;
        let is_old = matches!(&answer, Err(refused) if refused.status == Some(409));
        files.try_set(match answer {
            Ok(read) => Files::Here(Arc::new(read)),
            Err(refused) if refused.status == Some(404) => Files::Missing,
            Err(refused) => Files::Refused(refused.message),
        });
        if is_old {
            self.read_pulls(LIST);
        }
    }
}

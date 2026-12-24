//! The pull requests of the day: how each of them stands, who waits for a place, and what comes
//! of a decision. There is no GitHub behind them.

mod decided;
mod told;
mod view;

use std::{cmp::Reverse, collections::HashMap};

use akash_proto::{ProjectId, RunId, RunStepKind};

use super::{
    events::{Step, What},
    player::Now,
    scene::Scene,
    story::Story,
    when::{MINUTE, SECOND, Time},
};
use crate::office::active;
use decided::Kept;
use told::Stands;
pub use told::{Pull, Written, written};

/// So long a closing can be taken back. Before that nobody gets the place it freed.
const UNDO: i64 = MINUTE;
/// How long the checks of a new one take.
const CHECKS: i64 = 20 * SECOND;

/// Something happens to a pull request.
#[derive(Debug, Clone)]
pub enum Change {
    Opens,
    Stands(Stands),
    /// A maintainer says something about it.
    Reviewed,
    /// Its agent has it, but it isn't open yet.
    Waits {
        line: String,
        ready: bool,
    },
    /// The person tells its agent what is missing.
    SentBack {
        message: String,
        /// The agent has something else to do, so its answer is all that comes of it.
        beside: bool,
    },
    /// The person writes something below it.
    Answered,
    Closed,
    Reopened,
    Merged,
    /// Its closing can't be taken back any more.
    PlaceFree,
}

/// One that was opened.
struct Open {
    number: u64,
    project: String,
    by: RunId,
    stands: Stands,
    since_ms: i64,
    opened_ms: i64,
    /// When something last happened to it that others can see.
    changed_ms: i64,
    /// When its checks began, and later when they were through.
    checked_ms: i64,
    reviewed_ms: Option<i64>,
    answered: bool,
    sent_back: Option<SentBack>,
}

struct SentBack {
    message: String,
    beside: bool,
    at_ms: i64,
}

struct Closed {
    it: Open,
    at_ms: i64,
    merged: bool,
}

/// One that its agent hasn't opened yet.
struct Waiting {
    number: u64,
    project: String,
    by: RunId,
    line: String,
    /// Only a place is missing.
    ready: bool,
    since_ms: i64,
}

#[derive(Default)]
pub struct Pulls {
    open: Vec<Open>,
    closed: Vec<Closed>,
    /// In the order in which they go in.
    waiting: Vec<Waiting>,
    /// What a yes can name, the newest last.
    kept: Vec<(String, Kept)>,
    /// How each project's list read last, and its version.
    versions: HashMap<ProjectId, (u64, u64)>,
}

impl Pulls {
    /// Checks and maintainers go on, whatever becomes of the agent that opened it.
    pub fn is_from_outside(&self, number: u64, change: &Change) -> bool {
        match change {
            Change::PlaceFree => true,
            Change::Stands(_) | Change::Reviewed => {
                self.is_open(number) || self.closed.iter().any(|closed| closed.it.number == number)
            }
            _ => false,
        }
    }

    fn is_open(&self, number: u64) -> bool {
        self.open.iter().any(|it| it.number == number)
    }

    pub fn apply(&mut self, pull: &Pull, change: &Change, at_ms: i64) {
        let number = pull.number;
        match change {
            Change::Opens => {
                self.waiting.retain(|it| it.number != number);
                self.open.push(Open {
                    number,
                    project: pull.project.clone(),
                    by: pull.by.clone(),
                    stands: Stands::Checking,
                    since_ms: at_ms,
                    opened_ms: at_ms,
                    changed_ms: at_ms,
                    checked_ms: at_ms,
                    reviewed_ms: None,
                    answered: false,
                    sent_back: None,
                });
            }
            Change::Waits { line, ready } => self.waits(pull, line, *ready, at_ms),
            Change::Closed | Change::Merged => {
                let merged = matches!(change, Change::Merged);
                let gone = self.open.extract_if(.., |it| it.number == number);
                let gone = gone.map(|it| Closed { it, at_ms, merged });
                self.closed.extend(gone);
            }
            Change::Reopened => {
                let is_it = |closed: &mut Closed| closed.it.number == number && !closed.merged;
                let back = self.closed.extract_if(.., is_it).map(|closed| Open {
                    changed_ms: at_ms,
                    ..closed.it
                });
                self.open.extend(back);
            }
            Change::PlaceFree => {}
            _ => {
                if let Some(it) = self.opened().find(|it| it.number == number) {
                    it.apply(change, at_ms);
                }
            }
        }
    }

    /// Also what was closed since. It could be opened again.
    fn opened(&mut self) -> impl Iterator<Item = &mut Open> {
        let closed = self.closed.iter_mut().map(|closed| &mut closed.it);
        self.open.iter_mut().chain(closed)
    }

    fn waits(&mut self, pull: &Pull, line: &str, ready: bool, at_ms: i64) {
        let line = line.to_owned();
        let mut waiting = self.waiting.iter_mut();
        if let Some(it) = waiting.find(|it| it.number == pull.number) {
            if it.ready != ready {
                it.since_ms = at_ms;
            }
            (it.line, it.ready) = (line, ready);
        } else if !self.is_open(pull.number) {
            self.waiting.push(Waiting {
                number: pull.number,
                project: pull.project.clone(),
                by: pull.by.clone(),
                line,
                ready,
                since_ms: at_ms,
            });
        }
    }

    /// An agent may be through with what its pull request was sent back for.
    pub fn may_come_back(&mut self, who: &RunId, what: &What, at_ms: i64) {
        for it in self.opened().filter(|it| it.by == *who) {
            let Some(back) = &it.sent_back else {
                continue;
            };
            it.since_ms = match what {
                What::Ends { .. } | What::Stops { .. } => at_ms,
                What::Answers { id, .. } if back.beside && *id == back.message => at_ms,
                // As if the person had said nothing.
                What::Forgets { id } if *id == back.message => it.since_ms,
                _ => continue,
            };
            it.sent_back = None;
        }
    }

    /// From when on somebody else can have the last of the `left` places in a project. Each
    /// closing holds one back for a while.
    fn free_from(&self, project: &str, left: usize) -> Option<i64> {
        let last = left.checked_sub(1)?;
        let here = |closed: &&Closed| closed.it.project == project && !closed.merged;
        let held = self.closed.iter().filter(here);
        let mut held: Vec<i64> = held.map(|closed| closed.at_ms + UNDO).collect();
        held.sort_unstable_by_key(|until_ms| Reverse(*until_ms));
        Some(held.get(last).copied().unwrap_or(i64::MIN))
    }
}

impl Open {
    fn apply(&mut self, change: &Change, at_ms: i64) {
        match change {
            Change::Stands(stands) => {
                if self.stands == Stands::Checking {
                    self.checked_ms = at_ms;
                }
                (self.stands, self.since_ms) = (*stands, at_ms);
            }
            Change::Reviewed => self.reviewed_ms = Some(at_ms),
            Change::Answered => self.answered = true,
            Change::SentBack { message, beside } => {
                self.sent_back = Some(SentBack {
                    message: message.clone(),
                    beside: *beside,
                    at_ms,
                });
                // Nobody else can see that.
                return;
            }
            _ => return,
        }
        self.changed_ms = at_ms;
    }
}

impl Story {
    pub fn pull(&self, number: u64) -> Option<&Pull> {
        let later = self.pulls.waiting.iter().chain(&self.pulls.back);
        let mut pulls = self.told.pull_requests.iter().chain(later);
        pulls.find(|pull| pull.number == number)
    }

    /// Everything the files know about the pull requests of an agent.
    pub fn pull_changes(&self, who: &RunId) -> Vec<(Time, u64, Change)> {
        let pulls = self.told.pull_requests.iter().chain(&self.pulls.waiting);
        let mut changes = Vec::new();
        for pull in pulls.filter(|pull| pull.by == *who) {
            let mut add = |at, change| changes.push((at, pull.number, change));
            if let Some(first) = pull.states.first() {
                add(first.at, Change::Opens);
            }
            for state in &pull.states {
                if state.state != Stands::Checking {
                    add(state.at, Change::Stands(state.state));
                }
            }
            if let Some(word) = &pull.last_word {
                add(word.at, Change::Reviewed);
            }
            for waits in &pull.waits {
                let (line, ready) = (waits.line.clone(), waits.ready);
                add(waits.at, Change::Waits { line, ready });
            }
        }
        changes
    }
}

impl Scene {
    fn is_at_work(&self, who: &RunId) -> bool {
        let agent = self.actor(who);
        agent.is_some_and(|agent| active(agent.run.state))
    }

    /// Everyone who is finished and wants a place, and from when on there is one.
    fn rooms(&self) -> Vec<(u64, Option<i64>)> {
        let wants = |it: &&Waiting| it.ready && self.is_at_work(&it.by);
        let mut given: Vec<&str> = Vec::new();
        let rooms = self.pulls.waiting.iter().filter(wants).map(|it| {
            let own = it.project.as_str();
            let most = self.story.pulls.project(own).and_then(|it| it.most);
            let from = match most {
                Some(most) => {
                    let open = self.pulls.open.iter().map(|it| it.project.as_str());
                    let taken = open.chain(given.iter().copied());
                    let taken = taken.filter(|project| *project == own).count();
                    let left = (most as usize).saturating_sub(taken);
                    self.pulls.free_from(own, left)
                }
                None => Some(i64::MIN),
            };
            given.extend(from.map(|_| own));
            (it.number, from)
        });
        rooms.collect()
    }
}

impl Now {
    /// What comes of it for whoever waits for a place.
    pub fn moves_on(&mut self, number: u64, change: &Change, who: &RunId, at: Time) {
        match change {
            Change::Closed => {
                let change = Change::PlaceFree;
                self.plan(at, UNDO, who, What::Pull { number, change });
            }
            Change::Merged | Change::Reopened | Change::PlaceFree => {}
            Change::Waits { ready: true, .. } => {}
            _ => return,
        }
        self.fills_places(at);
    }

    pub fn fills_places(&mut self, at: Time) {
        let now_ms = self.story.clock.real(at);
        for (number, from) in self.scene.rooms() {
            let Some(who) = self.story.pull(number).map(|pull| pull.by.clone()) else {
                continue;
            };
            let agent = self.scene.actor(&who);
            let is_stuck = agent.is_some_and(|agent| agent.run.stuck.is_some());
            match from {
                Some(from) if from <= now_ms => self.goes_in(number, &who, at),
                Some(_) if is_stuck => {
                    let because = "There's a free place now, so its fix goes in next.".into();
                    self.does(at, &who, What::Works { because });
                }
                None if !is_stuck => self.waits_again(&who, at),
                _ => {}
            }
        }
    }

    /// Somebody wanted the place back that it was going to have.
    fn waits_again(&mut self, who: &RunId, at: Time) {
        let story = self.story.clone();
        let stuck = story.agent(&who.0).and_then(|agent| agent.stuck.as_ref());
        let Some(stuck) = stuck else {
            return;
        };
        let because = "The place is taken again, so it waits.".into();
        self.does(at, who, What::Works { because });
        let stuck = What::Stuck {
            since: story.clock.moment.when(stuck.since).unwrap_or(at),
            why: stuck.agent_says.clone(),
            same: stuck.same_line.clone(),
        };
        self.does(at, who, stuck);
    }

    fn goes_in(&mut self, number: u64, who: &RunId, at: Time) {
        self.nothing_else(who);
        let opened = format!("Opened pull request {number}");
        let step = Step::new(RunStepKind::Changed, opened);
        self.does(at, who, What::Does(step));
        let then = self.story.pull(number).and_then(|pull| pull.then.clone());
        if let Some(then) = then {
            self.does(at, who, What::Tells(then));
        }
        let ends = What::Ends {
            because: format!("Pull request {number} is open."),
            report: None,
            seen: true,
        };
        self.does(at, who, ends);
        self.opens(number, who, Stands::InReview, at);
    }

    /// Its checks run, and then it stands like that.
    fn opens(&mut self, number: u64, who: &RunId, then: Stands, at: Time) {
        let change = Change::Opens;
        self.does(at, who, What::Pull { number, change });
        let change = Change::Stands(then);
        self.plan(at, CHECKS, who, What::Pull { number, change });
    }
}

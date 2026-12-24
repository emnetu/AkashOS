//! What the person decides about a pull request of the day, and how to take it back. A yes only
//! counts for exactly what they have read before it.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
};

use akash_proto::{
    DoPull, MergeWay, PlanPull, ProjectId, PullAction, PullBack, PullCheckState, PullDone,
    PullEffect, PullFiles, PullMerging, PullPlan, PullRequest, PullRequests, ReadPullFiles, RunId,
    RunState, SetPullPlaces,
};

use super::{Change, UNDO, told::Stands};
use crate::{
    Error, Result,
    day::{
        events::What,
        player::{Day, Now},
        when::Time,
    },
    random_id,
    runs::{WORDLESS, WORDS, words},
};

/// So many plans stay good at the same time.
const PLANS: usize = 64;

const NO_PROJECT: Error = Error::Missing("This project isn't there any more.");
const NOT_OPEN: &str = "This pull request isn't open any more.";
const CHANGED: &str = "Something has changed since you read this.";
const TAKEN: &str = "Its place is taken.";
const NO_LIMITS: Error = Error::Invalid("This is the sample day, so its limits stay as they are.");

/// What windows have seen stays current even when the person takes back an answer.
#[derive(Default)]
pub struct Plans {
    /// What a yes can name, the newest last.
    kept: Vec<(String, Kept)>,
    /// How each project's list read last, and its version.
    versions: HashMap<ProjectId, (u64, u64)>,
}

enum Kept {
    Plan(Box<Planned>),
    /// The way back from what the person has done.
    Back {
        number: u64,
        does: PullAction,
    },
}

struct Planned {
    asked: PlanPull,
    /// As it was then.
    pull: PullRequest,
    plan: PullPlan,
}

/// What the person's words to its agent are about.
pub struct Back {
    number: u64,
    who: RunId,
    beside: bool,
}

impl Plans {
    fn keeps(&mut self, seen: String, kept: Kept) {
        self.kept.push((seen, kept));
        let is_plan = |(_, kept): &(String, Kept)| matches!(kept, Kept::Plan(_));
        if self.kept.iter().filter(|it| is_plan(it)).count() > PLANS
            && let Some(oldest) = self.kept.iter().position(is_plan)
        {
            self.kept.remove(oldest);
        }
    }

    fn takes(&mut self, seen: &str) -> Option<Kept> {
        let place = self.kept.iter().position(|(it, _)| it == seen)?;
        Some(self.kept.remove(place).1)
    }

    /// A higher one for every list that reads differently, also after a restart.
    fn version(&mut self, list: &PullRequests, now_ms: i64) -> u64 {
        let mut hasher = DefaultHasher::new();
        let written = serde_json::to_vec(list);
        written.unwrap_or_default().hash(&mut hasher);
        let reads = hasher.finish();
        let now = u64::try_from(now_ms).unwrap_or_default();
        let project = list.project_id.clone();
        let (known, version) = self.versions.entry(project).or_insert((reads, now));
        if *known != reads {
            (*known, *version) = (reads, now.max(*version + 1));
        }
        *version
    }
}

impl Day {
    /// The pull requests of one project, as they are now.
    pub fn pulls(&self, project: &ProjectId) -> Result<PullRequests> {
        let mut all = self.all_pulls().into_iter();
        all.find(|list| list.project_id == *project)
            .ok_or(NO_PROJECT)
    }

    /// Those of every project.
    pub fn all_pulls(&self) -> Vec<PullRequests> {
        let now_ms = self.0.kernel.now_ms();
        let mut now = self.0.now();
        let lists = now.projects().into_iter().map(|(project, _)| {
            let list = now.scene.pull_requests(&project);
            PullRequests {
                version: now.plans.version(&list, now_ms),
                as_of_ms: Some(now_ms),
                ..list
            }
        });
        lists.collect()
    }

    pub fn pull_plan(&self, asked: PlanPull) -> Result<PullPlan> {
        let seen = random_id(&*self.0.kernel)?;
        let mut now = self.0.now();
        let (pull, plan) = now.planned(&asked)?;
        let shown = PullPlan {
            seen: seen.clone(),
            ..plan.clone()
        };
        let planned = Planned { asked, pull, plan };
        now.plans.keeps(seen, Kept::Plan(Box::new(planned)));
        Ok(shown)
    }

    pub fn pull_do(&self, yes: &DoPull) -> Result<PullDone> {
        let back = random_id(&*self.0.kernel)?;
        self.acts(|now, at| {
            let changed = || Error::Conflict(CHANGED.into());
            let (number, action) = match now.plans.takes(&yes.seen).ok_or_else(changed)? {
                Kept::Plan(kept) => {
                    let (pull, plan) = now.planned(&kept.asked)?;
                    if pull != kept.pull || plan != kept.plan {
                        return Err(changed());
                    }
                    if let Some(why) = plan.stops {
                        return Err(Error::Conflict(why));
                    }
                    (pull.number, kept.asked.action)
                }
                Kept::Back { number, does } => (number, does),
            };
            let pull = now.story.pull(number);
            if pull.is_none_or(|pull| pull.project != yes.project_id.0) {
                return Err(changed());
            }
            let done = now.decides(at, number, action, back)?;
            now.forget_answer();
            Ok(done)
        })
    }

    pub fn pull_places(&self, _: &SetPullPlaces) -> Result<PullRequests> {
        Err(NO_LIMITS)
    }

    pub fn pull_files(&self, _: &ReadPullFiles) -> Result<PullFiles> {
        Err(Error::Missing(Self::NO_FILES))
    }
}

impl Now {
    /// Before anybody has heard the words.
    pub fn goes_back(&self, number: u64) -> Result<Back> {
        let mut open = self.scene.pulls.open.iter();
        let it = open.find(|it| it.number == number);
        let who = it.ok_or(Error::Conflict(NOT_OPEN.into()))?.by.clone();
        // Whoever was done takes nothing else up again.
        let agent = self.scene.actor(&who);
        let beside = agent.is_some_and(|agent| agent.run.state != RunState::Reported);
        Ok(Back {
            number,
            who,
            beside,
        })
    }

    /// `heard`: everyone who has the words now.
    pub fn sends_back(&mut self, at: Time, back: Back, message: &str, heard: &[RunId]) {
        let Back {
            number,
            who,
            beside,
        } = back;
        if heard.contains(&who) {
            let message = message.to_owned();
            let change = Change::SentBack { message, beside };
            self.does(at, &who, What::Pull { number, change });
        }
    }

    /// The pull request, and what would happen now.
    fn planned(&self, asked: &PlanPull) -> Result<(PullRequest, PullPlan)> {
        let conflict = |why: &str| Err(Error::Conflict(why.into()));
        let list = self.scene.pull_requests(&asked.project_id);
        let Some(pull) = list.mine.iter().find(|pull| pull.number == asked.number) else {
            return conflict(NOT_OPEN);
        };
        if pull.head != asked.head {
            return conflict(CHANGED);
        }
        let plan = match &asked.action {
            PullAction::Merge { how } => {
                let adds = PullEffect {
                    says: "Adds it as one commit to".into(),
                    about: Some(pull.into.clone()),
                };
                PullPlan {
                    stops: self.stops(&list, pull, *how),
                    ..plan(vec![adds], None, "A second pull request can take it back.")
                }
            }
            PullAction::Close { says } => closes(&list, says.as_deref())?,
            PullAction::Answer { says } => plan(
                vec![effect("A comment on GitHub, under your name")],
                Some(words(says, WORDS).ok_or(WORDLESS)?),
                "On GitHub you can change or delete it.",
            ),
            PullAction::Reopen => return conflict("It is open already."),
            PullAction::Revert => return conflict("It hasn't gone in yet."),
        };
        Ok((pull.clone(), plan))
    }

    /// Why it can't be merged now.
    fn stops(&self, list: &PullRequests, pull: &PullRequest, how: MergeWay) -> Option<String> {
        let has = |state| pull.checks.iter().any(|check| check.state == state);
        let why = if list.merges.is_empty() {
            let mut projects = self.projects().into_iter();
            let project = projects.find(|(id, _)| *id == list.project_id);
            let name = project.map_or_else(String::new, |(_, name)| name);
            return Some(format!("The maintainers of {name} decide that."));
        } else if !list.merges.contains(&how) {
            "It can't be merged this way here."
        } else if pull.merging == PullMerging::Conflicts {
            "It has a conflict."
        } else if has(PullCheckState::Failed) {
            "One check failed."
        } else if has(PullCheckState::Running) {
            "Its checks are still running."
        } else if pull.merging != PullMerging::Clean {
            "It waits for a review."
        } else {
            return None;
        };
        Some(why.into())
    }

    /// `seen` names the way back, if there is one.
    fn decides(
        &mut self,
        at: Time,
        number: u64,
        action: PullAction,
        seen: String,
    ) -> Result<PullDone> {
        let story = self.story.clone();
        let at_ms = story.clock.real(at);
        let Some(pull) = story.pull(number) else {
            return Err(Error::Conflict(NOT_OPEN.into()));
        };
        let (change, back) = match &action {
            PullAction::Close { .. } => {
                let project = ProjectId(pull.project.clone());
                let list = self.scene.pull_requests(&project);
                let until_ms = goes_in_after(&list).map(|_| at_ms + UNDO);
                let back = (PullAction::Reopen, opens_again(&list), until_ms);
                (Change::Closed, Some(back))
            }
            PullAction::Merge { .. } => {
                let says = "A second pull request can take it back.".into();
                let back = undoes(&story.pulls.back, number);
                let back = back.map(|_| (PullAction::Revert, says, None));
                (Change::Merged, back)
            }
            PullAction::Answer { .. } => (Change::Answered, None),
            PullAction::Reopen => {
                self.has_room_for(number)?;
                (Change::Reopened, None)
            }
            PullAction::Revert => {
                let Some(other) = undoes(&story.pulls.back, number) else {
                    return Err(Error::Conflict(NOT_OPEN.into()));
                };
                self.opens(other.number, &other.by, Stands::Ready, at);
                return Ok(PullDone {
                    number,
                    did: action,
                    at_ms,
                    back: None,
                });
            }
        };
        self.does(at, &pull.by, What::Pull { number, change });
        let back = back.map(|(does, says, until_ms)| {
            let kept = Kept::Back {
                number,
                does: does.clone(),
            };
            self.plans.keeps(seen.clone(), kept);
            PullBack {
                seen,
                does,
                says,
                until_ms,
            }
        });
        Ok(PullDone {
            number,
            did: action,
            at_ms,
            back,
        })
    }

    /// Whether it can be opened again.
    fn has_room_for(&self, number: u64) -> Result<()> {
        let pulls = &self.scene.pulls;
        let mut closed = pulls.closed.iter().filter(|closed| !closed.merged);
        let Some(closed) = closed.find(|closed| closed.it.number == number) else {
            return Err(Error::Conflict("It is open already.".into()));
        };
        let project = &closed.it.project;
        let most = self.story.pulls.project(project).and_then(|it| it.most);
        let open = pulls.open.iter().filter(|it| it.project == *project);
        match most.is_some_and(|most| open.count() >= most as usize) {
            true => Err(Error::Conflict(TAKEN.into())),
            false => Ok(()),
        }
    }
}

/// The one that takes back what this one did.
fn undoes(back: &[super::Pull], number: u64) -> Option<&super::Pull> {
    back.iter().find(|it| it.takes_back == Some(number))
}

fn plan(will: Vec<PullEffect>, writes: Option<String>, way_back: &str) -> PullPlan {
    PullPlan {
        seen: String::new(),
        will,
        writes,
        way_back: way_back.into(),
        stops: None,
    }
}

fn effect(says: impl Into<String>) -> PullEffect {
    PullEffect {
        says: says.into(),
        about: None,
    }
}

fn closes(list: &PullRequests, says: Option<&str>) -> Result<PullPlan> {
    let writes = says.map(|says| words(says, WORDS).ok_or(WORDLESS));
    let writes = writes.transpose()?;
    let mut will = vec![effect("Without merging")];
    if writes.is_some() {
        will.push(effect("Your words appear below it, under your name"));
    }
    match list.places.most {
        Some(1) => will.push(effect("That frees your only place")),
        Some(most) => {
            let most = in_words(most);
            will.push(effect(format!("That frees one of your {most} places")));
        }
        None => {}
    }
    Ok(plan(will, writes, &opens_again(list)))
}

/// Who gets the place that one more closing frees. While others are free, nobody needs it.
fn goes_in_after(list: &PullRequests) -> Option<&str> {
    let free = (list.places.most? + 1).checked_sub(list.places.taken)?;
    let mut ready = list.next.iter().filter(|next| next.ready);
    let next = ready.nth(free.checked_sub(1)? as usize)?;
    Some(&next.run.name)
}

fn opens_again(list: &PullRequests) -> String {
    match goes_in_after(list) {
        Some(name) => format!("It can be opened again until {name} takes its place."),
        None => "It can be opened again.".into(),
    }
}

fn in_words(n: u32) -> String {
    const WORDS: [&str; 10] = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    let word = (n as usize).checked_sub(1).and_then(|n| WORDS.get(n));
    word.map_or_else(|| n.to_string(), |word| (*word).into())
}

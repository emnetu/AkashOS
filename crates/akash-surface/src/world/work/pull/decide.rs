//! Merging and closing. What either would do is read before anybody asks for it and stands
//! under its button. A press says yes to exactly that, once.

use akash_proto::{
    DoPull, PlanPull, ProjectId, PullAction, PullDone, PullPlan, PullRequest, PullRequests,
    PullTurn,
};
use leptos::{prelude::*, task::spawn_local};

use super::{
    AHEAD, LIST, Pulls,
    acts::{Act, Does, acts},
    offer::{Can, Offer, Plan, Went, offer},
    rows::{Did, Done, Row},
};
use crate::world::work::{service, state::Work};

const PLAN: &str = "/api/live/pulls/plan";
const DO: &str = "/api/live/pulls/do";
/// After so long it says who is waited for.
const SLOW_MS: i32 = 400;

/// A press that nobody has confirmed, or that was refused.
#[derive(Clone, PartialEq)]
pub struct Tried {
    number: u64,
    does: Does,
    went: Went,
}

/// What the service is asked for. Words go another way.
fn action(does: Does) -> Option<PullAction> {
    match does {
        Does::Merge(how) => Some(PullAction::Merge { how }),
        Does::Close => Some(PullAction::Close { says: None }),
        Does::SendBack | Does::Answer => None,
    }
}

fn done(did: &PullAction) -> Done {
    match did {
        PullAction::Merge { .. } => Done::Merged,
        PullAction::Close { .. } => Done::Closed,
        PullAction::SendBack { .. } => Done::Answered,
    }
}

impl Pulls {
    /// All there is to press for the chosen one.
    pub fn offers(&self) -> Vec<Offer> {
        let Some(row) = self.chosen.get() else {
            return Vec::new();
        };
        let (stops, pull) = (self.stops(), &row.pull);
        let one = |act: Act| {
            // Another commit makes it another question.
            let is_plan = |plan: &&Plan| {
                let of = &plan.pull;
                plan.does == act.does && of.number == pull.number && of.head == pull.head
            };
            let is_try = |one: &&Tried| one.number == pull.number && one.does == act.does;
            let went = self.tried.with(|all| Some(all.iter().find(is_try)?.went.clone()));
            self.plans.with(|all| {
                let plan = all.iter().find(is_plan);
                offer(act.clone(), stops, plan, went.as_ref())
            })
        };
        self.acts(&row).into_iter().map(one).collect()
    }

    fn acts(&self, row: &Row) -> Vec<Act> {
        let did = self.did(row.pull.number);
        let all = |now: &PullRequests| acts(row, &now.merges, &now.places, did.as_ref());
        let now = self.now;
        now.with(|now| now.as_ref().map(all).unwrap_or_default())
    }

    /// Why nobody can decide anything at GitHub now: whoever does knows how it stands.
    fn stops(&self) -> Option<&'static str> {
        let is_old = |now: &PullRequests| now.trouble.is_some();
        if self.now.with(|now| now.as_ref().is_some_and(is_old)) {
            return Some("Once GitHub answers again.");
        }
        let reads_older = self.is_older();
        reads_older.then_some("Once you have seen its newest commit.")
    }

    /// What nobody has asked about yet: for the chosen one, and then for those that need the
    /// person.
    fn unplanned(&self) -> Option<(PullRequest, Does, PullAction)> {
        if self.stops().is_some() {
            return None;
        }
        let (chosen, rows) = (self.chosen.get(), self.rows.get());
        let needs = |row: &&Row| row.pull.standing.turn == PullTurn::Yours;
        let needs = rows.iter().filter(needs).take(AHEAD);
        chosen.iter().chain(needs).find_map(|row| {
            let is_known = |does| {
                let is_it = |plan: &Plan| plan.does == does && plan.pull == row.pull;
                self.plans.with(|plans| plans.iter().any(is_it))
            };
            let mut acts = self.acts(row).into_iter();
            let next = acts.find(|act| {
                !act.waits && action(act.does).is_some() && !is_known(act.does)
            })?;
            Some((row.pull.clone(), next.does, action(next.does)?))
        })
    }

    /// Keeps what became of a press. `None`: it is over.
    fn tell(&self, number: u64, does: Does, went: Option<Went>) {
        self.tried.update(|all| {
            all.retain(|one| (one.number, one.does) != (number, does));
            all.extend(went.map(|went| Tried { number, does, went }));
        });
    }

    fn is_on_its_way(&self, number: u64, does: Does) -> bool {
        let is_it = |one: &Tried| (one.number, one.does) == (number, does);
        let is_sent = |one: &Tried| is_it(one) && one.went == Went::Sent;
        self.tried.with_untracked(|all| all.iter().any(is_sent))
    }

    /// Whoever goes on to another one has read why the last press did nothing.
    pub fn forget_refusals(&self) {
        let is_refused = |one: &Tried| matches!(one.went, Went::Refused(_));
        if self.tried.with_untracked(|all| all.iter().any(is_refused)) {
            self.tried.update(|all| all.retain(|one| !is_refused(one)));
        }
    }

    /// From now on its row says what was done.
    pub fn decided(&self, did: Did) {
        self.did.update(|all| {
            all.retain(|one| one.number != did.number);
            all.push(did);
        });
    }
}

impl Work {
    /// Reads what can be decided as soon as someone is in the project, one after the other,
    /// and again when something about it has changed.
    pub(super) fn plan_ahead(&self) {
        let (work, pulls) = (*self, self.pulls);
        let is_here = Memo::new(move |_| {
            let at = work.area.world.at.get();
            at.place == Some(work.place.key)
        });
        Effect::new(move |_| {
            let next = is_here.get().then(|| pulls.unplanned()).flatten();
            let Some(((pull, does, action), project_id)) = next.zip(work.project()) else {
                return;
            };
            if !pulls.is_planning.get_value() {
                pulls.is_planning.set_value(true);
                spawn_local(work.read_plan(project_id, pull, does, action));
            }
        });
    }

    async fn read_plan(self, project_id: ProjectId, pull: PullRequest, does: Does, action: PullAction) {
        let question = PlanPull {
            project_id,
            number: pull.number,
            head: pull.head.clone(),
            action,
        };
        let answer = service::ask::<PullPlan>(PLAN, &question, None).await;
        let is_old = matches!(&answer, Err(refused) if refused.status == Some(409));
        let says = answer.map_err(|refused| match refused.status {
            Some(404) => "AkashOS can't do this yet.".to_owned(),
            _ => refused.message,
        });
        self.pulls.is_planning.set_value(false);
        self.pulls.plans.update(|plans| {
            plans.retain(|plan| (plan.pull.number, plan.does) != (pull.number, does));
            plans.push(Plan { does, pull, says });
        });
        if is_old {
            self.read_pulls(LIST);
        }
    }

    /// Says yes to what stands under this button.
    pub fn decide(&self, does: Does) {
        let (work, pulls) = (*self, self.pulls);
        let can = |offer: &Offer| offer.does == does && offer.can == Can::Now;
        let can = untrack(|| pulls.offers()).iter().any(can);
        let chosen = pulls.chosen.get_untracked().filter(|_| can);
        let (Some(project_id), Some(Row { pull, .. })) = (self.project(), chosen) else {
            return;
        };
        let (number, head) = (pull.number, pull.head);
        let is_it = |plan: &&Plan| (plan.pull.number, plan.does) == (number, does);
        let plan = pulls.plans.with_untracked(|plans| plans.iter().find(is_it).cloned());
        let Some(Ok(plan)) = plan.map(|plan| plan.says) else {
            return;
        };
        pulls.tell(number, does, Some(Went::Sent));
        spawn_local(async move {
            let question = DoPull {
                project_id,
                seen: plan.seen,
            };
            let refused = match service::ask::<PullDone>(DO, &question, None).await {
                Ok(PullDone { did, at_ms, .. }) => {
                    pulls.tell(number, does, None);
                    return pulls.decided(Did {
                        number,
                        head,
                        what: done(&did),
                        at_ms,
                        back: Some(plan.way_back),
                    });
                }
                Err(refused) => refused,
            };
            // What was read is worth nothing any more. The next press needs a new plan.
            pulls.plans.update(|plans| {
                plans.retain(|plan| (plan.pull.number, plan.does) != (number, does));
            });
            if refused.status.is_none() {
                let why = "Nobody knows yet whether that went through.";
                pulls.tell(number, does, Some(Went::Refused(why.to_owned())));
                return work.ask_github();
            }
            pulls.tell(number, does, Some(Went::Refused(refused.message)));
            work.read_pulls(LIST);
        });
        spawn_local(async move {
            service::wait(SLOW_MS).await;
            if pulls.is_on_its_way(number, does) {
                pulls.tell(number, does, Some(Went::Slowly));
            }
        });
    }
}

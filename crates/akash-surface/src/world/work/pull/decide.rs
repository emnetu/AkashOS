//! What can be decided about the chosen one. What merging or closing it would do is read
//! before anybody asks for it, and stands under the button.

use akash_proto::{PlanPull, ProjectId, PullAction, PullPlan, PullRequest, PullRequests, PullTurn};
use leptos::{prelude::*, task::spawn_local};

use super::{
    AHEAD, LIST, Pulls,
    acts::{Act, Does, acts, way_back},
    offer::{Can, Offer, Plan, Went, offer},
    rows::Row,
};
use crate::world::work::{service, state::Work};

pub const PLAN: &str = "/api/live/pulls/plan";
const NOT_YET: &str = "AkashOS can't do this yet.";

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
        Does::SendBack | Does::Answer | Does::TakeBack => None,
    }
}

impl Pulls {
    /// What a decision is about: the chosen one, unless the lines of another are in front.
    pub fn at_hand(&self) -> Option<Row> {
        let open = self.open.with(|open| open.as_ref().map(|open| open.number));
        let is_it = |row: &Row| open.is_none_or(|open| open == row.pull.number);
        self.chosen.get().filter(is_it)
    }

    /// All there is to press for it.
    pub fn offers(&self) -> Vec<Offer> {
        let Some(row) = self.at_hand() else {
            return Vec::new();
        };
        let acts = self.acts(&row).into_iter();
        let mut offers: Vec<Offer> = acts.map(|act| self.offer(&row.pull, act)).collect();
        // One decision at a time. The others look the same until this one is through.
        if offers.iter().any(|offer| offer.can == Can::Sent) {
            for offer in &mut offers {
                if offer.can == Can::Now {
                    offer.can = Can::Soon;
                }
            }
        }
        offers
    }

    /// What leads back from what was decided about it.
    pub fn way_back(&self) -> Option<Offer> {
        let pull = self.at_hand()?.pull;
        let act = way_back(&self.did(pull.number)?)?;
        Some(self.offer(&pull, act))
    }

    /// Whether the first of them is what `Ctrl Enter` does. Only where it's the person's turn,
    /// and never for words that everybody could read.
    pub fn leads(&self, offers: &[Offer]) -> bool {
        let is_theirs = |row: &Option<Row>| {
            row.as_ref()
                .is_some_and(|row| row.pull.standing.turn == PullTurn::Yours)
        };
        let is_ready = offers.first().is_some_and(|first| {
            first.does != Does::Answer && matches!(first.can, Can::Now | Can::Sent)
        });
        is_ready && self.chosen.with(is_theirs)
    }

    fn offer(&self, pull: &PullRequest, act: Act) -> Offer {
        // Another commit makes it another question.
        let is_plan = |plan: &&Plan| {
            let of = &plan.pull;
            plan.does == act.does && of.number == pull.number && of.head == pull.head
        };
        let is_try = |one: &&Tried| one.number == pull.number && one.does == act.does;
        let plan = self.plans.with(|all| all.iter().find(is_plan).cloned());
        let went = self
            .tried
            .with(|all| all.iter().find(is_try).map(|one| one.went.clone()));
        offer(act, self.stops(), plan.as_ref(), went.as_ref())
    }

    fn acts(&self, row: &Row) -> Vec<Act> {
        let did = self.did(row.pull.number);
        let all = |now: &PullRequests| acts(row, &now.merges, &now.places, did.as_ref());
        let now = self.now;
        now.with(|now| now.as_ref().map(all).unwrap_or_default())
    }

    /// Why nobody can decide anything at GitHub now: whoever does knows how it stands.
    fn stops(&self) -> Option<&'static str> {
        if self.is_down.get() {
            return Some("Once AkashOS answers again.");
        }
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
            let next =
                acts.find(|act| !act.waits && action(act.does).is_some() && !is_known(act.does))?;
            Some((row.pull.clone(), next.does, action(next.does)?))
        })
    }

    /// The yes to what stands under this button now.
    pub fn seen(&self, number: u64, does: Does) -> Option<String> {
        let is_it = |plan: &&Plan| (plan.pull.number, plan.does) == (number, does);
        self.plans.with_untracked(|plans| {
            let plan = plans.iter().find(is_it)?;
            Some(plan.says.as_ref().ok()?.seen.clone())
        })
    }

    /// A yes works once, whatever became of it.
    pub fn use_up(&self, number: u64, does: Does) {
        self.plans.update(|plans| {
            plans.retain(|plan| (plan.pull.number, plan.does) != (number, does));
        });
    }

    /// Keeps what became of a press. `None`: it is over.
    pub fn tell(&self, number: u64, does: Does, went: Option<Went>) {
        self.tried.update(|all| {
            all.retain(|one| (one.number, one.does) != (number, does));
            all.extend(went.map(|went| Tried { number, does, went }));
        });
    }

    pub fn went(&self, number: u64, does: Does) -> Option<Went> {
        let is_it = |one: &&Tried| (one.number, one.does) == (number, does);
        self.tried
            .with(|all| all.iter().find(is_it).map(|one| one.went.clone()))
    }

    /// Whoever goes on to another one has read why the last press did nothing.
    pub fn forget_refusals(&self) {
        let is_refused = |one: &Tried| matches!(one.went, Went::Refused(_));
        if self.tried.with_untracked(|all| all.iter().any(is_refused)) {
            self.tried.update(|all| all.retain(|one| !is_refused(one)));
        }
    }

    /// What nobody could say is asked again. What AkashOS can't do yet stays as it is.
    pub fn forget_failures(&self) {
        let is_failed = |plan: &Plan| plan.says.as_ref().is_err_and(|why| why != NOT_YET);
        if self.plans.with_untracked(|all| all.iter().any(is_failed)) {
            self.plans.update(|all| all.retain(|plan| !is_failed(plan)));
        }
    }
}

impl Work {
    /// Reads what can be decided as soon as someone is in the project, one after the other,
    /// and again when something about it has changed.
    pub fn plan_ahead(&self) {
        let (work, pulls) = (*self, self.pulls);
        Effect::new(move |was_down: Option<bool>| {
            let is_down = pulls.is_down.get();
            if was_down == Some(true) && !is_down {
                pulls.forget_failures();
            }
            let is_free = pulls.is_here.get() && !pulls.is_planning.get_value();
            let next = pulls.unplanned().filter(|_| is_free);
            if let Some(((pull, does, action), project_id)) = next.zip(work.pull_project()) {
                pulls.is_planning.set_value(true);
                spawn_local(work.read_plan(project_id, pull, does, action));
            }
            is_down
        });
    }

    async fn read_plan(
        self,
        project_id: ProjectId,
        pull: PullRequest,
        does: Does,
        action: PullAction,
    ) {
        let question = PlanPull {
            project_id,
            number: pull.number,
            head: pull.head.clone(),
            action,
        };
        let answer = service::ask::<PullPlan>(PLAN, &question, None).await;
        let is_old = matches!(&answer, Err(refused) if refused.status == Some(409));
        let says = answer.map_err(|refused| match refused.status {
            Some(404) => NOT_YET.to_owned(),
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
}

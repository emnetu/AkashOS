//! The people named before sending. The service expands a team, not the first
//! agent in it. Naming agents individually can also wake a finished agent.

use akash_proto::{MessageState, Run, RunAudience, RunId, RunSay, RunState};
use leptos::prelude::*;

use super::Crew;

#[derive(Clone, PartialEq)]
pub(super) struct Address {
    pub anchor: RunId,
    pub to: RunAudience,
    pub pull: Option<u64>,
    pub ids: Vec<RunId>,
    pub who: String,
}

pub(super) fn one(id: RunId) -> RunAudience {
    RunAudience::Runs { runs: vec![id] }
}

pub(super) fn members<'a>(all: &'a [Run], to: &RunAudience) -> Vec<&'a Run> {
    if let RunAudience::Runs { runs } = to {
        return runs
            .iter()
            .filter_map(|id| all.iter().find(|run| run.run_id == *id))
            .collect();
    }
    let mut chosen = Vec::new();
    for run in all {
        if run.project_id.is_none() {
            continue;
        }
        let mut root = run;
        let mut in_tree = false;
        for _ in 0..akash_proto::RUN_LEVELS {
            if matches!(to, RunAudience::Tree { run } if *run == root.run_id) {
                in_tree = true;
            }
            let Some(parent) = root.under.as_ref() else {
                break;
            };
            let Some(next) = all
                .iter()
                .find(|r| r.run_id == *parent && r.project_id == run.project_id)
            else {
                break;
            };
            root = next;
        }
        if root.under.is_some()
            || matches!(
                root.state,
                RunState::Applied | RunState::Stopped | RunState::Failed
            )
        {
            continue;
        }
        let receives = match to {
            RunAudience::Everyone => true,
            RunAudience::Project { project_id } => run.project_id.as_ref() == Some(project_id),
            RunAudience::Tree { .. } => in_tree,
            RunAudience::Runs { .. } => unreachable!(),
        };
        if receives {
            chosen.push(run);
        }
    }
    chosen
}

fn named(names: &[String]) -> String {
    match names {
        [] => "nobody".to_owned(),
        [one] => one.clone(),
        [first @ .., last] if first.len() <= 3 => format!("{} and {last}", first.join(", ")),
        many => format!("{} and {} more", many[..3].join(", "), many.len() - 3),
    }
}

pub(in super::super) fn when(run: &Run, named: bool) -> &'static str {
    match run.state {
        RunState::NeedsYou => "After your answer.",
        RunState::Working => "After this step.",
        _ if named => "Goes on with your words.",
        _ => "When it goes on.",
    }
}

pub(in super::super) fn waiting(run: &Run) -> usize {
    run.messages
        .iter()
        .filter(|m| m.state == MessageState::Queued)
        .count()
}

impl Address {
    pub fn same_as(&self, other: &Self) -> bool {
        if self.pull != other.pull {
            return false;
        }
        match (&self.to, &other.to) {
            (RunAudience::Runs { runs: a }, RunAudience::Runs { runs: b }) => {
                a.len() == b.len() && a.iter().all(|id| b.contains(id))
            }
            _ => self.to == other.to,
        }
    }

    pub fn new(crew: Crew, anchor: RunId, to: RunAudience, pull: Option<u64>) -> Self {
        let (ids, who) = crew.runs.with_untracked(|all| {
            let people = members(all, &to);
            let ids = people.iter().map(|r| r.run_id.clone()).collect::<Vec<_>>();
            let n = ids.len();
            let who = match (&to, people.first()) {
                (RunAudience::Everyone, Some(_)) => format!("all {n}, in every project"),
                (RunAudience::Project { .. }, Some(run)) => format!("all {n} in {}", run.project),
                (RunAudience::Tree { .. }, Some(_)) => {
                    let name = people
                        .iter()
                        .find(|r| r.run_id == anchor)
                        .map(|r| r.name.as_str());
                    format!("{} and their agents ({n})", name.unwrap_or("this agent"))
                }
                _ => named(&people.iter().map(|run| crew.name(run)).collect::<Vec<_>>()),
            };
            (ids, who)
        });
        Self {
            anchor,
            to,
            pull,
            ids,
            who,
        }
    }

    pub fn next(&self, crew: Crew) -> Option<Self> {
        if self.pull.is_some() {
            return None;
        }
        let run = crew.find(&self.anchor)?;
        let mut scopes = vec![one(self.anchor.clone())];
        if crew
            .runs
            .with_untracked(|all| all.iter().any(|r| r.under.as_ref() == Some(&self.anchor)))
        {
            scopes.push(RunAudience::Tree {
                run: self.anchor.clone(),
            });
        }
        if let Some(project_id) = run.project_id {
            scopes.push(RunAudience::Project { project_id });
        }
        scopes.push(RunAudience::Everyone);
        let at = scopes
            .iter()
            .position(|to| *to == self.to)
            .map_or(0, |at| at + 1);
        scopes
            .into_iter()
            .skip(at)
            .map(|to| Self::new(crew, self.anchor.clone(), to, None))
            .find(|next| !next.ids.is_empty())
    }

    pub fn toggled(&self, crew: Crew, id: RunId) -> Self {
        let mut runs = self.ids.clone();
        if runs.contains(&id) {
            runs.retain(|one| *one != id);
        } else {
            runs.push(id);
        }
        let anchor = runs.first().unwrap_or(&self.anchor).clone();
        Self::new(crew, anchor, RunAudience::Runs { runs }, None)
    }

    pub fn check(&self, all: &[Run]) -> Result<(), &'static str> {
        if self.ids.is_empty() {
            return Err("Nobody is selected. Choose who should hear this.");
        }
        if self.pull.is_some() && self.to != one(self.anchor.clone()) {
            return Err("A note about a pull request is for its agent only.");
        }
        let now = members(all, &self.to);
        if now.len() != self.ids.len()
            || now.iter().any(|r| !self.ids.contains(&r.run_id))
            || self
                .ids
                .iter()
                .enumerate()
                .any(|(at, id)| self.ids[..at].contains(id))
            || matches!(&self.to, RunAudience::Runs { runs } if runs != &self.ids)
        {
            return Err("The recipients have changed. Choose who should hear this again.");
        }
        if now.iter().any(|run| run.project_id.is_none()) {
            return Err(
                "One of these projects is no longer shared. Choose who should hear this again.",
            );
        }
        Ok(())
    }

    pub fn request(&self, all: &[Run], text: &str) -> Result<RunSay, &'static str> {
        self.check(all)?;
        let text = text.trim();
        if text.is_empty() {
            return Err("Write something first.");
        }
        if text.chars().count() > 4000 {
            return Err("The message can have at most 4,000 characters.");
        }
        Ok(RunSay {
            to: self.to.clone(),
            text: text.into(),
            pull: self.pull,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::agents::sample;

    #[test]
    fn a_branch_reaches_its_children_not_its_siblings_or_other_projects() {
        let mut top = sample::kite();
        top.project_id = Some(akash_proto::ProjectId("harbour".into()));
        let mut first = top.clone();
        first.run_id = RunId("first".into());
        first.under = Some(top.run_id.clone());
        let mut sibling = first.clone();
        sibling.run_id = RunId("sibling".into());
        let mut last = first.clone();
        last.run_id = RunId("last".into());
        last.under = Some(first.run_id.clone());
        let mut another = top.clone();
        another.run_id = RunId("another".into());
        another.project_id = Some(akash_proto::ProjectId("labels".into()));
        let tree = RunAudience::Tree {
            run: first.run_id.clone(),
        };
        let project = RunAudience::Project {
            project_id: top.project_id.clone().unwrap(),
        };
        let all = [last, sibling, first, top, another];
        assert_eq!(members(&all, &tree), [&all[0], &all[2]]);
        assert_eq!(members(&all, &project).len(), 4);
        assert_eq!(members(&all, &RunAudience::Everyone).len(), 5);
    }

    #[test]
    fn a_draft_cannot_gain_a_recipient_or_widen_a_private_subject() {
        let mut run = sample::kite();
        run.project_id = Some(akash_proto::ProjectId("harbour".into()));
        let mut target = Address {
            anchor: run.run_id.clone(),
            to: one(run.run_id.clone()),
            pull: Some(31),
            ids: vec![run.run_id.clone()],
            who: run.name.clone(),
        };
        let mut all = vec![run];
        let mut other = target.clone();
        other.pull = Some(32);
        assert!(!target.same_as(&other));
        other.pull = None;
        assert!(!target.same_as(&other));
        other.to = RunAudience::Everyone;
        assert!(!target.same_as(&other));
        let note = target.request(&all, "  Try again ").unwrap();
        assert_eq!(note.text, "Try again");
        assert_eq!(note.pull, Some(31));
        assert!(target.request(&all, " ").is_err());
        assert!(target.request(&all, &"a".repeat(4001)).is_err());
        target.to = RunAudience::Everyone;
        assert!(target.request(&all, "Try again").is_err());
        target.pull = None;
        assert!(target.request(&all, "Try again").is_ok());
        let mut new = all[0].clone();
        new.run_id = RunId("new".into());
        all.push(new);
        target.to = RunAudience::Everyone;
        assert!(target.request(&all, "Try again").is_err());
        target.to = one(all[0].run_id.clone());
        assert!(target.request(&all[1..], "Try again").is_err());
    }

    #[test]
    fn a_named_draft_follows_the_same_people_in_either_order_but_not_a_broadcast() {
        let run = sample::kite();
        let other = RunId("other".into());
        let ids = vec![run.run_id.clone(), other.clone()];
        let saved = Address {
            anchor: run.run_id,
            to: RunAudience::Runs { runs: ids.clone() },
            pull: None,
            ids,
            who: "Both".into(),
        };
        let mut reopened = saved.clone();
        reopened.anchor = other.clone();
        reopened.ids.reverse();
        reopened.to = RunAudience::Runs {
            runs: reopened.ids.clone(),
        };
        assert!(saved.same_as(&reopened));
        reopened.to = one(other);
        assert!(!saved.same_as(&reopened));
        reopened.to = RunAudience::Everyone;
        assert!(!saved.same_as(&reopened));
    }

    #[test]
    fn only_the_top_ends_a_tree_and_readers_get_the_words_too() {
        let mut top = sample::kite();
        top.project_id = Some(akash_proto::ProjectId("harbour".into()));
        top.state = RunState::Ready;
        let mut child = top.clone();
        child.run_id = RunId("child".into());
        child.under = Some(top.run_id.clone());
        child.state = RunState::Reported;
        child.may_change = akash_proto::MayChange::Nothing;
        let mut all = [top, child];
        assert_eq!(members(&all, &RunAudience::Everyone).len(), 2);
        for state in [RunState::Applied, RunState::Stopped, RunState::Failed] {
            all[0].state = state;
            assert!(members(&all, &RunAudience::Everyone).is_empty());
            assert_eq!(members(&all, &one(all[1].run_id.clone())), [&all[1]]);
        }
    }
}

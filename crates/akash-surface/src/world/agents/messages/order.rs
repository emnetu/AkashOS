//! A message can belong to a replayed day. History orders the person's other
//! actions; an apply has no history number and can only be undone by run id.

use akash_proto::{Actor, Deed, HistoryTarget, MessageId, PastChange, Run, RunId, RunState, RunStepKind};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use super::{Crew, Mail, live};
use crate::world::{agents::review, state::Key};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Action {
    Words(MessageId),
    Applied { run: RunId, step: u32, at_ms: i64 },
}

impl Action {
    fn applied(run: &Run) -> Option<Self> {
        (run.can_undo && run.under.is_none() && run.state == RunState::Applied
            && run.last.kind == RunStepKind::Applied).then(|| Self::Applied {
            run: run.run_id.clone(),
            step: run.last.seq,
            at_ms: run.last.at_ms,
        })
    }
}

#[derive(Clone)]
pub(super) struct Last {
    pub turn: Key,
    pub head: Result<u64, String>,
    pub action: Action,
}

#[derive(Debug, PartialEq, Eq)]
enum Next {
    Agent,
    Change(u64),
    Other,
}

/// After undoing a tick the receipt can already point at a change *before* the message.
/// Use the exact history entry, not a second tick that would make yet another change.
fn next(before: u64, change: Option<&PastChange>, shown: Option<&Deed>) -> Result<Next, &'static str> {
    let newer = change.filter(|c| c.seq > before);
    match shown {
        Some(Deed::ActOnItem { id, .. }) => {
            return newer
                .filter(|c| matches!(&c.target, HistoryTarget::Item { id: item, .. } if item == id))
                .map(|c| Next::Change(c.seq))
                .ok_or("That item doesn't match the latest change. Choose what to undo in What changed.");
        }
        Some(Deed::Undo { change: Some(seq) }) if newer.is_some_and(|c| c.seq != *seq) => {
            return Err("Something else changed since. Choose what to undo in What changed.");
        }
        Some(Deed::Undo { .. }) | None => {}
        Some(_) => return Ok(Next::Other),
    }
    Ok(newer.map_or(Next::Agent, |c| Next::Change(c.seq)))
}

async fn latest() -> Result<Option<PastChange>, String> {
    match live::get::<Option<PastChange>>("/api/history/next").await {
        Ok(None) => Ok(None),
        Ok(Some(change)) if change.by == Actor::Person && change.can_undo && change.undoes.is_none() => Ok(Some(change)),
        Ok(Some(_)) => Err("The latest change isn’t one you can undo.".into()),
        Err(e) => Err(e.message),
    }
}

pub(super) async fn head() -> Result<u64, String> {
    Ok(latest().await?.map_or(0, |c| c.seq))
}

impl Mail {
    pub(super) fn remember(self, last: Last) {
        // Confirmations need not come back in the order of the presses.
        self.order.update_value(|all| {
            let at = all.partition_point(|entry| entry.turn < last.turn);
            all.insert(at, last);
        });
    }

    pub(in super::super) fn applied(self, run: &Run, turn: Key, head: Option<Result<u64, String>>) {
        self.order.update_value(|all| {
            all.retain(|entry| !matches!(&entry.action, Action::Applied { run: id, .. } if *id == run.run_id));
        });
        if let (Some(action), Some(head)) = (Action::applied(run), head) {
            self.remember(Last { turn, action, head });
        }
    }

    pub(super) fn forget(self, action: &Action) {
        self.order.update_value(|all| all.retain(|entry| entry.action != *action));
    }

    pub(in super::super) fn take_back(self, crew: Crew, in_review: impl FnOnce(&RunId) -> bool + 'static) -> bool {
        if self.busy.get_untracked() { return true }
        let Some(last) = self.order.with_value(|all| all.last().cloned()) else {
            return false;
        };
        let world = crew.world;
        let undo = world.said.with_untracked(|said| said.as_ref()?.undo.clone());
        if matches!(&undo, Some(deed) if !matches!(deed, Deed::Undo { .. } | Deed::ActOnItem { .. })) {
            return false;
        }
        if !crew.pending.with_untracked(std::collections::HashSet::is_empty) {
            world.say("Wait for the agent’s reply before undoing.", None);
            return true;
        }
        let Ok(before) = last.head else {
            world.trouble("The order of changes wasn’t confirmed. Use the button beside what you want to take back.");
            return true;
        };
        self.busy.set(true);
        let store = self.store.get_value();
        spawn_local(async move {
            let change = latest().await;
            if self.store.get_value() != store {
                return;
            }
            self.busy.set(false);
            if !crew.pending.with_untracked(std::collections::HashSet::is_empty)
                || !self.order.with_value(|all| all.last().is_some_and(|item| item.turn == last.turn))
                || world.said.with_untracked(|said| said.as_ref()?.undo.clone()) != undo
            {
                return world.trouble("Something changed while checking. Check what to undo.");
            }
            match change.and_then(|change| next(before, change.as_ref(), undo.as_ref()).map_err(String::from)) {
                Err(why) => return world.trouble(why),
                Ok(Next::Change(seq)) => {
                    world.said.set(None);
                    return world.run(Deed::Undo { change: Some(seq) });
                }
                Ok(Next::Other) => return world.undo(),
                Ok(Next::Agent) => {}
            }
            world.said.set(None);
            match &last.action {
                Action::Words(id) => self.withdraw(crew, id.clone()),
                Action::Applied { run, .. } => {
                    if crew.find(run).as_ref().and_then(Action::applied).as_ref() != Some(&last.action) {
                        self.forget(&last.action);
                        return world.trouble("That result changed. Review it before taking anything out.");
                    }
                    if in_review(run) {
                        return;
                    }
                    let id = run.clone();
                    crew.request(id.clone(), async move {
                        let result = review::undo(id.clone()).await?;
                        if self.store.get_value() != store {
                            return Err("The store changed while taking out that result.".into());
                        }
                        if result.run.run_id != id {
                            return Err("That reply was for a different agent.".into());
                        }
                        self.forget(&last.action);
                        world.say(result.run.because.clone(), None);
                        Ok(result.run)
                    });
                }
            }
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use akash_proto::{ItemAction, ItemKind};
    use crate::world::agents::sample;

    #[test]
    fn undo_the_tick_then_the_message_without_touching_the_previous_change() {
        let tick = PastChange {
            seq: 8,
            at_ms: 10,
            by: Actor::Person,
            sentence: "Done: pack the labels".into(),
            name: None,
            target: HistoryTarget::Item { id: "labels".into(), kind: ItemKind::Todo },
            can_undo: true,
            since: None,
            removed: false,
            undoes: None,
            bin_until_ms: None,
        };
        let receipt = |seq| Deed::Undo { change: Some(seq) };
        let untick = Deed::ActOnItem { id: "labels".into(), action: ItemAction::SetDone { done: false } };
        for shown in [Some(&receipt(8)), Some(&untick), None] {
            assert_eq!(next(6, Some(&tick), shown), Ok(Next::Change(8)));
        }
        assert!(next(6, Some(&tick), Some(&receipt(7))).is_err());
        let different = Deed::ActOnItem { id: "ticket".into(), action: ItemAction::SetDone { done: false } };
        assert!(next(6, Some(&tick), Some(&different)).is_err());
        assert!(next(8, Some(&tick), Some(&untick)).is_err());
        let earlier = PastChange { seq: 6, ..tick };
        assert_eq!(next(6, Some(&earlier), Some(&receipt(6))), Ok(Next::Agent));
        assert_eq!(next(0, None, None), Ok(Next::Agent));
    }

    #[test]
    fn a_second_apply_even_of_the_same_run_is_not_the_change_to_undo() {
        let mut run = sample::kite();
        run.state = RunState::Applied;
        run.can_undo = true;
        run.last.kind = RunStepKind::Applied;
        let first = Action::applied(&run).unwrap();
        run.last.seq += 1;
        assert_ne!(Action::applied(&run), Some(first));
        run.last.kind = RunStepKind::Undone;
        assert_eq!(Action::applied(&run), None);
        run.last.kind = RunStepKind::Applied;
        run.under = Some(RunId("lead".into()));
        assert_eq!(Action::applied(&run), None);
    }
}

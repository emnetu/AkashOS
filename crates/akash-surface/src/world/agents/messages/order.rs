//! A message can belong to a replayed day. Compare History numbers, not clocks.
//! A project change has no such number and must not expose an older Undo.

use akash_proto::{
    Actor, Deed, HistoryTarget, MessageId, PastChange, QuestionId, Run, RunAnswerUndo, RunId,
    RunState, RunStepKind,
};
use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use super::{Crew, Mail, live};
use crate::world::{agents::review, state::Key};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Action {
    Words(MessageId),
    Answer { run: RunId, question: QuestionId },
    Applied { run: RunId, step: u32, at_ms: i64 },
    Elsewhere { how: String, by: Option<Deed> },
}

impl Action {
    fn undo_on_line(&self, shown: &Deed) -> bool {
        // Closing a draft or a pull request gives the line its own way back,
        // even if the last change on disk came from somewhere else.
        if matches!(shown, Deed::OpenFile { .. } | Deed::ReopenPull { .. }) {
            return true;
        }
        match self {
            Self::Answer { .. } if matches!(shown, Deed::UndoSampleAnswer { .. }) => false,
            Self::Elsewhere { by, .. } => by.as_ref() == Some(shown),
            _ => !matches!(shown, Deed::Undo { .. } | Deed::ActOnItem { .. }),
        }
    }

    fn applied(run: &Run) -> Option<Self> {
        (run.can_undo
            && run.under.is_none()
            && run.state == RunState::Applied
            && run.last.kind == RunStepKind::Applied)
            .then(|| Self::Applied {
                run: run.run_id.clone(),
                step: run.last.seq,
                at_ms: run.last.at_ms,
            })
    }
}

#[derive(Clone)]
pub(super) struct Last {
    pub turn: Key,
    pub head: Option<Result<u64, String>>,
    pub action: Action,
}

#[derive(Debug, PartialEq)]
enum Next<'a> {
    Local(&'a Action),
    Change(u64),
}

/// After undoing a tick the receipt can already point at a change *before* the message.
/// Use the exact history entry, not a second tick that would make yet another change.
fn next<'a>(
    action: &'a Action,
    before: u64,
    change: Option<&PastChange>,
    shown: Option<&Deed>,
) -> Result<Next<'a>, &'static str> {
    let newer = change.filter(|c| c.seq > before);
    if newer.is_none() && matches!(action, Action::Elsewhere { .. }) {
        return Ok(Next::Local(action));
    }
    match shown {
        Some(Deed::UndoSampleAnswer { run, question }) if matches!(action, Action::Answer { run: id, question: q } if run == id && question == q) =>
            {}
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
        Some(_) => {
            return Err("Something else changed since. Choose what to undo in What changed.");
        }
    }
    Ok(newer.map_or(Next::Local(action), |c| Next::Change(c.seq)))
}

async fn latest() -> Result<Option<PastChange>, String> {
    match live::get::<Option<PastChange>>("/api/history/next").await {
        Ok(None) => Ok(None),
        Ok(Some(change))
            if change.by == Actor::Person && change.can_undo && change.undoes.is_none() =>
        {
            Ok(Some(change))
        }
        Ok(Some(_)) => Err("The latest change isn’t one you can undo.".into()),
        Err(e) => Err(e.message),
    }
}

pub(in super::super) async fn head() -> Result<u64, String> {
    Ok(latest().await?.map_or(0, |c| c.seq))
}

impl Mail {
    pub(in super::super) fn answered(
        self,
        turn: Key,
        head: Result<u64, String>,
        receipt: &RunAnswerUndo,
    ) -> bool {
        self.remember(Last {
            turn,
            head: Some(head),
            action: Action::Answer {
                run: receipt.run_id.clone(),
                question: receipt.question_id.clone(),
            },
        });
        self.last_answer(receipt).is_some()
    }

    pub(in super::super) fn last_answer(
        self,
        receipt: &RunAnswerUndo,
    ) -> Option<Result<u64, String>> {
        self.order.with_value(|all| {
            let last = all.last()?;
            match &last.action {
                Action::Answer { run, question }
                    if run == &receipt.run_id && question == &receipt.question_id =>
                {
                    last.head.clone()
                }
                _ => None,
            }
        })
    }

    /// Use exactly the same ordering as Ctrl Z when naming the next Undo in History.
    pub(in super::super) fn answer_is_next(self, history: Option<&PastChange>) -> bool {
        self.order.with_value(|all| {
            all.last().is_some_and(|last| {
                let Some(Ok(before)) = last.head.as_ref() else {
                    return false;
                };
                matches!(
                    next(&last.action, *before, history, None),
                    Ok(Next::Local(Action::Answer { .. }))
                )
            })
        })
    }

    pub(in super::super) fn undid_answer(self, receipt: &RunAnswerUndo) {
        self.forget(&Action::Answer {
            run: receipt.run_id.clone(),
            question: receipt.question_id.clone(),
        });
    }

    pub(super) fn remember(self, last: Last) {
        // Confirmations need not come back in the order of the presses.
        self.order.update_value(|all| {
            if matches!(last.action, Action::Elsewhere { .. }) {
                all.clear();
            }
            let at = all.partition_point(|entry| entry.turn < last.turn);
            all.insert(at, last);
        });
    }

    pub(in super::super) fn elsewhere(
        self,
        turn: Key,
        how: String,
        by: Option<Deed>,
    ) -> impl Future<Output = ()> {
        // Stop Ctrl Z here immediately, including while History is still answering.
        self.remember(Last {
            turn,
            head: None,
            action: Action::Elsewhere { how, by },
        });
        async move {
            let before = head().await;
            self.order.update_value(|all| {
                if let Some(entry) = all.iter_mut().find(|entry| entry.turn == turn) {
                    entry.head = Some(before);
                }
            });
        }
    }

    /// While the order is unknown, never promise the key for an older change.
    pub(in super::super) fn history_is_next(self, seq: u64) -> bool {
        self.order.with_value(|all| {
            all.last()
                .is_none_or(|last| matches!(last.head, Some(Ok(before)) if seq > before))
        })
    }

    pub(in super::super) fn applied(self, run: &Run, turn: Key, head: Option<Result<u64, String>>) {
        self.order.update_value(|all| {
            all.retain(|entry| !matches!(&entry.action, Action::Applied { run: id, .. } if *id == run.run_id));
        });
        if head.is_some()
            && let Some(action) = Action::applied(run)
        {
            self.remember(Last { turn, action, head });
        }
    }

    pub(super) fn forget(self, action: &Action) {
        self.order
            .update_value(|all| all.retain(|entry| entry.action != *action));
    }

    pub(in super::super) fn take_back(
        self,
        crew: Crew,
        in_review: impl FnOnce(&RunId) -> bool + 'static,
    ) -> bool {
        if self.busy.get_untracked() {
            return true;
        }
        let Some(last) = self.order.with_value(|all| all.last().cloned()) else {
            return false;
        };
        let world = crew.world;
        let undo = world
            .said
            .with_untracked(|said| said.as_ref()?.undo.clone());
        if undo
            .as_ref()
            .is_some_and(|deed| last.action.undo_on_line(deed))
        {
            return false;
        }
        if !crew
            .pending
            .with_untracked(std::collections::HashSet::is_empty)
        {
            world.say("Wait for the agent’s reply before undoing.", None);
            return true;
        }
        let Some(Ok(before)) = last.head else {
            if let Action::Elsewhere { how, .. } = last.action {
                world.say(how, None);
            } else {
                world.trouble("The order of changes wasn’t confirmed. Use the button beside what you want to take back.");
            }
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
            if !crew
                .pending
                .with_untracked(std::collections::HashSet::is_empty)
                || !self
                    .order
                    .with_value(|all| all.last().is_some_and(|item| item.turn == last.turn))
                || world
                    .said
                    .with_untracked(|said| said.as_ref()?.undo.clone())
                    != undo
            {
                return world.trouble("Something changed while checking. Check what to undo.");
            }
            match change.and_then(|change| {
                next(&last.action, before, change.as_ref(), undo.as_ref()).map_err(String::from)
            }) {
                Err(why) => world.trouble(why),
                Ok(Next::Change(seq)) => {
                    world.said.set(None);
                    world.run(Deed::Undo { change: Some(seq) });
                }
                Ok(Next::Local(Action::Elsewhere { how, .. })) => world.say(how.clone(), None),
                Ok(Next::Local(Action::Answer { run, question })) => {
                    world.run(Deed::UndoSampleAnswer {
                        run: run.clone(),
                        question: question.clone(),
                    });
                }
                Ok(Next::Local(Action::Words(id))) => {
                    world.said.set(None);
                    self.withdraw(crew, id.clone());
                }
                Ok(Next::Local(Action::Applied { run, .. })) => {
                    world.said.set(None);
                    self.take_out(crew, run, last.action.clone(), in_review);
                }
            }
        });
        true
    }

    fn take_out(
        self,
        crew: Crew,
        run: &RunId,
        action: Action,
        in_review: impl FnOnce(&RunId) -> bool,
    ) {
        let world = crew.world;
        if crew.find(run).as_ref().and_then(Action::applied).as_ref() != Some(&action) {
            self.forget(&action);
            return world.trouble("That result changed. Review it before taking anything out.");
        }
        if in_review(run) {
            return;
        }
        let store = self.store.get_value();
        let id = run.clone();
        crew.request(id.clone(), async move {
            let result = review::undo(id.clone()).await?;
            if self.store.get_value() != store {
                return Err("The store changed while taking out that result.".into());
            }
            if result.run.run_id != id {
                return Err("That reply was for a different agent.".into());
            }
            self.forget(&action);
            world.say(result.run.because.clone(), None);
            Ok(result.run)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::agents::sample;
    use akash_proto::{ItemAction, ItemKind};

    fn tick(seq: u64) -> PastChange {
        PastChange {
            seq,
            at_ms: 10,
            by: Actor::Person,
            sentence: "Done: pack the labels".into(),
            name: None,
            target: HistoryTarget::Item {
                id: "labels".into(),
                kind: ItemKind::Todo,
            },
            can_undo: true,
            since: None,
            removed: false,
            undoes: None,
            bin_until_ms: None,
        }
    }

    #[test]
    fn a_later_history_change_precedes_the_sample_answer_even_after_its_line_is_gone() {
        let undo = Deed::UndoSampleAnswer {
            run: RunId("larch".into()),
            question: QuestionId("1".into()),
        };
        let answer = Action::Answer {
            run: RunId("larch".into()),
            question: QuestionId("1".into()),
        };
        assert!(!answer.undo_on_line(&undo));
        for line in [Some(&undo), None] {
            assert_eq!(next(&answer, 7, Some(&tick(8)), line), Ok(Next::Change(8)));
            assert_eq!(
                next(&answer, 7, Some(&tick(7)), line),
                Ok(Next::Local(&answer))
            );
            assert_eq!(next(&answer, 7, None, line), Ok(Next::Local(&answer)));
        }
    }

    #[test]
    fn only_a_confirmed_answer_ahead_of_history_and_other_actions_is_next() {
        let owner = Owner::new();
        owner.set();
        let mail = Mail::new();
        let local = RunAnswerUndo {
            run_id: RunId("larch".into()),
            question_id: QuestionId("1".into()),
            seen: "choice".into(),
        };
        assert!(!mail.answer_is_next(None));
        mail.answered(1, Err("History unavailable".into()), &local);
        assert!(!mail.answer_is_next(None));
        mail.answered(2, Ok(7), &local);
        assert!(mail.answer_is_next(None));
        assert!(mail.answer_is_next(Some(&tick(7))));
        assert!(!mail.answer_is_next(Some(&tick(8))));
        let mut revised = local.clone();
        revised.question_id = QuestionId("2".into());
        assert!(mail.last_answer(&revised).is_none());
        mail.remember(Last {
            turn: 3,
            head: Some(Ok(7)),
            action: Action::Words(MessageId("later".into())),
        });
        assert!(!mail.answer_is_next(Some(&tick(7))));
    }

    #[test]
    fn undo_the_tick_then_the_message_without_touching_the_previous_change() {
        let words = Action::Words(MessageId("message".into()));
        let tick = tick(8);
        let next = |before, change: Option<&PastChange>, shown: Option<&Deed>| {
            next(&words, before, change, shown)
        };
        let receipt = |seq| Deed::Undo { change: Some(seq) };
        let untick = Deed::ActOnItem {
            id: "labels".into(),
            action: ItemAction::SetDone { done: false },
        };
        for shown in [Some(&receipt(8)), Some(&untick), None] {
            assert_eq!(next(6, Some(&tick), shown), Ok(Next::Change(8)));
        }
        assert!(next(6, Some(&tick), Some(&receipt(7))).is_err());
        let different = Deed::ActOnItem {
            id: "ticket".into(),
            action: ItemAction::SetDone { done: false },
        };
        assert!(next(6, Some(&tick), Some(&different)).is_err());
        assert!(next(8, Some(&tick), Some(&untick)).is_err());
        let earlier = PastChange { seq: 6, ..tick };
        assert_eq!(
            next(6, Some(&earlier), Some(&receipt(6))),
            Ok(Next::Local(&words))
        );
        assert_eq!(next(0, None, None), Ok(Next::Local(&words)));
    }

    #[test]
    fn saving_after_sending_keeps_the_words_and_the_older_tick() {
        let owner = Owner::new();
        owner.set();
        let mail = Mail::new();
        let save = Action::Elsewhere {
            how: "Open the file and press Undo save.".into(),
            by: None,
        };
        let words = Action::Words(MessageId("message".into()));
        mail.remember(Last {
            turn: 1,
            action: words,
            head: Some(Ok(6)),
        });
        mail.remember(Last {
            turn: 3,
            action: save.clone(),
            head: Some(Ok(6)),
        });
        assert!(!mail.history_is_next(6));
        assert!(mail.history_is_next(8));
        // An older result can arrive after the save.
        let mut run = sample::kite();
        run.state = RunState::Applied;
        run.can_undo = true;
        run.last.kind = RunStepKind::Applied;
        mail.applied(&run, 2, Some(Ok(6)));
        mail.order.with_value(|all| {
            let last = all.last().unwrap();
            let before = last.head.clone().unwrap().unwrap();
            let old = Deed::Undo { change: Some(6) };
            assert_eq!(
                next(&last.action, before, Some(&tick(6)), None),
                Ok(Next::Local(&save))
            );
            assert_eq!(
                next(&last.action, before, Some(&tick(8)), None),
                Ok(Next::Change(8))
            );
            assert_eq!(
                next(&last.action, before, Some(&tick(6)), Some(&old)),
                Ok(Next::Local(&save))
            );
        });
    }

    #[test]
    fn a_project_change_only_yields_to_its_own_undo_on_the_line() {
        let by = Deed::Undo { change: Some(9) };
        let later = Action::Elsewhere {
            how: "Open the project.".into(),
            by: Some(by.clone()),
        };
        assert!(later.undo_on_line(&by));
        assert!(!later.undo_on_line(&Deed::Undo { change: Some(8) }));
        assert_eq!(next(&later, 8, None, None), Ok(Next::Local(&later)));
        let saved = Action::Elsewhere {
            how: "Open the file.".into(),
            by: None,
        };
        assert!(!saved.undo_on_line(&by));
        assert!(saved.undo_on_line(&Deed::OpenFile {
            project: akash_proto::ProjectId("harbour".into()),
            path: "berths.txt".into(),
            line: None,
        }));
    }

    #[test]
    fn an_unconfirmed_order_never_promises_the_older_history_change() {
        let owner = Owner::new();
        owner.set();
        let mail = Mail::new();
        assert!(mail.history_is_next(7));
        for head in [None, Some(Err("Unavailable".into()))] {
            mail.remember(Last {
                turn: 1,
                action: Action::Elsewhere {
                    how: "Open Settings.".into(),
                    by: None,
                },
                head,
            });
            assert!(!mail.history_is_next(7));
        }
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

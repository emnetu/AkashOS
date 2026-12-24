//! Taking back what was done, one change after the other, and having it again.
//!
//! "Undo" by itself means the newest change that can still be taken back, so pressing the
//! key again goes further back. Only the service knows which one that is. The window says
//! what happened and what the key takes back next, so nobody presses it blindly.

use akash_proto::{Deed, HistoryTarget, ItemId, PastChange, UndoOutcome};

use super::{bin::Bin, past, recall::SEE, saving::Saving};
use crate::{
    live::{self, Refused},
    world::{agents, deeds::Said, state::World},
};

const NEWEST: &str = "/api/history/next";
const UNDONE: &str = "/api/history/next?back=true";

/// The change that can be taken back next, and the one that was undone last.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ahead {
    pub undo: Option<PastChange>,
    pub again: Option<PastChange>,
}

impl Ahead {
    pub async fn look() -> Result<Self, Refused> {
        if live::preview() {
            return Ok(Self::default());
        }
        Ok(Self {
            undo: live::get(NEWEST).await?,
            again: live::get(UNDONE).await?,
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Which {
    Change(u64),
    /// The newest change that can be taken back.
    Newest,
    /// What was taken back last, to have it again.
    Undone,
    /// The one that deleted this.
    Deletion(ItemId),
}

impl Which {
    /// The number of the change to undo, if there is one.
    async fn number(&self, bin: Bin) -> Result<Option<u64>, Refused> {
        let path = match self {
            Self::Change(number) => return Ok(Some(*number)),
            Self::Deletion(id) => {
                if bin.deletion(id).is_none() {
                    bin.look().await?;
                }
                return Ok(bin.deletion(id));
            }
            Self::Newest => NEWEST,
            Self::Undone => UNDONE,
        };
        let next = live::get::<Option<PastChange>>(path).await?;
        Ok(next.and_then(|change| Some(past::way_back(&change)?.1)))
    }
}

/// Does it, and says what is so now.
pub async fn take_back(world: World, saving: Saving, which: Which) -> Said {
    if live::preview() {
        return nothing(which);
    }
    let number = match which.number(saving.bin()).await {
        Ok(Some(number)) => number,
        Ok(None) => return nothing(which),
        Err(refused) => return failed(refused, which),
    };
    let path = format!("/api/history/{number}/undo");
    match live::post::<UndoOutcome>(&path, &(), None).await {
        Ok(UndoOutcome::Done {
            change,
            undone,
            now,
        }) => {
            saving.take_over(&change, now);
            // Whoever presses the key several times quickly only reads the last line.
            let history = if !saving.is_waiting() && undone.undoes.is_none() {
                live::get::<Option<PastChange>>(NEWEST).await.ok()
            } else {
                None
            };
            let said = told(&change, &undone, history.as_ref().and_then(Option::as_ref));
            let refresh = async {
                match &change.target {
                    HistoryTarget::Item { id, .. } if change.removed || undone.removed => {
                        saving.after_deletion(id, said).await
                    }
                    _ => said,
                }
            };
            after_refresh(refresh, || match history {
                Some(next) if !saving.is_waiting() => agents::next_answer(world, next.as_ref()),
                // An unavailable history cannot establish whether an answer comes next.
                _ => agents::NextAnswer::History,
            })
            .await
        }
        Ok(UndoOutcome::ChangedSince { now, before }) => too_late(now == before),
        Err(refused) => failed(refused, Which::Change(number)),
    }
}

/// Refreshing a kept answer can take long enough for a different window to retire
/// the local receipt. Decide what the key will do only when the line is ready.
async fn after_refresh(
    refresh: impl Future<Output = Said>,
    next: impl FnOnce() -> agents::NextAnswer,
) -> Said {
    let mut said = refresh.await;
    match next() {
        agents::NextAnswer::History => {}
        agents::NextAnswer::Expired => {
            said.before = None;
            said.undo = None;
        }
        agents::NextAnswer::Available { name, deed } => {
            said.before = Some(format!("Before that, you answered {name}."));
            said.undo = Some(deed);
        }
    }
    said
}

fn undo(change: u64) -> Deed {
    Deed::Undo {
        change: Some(change),
    }
}

/// `change` is the undo itself, and `next` what the key takes back after it.
fn told(change: &PastChange, undone: &PastChange, next: Option<&PastChange>) -> Said {
    let text = past::closed(&change.sentence);
    if let Some(first) = undone.undoes {
        // Something is there again, so "Undo" means that.
        return Said {
            text,
            undo: Some(undo(first)),
            ..Said::default()
        };
    }
    let again = past::way_back(undone).map(|(label, by)| (label.into(), undo(by)));
    Said {
        text,
        more: again.into_iter().collect(),
        before: next.map(|next| format!("Before that: {}", in_passing(&next.sentence))),
        undo: next.map(|next| undo(next.seq)),
        ..Said::default()
    }
}

/// Nothing happened: somebody was quicker.
fn too_late(is_as_before: bool) -> Said {
    let text = match is_as_before {
        true => "Nothing is left of this change.",
        false => "That was changed again later, so it stays.",
    };
    Said {
        text: text.into(),
        wrong: !is_as_before,
        ..Said::default()
    }
}

fn nothing(which: Which) -> Said {
    if let Which::Deletion(_) = which {
        return Said {
            text: "Nothing is left of this to bring back.".into(),
            wrong: true,
            ..Said::default()
        };
    }
    let text = match which {
        Which::Undone => "Nothing was undone just now.",
        _ => "Nothing left to undo.",
    };
    // What went longer ago has its way back in the list.
    Said {
        text: text.into(),
        more: vec![(SEE.into(), Deed::ShowHistory)],
        ..Said::default()
    }
}

fn failed(refused: Refused, which: Which) -> Said {
    let again = match which {
        // A change that is gone doesn't come back.
        Which::Change(_) if refused.status == Some(404) => None,
        Which::Change(change) => Some(undo(change)),
        Which::Newest => Some(Deed::Undo { change: None }),
        Which::Deletion(id) => Some(Deed::BringBack { id }),
        Which::Undone => None,
    };
    let again = again.map(|deed| ("Try again".into(), deed));
    Said {
        text: refused.message,
        more: again.into_iter().collect(),
        wrong: true,
        ..Said::default()
    }
}

/// A sentence inside another one: "text size is now 18".
fn in_passing(sentence: &str) -> String {
    let short = sentence.split(". It was").next().unwrap_or(sentence);
    let first = short.split(' ').next().unwrap_or_default();
    let mut letters = short.chars();
    match letters.next() {
        // "AkashOS" keeps its letters.
        Some(letter) if !first.chars().skip(1).any(char::is_uppercase) => {
            letter.to_lowercase().chain(letters).collect()
        }
        _ => short.into(),
    }
}

#[cfg(test)]
mod tests {
    use akash_proto::{Actor, HistoryTarget, ItemKind, Since};

    use super::*;

    fn change(seq: u64, sentence: &str) -> PastChange {
        PastChange {
            seq,
            at_ms: 0,
            by: Actor::Person,
            sentence: sentence.into(),
            name: Some("Lease draft".into()),
            target: HistoryTarget::Item {
                id: "lease".into(),
                kind: ItemKind::Note,
            },
            can_undo: true,
            removed: false,
            since: None,
            undoes: None,
            bin_until_ms: None,
        }
    }

    /// Change 4 deleted something, and change 7 took that back.
    fn brought_back() -> (PastChange, PastChange) {
        let undone = PastChange {
            can_undo: false,
            removed: true,
            since: Some(Since::Undone {
                at_ms: 0,
                by: Some(7),
            }),
            ..change(4, "Deleted Lease draft")
        };
        let undo = PastChange {
            undoes: Some(4),
            ..change(7, "Brought back Lease draft")
        };
        (undo, undone)
    }

    #[test]
    fn an_undo_offers_to_reverse_it_and_names_what_the_key_does_next() {
        let (change, undone) = brought_back();
        let next = self::change(3, "Text size is now 18. It was 15");
        let said = told(&change, &undone, Some(&next));
        assert_eq!(said.text, "Brought back Lease draft.");
        assert_eq!(said.more, [("Delete it again".to_owned(), undo(7))]);
        assert_eq!(
            said.before.as_deref(),
            Some("Before that: text size is now 18")
        );
        assert_eq!(said.undo, Some(undo(3)));

        let last = told(&change, &undone, None);
        assert_eq!((last.before, last.undo), (None, None));
    }

    #[test]
    fn a_kept_mail_refresh_finishes_before_checking_the_local_answer() {
        use std::{
            cell::Cell,
            pin::pin,
            task::{Context, Poll, Waker},
        };

        for expires in [false, true] {
            let (change, undone) = brought_back();
            let older = self::change(3, "Text size is now 18. It was 15");
            let available = Cell::new(true);
            let release = Cell::new(false);
            let refresh = std::future::poll_fn(|_| {
                if release.get() {
                    Poll::Ready(told(&change, &undone, Some(&older)))
                } else {
                    Poll::Pending
                }
            });
            let deed = Deed::UndoSampleAnswer {
                run: akash_proto::RunId("larch".into()),
                question: akash_proto::QuestionId("1".into()),
            };
            let mut result = pin!(after_refresh(refresh, || {
                if available.get() {
                    agents::NextAnswer::Available {
                        name: "Larch".into(),
                        deed: deed.clone(),
                    }
                } else {
                    agents::NextAnswer::Expired
                }
            }));
            let mut cx = Context::from_waker(Waker::noop());
            assert!(result.as_mut().poll(&mut cx).is_pending());
            available.set(!expires);
            release.set(true);
            let Poll::Ready(said) = result.poll(&mut cx) else {
                panic!("still waiting")
            };
            assert_eq!(said.text, "Brought back Lease draft.");
            assert_eq!(said.more, [("Delete it again".into(), undo(7))]);
            assert_eq!(said.undo, (!expires).then_some(deed.clone()));
            assert_eq!(
                said.before.as_deref(),
                (!expires).then_some("Before that, you answered Larch.")
            );
        }
    }

    #[test]
    fn what_was_brought_back_can_be_taken_back_like_the_first_time() {
        let (undo_of_four, _) = brought_back();
        let undone = PastChange {
            since: Some(Since::Undone {
                at_ms: 0,
                by: Some(8),
            }),
            ..undo_of_four
        };
        let change = PastChange {
            undoes: Some(7),
            ..change(8, "Deleted Lease draft")
        };
        let said = told(&change, &undone, None);
        assert_eq!(said.text, "Deleted Lease draft.");
        assert_eq!((said.more.len(), said.undo), (0, Some(undo(4))));
    }

    #[test]
    fn a_sentence_inside_another_begins_small_but_a_name_keeps_its_letters() {
        for (sentence, inside) in [
            ("Deleted Lease draft", "deleted Lease draft"),
            ("Text size is now 18. It was 15", "text size is now 18"),
            ("AkashOS is now dark", "AkashOS is now dark"),
            ("", ""),
        ] {
            assert_eq!(in_passing(sentence), inside);
        }
    }

    #[test]
    fn a_failed_undo_can_be_tried_again_unless_the_change_is_gone() {
        let refused = |status| Refused {
            status,
            message: "Could not reach AkashOS.".into(),
            body: String::new(),
        };
        let again = failed(refused(None), Which::Change(4)).more;
        assert_eq!(again, [("Try again".to_owned(), undo(4))]);
        assert_eq!(failed(refused(Some(404)), Which::Change(4)).more, []);
    }
}

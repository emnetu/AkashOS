//! One send has one id. A run can change in the stream before the POST comes
//! back, and a read message can fall out of the run's short history later.

use akash_proto::{MessageId, MessageState, Run, RunId, RunMessage, RunSaid};
use leptos::prelude::*;

use super::{Crew, address::Address};
use crate::canvas::cards::format::Clock;

#[derive(Clone, PartialEq, Eq)]
pub(in super::super) enum Delivery {
    Unconfirmed,
    Known(MessageState),
    Missed(String),
    AlreadyRead,
    TakenBack,
}

impl Delivery {
    pub fn queued(&self) -> bool {
        matches!(self, Self::Known(MessageState::Queued))
    }

    pub fn line(&self, clock: Clock) -> String {
        match self {
            Self::Unconfirmed => "No confirmation yet.".into(),
            Self::Known(MessageState::Queued) => "Queued. Not read yet.".into(),
            Self::Known(MessageState::Read { at_ms }) => {
                format!("Read at {}.", clock.exact(*at_ms))
            }
            Self::Known(MessageState::Answered { at_ms, .. }) => {
                format!("Answered at {}.", clock.exact(*at_ms))
            }
            Self::Missed(why) => format!("Not delivered. {why}"),
            Self::AlreadyRead => "Already read.".into(),
            Self::TakenBack => "Taken back before it was read.".into(),
        }
    }

    pub fn answer(&self) -> Option<&str> {
        match self {
            Self::Known(MessageState::Answered { answer, .. }) => Some(&answer.0),
            _ => None,
        }
    }

    fn update(&mut self, state: &MessageState) -> bool {
        use MessageState::{Answered, Queued, Read};
        let advances = matches!(
            (&*self, state),
            (Self::Unconfirmed, _)
                | (
                    Self::Known(Queued) | Self::AlreadyRead,
                    Read { .. } | Answered { .. }
                )
                | (Self::Known(Read { .. }), Answered { .. })
        );
        if advances {
            *self = Self::Known(state.clone());
        }
        advances
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(in super::super) struct Recipient {
    pub id: RunId,
    pub name: String,
    pub delivery: Delivery,
}

#[derive(Clone, PartialEq, Eq)]
pub(in super::super) struct Receipt {
    pub id: MessageId,
    pub pull: Option<u64>,
    pub at_ms: Option<i64>,
    pub who: String,
    pub text: String,
    pub people: Vec<Recipient>,
}

fn sent<'a>(run: &'a Run, id: &MessageId) -> Option<&'a RunMessage> {
    run.messages
        .iter()
        .find(|m| m.message_id == *id && m.from.is_none())
}

pub(super) fn confirmed(address: &Address, text: &str, said: &RunSaid) -> bool {
    !said.message_id.0.is_empty()
        && !said.runs.is_empty()
        && (address.pull.is_none() || (said.runs.len() == 1 && said.missed.is_empty()))
        && said.runs.iter().all(|run| {
            address.ids.contains(&run.run_id)
                && sent(run, &said.message_id)
                    .is_some_and(|message| message.text == text && message.pull == address.pull)
                && !said.missed.iter().any(|miss| miss.run_id == run.run_id)
        })
}

impl Receipt {
    pub(super) fn new(crew: Crew, address: Address, text: String, said: &RunSaid) -> Self {
        let mut people = Vec::new();
        for id in address
            .ids
            .iter()
            .chain(said.runs.iter().map(|r| &r.run_id))
            .chain(said.missed.iter().map(|m| &m.run_id))
        {
            if people.iter().any(|person: &Recipient| person.id == *id) {
                continue;
            }
            let name = crew
                .find(id)
                .as_ref()
                .or_else(|| said.runs.iter().find(|r| r.run_id == *id))
                .map(|r| crew.label(r))
                .unwrap_or_else(|| id.0.clone());
            let missed = said.missed.iter().find(|m| m.run_id == *id);
            let delivery =
                missed.map_or(Delivery::Unconfirmed, |m| Delivery::Missed(m.why.clone()));
            people.push(Recipient {
                id: id.clone(),
                name,
                delivery,
            });
        }
        let mut receipt = Self {
            id: said.message_id.clone(),
            who: address.who,
            pull: address.pull,
            at_ms: None,
            text,
            people,
        };
        receipt.hear(&said.runs);
        crew.runs.with_untracked(|runs| receipt.hear(runs));
        receipt
    }

    pub fn hear(&mut self, runs: &[Run]) -> bool {
        let mut changed = false;
        for run in runs {
            if let Some(person) = self.people.iter_mut().find(|p| p.id == run.run_id)
                && let Some(m) = sent(run, &self.id)
            {
                self.at_ms.get_or_insert(m.at_ms);
                changed |= person.delivery.update(&m.state);
            }
        }
        changed
    }

    /// Only a complete withdrawal undoes the send. A miss on the original send
    /// never got the words. A miss on withdrawal means someone read them first.
    pub(super) fn withdrew(&mut self, said: &RunSaid) -> bool {
        let mut withdrawn = false;
        for person in &mut self.people {
            if !person.delivery.queued() && person.delivery != Delivery::Unconfirmed {
                continue;
            }
            if said.missed.iter().any(|miss| miss.run_id == person.id) {
                person.delivery = Delivery::AlreadyRead;
            } else if let Some(run) = said.runs.iter().find(|run| run.run_id == person.id) {
                if let Some(message) = sent(run, &self.id) {
                    person.delivery.update(&message.state);
                } else {
                    person.delivery = Delivery::TakenBack;
                    withdrawn = true;
                }
            }
        }
        withdrawn
            && said.missed.is_empty()
            && self
                .people
                .iter()
                .all(|p| matches!(p.delivery, Delivery::TakenBack | Delivery::Missed(_)))
    }

    pub fn waiting(&self) -> usize {
        self.people.iter().filter(|p| p.delivery.queued()).count()
    }

    pub fn for_run(&self, run: &RunId) -> Option<&Recipient> {
        self.people.iter().find(|person| person.id == *run)
    }

    pub fn subject(&self) -> String {
        match self.pull {
            Some(number) => format!("To {}, about {number}", self.who),
            None => format!("To {}", self.who),
        }
    }

    pub fn line(&self, clock: Clock) -> String {
        if let [one] = self.people.as_slice() {
            return format!("{}: {}", one.name, one.delivery.line(clock));
        }
        let mut read = 0;
        let mut answered = 0;
        let mut back = 0;
        let mut missed = 0;
        let mut unknown = 0;
        for person in &self.people {
            match person.delivery {
                Delivery::Known(MessageState::Answered { .. }) => {
                    read += 1;
                    answered += 1;
                }
                Delivery::AlreadyRead | Delivery::Known(MessageState::Read { .. }) => read += 1,
                Delivery::Known(MessageState::Queued) => {}
                Delivery::TakenBack => back += 1,
                Delivery::Missed(_) => missed += 1,
                Delivery::Unconfirmed => unknown += 1,
            }
        }
        let total = self.people.len();
        let mut parts = vec![format!("{read} of {total} have read it")];
        for (count, label) in [
            (self.waiting(), "queued"),
            (answered, "answered"),
            (back, "taken back"),
            (missed, "not delivered"),
            (unknown, "unconfirmed"),
        ] {
            if count > 0 {
                parts.push(format!("{count} {label}"));
            }
        }
        format!("{}.", parts.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Action, Last, Mail};
    use super::*;
    use crate::world::agents::sample;
    use akash_proto::{RunMessage, RunMissed, Said};

    #[test]
    fn a_note_about_a_pull_requires_confirmation_from_its_own_agent() {
        let mut run = sample::kite();
        let address = Address {
            anchor: run.run_id.clone(),
            to: super::super::one(run.run_id.clone()),
            pull: Some(31),
            ids: vec![run.run_id.clone()],
            who: run.name.clone(),
        };
        let message_id = MessageId("reply".into());
        run.messages.push(RunMessage {
            message_id: message_id.clone(),
            from: None,
            text: "Try this".into(),
            at_ms: 1,
            state: MessageState::Queued,
            pull: Some(31),
        });
        let mut said = RunSaid {
            message_id,
            runs: vec![run],
            missed: vec![],
        };
        assert!(confirmed(&address, "Try this", &said));
        assert!(!confirmed(&address, "Different", &said));
        said.runs[0].messages[0].pull = Some(32);
        assert!(!confirmed(&address, "Try this", &said));
        said.runs[0].messages[0].pull = Some(31);
        said.runs[0].run_id = RunId("other".into());
        assert!(!confirmed(&address, "Try this", &said));
    }

    fn queued(ids: impl IntoIterator<Item = RunId>) -> Receipt {
        Receipt {
            id: MessageId("note".into()),
            pull: None,
            at_ms: None,
            who: "team".into(),
            text: "Try this".into(),
            people: ids
                .into_iter()
                .map(|id| Recipient {
                    name: id.0.clone(),
                    id,
                    delivery: Delivery::Known(MessageState::Queued),
                })
                .collect(),
        }
    }

    #[test]
    fn a_read_while_withdrawing_leaves_the_send_in_order_with_nothing_to_retry() {
        let owner = Owner::new();
        owner.set();
        let mail = Mail::new();
        let run = sample::kite();
        let receipt = queued([run.run_id.clone()]);
        let id = receipt.id.clone();
        mail.receipts.set(vec![receipt]);
        mail.remember(Last {
            turn: 1,
            head: Some(Ok(1)),
            action: Action::Words(id.clone()),
        });
        mail.record_withdrawal(&RunSaid {
            message_id: id.clone(),
            runs: vec![],
            missed: vec![RunMissed {
                run_id: run.run_id,
                why: "Already read.".into(),
            }],
        });
        mail.receipts.with_untracked(|all| {
            assert_eq!(all[0].waiting(), 0);
            assert!(matches!(all[0].people[0].delivery, Delivery::AlreadyRead));
        });
        mail.order
            .with_value(|all| assert_eq!(all.last().unwrap().action, Action::Words(id)));
    }

    #[test]
    fn only_a_complete_withdrawal_releases_the_older_action() {
        let owner = Owner::new();
        owner.set();
        let mail = Mail::new();
        let run = sample::kite();
        let mut other = run.clone();
        other.run_id = RunId("other".into());
        let receipt = queued([run.run_id.clone(), other.run_id.clone()]);
        let id = receipt.id.clone();
        mail.receipts.set(vec![receipt]);
        let older = Action::Words(MessageId("older".into()));
        let sent = Action::Words(id.clone());
        for (turn, action) in [(1, older.clone()), (2, sent.clone())] {
            mail.remember(Last {
                turn,
                head: Some(Ok(1)),
                action,
            });
        }
        let mut reply = RunSaid {
            message_id: id,
            runs: vec![run],
            missed: vec![],
        };
        mail.record_withdrawal(&reply);
        mail.order
            .with_value(|all| assert_eq!(all.last().unwrap().action, sent));
        reply.runs = vec![other];
        mail.record_withdrawal(&reply);
        mail.order
            .with_value(|all| assert_eq!(all.last().unwrap().action, older));
        mail.receipts
            .with_untracked(|all| assert_eq!(all[0].waiting(), 0));
    }

    #[test]
    fn a_missing_confirmation_is_not_the_same_as_an_initial_delivery_failure() {
        let run = sample::kite();
        let mut receipt = queued([run.run_id.clone(), RunId("other".into())]);
        let reply = RunSaid {
            message_id: receipt.id.clone(),
            runs: vec![run],
            missed: vec![],
        };
        receipt.people[1].delivery = Delivery::Unconfirmed;
        let mut failed = receipt.clone();
        failed.people[1].delivery = Delivery::Missed("The agent has stopped.".into());
        assert!(!receipt.withdrew(&reply));
        assert_eq!(receipt.waiting(), 0);
        assert!(failed.withdrew(&reply));
    }

    #[test]
    fn a_late_step_cannot_reverse_a_reply_or_a_confirmed_withdrawal() {
        let mut run = sample::kite();
        let mut receipt = queued([run.run_id.clone(), RunId("other".into())]);
        let id = receipt.id.clone();
        run.messages.push(RunMessage {
            message_id: MessageId("another".into()),
            from: None,
            text: "Try this".into(),
            at_ms: 1,
            state: MessageState::Read { at_ms: 2 },
            pull: None,
        });
        assert!(!receipt.hear(std::slice::from_ref(&run)));
        run.messages[0].message_id = id.clone();
        assert!(receipt.hear(std::slice::from_ref(&run)));
        run.messages[0].state = MessageState::Answered {
            read_ms: 2,
            at_ms: 3,
            answer: Said("Done".into()),
        };
        assert!(receipt.hear(std::slice::from_ref(&run)));
        assert_eq!(receipt.waiting(), 1);
        let mut other = run.clone();
        other.run_id = RunId("other".into());
        let mut withdrawn = other.clone();
        withdrawn.messages.clear();
        assert!(!receipt.withdrew(&RunSaid {
            message_id: id,
            runs: vec![withdrawn],
            missed: vec![RunMissed {
                run_id: run.run_id.clone(),
                why: "Already read.".into(),
            }],
        }));
        run.messages[0].state = MessageState::Queued;
        assert!(!receipt.hear(&[run, other]));
        assert_eq!(receipt.waiting(), 0);
        assert_eq!(
            receipt.line(sample::CLOCK),
            "1 of 2 have read it, 1 answered, 1 taken back."
        );
    }
}

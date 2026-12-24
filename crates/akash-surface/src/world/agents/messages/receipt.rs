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

    pub(super) fn withdrew(&mut self, said: &RunSaid) {
        for person in &mut self.people {
            if said.runs.iter().any(|run| run.run_id == person.id)
                && (person.delivery.queued() || person.delivery == Delivery::Unconfirmed)
            {
                person.delivery = Delivery::TakenBack;
            } else if said.missed.iter().any(|miss| miss.run_id == person.id)
                && (person.delivery.queued() || person.delivery == Delivery::Unconfirmed)
            {
                person.delivery = Delivery::AlreadyRead;
            }
        }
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

    #[test]
    fn a_late_step_cannot_reverse_a_reply_or_a_confirmed_withdrawal() {
        let mut run = sample::kite();
        let id = MessageId("note".into());
        let mut receipt = Receipt {
            id: id.clone(),
            pull: None,
            at_ms: None,
            who: "both".into(),
            text: "Try this".into(),
            people: [run.run_id.clone(), RunId("other".into())]
                .into_iter()
                .map(|id| Recipient {
                    name: id.0.clone(),
                    id,
                    delivery: Delivery::Known(MessageState::Queued),
                })
                .collect(),
        };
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
        receipt.withdrew(&RunSaid {
            message_id: id,
            runs: vec![other.clone()],
            missed: vec![RunMissed {
                run_id: run.run_id.clone(),
                why: "Already read.".into(),
            }],
        });
        run.messages[0].state = MessageState::Queued;
        assert!(!receipt.hear(&[run, other]));
        assert_eq!(receipt.waiting(), 0);
        assert_eq!(
            receipt.line(sample::CLOCK),
            "1 of 2 have read it, 1 answered, 1 taken back."
        );
    }
}

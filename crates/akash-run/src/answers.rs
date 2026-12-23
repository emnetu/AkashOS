//! What the person answered, and whether the agent has heard it.

use std::fmt::Write as _;

use akash_proto::{QuestionId, QuestionState, RunQuestion};
use serde::{Deserialize, Serialize};

use crate::{
    copy::No,
    office::Draft,
    store::Record,
    tools::{Effect, Then},
};

/// Answers that an agent hears again when it starts anew.
const ANSWERS: usize = 10;

/// An answer from the person, as the agent hears it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Told {
    pub question: QuestionId,
    pub asked: String,
    pub answer: String,
    /// Until then it comes with the next thing the agent hears.
    pub sent: bool,
}

impl Draft {
    pub fn keep(&mut self, told: Told) {
        let answers = &mut self.record.answers;
        answers.push(told);
        answers.drain(..answers.len().saturating_sub(ANSWERS));
    }

    /// Everything the person decided, for an agent that starts anew.
    pub fn retell(&mut self) -> Vec<(String, String)> {
        let answers = self.record.answers.iter_mut();
        let heard = answers.map(|told| {
            told.sent = true;
            (told.asked.clone(), told.answer.clone())
        });
        heard.collect()
    }

    /// The person has decided something that the agent hasn't heard yet.
    pub fn unheard(&self) -> bool {
        self.record.answers.iter().any(|told| !told.sent)
    }

    /// Adds that to what the agent hears now.
    pub fn add_unheard(&mut self, tell: &mut String) {
        for told in self.record.answers.iter_mut().filter(|told| !told.sent) {
            told.sent = true;
            let Told { asked, answer, .. } = told;
            let _ = write!(
                tell,
                "\n\nThe person has decided something you had asked: {asked}\n{answer}"
            );
        }
    }

    /// An agent can't ask or finish before it has heard what the person decided.
    pub fn after_news(&self, effect: Effect) -> Effect {
        let (tell, step) = match effect.then {
            Then::Ask(_) if self.unheard() => (
                "Your question wasn't asked, because the person has decided something first. Ask \
                 again if you still need an answer.",
                "Wanted to ask you something before it had heard your decision.",
            ),
            Then::Finish(_) if self.unheard() => (
                "You aren't finished, because the person has decided something first. Use finish \
                 again when your work fits it.",
                "Wanted to finish before it had heard your decision.",
            ),
            _ => return effect,
        };
        No {
            tell: tell.into(),
            step: step.into(),
            ..No::default()
        }
        .into()
    }
}

impl Record {
    /// Its questions with an answer from the person that the agent has heard.
    pub fn heard(&mut self) -> impl Iterator<Item = &mut RunQuestion> {
        let answers = &self.answers;
        let questions = self.earlier.iter_mut().chain(&mut self.question);
        questions.filter(move |question| {
            let mut unheard = answers.iter().filter(|told| !told.sent);
            matches!(question.state, QuestionState::Answered { .. })
                && !unheard.any(|told| told.question == question.question_id)
        })
    }
}

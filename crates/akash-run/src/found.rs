//! A question that found its own answer: the project changed, and now it says what the agent
//! had asked. The person sees the line, and can still decide otherwise.

use std::collections::BTreeMap;

use akash_proto::{QuestionState, RunPlace, RunQuestion, RunStepKind, Said};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::{
    copy::{Copy, No, Tried, Trouble},
    office::Draft,
    question::{TEXT, short, show},
    store::Record,
    tools::{Effect, Then, said},
};

/// Earlier questions that are kept for the person to look at.
const EARLIER: usize = 5;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct FoundAnswer {
    /// The words that fill the gap in your question.
    answer: String,
    /// The file that says so now. It can't be one you have changed yourself.
    path: String,
    /// The line in it that says so, counted from 1.
    line: usize,
}

pub(crate) fn found(copy: &Copy, input: FoundAnswer, record: &Record) -> Tried<Effect> {
    let looked_again = |question: &RunQuestion| match &question.state {
        QuestionState::LookingAgain { .. } => true,
        // It went on first, and says why only now.
        QuestionState::Withdrawn { path, .. } => path.is_some(),
        _ => false,
    };
    if !record.question.as_ref().is_some_and(looked_again) {
        return Err(unfounded(
            "This is only for a question that you were told to look at again. Go on with what \
             you found out.",
        ));
    }
    if !short(&input.answer) {
        return Err(unfounded(
            "Say in 1 to 600 characters what fills the gap in your question.",
        ));
    }
    let mut untouched = BTreeMap::new();
    let Some(place) = show(copy, &input.path, input.line, 3, &mut untouched)? else {
        return Err(unfounded("Name the file and the line that say so."));
    };
    if untouched.is_empty() {
        return Err(No::new(
            &place.path,
            "Took its own change for the answer to its question.",
            "You changed this file yourself, so it can't answer your question. Name a line of \
             the project that you haven't touched, or ask again.",
        )
        .into());
    }
    let answer = said(&input.answer, TEXT);
    let mut effect = Effect::new(
        RunStepKind::Withdrawn,
        "Found the answer to its question in this file.",
        "Go on with it. The person sees your answer with this line and can still decide \
         otherwise. You will hear it then.",
    )
    .at(&place.path);
    effect.said = Some(answer.clone());
    effect.then = Then::Found(answer, place);
    Ok(effect)
}

fn unfounded(tell: &str) -> Trouble {
    No {
        tell: tell.into(),
        step: "Wanted to answer its own question, but couldn't show how it knows.".into(),
        ..No::default()
    }
    .into()
}

impl Draft {
    pub fn found(&mut self, answer: &Said, place: &RunPlace) {
        let Some(question) = &mut self.record.question else {
            return;
        };
        question.state = QuestionState::Found {
            at_ms: self.now_ms,
            answer: answer.clone(),
            place: place.clone(),
        };
        for choice in &mut question.choices {
            choice.writes.clear();
        }
        self.record.asking = None;
    }

    /// Another question takes its place. One that found its own answer stays with the run.
    pub fn put_aside(&mut self) {
        let found =
            |question: &mut RunQuestion| matches!(question.state, QuestionState::Found { .. });
        if let Some(question) = self.record.question.take_if(found) {
            let earlier = &mut self.record.earlier;
            earlier.push(question);
            earlier.drain(..earlier.len().saturating_sub(EARLIER));
        }
    }
}

#[cfg(test)]
mod tests;

//! A question that found its own answer: the project changed, and now it says what the agent
//! had asked. The person sees the line, and can still decide otherwise.

use std::collections::BTreeMap;

use akash_proto::{
    QuestionId, QuestionState, Run, RunAnswer, RunPlace, RunQuestion, RunReply, RunState,
    RunStepKind, Said,
};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::{
    Error, Result,
    answers::Told,
    copy::{Copy, No, Tried, Trouble},
    office::{Draft, active},
    question::{TEXT, choice_of, short, show, told},
    runs::{Runs, checked},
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

    /// The person decides what the agent had found out itself.
    fn decide(&mut self, id: &QuestionId, answer: RunReply) -> Result<()> {
        let question = self.record.found(id);
        let Some((question, found, place)) = question.and_then(|question| {
            let QuestionState::Found { answer, place, .. } = &question.state else {
                return None;
            };
            let (found, place) = (answer.clone(), place.clone());
            Some((question, found, place))
        }) else {
            return Err(Error::Conflict(
                "This question already has an answer.".into(),
            ));
        };
        if matches!(answer, RunReply::Agent) {
            return Err(Error::Invalid(
                "The agent goes on with what it found. Say what should be different.",
            ));
        }
        let answer = checked(question, answer)?;
        let heard = format!(
            "{}\nThat counts now, not what you had found yourself: {}\nChange whatever doesn't \
             fit it.",
            told(question, &answer, None),
            found.0,
        );
        let told = Told {
            question: id.clone(),
            asked: question.sentence(),
            answer: heard,
            sent: false,
        };
        let choice = choice_of(&answer).and_then(|choice| question.choices.get(choice));
        let chosen = choice.map(|choice| choice.answer.clone());
        let text = match &answer {
            RunReply::Words { text } => format!("You decided this yourself: {text}"),
            RunReply::Choice { .. } | RunReply::Agent => "You decided this yourself.".into(),
        };
        let path = place.path.clone();
        question.place = Some(place);
        question.state = QuestionState::Answered {
            at_ms: self.now_ms,
            answer,
            read_ms: None,
            used: None,
            seen: None,
        };
        self.keep(told);
        let step = self.step(RunStepKind::Answered, text);
        (step.path, step.said) = (Some(path), chosen);
        Ok(())
    }
}

impl Record {
    pub fn found(&mut self, id: &QuestionId) -> Option<&mut RunQuestion> {
        let mut questions = self.earlier.iter_mut().chain(&mut self.question);
        questions.find(|question| {
            question.question_id == *id && matches!(question.state, QuestionState::Found { .. })
        })
    }
}

impl Runs {
    /// An agent at work hears it with its next step. One that has ended goes on at once.
    pub(crate) fn decide(&self, request: RunAnswer) -> Result<Run> {
        let office = &self.0;
        let run = &request.run_id;
        let before = office.record(run)?;
        let project = self.place_of(&before)?.project.clone();
        // Looked for before anyone has to wait for it. One at work doesn't need it.
        let agent = office.agent_of(&before);

        let _applying = self.applying();
        let _alone = office.alone();
        let mut draft = office.draft(run)?;
        if draft.record.applied.is_some() {
            let why = "Its result is in your project. Undo that first.";
            return Err(Error::Conflict(why.into()));
        }
        draft.decide(&request.question_id, request.answer)?;
        if active(draft.record.state) {
            return office.save(draft, |_, _| Ok(()));
        }
        let agent = agent?;
        office.room()?;
        if let Some(renewed) = self.renew_rules(&mut draft)? {
            draft.step(RunStepKind::Resumed, renewed);
        }
        let brief = self.again(&mut draft, None)?;
        draft.state(RunState::Working, "It has your answer and goes on.");
        self.go_on(draft, project, agent, brief)
    }
}

#[cfg(test)]
mod tests;

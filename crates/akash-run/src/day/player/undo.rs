//! One way back, for the latest answer. An agent can have read it, told others and
//! replaced events in the story by the time the person takes it back.

use std::collections::{HashMap, HashSet, VecDeque};

use akash_proto::{QuestionState, RunAnswerUndo, RunId, RunUpdates};

use super::{Day, Event, Held, Now, Scene};
use crate::{Error, Result};

/// Only what the story can change. The clock, window, message counter, pull request
/// plans and versions belong to the live player throughout.
pub(super) struct BeforeAnswer {
    who: RunId,
    scene: Scene,
    coming: VecDeque<Event>,
    held: HashMap<RunId, Held>,
    done: HashSet<(RunId, String)>,
}

impl Now {
    pub fn remember_answer(&mut self, who: &RunId) {
        self.forget_answer();
        self.before_answer = Some(Box::new(BeforeAnswer {
            who: who.clone(),
            scene: self.scene.clone(),
            coming: self.coming.clone(),
            held: self.held.clone(),
            done: self.done.clone(),
        }));
    }

    pub fn forget_answer(&mut self) {
        if let Some(before) = self.before_answer.take() {
            self.scene.forget_answer(&before.who);
        }
    }

    fn still_answered(&self, request: &RunAnswerUndo) -> bool {
        let agent = self.scene.actor(&request.run_id);
        let question = agent.and_then(|agent| agent.run.question.as_ref());
        question.is_some_and(|q| {
            q.question_id == request.question_id
                && matches!(&q.state, QuestionState::Answered { seen: Some(seen), .. }
                    if *seen == request.seen)
        })
    }
}

impl Day {
    /// Play to the same moment without this answer. Everyone who follows the day
    /// gets the same complete update, including the window that asked.
    pub fn undo_answer(&self, request: RunAnswerUndo) -> Result<RunUpdates> {
        self.acts(|now, at| {
            let matches = now.still_answered(&request);
            let before = now
                .before_answer
                .take_if(|before| matches && before.who == request.run_id);
            let Some(before) = before else {
                return Err(Error::Conflict(
                    "That answer can't be taken back any more.".into(),
                ));
            };
            let answered = std::mem::replace(&mut now.scene, before.scene);
            now.coming = before.coming;
            now.held = before.held;
            now.done = before.done;
            now.happens_until(at.0);
            now.scene.restored(&answered, &before.who);
            Ok(now.scene.since(answered.cursor()))
        })
    }
}

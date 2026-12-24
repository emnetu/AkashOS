//! What the person does with the agents of the day. The words are the ones of real runs.

use akash_proto::{
    MayChange, MessageId, MessageState, QuestionState, Run, RunAnswer, RunAudience, RunId,
    RunMissed, RunReply, RunResume, RunSaid, RunSay, RunState, RunStepKind, RunUnsay,
};

use super::{
    events::{Step, What},
    player::{Day, Now},
    when::{SECOND, Time},
};
use crate::{
    Error, Result,
    handover::in_its_copy,
    office::{GONE, active},
    random_id,
    runs::{WORDLESS, WORDS, checked, open_question, words},
};

/// How long until an agent has a step in which it takes up what the person did.
const NOTICES: i64 = 2_500;
/// Many don't all have it at the same moment.
const APART: i64 = SECOND;
const ASKS_AGAIN: i64 = 8 * SECOND;
/// Longer than anything takes that an agent starts because of the person's words.
const RESTS: i64 = 14 * SECOND;

const NO_RIGHTS: &str = "This is the sample day. There are no files behind it, so there is \
                         nothing to allow or to forbid.";
const TWO_ANSWERS: &str = "This is the sample day, so only its own answers lead anywhere. A real \
                           agent reads your words.";

impl Day {
    /// What the person does comes at once, and what follows from it later.
    pub(super) fn acts<T>(&self, act: impl FnOnce(&mut Now, Time) -> Result<T>) -> Result<T> {
        self.opens(0);
        let mut now = self.0.now();
        let at = now.story.clock.time(self.0.kernel.now_ms());
        now.happens_until(at.0);
        let done = act(&mut now, at);
        self.0.tell(&now);
        done
    }

    pub(crate) fn answer(&self, request: RunAnswer) -> Result<Run> {
        self.acts(|now, at| {
            let who = &request.run_id;
            let run = now.run(who)?;
            let id = &request.question_id;
            let question = open_question(run.question.as_ref(), &run.earlier, id)?;
            let answer = match checked(question, request.answer)? {
                RunReply::Words { text } => {
                    let mut choices = question.choices.iter();
                    let choice = choices.position(|it| it.answer.0 == text);
                    let choice = choice.ok_or(Error::Conflict(TWO_ANSWERS.into()))?;
                    RunReply::Choice {
                        choice: choice as u32,
                    }
                }
                answer => answer,
            };
            let seen = random_id(&*self.0.kernel)?;
            now.remember_answer(who);
            now.does(at, who, What::Decided { answer, seen });
            now.plan(at, NOTICES, who, What::Learns);
            now.run(who)
        })
    }

    pub(crate) fn stop(&self, run: &RunId) -> Result<Run> {
        self.acts(|now, at| {
            let stopped = now.run(run)?;
            if !active(stopped.state) {
                return Ok(stopped);
            }
            for who in now.scene.below(run) {
                // Whoever was stopped before stays so when this one goes on.
                if now.held.contains_key(&who) {
                    continue;
                }
                let it = now.run(&who)?;
                let own = who == *run;
                if active(it.state) {
                    let text = match own {
                        true => "You stopped it.".to_owned(),
                        false => format!("You stopped {}, and so it stopped too.", stopped.name),
                    };
                    let because = format!("{text} {}", in_its_copy(it.changed as usize));
                    now.changes(at, &who, What::Stops { text, because });
                }
                now.hold(&who, at, (!own).then(|| run.clone()));
            }
            now.run(run)
        })
    }

    pub(crate) fn resume(&self, request: RunResume) -> Result<Run> {
        let text = request.words.as_deref();
        let text = text.map(|text| words(text, WORDS).ok_or(WORDLESS));
        let text = text.transpose()?;
        if (request.may_change).is_some_and(|may| may != MayChange::Everything) {
            return Err(Error::Conflict(NO_RIGHTS.into()));
        }
        self.acts(|now, at| {
            let message = text.map(|text| (now.next_id(), text));
            now.goes_on(at, &request.run_id, message)?;
            now.run(&request.run_id)
        })
    }

    pub(crate) fn seen(&self, run: &RunId) -> Result<Run> {
        self.acts(|now, at| {
            let done = now.run(run)?;
            if done.state == RunState::Reported && !done.seen {
                now.does(at, run, What::Seen);
            }
            now.run(run)
        })
    }

    pub(crate) fn remove(&self, run: &RunId) -> Result<()> {
        self.acts(|now, _| {
            let gone = now.run(run)?;
            if let Some(top) = now.scene.way(run).first().filter(|top| top.run_id != *run) {
                let (name, top) = (gone.name, &top.name);
                let why = format!("{name} works for {top}, so it goes when {top} goes.");
                return Err(Error::Conflict(why));
            }
            if active(gone.state) {
                return Err(Error::Conflict("Stop this agent first.".into()));
            }
            now.remove(&now.scene.below(run));
            Ok(())
        })
    }

    pub(crate) fn say(&self, say: RunSay) -> Result<RunSaid> {
        let text = words(&say.text, WORDS).ok_or(WORDLESS)?;
        self.acts(|now, at| {
            let back = say.pull.map(|number| now.goes_back(number)).transpose()?;
            let mut meant = now.scene.runs();
            let by_name = match &say.to {
                RunAudience::Runs { runs } => {
                    for run in runs {
                        now.run(run)?;
                    }
                    meant.retain(|run| runs.contains(&run.run_id));
                    true
                }
                RunAudience::Tree { run } => {
                    let tree = now.scene.below(&now.run(run)?.run_id);
                    meant.retain(|run| tree.contains(&run.run_id));
                    false
                }
                RunAudience::Project { project_id } => {
                    meant.retain(|run| run.project_id.as_ref() == Some(project_id));
                    false
                }
                RunAudience::Everyone => false,
            };

            let id = now.next_id();
            let (mut heard, mut missed) = (Vec::new(), Vec::new());
            // Whoever started last is the first to have a step.
            let mut later = meant.len() as i64;
            for run in meant {
                later -= 1;
                let who = run.run_id;
                // The one above may just have taken it along.
                let why = if by_name && !active(now.run(&who)?.state) {
                    let message = Some((id.clone(), text.clone()));
                    let went_on = now.goes_on(at, &who, message);
                    went_on.err().map(|error| error.to_string())
                } else {
                    let over = now.over(&who);
                    if over.is_none() {
                        now.hears(at, &who, &id, &text, Some(NOTICES + APART * later));
                    }
                    over
                };
                match why {
                    Some(why) => missed.push(RunMissed { run_id: who, why }),
                    None => heard.push(who),
                }
            }
            if heard.is_empty() {
                let why = missed.pop().map(|missed| missed.why);
                let why = why.unwrap_or("Nobody is there who could hear this.".into());
                return Err(Error::Conflict(why));
            }
            if let Some(back) = back {
                now.sends_back(at, back, &id, &heard);
            }
            Ok(now.said_to(id, &heard, missed))
        })
    }

    pub(crate) fn unsay(&self, words: &RunUnsay) -> Result<RunSaid> {
        let id = words.message_id.0.clone();
        self.acts(|now, at| {
            let (mut spared, mut missed) = (Vec::new(), Vec::new());
            for agent in now.scene.told(&id) {
                let mut messages = agent.messages.iter();
                let mine = messages.find(|it| it.message_id.0 == id && it.from.is_none());
                let run_id = agent.run.run_id.clone();
                match mine.map(|message| &message.state) {
                    Some(MessageState::Queued) => spared.push(run_id),
                    Some(_) => missed.push(RunMissed {
                        run_id,
                        why: format!("{} has read it already.", agent.run.name),
                    }),
                    None => {}
                }
            }
            if spared.is_empty() && missed.is_empty() {
                return Err(Error::Missing("These words aren't there any more."));
            }
            for who in &spared {
                now.changes(at, who, What::Forgets { id: id.clone() });
            }
            Ok(now.said_to(id, &spared, missed))
        })
    }
}

impl Now {
    /// Only a change by the person supersedes an answer. Looking at a report,
    /// a refused request and the agents' own steps leave it possible to undo.
    fn changes(&mut self, at: Time, who: &RunId, what: What) {
        self.forget_answer();
        self.does(at, who, what);
    }

    fn run(&self, who: &RunId) -> Result<Run> {
        self.scene.run(who).ok_or(GONE)
    }

    fn next_id(&mut self) -> String {
        self.said += 1;
        format!("s{}", self.said)
    }

    fn hears(&mut self, at: Time, who: &RunId, id: &str, text: &str, wakes: Option<i64>) {
        let hears = What::Hears {
            id: id.into(),
            from: None,
            sent: None,
            text: text.into(),
            wakes,
        };
        self.changes(at, who, hears);
    }

    /// Why words to its whole tree don't reach it any more.
    fn over(&self, who: &RunId) -> Option<String> {
        let top = self.scene.way(who).into_iter().next()?;
        let over = [RunState::Applied, RunState::Stopped, RunState::Failed];
        let state = self.scene.run(&top.run_id)?.state;
        let name = top.name;
        over.contains(&state).then(|| {
            format!("{name} isn't at work any more. Write to {name} by name, and it goes on.")
        })
    }

    fn said_to(&self, id: String, to: &[RunId], missed: Vec<RunMissed>) -> RunSaid {
        let mut runs = self.scene.runs();
        runs.retain(|run| to.contains(&run.run_id));
        RunSaid {
            message_id: MessageId(id),
            runs,
            missed,
        }
    }

    /// With everyone who stopped because it did.
    fn goes_on(&mut self, at: Time, who: &RunId, words: Option<(String, String)>) -> Result<()> {
        let run = self.run(who)?;
        let stopped = run.state == RunState::Stopped;
        let why_not = match run.state {
            RunState::NeedsYou => Some("It waits for an answer to its question."),
            RunState::Working => Some("It is at work already."),
            _ if stopped || words.is_some() => None,
            _ => Some("It is finished. Say what should be different."),
        };
        if let Some(why_not) = why_not {
            return Err(Error::Conflict(why_not.into()));
        }
        let above = run.under.as_ref().and_then(|above| self.scene.run(above));
        if let Some(above) = above.filter(|above| !active(above.state)) {
            let (name, above) = (run.name, above.name);
            let why = format!("{name} works for {above}. Let {above} go on first.");
            return Err(Error::Conflict(why));
        }

        let text = match &words {
            None => "You let it go on.".into(),
            Some((_, words)) if stopped => format!("You let it go on and said: {words}"),
            Some((_, words)) => format!("You sent it back: {words}"),
        };
        let mut tree = self.scene.below(who);
        tree.retain(|id| {
            let held = self.held.get(id);
            held.is_some_and(|held| held.with.as_ref() == Some(who))
        });
        self.starts_again(at, who, text)?;
        for below in tree {
            if self.run(&below)?.state == RunState::Stopped {
                let text = format!("It goes on, because {} does.", run.name);
                self.starts_again(at, &below, text)?;
            } else {
                self.release(&below, at);
            }
        }
        if let Some((id, words)) = words {
            self.hears(at, who, &id, &words, None);
        }
        if !stopped {
            let rests = What::Rests {
                because: run.because,
                report: run.report.map(|report| report.0),
            };
            self.plan(at, RESTS, who, rests);
        }
        Ok(())
    }

    fn starts_again(&mut self, at: Time, who: &RunId, text: String) -> Result<()> {
        let question = self.run(who)?.question;
        self.release(who, at);
        self.changes(at, who, What::GoesOn { text });
        self.plan(at, NOTICES, who, What::Listens);
        let taken_back = |state: &QuestionState| matches!(state, QuestionState::Withdrawn { .. });
        if let Some(question) = question.filter(|question| taken_back(&question.state)) {
            let text = format!("Asked you again: {}", question.sentence());
            let step = Step::new(RunStepKind::Asked, text);
            self.plan(at, ASKS_AGAIN, who, What::Does(step));
            self.plan(at, ASKS_AGAIN, who, What::Asks);
        }
        Ok(())
    }
}

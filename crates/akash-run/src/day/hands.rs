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
    runs::{WORDLESS, WORDS, checked, open_question, words},
};

/// How long until an agent has a step in which it takes up what the person did.
const NOTICES: i64 = 2_500;
/// Many don't all have it at the same moment.
const APART: i64 = 2_300;
/// Until it has asked its question again, or is done again.
const AGAIN: i64 = 11 * SECOND;

const NO_RIGHTS: &str = "This is the sample day. There are no files behind it, so there is \
                         nothing to allow or to forbid.";
const TWO_ANSWERS: &str = "This is the sample day, so only its own answers lead anywhere. A real \
                           agent reads your words.";

impl Day {
    /// What the person does comes at once, and what follows from it later.
    fn acts<T>(&self, act: impl FnOnce(&mut Now, Time) -> Result<T>) -> Result<T> {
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
            now.does(at, who, What::Decided(answer));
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
                let it = now.run(&who)?;
                if !active(it.state) {
                    continue;
                }
                let own = who == *run;
                let text = match own {
                    true => "You stopped it.".to_owned(),
                    false => format!("You stopped {}, and so it stopped too.", stopped.name),
                };
                let because = format!("{text} {}", in_its_copy(it.changed as usize));
                now.does(at, &who, What::Stops { text, because });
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
            let id = now.next_id();
            let meant: Vec<Run> = match &say.to {
                RunAudience::Runs { runs } => {
                    let runs = runs.iter().map(|run| now.run(run));
                    runs.collect::<Result<_>>()?
                }
                RunAudience::Tree { run } => {
                    let tree = now.scene.below(&now.run(run)?.run_id);
                    let runs = tree.iter().map(|run| now.run(run));
                    runs.collect::<Result<_>>()?
                }
                RunAudience::Project { project_id } => {
                    let mut runs = now.scene.runs();
                    runs.retain(|run| run.project_id.as_ref() == Some(project_id));
                    runs
                }
                RunAudience::Everyone => now.scene.runs(),
            };
            let by_name = matches!(say.to, RunAudience::Runs { .. });

            let (mut heard, mut missed, mut awake) = (Vec::new(), Vec::new(), 0);
            // Whoever started last is the first to have a step.
            for run in meant.into_iter().rev() {
                let why = match by_name && !active(run.state) {
                    true => {
                        let message = Some((id.clone(), text.clone()));
                        now.goes_on(at, &run.run_id, message)
                            .err()
                            .map(|error| error.to_string())
                    }
                    false => now.over(&run.run_id),
                };
                if let Some(why) = why {
                    missed.push(RunMissed {
                        run_id: run.run_id,
                        why,
                    });
                    continue;
                }
                if active(run.state) || !by_name {
                    let wakes = Some(NOTICES + APART * awake);
                    now.hears(at, &run.run_id, &id, &text, wakes);
                    awake += i64::from(active(run.state));
                }
                heard.push(run.run_id);
            }
            if heard.is_empty() {
                let why = missed.pop().map(|missed| missed.why);
                let why = why.unwrap_or("Nobody is there who could hear this.".into());
                return Err(Error::Conflict(why));
            }
            now.said_to(id, &heard, missed)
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
                now.does(at, who, What::Forgets { id: id.clone() });
            }
            now.said_to(id, &spared, missed)
        })
    }
}

impl Now {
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
        self.does(at, who, hears);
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

    fn said_to(&self, id: String, to: &[RunId], missed: Vec<RunMissed>) -> Result<RunSaid> {
        let mut runs = self.scene.runs();
        runs.retain(|run| to.contains(&run.run_id));
        Ok(RunSaid {
            message_id: MessageId(id),
            runs,
            missed,
        })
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
            let text = format!("It goes on, because {} does.", run.name);
            self.starts_again(at, &below, text)?;
        }
        if let Some((id, words)) = words {
            self.hears(at, who, &id, &words, None);
        }
        // Nothing more is written down for it, so it ends as it did before.
        if !stopped {
            let step = Step::new(RunStepKind::Finished, "Done again. Nothing has changed.");
            self.plan(at, AGAIN, who, What::Does(step));
            let ends = What::Ends {
                because: run.because,
                report: run.report.map(|report| report.0),
                seen: true,
            };
            self.plan(at, AGAIN, who, ends);
        }
        Ok(())
    }

    fn starts_again(&mut self, at: Time, who: &RunId, text: String) -> Result<()> {
        let question = self.run(who)?.question;
        self.release(who, at);
        self.does(at, who, What::GoesOn { text });
        self.plan(at, NOTICES, who, What::Listens);
        let taken_back = |state: &QuestionState| matches!(state, QuestionState::Withdrawn { .. });
        if let Some(question) = question.filter(|question| taken_back(&question.state)) {
            let text = format!("Asked you again: {}", question.before.0);
            let step = Step::new(RunStepKind::Asked, text);
            self.plan(at, AGAIN, who, What::Does(step));
            self.plan(at, AGAIN, who, What::Asks);
        }
        Ok(())
    }
}

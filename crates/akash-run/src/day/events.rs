//! What happens in the day, one thing after the other.

pub mod steps;

use akash_proto::{RunChange, RunId, RunReply, RunStepKind};

use super::{
    pulls::Change,
    story::{Story, Word},
    told::{Agent, Stands},
    when::{SECOND, Time},
};

/// Agents that do something in the same minute don't do it in the same second.
const APART: i64 = 4 * SECOND;

/// One thing that happens to one agent.
#[derive(Debug, Clone)]
pub struct Event {
    pub at: Time,
    pub who: RunId,
    pub what: What,
}

#[derive(Debug, Clone)]
pub enum What {
    Begins,
    Hears {
        id: String,
        /// `None` for the person.
        from: Option<RunId>,
        /// `None` when that is now.
        sent: Option<Time>,
        text: String,
        /// How long until it listens. `None` for the files, which say themselves when it reads.
        wakes: Option<i64>,
    },
    Reads {
        id: String,
    },
    /// It takes up everything that it hasn't read yet.
    Listens,
    Works {
        because: String,
    },
    Does(Step),
    /// What the step it is at has shown so far.
    Shows(String),
    /// Where it is with its task.
    Tells(String),
    Asks,
    Stuck {
        since: Time,
        why: String,
        same: Option<String>,
    },
    Ends {
        because: String,
        report: Option<String>,
        /// The person saw it before they left.
        seen: bool,
    },
    Answers {
        id: String,
        answer: String,
    },
    /// The person answers its question.
    Decided {
        answer: RunReply,
        seen: String,
    },
    /// It has that answer in hand.
    Learns,
    /// The person stops it, or the one above it.
    Stops {
        text: String,
        because: String,
    },
    /// The person lets it go on, from where it was stopped or after it was done.
    GoesOn {
        text: String,
    },
    /// It was done before the person sent it back. When it has nothing to do, it is done again.
    Rests {
        because: String,
        report: Option<String>,
    },
    /// The person has looked at its result.
    Seen,
    /// The person takes back what they wrote to it.
    Forgets {
        id: String,
    },
    /// Something happens to a pull request that this agent made.
    Pull {
        number: u64,
        change: Change,
    },
}

#[derive(Debug, Clone)]
pub struct Step {
    pub kind: RunStepKind,
    pub text: String,
    pub path: Option<String>,
    pub said: Option<String>,
    pub run: Option<RunId>,
    pub shows: Option<String>,
    /// It is at this until it does something else.
    pub running: bool,
    pub writes: Vec<RunChange>,
    /// Pictures and pages by their ids, a later version after the one before.
    pub makes: Vec<String>,
}

impl Step {
    pub fn new(kind: RunStepKind, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
            path: None,
            said: None,
            run: None,
            shows: None,
            running: false,
            writes: Vec::new(),
            makes: Vec::new(),
        }
    }
}

impl What {
    /// The files only know the minute. Within it an agent first hears something, then does
    /// something, and then it is done.
    fn place(&self) -> u8 {
        match self {
            Self::Begins => 0,
            Self::Hears { .. } => 1,
            Self::Reads { .. } => 2,
            Self::Works { .. } => 3,
            Self::Does(_) | Self::Shows(_) => 4,
            Self::Tells(_) => 5,
            Self::Asks | Self::Stuck { .. } | Self::Ends { .. } => 6,
            // Pull requests. The files have no other kinds.
            _ => 7,
        }
    }
}

/// Everything in the day's files that happens by itself, each at a moment of its own.
pub fn events(story: &Story) -> Vec<Event> {
    let mut plan = Plan {
        story,
        events: Vec::new(),
    };
    let words = story.words();
    for word in &words {
        plan.word(word);
    }
    for (place, agent) in (0..).zip(story.agents()) {
        plan.agent(agent, &words, APART * place);
    }
    let mut events = plan.events;
    events.sort_by_key(|event| (event.at, event.what.place()));
    let mut last = Time(i64::MIN);
    for event in &mut events {
        event.at = event.at.max(Time(last.0.saturating_add(1)));
        last = event.at;
    }
    events
}

struct Plan<'a> {
    story: &'a Story,
    events: Vec<Event>,
}

impl Plan<'_> {
    /// `apart` is how far into its minute, for what is still to come.
    fn add(&mut self, written: Time, apart: i64, who: &RunId, what: What) {
        let moment = &self.story.clock.moment;
        let later = written > moment.at;
        let at = Time(written.0 + if later { apart } else { 0 });
        self.events.extend(moment.when(at).map(|at| Event {
            at,
            who: who.clone(),
            what,
        }));
    }

    fn word(&mut self, word: &Word) {
        let id = || word.id.clone();
        let place = self.story.agents().position(|agent| agent.id == word.who);
        let apart = APART * place.unwrap_or(0) as i64;
        if let Some(sent) = self.story.clock.moment.when(word.at) {
            let hears = What::Hears {
                id: id(),
                from: word.from.clone(),
                sent: Some(sent),
                text: word.text.clone(),
                wakes: None,
            };
            self.add(word.at, 0, &word.who, hears);
        }
        if let Some(read) = word.read {
            self.add(read, apart, &word.who, What::Reads { id: id() });
        }
        if let Some((at, answer)) = &word.answered {
            let answer = answer.clone();
            self.add(*at, apart, &word.who, What::Answers { id: id(), answer });
        }
    }

    fn agent(&mut self, agent: &Agent, words: &[Word], apart: i64) {
        let story = self.story;
        self.add(agent.started, 0, &agent.id, What::Begins);
        for (at, step) in steps::of(story, agent, words) {
            // Its words are there at once for the one it writes to.
            let writes = step.kind == RunStepKind::Said && step.run.is_some();
            let apart = if writes { 0 } else { apart };
            self.add(at, apart, &agent.id, What::Does(step));
        }
        for line in story.added.grows.get(&agent.id).into_iter().flatten() {
            self.add(line.at, apart, &agent.id, What::Shows(line.text.clone()));
        }

        for state in &agent.states {
            if !story.happens(&agent.id, state.at) {
                continue;
            }
            let because = state.why.clone();
            if state.state == Stands::Done
                && let Some(step) = steps::finished(story, agent, state)
            {
                self.add(state.at, apart, &agent.id, What::Does(step));
            }
            let what = match state.state {
                Stands::Working if state.at == agent.started => continue,
                Stands::Working => What::Works {
                    because: because.unwrap_or("It goes on from where it was.".into()),
                },
                Stands::Asks => What::Asks,
                // From when somebody noticed it.
                Stands::Stuck => continue,
                Stands::Done => What::Ends {
                    because: because.unwrap_or_default(),
                    report: story.report(agent, state.at),
                    seen: story.away().is_some_and(|(left, _)| state.at < left),
                },
            };
            self.add(state.at, apart, &agent.id, what);
        }
        self.stuck(agent, apart);

        for line in story.added.summaries.get(&agent.id).into_iter().flatten() {
            if story.happens(&agent.id, line.at) && !story.replaced(line.without.as_deref()) {
                self.add(line.at, apart, &agent.id, What::Tells(line.text.clone()));
            }
        }
        if let Some(&at) = story.added.ends.get(&agent.id)
            && story.happens(&agent.id, at)
        {
            self.add(at, apart, &agent.id, What::Tells(agent.summary.clone()));
        }
        for (at, number, change) in story.pull_changes(&agent.id) {
            if story.happens(&agent.id, at) {
                self.add(at, apart, &agent.id, What::Pull { number, change });
            }
        }
    }

    fn stuck(&mut self, agent: &Agent, apart: i64) {
        let Some(stuck) = &agent.stuck else {
            return;
        };
        let Some(since) = self.story.clock.moment.when(stuck.since) else {
            return;
        };
        let more = stuck.tries.iter().filter(|at| **at > stuck.noticed);
        for &at in std::iter::once(&stuck.noticed).chain(more) {
            let tries = stuck.tries.iter().filter(|tried| **tried <= at).count();
            let why = match tries {
                0 => stuck.agent_says.clone(),
                _ => format!(
                    "It has done the same check {tries} times, always with the same result."
                ),
            };
            let same = stuck.same_line.clone();
            self.add(at, apart, &agent.id, What::Stuck { since, why, same });
        }
    }
}

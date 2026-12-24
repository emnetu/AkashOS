//! The day's files, seen from the moment the day is opened at.
//!
//! While the day goes on, the person is there. So nothing happens in their name: what they say
//! and whom they start later that day is left out, with everything that follows from it.

use akash_proto::RunId;

use super::{
    clock::Clock,
    pulls::{self, Written},
    told::{self, Added, Agent, Because, Kind, Message, Picture, Stands, Step, Told},
    when::Time,
};

/// What the files call the person.
const YOU: &str = "you";

pub struct Story {
    pub told: Told,
    pub added: Added,
    pub pulls: Written,
    pub clock: Clock,
}

/// What somebody told one agent.
#[derive(Debug, Clone)]
pub struct Word {
    pub id: String,
    /// `None` for the person.
    pub from: Option<RunId>,
    pub who: RunId,
    /// Others got the same words.
    pub to_many: bool,
    pub at: Time,
    pub text: String,
    pub read: Option<Time>,
    pub answered: Option<(Time, String)>,
}

impl Story {
    pub fn open(clock: Clock) -> Self {
        Self {
            told: told::told(&clock),
            added: told::added(&clock),
            pulls: pulls::written(&clock),
            clock,
        }
    }

    /// Everyone who is there sooner or later.
    pub fn agents(&self) -> impl Iterator<Item = &Agent> {
        let there =
            |agent: &&Agent| agent.started_by != YOU || agent.started <= self.clock.moment.at;
        self.told.agents.iter().filter(there)
    }

    pub fn agent(&self, who: &str) -> Option<&Agent> {
        self.agents().find(|agent| agent.id.0 == who)
    }

    pub fn picture(&self, id: &str) -> Option<&Picture> {
        self.told.pictures.iter().find(|picture| picture.id == id)
    }

    pub fn above(&self, agent: &Agent) -> Option<&Agent> {
        self.agent(&agent.started_by)
    }

    /// When the person was away last, before this moment.
    pub fn away(&self) -> Option<(Time, Time)> {
        let breaks = self
            .told
            .moments
            .iter()
            .filter_map(|it| Some((it.away_since?, it.at)));
        let mut before = breaks.filter(|(left, _)| *left < self.clock.moment.at);
        let (left, came) = before.next_back()?;
        Some((left, came.min(self.clock.moment.at)))
    }

    /// Whether this can happen without words that nobody has said.
    pub fn happens(&self, who: &RunId, at: Time) -> bool {
        let follows = |it: &&Because| it.who == *who && (it.from..=it.to).contains(&at);
        let mut because = self.added.because_of.iter().filter(follows);
        because.all(|it| self.was_said(&it.message))
    }

    /// Something else happened in its place, because that message was said.
    pub fn replaced(&self, without: Option<&str>) -> bool {
        without.is_some_and(|message| self.was_said(message))
    }

    fn was_said(&self, message: &str) -> bool {
        let mut messages = self.told.messages.iter();
        messages.any(|it| it.id == message && (it.from != YOU || it.at <= self.clock.moment.at))
    }

    /// What it told whoever wants to know when it was done, at that moment.
    pub fn report(&self, agent: &Agent, at: Time) -> Option<String> {
        let mut messages = self.told.messages.iter();
        let message = messages.find(|it| it.from == agent.id.0 && it.at == at)?;
        Some(message.text.clone())
    }

    /// What it wrote to the person or to another agent while it had more to do.
    pub fn letters<'a>(&'a self, agent: &'a Agent) -> impl Iterator<Item = &'a Message> {
        let done = |at| {
            let mut states = agent.states.iter();
            states.any(|it| it.at == at && it.state == Stands::Done)
        };
        let messages = self.told.messages.iter().filter(|it| it.from == agent.id.0);
        messages.filter(move |it| !done(it.at) && self.happens(&agent.id, it.at))
    }

    /// Everything that agents are told, by the person or by each other.
    pub fn words(&self) -> Vec<Word> {
        let mut words = Vec::new();
        for message in &self.told.messages {
            let from = match message.from.as_str() {
                YOU if message.at <= self.clock.moment.at => None,
                YOU => continue,
                other => match self.agent(other) {
                    Some(agent) if self.happens(&agent.id, message.at) => Some(agent),
                    _ => continue,
                },
            };
            for got in &message.got {
                let Some(who) = self.agent(&got.who) else {
                    continue;
                };
                let word = Word {
                    id: message.id.clone(),
                    from: from.map(|agent| agent.id.clone()),
                    who: who.id.clone(),
                    to_many: message.got.len() > 1,
                    at: message.at,
                    text: message.text.clone(),
                    read: got.read,
                    answered: got.answered.zip(got.answer.clone()),
                };
                words.extend(from.and_then(|asked| heard_back(asked, &word)));
                words.push(word);
            }
        }
        for agent in self.agents() {
            words.extend(self.later_tasks(agent, &words));
        }
        words
    }

    /// What the person asked an agent for after its first task, where no message says it.
    fn later_tasks(&self, agent: &Agent, words: &[Word]) -> Vec<Word> {
        let known = |text: &str| {
            let mut words = words.iter();
            words.any(|word| word.who == agent.id && word.text == text)
        };
        let later = agent.asked.iter().zip(1..).skip(1);
        let mine = later.filter(|(asked, _)| {
            asked.by == YOU && asked.at <= self.clock.moment.at && !known(&asked.text)
        });
        let words = mine.map(|(asked, n)| Word {
            id: format!("{}-{n}", agent.id.0),
            from: None,
            who: agent.id.clone(),
            to_many: false,
            at: asked.at,
            text: asked.text.clone(),
            read: Some(asked.at),
            answered: None,
        });
        words.collect()
    }
}

/// An answer reaches the agent that asked as a message, if one of its steps reads it.
fn heard_back(asked: &Agent, word: &Word) -> Option<Word> {
    let (at, text) = word.answered.clone()?;
    let reads =
        |step: &&Step| step.kind == Kind::Read && step.at >= at && step.line.ends_with("answer");
    let read = asked.steps.iter().find(reads)?.at;
    Some(Word {
        id: format!("{}-answer", word.id),
        from: Some(word.who.clone()),
        who: asked.id.clone(),
        to_many: false,
        at,
        text,
        read: Some(read),
        answered: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(moment: &str) -> Story {
        Story::open(Clock::unmoved(moment))
    }

    #[test]
    fn an_answer_is_also_a_message_to_the_one_who_asked_when_it_reads_it() {
        let words = at("15:20").words();
        let heard = |id: &str| words.iter().find(|word| word.id == id);
        for (id, from, who) in [
            ("m2-answer", "alder", "clove"),
            ("m5-answer", "bracken", "rook"),
            ("m7-answer", "alder", "larch"),
        ] {
            let word = heard(id).unwrap();
            assert_eq!(word.from, Some(RunId(from.into())));
            assert_eq!(word.who, RunId(who.into()));
            assert!(word.read >= Some(word.at));
        }
        // Clove was done and never read this one.
        assert!(heard("m4-answer").is_none());
        // It asked for that before there were messages.
        assert!(heard("umber-2").is_some_and(|word| word.from.is_none()));
    }

    #[test]
    fn nothing_is_said_and_nobody_started_in_the_persons_name() {
        let story = at("10:00 x1");
        assert!(story.agent("woad").is_none() && story.agent("yarrow").is_none());
        let words = story.words();
        let later = |word: &&Word| word.from.is_none() && word.at > story.clock.moment.at;
        assert_eq!(words.iter().filter(later).count(), 0);
        // Dunlin was only asked for a wake at 10:31. Without that it stays done.
        let dunlin = story.agent("dunlin").unwrap();
        assert!(!words.iter().any(|word| word.id == "m13"));
        let happen = dunlin
            .steps
            .iter()
            .filter(|it| story.happens(&dunlin.id, it.at));
        assert_eq!(happen.count(), 7);

        // Whoever comes at the end sees all of it.
        let story = at("15:20");
        assert_eq!(story.agents().count(), 12);
        assert!(
            dunlin
                .steps
                .iter()
                .all(|it| story.happens(&dunlin.id, it.at))
        );
    }
}

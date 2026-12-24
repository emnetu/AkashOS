//! What the agents do because of something the person says or decides while the day is open.
//!
//! Each of them only reacts to what it reads or hears itself, and what it writes sets the next
//! one going. So whoever is stopped holds up what would have come from it, and nothing else.

use std::collections::{BTreeMap, HashMap};

use akash_proto::{QuestionState, RunId, RunMessage, RunState, RunStepKind};
use serde::Deserialize;

use super::{
    events::{Event, Step, What, steps},
    player::Now,
    told::{self, Kind},
    when::{SECOND, Time},
};
use crate::{office::active, question::choice_of};

/// How long until an agent has a step in which it reads what another one wrote.
const READS: i64 = 4 * SECOND;
const ANSWERS: i64 = 5 * SECOND;
const SAMPLE: &str = "This is the sample day, so I can only read this. A real agent would go on \
                      from here.";

/// `day/after.json`.
#[derive(Deserialize)]
pub struct After {
    /// What the person's words are about, and the words that tell it.
    topics: BTreeMap<String, Vec<String>>,
    /// The same for what the person says in the day's own files.
    means: HashMap<String, String>,
    /// The step in which an agent hears nothing.
    deaf_in: HashMap<RunId, String>,
    /// From when it is there, by the letter.
    arrives: Script,
    /// From when an agent reads it, or knows the answer to its question.
    reads: Script,
}

type Script = HashMap<RunId, HashMap<String, Vec<Entry>>>;

#[derive(Deserialize)]
struct Entry {
    /// Seconds.
    after: i64,
    /// Not when this letter was there before.
    unless: Option<String>,
    #[serde(flatten)]
    then: Then,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Then {
    /// The rest that the files have for it doesn't come any more.
    Instead,
    Listens,
    Does(Deed),
    Shows(String),
    Tells(String),
    Works(String),
    Writes(Letter),
    Answers {
        key: Option<String>,
        text: String,
    },
    Done {
        why: String,
        report: Letter,
    },
}

#[derive(Deserialize)]
struct Deed {
    kind: Kind,
    line: String,
    text: Option<String>,
    picture: Option<String>,
    #[serde(default)]
    running: bool,
}

#[derive(Deserialize)]
struct Letter {
    to: RunId,
    /// Each letter is written once, so this is its id too.
    key: String,
    text: String,
}

impl After {
    pub fn read() -> Self {
        let read = serde_json::from_str(include_str!("../../day/after.json"));
        read.expect("the files of the sample day can be read")
    }

    /// What a message is about. Between agents that is the letter itself.
    fn about<'a>(&'a self, message: &'a RunMessage) -> &'a str {
        let id = &message.message_id.0;
        if message.from.is_some() {
            return id;
        }
        let words = message.text.to_lowercase();
        let words = words.split(|c: char| !c.is_alphanumeric());
        let words: Vec<_> = words.filter(|word| !word.is_empty()).collect();
        let text = format!(" {} ", words.join(" "));
        let named = |words: &[String]| words.iter().any(|it| text.contains(&format!(" {it} ")));
        let mut topics = self.topics.iter();
        let topic = topics.find(|(_, words)| named(words));
        self.means
            .get(id)
            .unwrap_or(topic.map_or(id, |(topic, _)| topic))
    }
}

impl Now {
    /// Sets going what comes of this, as far as the files don't say it themselves.
    pub fn follows(&mut self, event: &Event) {
        let (who, at) = (&event.who, event.at);
        match &event.what {
            What::Hears {
                id,
                wakes: Some(wakes),
                ..
            } => self.wakes(who, id, *wakes, at),
            What::Listens => self.listens(who, at),
            // So that it does the same thing only once.
            What::Reads { id } => {
                let agent = self.scene.actor(who);
                let mut messages = agent.into_iter().flat_map(|agent| &agent.messages);
                if let Some(message) = messages.find(|it| it.message_id.0 == *id) {
                    let about = self.after.about(message).to_owned();
                    self.done.insert((who.clone(), about));
                }
            }
            What::Learns => {
                let agent = self.scene.actor(who);
                let question = agent.and_then(|agent| agent.run.question.as_ref());
                if let Some(QuestionState::Answered { answer, .. }) = question.map(|it| &it.state)
                    && let Some(choice) = choice_of(answer)
                {
                    self.takes_up(who, &format!("choice-{choice}"), None, at);
                }
            }
            // Nothing came of the person's words, so it ends as it did before.
            What::Rests { because, report } => {
                let agent = self.scene.actor(who);
                let idle = agent.filter(|agent| agent.is_at().is_none());
                if idle.is_some_and(|agent| agent.run.state == RunState::Working) {
                    let text = "Done again. Nothing has changed.";
                    let step = Step::new(RunStepKind::Finished, text);
                    self.does(at, who, What::Does(step));
                    let ends = What::Ends {
                        because: because.clone(),
                        report: report.clone(),
                        seen: true,
                    };
                    self.does(at, who, ends);
                }
            }
            What::Pull { number, change } => self.moves_on(*number, change, who, at),
            What::GoesOn { .. } => self.fills_places(at),
            _ => {}
        }
    }

    fn wakes(&mut self, who: &RunId, id: &str, wakes: i64, at: Time) {
        let after = self.after.clone();
        if let Some(entries) = after.arrives.get(who).and_then(|it| it.get(id)) {
            return self.plans(who, entries, None, at);
        }
        self.plan(at, wakes, who, What::Listens);
    }

    /// It reads everything that waits for it at once, as real agents do.
    fn listens(&mut self, who: &RunId, at: Time) {
        let after = self.after.clone();
        let Some(agent) = self.scene.actor(who) else {
            return;
        };
        let step = agent.is_at().map(|step| &step.text);
        let deaf = step.is_some() && step == after.deaf_in.get(who);
        if deaf || !active(agent.run.state) {
            return;
        }
        let waiting = agent.waiting();
        let many = |message: &RunMessage| self.scene.told(&message.message_id.0).count() > 1;
        let step = match &waiting[..] {
            [] => return,
            [one] => steps::reads(&self.story, one.from.as_ref(), many(one)),
            more => {
                let text = format!("Read {} messages", more.len());
                Step::new(RunStepKind::Told, text)
            }
        };
        for message in &waiting {
            self.takes_up(who, after.about(message), Some(message), at);
            let id = message.message_id.0.clone();
            self.plan(at, 0, who, What::Reads { id });
        }
        self.plan(at, 0, who, What::Does(step));
    }

    fn takes_up(&mut self, who: &RunId, about: &str, message: Option<&RunMessage>, at: Time) {
        let after = self.after.clone();
        if let Some(entries) = after.reads.get(who).and_then(|it| it.get(about))
            && self.done.insert((who.clone(), about.to_owned()))
        {
            return self.plans(who, entries, message, at);
        }
        let Some(message) = message.filter(|message| message.from.is_none()) else {
            return;
        };
        let id = message.message_id.0.clone();
        if self.scene.told(&id).count() == 1 {
            let answer = SAMPLE.into();
            self.plan(at, ANSWERS, who, What::Answers { id, answer });
        }
    }

    fn plans(&mut self, who: &RunId, entries: &[Entry], cause: Option<&RunMessage>, at: Time) {
        let story = self.story.clone();
        let Some(agent) = story.agent(&who.0) else {
            return;
        };
        let letter = |letter: &Letter| {
            let what = What::Hears {
                id: letter.key.clone(),
                from: Some(who.clone()),
                sent: None,
                text: letter.text.clone(),
                wakes: Some(READS),
            };
            (letter.to.clone(), what)
        };
        for entry in entries {
            let heard = |id| self.scene.told(id).any(|agent| agent.run.run_id == *who);
            if entry.unless.as_deref().is_some_and(heard) {
                continue;
            }
            let own = |what| (who.clone(), what);
            let then = match &entry.then {
                Then::Instead => {
                    self.nothing_else(who);
                    continue;
                }
                Then::Listens => vec![own(What::Listens)],
                Then::Does(deed) => {
                    let step = steps::one(&story, agent, &[], &deed.written(at));
                    vec![own(What::Does(step))]
                }
                Then::Shows(text) => vec![own(What::Shows(text.clone()))],
                Then::Tells(text) => vec![own(What::Tells(text.clone()))],
                Then::Works(because) => vec![own(What::Works {
                    because: because.clone(),
                })],
                Then::Writes(it) => {
                    let step = steps::wrote(&story, &it.to.0, &it.text);
                    vec![own(What::Does(step)), letter(it)]
                }
                Then::Answers { key, text } => {
                    let Some(message) = cause else {
                        continue;
                    };
                    let (id, answer) = (message.message_id.0.clone(), text.clone());
                    let back = message.from.as_ref().map(|asked| {
                        let key = key.clone().unwrap_or_else(|| format!("{id}-answer"));
                        let (to, text) = (asked.clone(), text.clone());
                        letter(&Letter { to, key, text })
                    });
                    let answers = own(What::Answers { id, answer });
                    std::iter::once(answers).chain(back).collect()
                }
                Then::Done { why, report } => {
                    let mut step = Step::new(RunStepKind::Finished, why);
                    step.said = Some(report.text.clone());
                    let ends = What::Ends {
                        because: why.clone(),
                        report: Some(report.text.clone()),
                        seen: false,
                    };
                    vec![own(What::Does(step)), own(ends), letter(report)]
                }
            };
            for (who, what) in then {
                self.plan(at, entry.after * SECOND, &who, what);
            }
        }
    }
}

impl Deed {
    fn written(&self, at: Time) -> told::Step {
        told::Step {
            at,
            kind: self.kind,
            line: self.line.clone(),
            text: self.text.clone(),
            agent: None,
            picture: self.picture.clone(),
            earlier: false,
            running: self.running,
            made: None,
            without: None,
        }
    }
}

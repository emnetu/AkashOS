//! How the day stands: what each agent has done, heard and made so far.

mod actor;
mod view;

use std::sync::Arc;

use akash_proto::{
    Made, MayChange, ProjectId, QuestionId, QuestionState, Run, RunAgent, RunChoice, RunId,
    RunQuestion, RunState, RunStepKind, Said,
};

use actor::Actor;

use super::{
    events::{Event, Step, What},
    pictures::{self, Version},
    pulls::{Change, Pulls},
    story::Story,
};
use crate::question;

pub struct Scene {
    pub story: Arc<Story>,
    versions: Vec<Version>,
    /// In the order they started.
    agents: Vec<Actor>,
    /// Every version, the oldest first.
    made: Vec<Made>,
    pub pulls: Pulls,
    cursor: u64,
    /// The cursor when an agent was last removed.
    gone: u64,
}

impl Scene {
    /// Before anything has happened. `cursor` is where an earlier scene stopped.
    pub fn new(story: Arc<Story>, cursor: u64) -> Self {
        Self {
            versions: pictures::versions(&story.told),
            story,
            agents: Vec::new(),
            made: Vec::new(),
            pulls: Pulls::default(),
            cursor,
            gone: cursor,
        }
    }

    pub fn apply(&mut self, event: &Event) {
        let at_ms = self.story.clock.real(event.at);
        if matches!(event.what, What::Begins) {
            return self.begins(&event.who, at_ms);
        }
        if let What::Pull { number, change } = &event.what {
            if let Some(pull) = self.story.pull(*number) {
                self.pulls.apply(pull, change, at_ms);
            }
            self.cursor += 1;
            if !matches!(change, Change::SentBack { .. }) {
                return;
            }
        }
        let mut agents = self.agents.iter();
        let Some(place) = agents.position(|agent| agent.run.run_id == event.who) else {
            return;
        };
        match &event.what {
            What::Listens | What::Rests { .. } => return,
            What::Does(step) => self.makes(place, step, at_ms),
            What::Asks => self.agents[place].run.question = self.question(&event.who, at_ms),
            _ => {}
        }
        self.cursor += 1;
        let agent = &mut self.agents[place];
        agent.cursor = self.cursor;
        agent.apply(&event.what, at_ms, &self.story.clock);
        self.pulls.may_come_back(&event.who, &event.what, at_ms);
    }

    /// These agents go, with everything they made.
    pub fn remove(&mut self, who: &[RunId]) {
        let stays = |id: &RunId| !who.contains(id);
        self.agents.retain(|agent| stays(&agent.run.run_id));
        self.made
            .retain(|made| made.by.last().is_none_or(|by| stays(&by.run_id)));
        self.cursor += 1;
        self.gone = self.cursor;
    }

    fn begins(&mut self, who: &RunId, at_ms: i64) {
        let story = self.story.clone();
        let Some(agent) = story.agent(&who.0) else {
            return;
        };
        let mut projects = story.told.projects.iter();
        let project = projects.find(|project| project.id == agent.project);
        let task = agent.asked.first().map(|asked| asked.text.clone());
        let started = Step::new(RunStepKind::Started, "Started on a copy of the project");
        let above = story.above(agent);
        self.agents.push(Actor::new(Run {
            run_id: who.clone(),
            name: agent.name.clone(),
            part: Some(agent.job.clone()),
            project_id: Some(ProjectId(agent.project.clone())),
            project: project.map_or_else(String::new, |project| project.name.clone()),
            under: above.map(|above| above.id.clone()),
            shares: None,
            task: task.unwrap_or_default(),
            about: None,
            may_change: MayChange::Everything,
            others: 0,
            by: RunAgent::Sample,
            state: RunState::Working,
            cut_off: false,
            refused: false,
            stuck: None,
            since_ms: at_ms,
            // Nobody applies anything here, so it doesn't say what real runs say.
            because: format!("{} started it.", above.map_or("You", |above| &above.name)),
            started_ms: at_ms,
            question: None,
            earlier: Vec::new(),
            messages: Vec::new(),
            saying: None,
            summary: None,
            report: None,
            seen: false,
            last: started.at(1, at_ms),
            steps: 0,
            read: 0,
            changed: 0,
            left_out: 0,
            made: 0,
            newest: None,
            can_undo: false,
        }));
        // Everyone in its tree can start one less.
        self.cursor += 1;
        let top = self.way(who).first().map(|top| top.run_id.clone());
        let tree: Vec<RunId> = self.below(&top.unwrap_or(who.clone()));
        for agent in &mut self.agents {
            if tree.contains(&agent.run.run_id) {
                agent.cursor = self.cursor;
            }
        }
    }

    fn makes(&mut self, place: usize, step: &Step, at_ms: i64) {
        let agent = &self.agents[place];
        let (run, seq) = (agent.run.clone(), agent.steps.len() as u32 + 1);
        for id in &step.makes {
            let mut versions = self.versions.iter();
            let Some(version) = versions.find(|version| version.id.0 == *id) else {
                continue;
            };
            self.made.push(Made {
                made_id: version.id.clone(),
                file: version.file.clone(),
                at_ms,
                path: version.path.clone(),
                what: version.what.clone(),
                title: Some(Said(version.title.clone())),
                says: Some(Said(version.says.clone())).filter(|says| !says.0.is_empty()),
                project_id: run.project_id.clone(),
                project: run.project.clone(),
                by: self.way(&run.run_id),
                step: seq,
                version: version.version,
                before: version.before.clone(),
            });
        }
    }

    fn question(&self, who: &RunId, asked_ms: i64) -> Option<RunQuestion> {
        let agent = self.story.agent(&who.0)?;
        let asks = agent.question.as_ref()?;
        let said = |text: &str| Said(text.into());
        let choices = asks.choices.iter().map(|choice| RunChoice {
            answer: said(&choice.answer),
            effect: said(&choice.effect),
            writes: Vec::new(),
            picture: self.made(&choice.picture).cloned(),
        });
        let waiting = asks.holds_up.iter().map(|held| {
            let name = self
                .story
                .agent(&held.agent.0)
                .map(|agent| agent.name.as_str());
            format!("{} {}.", name.unwrap_or_default(), held.why)
        });
        // Asked again, it keeps the place of the first time.
        let before = self
            .actor(who)
            .and_then(|agent| agent.run.question.as_ref());
        let times = before.and_then(|before| before.question_id.0.parse().ok());
        let id = QuestionId(times.map_or(1, |times: u32| times + 1).to_string());
        let mut question = RunQuestion {
            question_id: id.clone(),
            first: before.map_or(id, |before| before.first.clone()),
            cause: String::new(),
            asked_ms,
            doing: said(&asks.doing),
            before: said(&asks.question),
            after: said(""),
            place: None,
            found: Vec::new(),
            choices: choices.collect(),
            suggestion: Some(said(&asks.because)),
            waiting: Said(waiting.collect::<Vec<_>>().join(" ")),
            outdated: Vec::new(),
            state: QuestionState::Open,
        };
        question.cause = question::cause(&agent.project, &question);
        Some(question)
    }
}

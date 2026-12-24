//! The pull requests of the sample day as they are written down: those in `day/day.json`, and
//! `day/pulls.json` with what that one leaves open. Everything in both is invented.

use akash_proto::{MergeWay, RunId};
use serde::Deserialize;

use crate::day::{clock::Clock, told::read, when::Time};

#[derive(Deserialize)]
pub struct Pull {
    pub number: u64,
    pub project: String,
    /// An agent, or "you".
    pub by: RunId,
    pub title: String,
    pub what: String,
    pub issue: Option<u64>,
    /// The first is when it was opened. None for what isn't open yet.
    #[serde(default)]
    pub states: Vec<State>,
    /// How it stands in the last of them.
    #[serde(default)]
    pub line: String,
    pub checks: Option<Checked>,
    pub size: Size,
    pub picture: Option<String>,
    pub solved_by: Option<Merged>,
    pub conflict: Option<Conflict>,
    pub last_word: Option<Word>,
    /// How it stands before it is opened.
    #[serde(default)]
    pub waits: Vec<Waits>,
    /// Where its agent is with its task once it is open.
    pub then: Option<String>,
    /// Merged before, and undone by this one.
    pub takes_back: Option<u64>,
}

#[derive(Deserialize)]
pub struct State {
    pub at: Time,
    pub state: Stands,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum Stands {
    #[serde(rename = "checking")]
    Checking,
    #[serde(rename = "ready")]
    Ready,
    #[serde(rename = "checks failed")]
    Failed,
    #[serde(rename = "waiting for a review")]
    InReview,
    /// Somebody else's fix for the same issue went in.
    #[serde(rename = "solved elsewhere")]
    Solved,
    #[serde(rename = "conflict")]
    Conflict,
}

/// The check that fails, and what it says.
#[derive(Deserialize)]
pub struct Checked {
    pub name: Option<String>,
    pub says: Option<String>,
}

#[derive(Deserialize)]
pub struct Size {
    pub files: u32,
    pub added: u32,
    pub removed: u32,
}

#[derive(Deserialize)]
pub struct Merged {
    pub number: u64,
    pub title: String,
    pub by: String,
    pub merged: Time,
    pub agent_says: Option<String>,
}

#[derive(Deserialize)]
pub struct Conflict {
    pub file: String,
    pub places: u32,
    pub with: Merged,
    pub agent_says: String,
}

#[derive(Deserialize)]
pub struct Word {
    pub by: String,
    pub at: Time,
    pub text: String,
}

#[derive(Deserialize)]
pub struct Waits {
    pub at: Time,
    pub line: String,
    /// Only a place is missing.
    pub ready: bool,
}

#[derive(Deserialize)]
pub struct Written {
    projects: Vec<Project>,
    issues: Vec<Issue>,
    details: Vec<Details>,
    pub waiting: Vec<Pull>,
    /// Those that the person opens to take another one back.
    pub back: Vec<Pull>,
}

#[derive(Deserialize)]
pub struct Project {
    id: String,
    pub merges: Vec<MergeWay>,
    pub most: Option<u32>,
    pub checks: Vec<Group>,
}

#[derive(Deserialize)]
pub struct Group {
    pub group: Option<String>,
    pub names: Vec<String>,
}

#[derive(Deserialize)]
pub struct Issue {
    number: u64,
    pub title: String,
}

#[derive(Deserialize)]
pub struct Details {
    number: u64,
    pub branch: String,
    pub head: String,
    pub commits: u32,
    pub about: String,
}

impl Written {
    pub fn project(&self, id: &str) -> Option<&Project> {
        self.projects.iter().find(|project| project.id == id)
    }

    pub fn issue(&self, number: u64) -> Option<&Issue> {
        self.issues.iter().find(|issue| issue.number == number)
    }

    pub fn details(&self, number: u64) -> Option<&Details> {
        self.details.iter().find(|it| it.number == number)
    }
}

pub fn written(clock: &Clock) -> Written {
    read(include_str!("../../../day/pulls.json"), clock)
}

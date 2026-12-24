//! The sample day as it is written down: `day/day.json`, and `day/added.json` with what that
//! one leaves open. Everything in both is invented.

use std::collections::HashMap;

use akash_proto::RunId;
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;

use super::{clock::Clock, pulls::Pull, when::Time};

#[derive(Deserialize)]
pub struct Told {
    pub projects: Vec<Project>,
    pub agents: Vec<Agent>,
    pub pictures: Vec<Picture>,
    pub messages: Vec<Message>,
    pub moments: Vec<Return>,
    pub pull_requests: Vec<Pull>,
}

/// A moment at which the person comes back, or only looks.
#[derive(Deserialize)]
pub struct Return {
    pub at: Time,
    pub away_since: Option<Time>,
}

#[derive(Clone, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub started: Time,
}

#[derive(Deserialize)]
pub struct Agent {
    pub id: RunId,
    pub name: String,
    pub job: String,
    pub project: String,
    /// An agent, or "you".
    pub started_by: String,
    pub started: Time,
    /// The first is its task.
    pub asked: Vec<Asked>,
    pub states: Vec<State>,
    /// Only true at the end of the day. `added.json` knows the ones before.
    pub summary: String,
    pub steps: Vec<Step>,
    pub question: Option<Question>,
    pub stuck: Option<Stuck>,
    pub made: Option<Letters>,
}

#[derive(Deserialize)]
pub struct Asked {
    pub by: String,
    pub at: Time,
    pub text: String,
}

#[derive(Deserialize)]
pub struct State {
    pub at: Time,
    pub state: Stands,
    pub why: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stands {
    Working,
    Asks,
    Stuck,
    Done,
}

#[derive(Clone, Deserialize)]
pub struct Step {
    pub at: Time,
    pub kind: Kind,
    pub line: String,
    /// The agent's own words after `think`, `say` and `ask`. Otherwise what came of the step.
    pub text: Option<String>,
    /// Whom it started.
    pub agent: Option<RunId>,
    pub picture: Option<String>,
    /// The version before the one `picture` names.
    #[serde(default)]
    pub earlier: bool,
    #[serde(default)]
    pub running: bool,
    /// It wrote the [`Letters`].
    pub made: Option<String>,
    /// The message that puts something else in its place.
    pub without: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Think,
    Say,
    Ask,
    Change,
    Start,
    Read,
    Run,
    Picture,
    Open,
    Search,
}

#[derive(Deserialize)]
pub struct Question {
    pub doing: String,
    pub question: String,
    pub choices: Vec<Choice>,
    pub because: String,
    pub holds_up: Vec<HeldUp>,
}

#[derive(Deserialize)]
pub struct Choice {
    pub answer: String,
    pub effect: String,
    pub picture: String,
}

#[derive(Deserialize)]
pub struct HeldUp {
    pub agent: RunId,
    /// Goes on after its name: "can't finish the evening without the last night".
    pub why: String,
}

#[derive(Deserialize)]
pub struct Stuck {
    pub since: Time,
    pub noticed: Time,
    #[serde(default)]
    pub tries: Vec<Time>,
    pub same_line: Option<String>,
    pub agent_says: String,
    pub would_help: String,
}

#[derive(Deserialize)]
pub struct Letters {
    pub items: Vec<Letter>,
}

#[derive(Deserialize)]
pub struct Letter {
    pub to: String,
    pub text: String,
}

#[derive(Deserialize)]
pub struct Picture {
    pub id: String,
    pub kind: PictureKind,
    pub title: String,
    pub file: String,
    pub width: u32,
    pub height: u32,
    pub why: String,
    pub before: Option<PictureBefore>,
    /// Another picture of the same thing, which this one makes old.
    pub replaces: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PictureKind {
    Picture,
    /// A page that somebody can use. The file shows what it looks like.
    Page,
}

#[derive(Deserialize)]
pub struct PictureBefore {
    pub id: String,
    pub file: String,
}

#[derive(Deserialize)]
pub struct Message {
    pub id: String,
    /// An agent, or "you".
    pub from: String,
    pub to: String,
    pub at: Time,
    pub text: String,
    pub got: Vec<Got>,
}

#[derive(Deserialize)]
pub struct Got {
    pub who: String,
    pub read: Option<Time>,
    pub answered: Option<Time>,
    pub answer: Option<String>,
}

#[derive(Deserialize)]
pub struct Added {
    /// Steps that somebody sees who comes at another time than the end of the day.
    pub steps: HashMap<RunId, Vec<Step>>,
    /// What the step an agent is at has shown so far.
    pub grows: HashMap<RunId, Vec<Line>>,
    /// Where an agent was with its task, from that moment on.
    pub summaries: HashMap<RunId, Vec<Line>>,
    /// Since when its summary in `day.json` is true.
    pub ends: HashMap<RunId, Time>,
    pub because_of: Vec<Because>,
    /// Clove has written it again since, and `day.json` only knows the new one.
    pub third_letter_before: String,
}

#[derive(Deserialize)]
pub struct Line {
    pub at: Time,
    pub text: String,
    pub without: Option<String>,
}

/// What an agent does in this time, it only does because the person wrote that message.
#[derive(Deserialize)]
pub struct Because {
    pub message: String,
    pub who: RunId,
    pub from: Time,
    pub to: Time,
}

pub fn told(clock: &Clock) -> Told {
    read(include_str!("../../day/day.json"), clock)
}

pub fn added(clock: &Clock) -> Added {
    read(include_str!("../../day/added.json"), clock)
}

pub(super) fn read<T: DeserializeOwned>(file: &str, clock: &Clock) -> T {
    let read = serde_json::from_str(file).and_then(|mut file: Value| {
        clock.moves(&mut file);
        serde_json::from_value(file)
    });
    read.expect("the files of the sample day can be read")
}

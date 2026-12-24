//! Directing many agents: who started whom, what the person tells them, what they make, and
//! what happened while nobody looked.
//!
//! An agent can start others for parts of its task. They report to it, and it reports to the
//! person, who decides about one result for all of them. [`Run::under`] says who started
//! whom. A tree stays or goes as a whole, so whoever has a run has everyone above it too.
//!
//! An agent can write to the one that started it and to those it started. Questions about
//! what the person wants go to the person, from every level.
//!
//! Nobody is at work below an agent that isn't. Stopping one stops everyone below it, and
//! when it goes on, so do they.

use serde::{Deserialize, Serialize};

use crate::{ProjectId, Run, RunId, Said};

/// The agent the person started, those it started, and those that they started.
pub const RUN_LEVELS: u32 = 3;
/// The most [`others`](crate::RunStart::others) that a start can allow.
pub const RUN_OTHERS: u32 = 39;
/// At work in one project, or waiting there for an answer. With that many, no agent can
/// start another. The person still can.
pub const RUNS_AT_ONCE: u32 = 12;

/// An agent as a sentence names it. A list of these is the way down to one, from the agent
/// the person started: "Kite › Finch".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedRun {
    pub run_id: RunId,
    pub name: String,
    /// Its task in short. Only the first one's is in the person's words.
    pub task: String,
}

/// It is at work and gets nowhere. AkashOS sees that by itself and never asks the agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunStuck {
    pub since_ms: i64,
    /// One sentence: "It has done the same step 14 times, with the same result each time." Or
    /// it has given no sign of life for ten minutes.
    pub why: String,
    /// The line that comes back each time, as it stands in what these steps
    /// [show](crate::RunStep::shows). As untrusted as they are.
    #[serde(default)]
    pub same: Option<String>,
}

/// `POST /api/run/say`: the person's words to one, some or all agents. Answers with
/// [`RunSaid`]. Each agent gets them itself, with its next step. None has to pass them on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunSay {
    pub to: RunAudience,
    /// 1 to 4000 characters.
    pub text: String,
    /// The number of the [pull request](crate::PullRequest) the person sends back with these
    /// words. An agent can have several, so AkashOS tells it which one is meant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "are", rename_all = "snake_case", deny_unknown_fields)]
pub enum RunAudience {
    /// Exactly these. One that has ended goes on with these words, as with `/api/run/resume`.
    Runs {
        runs: Vec<RunId>,
    },
    /// This one and everyone below it. Here and in the next two, a tree gets it unless the
    /// agent at its top was applied, stopped or has failed. Whoever has ended in another one
    /// isn't woken up. It hears it when it goes on.
    Tree {
        run: RunId,
    },
    Project {
        project_id: ProjectId,
    },
    /// In all projects.
    Everyone,
}

/// `POST /api/run/unsay`: takes the person's words back from everyone who hasn't read them.
/// Answers with [`RunSaid`]: `runs` don't get them any more, `missed` had read them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunUnsay {
    pub message_id: MessageId,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunSaid {
    pub message_id: MessageId,
    /// Everyone who gets it. It is refused when that would be nobody.
    pub runs: Vec<Run>,
    pub missed: Vec<RunMissed>,
}

/// Someone who was meant and can't hear it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunMissed {
    pub run_id: RunId,
    /// One sentence.
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MessageId(pub String);

/// What somebody told an agent, while it was at work or to set it to work again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunMessage {
    /// The same for everyone who got these words.
    pub message_id: MessageId,
    /// The agent directly above or below that wrote it. `None` for the person.
    pub from: Option<RunId>,
    pub at_ms: i64,
    /// With `from` an agent's words, and untrusted: show them as a quotation.
    pub text: String,
    pub state: MessageState,
    /// The number of the [pull request](crate::PullRequest) the person sent back with these words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum MessageState {
    /// It hears it with its next step, or when it goes on. It can't finish before that, and
    /// a restart of AkashOS doesn't lose it.
    Queued,
    /// It has done something since, with the words in hand.
    Read { at_ms: i64 },
    /// It said something back.
    Answered {
        read_ms: i64,
        at_ms: i64,
        answer: Said,
    },
}

/// `POST /api/run/made`: pictures and pages that agents wrote into their copies. Answers with
/// [`MadeList`]. Each copy has a file once, in its latest version, whether or not it was
/// applied. What an agent takes over from another as it is, isn't there twice.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MadeQuery {
    /// `None` for all projects.
    #[serde(default)]
    pub project_id: Option<ProjectId>,
    /// Only what this one and everyone below it made.
    #[serde(default)]
    pub run_id: Option<RunId>,
    /// Only what was made at this moment or later.
    #[serde(default)]
    pub since_ms: Option<i64>,
    /// Goes on after the last one of an earlier answer.
    #[serde(default)]
    pub before: Option<MadeId>,
    /// 60 without it, and at most 200.
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadeList {
    /// The newest first.
    pub made: Vec<Made>,
    /// There are older ones. Ask again with [`MadeQuery::before`].
    pub more: bool,
}

/// Stands for one file in exactly this version. When it is written again, it gets another
/// one, so what was fetched with an id can be kept.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MadeId(pub String);

/// The same in every version of a file, whichever agent in its copy writes it. A newer one with
/// the same mark takes the place of the one before.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MadeFile(pub String);

/// Everything a wall of pictures says about one of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Made {
    pub made_id: MadeId,
    pub file: MadeFile,
    pub at_ms: i64,
    pub path: String,
    pub what: MadeWhat,
    /// What it calls itself: the title inside a page or an SVG.
    pub title: Option<Said>,
    /// What the agent said with the step that wrote it, or else the last thing before that. At
    /// most 300 characters.
    pub says: Option<Said>,
    /// `None` when the project isn't granted any more.
    pub project_id: Option<ProjectId>,
    pub project: String,
    /// The way down to the agent that made it, which is the last one. Its task says what for.
    pub by: Vec<NamedRun>,
    /// The step of that agent which wrote this version: its [`seq`](crate::RunStep::seq).
    pub step: u32,
    /// Counts on when the file is written again, also by another agent in the same copy.
    pub version: u32,
    /// The version before this one, for as long as it can still be fetched. It isn't listed any
    /// more.
    #[serde(default)]
    pub before: Option<MadeId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum MadeWhat {
    /// In pixels, as its author meant it.
    Picture { width: u32, height: u32 },
    /// An HTML page.
    Page {
        /// It wants to run scripts. They don't run here, so it can look unfinished.
        scripts: bool,
    },
}

/// `POST /api/run/picture`: answers with a PNG, JPEG or WebP picture. AkashOS draws it from
/// what the agent wrote, also from an SVG. The window never gets the agent's own bytes. 404
/// when an agent has deleted the file, and for a version that was replaced, unless the newer
/// one names it as the one [`before`](Made::before).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PictureOf {
    pub made_id: MadeId,
    pub size: PictureSize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PictureSize {
    /// At most 640 pixels wide, and ready before it is listed. Of one that is taller than twice
    /// its width, this is only the top.
    Small,
    /// For a closer look: at most 10 million pixels. An SVG is drawn large, whatever size it
    /// gives itself.
    Whole,
}

/// `POST /api/run/page`: answers with [`MadePage`], or with 404 as `/api/run/picture`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PageOf {
    pub made_id: MadeId,
}

/// A page in one piece, with its own styles and pictures and without its scripts. Untrusted:
/// show it only through `srcdoc`, in a frame whose `sandbox` is empty.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MadePage {
    pub html: String,
    /// What it names and doesn't get: files that aren't there, and everything from the web.
    pub missing: Vec<String>,
}

/// `POST /api/run/since`: what finished, got stuck or asked, over all projects. Answers with
/// [`RunNews`], from memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunSince {
    /// Counts what happened at this moment or later.
    pub since_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunNews {
    /// How it stands at this moment. The next question can start here.
    pub now_ms: i64,
    /// All of them. Where the person is needed comes first, where nothing happened last.
    pub projects: Vec<ProjectNews>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectNews {
    /// `None` when the project isn't granted any more.
    pub project_id: Option<ProjectId>,
    pub project: String,
    /// How it stands now, as in [`Standing::line`](crate::Standing::line): "8 agents: 1 asks you
    /// something, 1 is stuck, 4 are working, 2 are done."
    pub line: String,
    /// What holds up others first, then what else needs the person, then the latest first. Each
    /// agent is there once, as it stands now: one that asked, got its answer and finished has
    /// finished. What needed the person earlier and still does is there as well.
    pub events: Vec<RunEvent>,
    pub at_work: u32,
    /// Pictures and pages since then.
    pub made: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunEvent {
    pub what: RunEventKind,
    pub at_ms: i64,
    /// The way down to the agent it is about, which is the last one.
    pub who: Vec<NamedRun>,
    /// One or two sentences that can stand alone.
    pub text: String,
    /// The [`Need`](crate::Need) that belongs to it, by its id. `None` when there is nothing
    /// to decide.
    pub need: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunEventKind {
    /// It waits for an answer.
    Asked,
    /// With a `need`, its result waits for the person. One below has reported to the one above.
    Finished,
    /// It failed, was cut off by a restart, or is at work and gets nowhere: [`RunStuck`].
    Stuck,
}

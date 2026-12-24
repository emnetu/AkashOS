//! One action, whether it is pressed or typed.
//!
//! "Make it dark" in the asking field and a button beside a setting lead to the same
//! [`Deed`]. The service writes deeds, from its own records and from the person's words.
//! A model, an item or a project's file never does: a [`ViewPlan`](crate::ViewPlan) has
//! no room for one. The window carries a deed out through the route that action already
//! has, so a deed grants nothing by itself.

use serde::{Deserialize, Serialize};

use crate::{
    Appearance, CheckpointId, Forget, ItemAction, ItemId, MotionPreference, PlaceId, ProjectId,
    ProviderId, RestoreScope, RunAudience, SessionId,
};

/// Something the person can press, with what it will do said beforehand.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Offer {
    /// "Merge it"
    pub label: String,
    /// "Adds 3 commits to main. Nothing is published."
    pub effect: String,
    /// Whether AkashOS can put things back afterwards. Without a way back the window asks
    /// before it acts. Known by the service, never claimed by a model.
    pub way_back: bool,
    pub deed: Deed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Deed {
    /// Done at once. `was` is what an undo goes back to.
    Set {
        to: Setting,
        was: Setting,
    },
    /// Without `about`: all of them. It only shows, and changes nothing.
    ShowSettings {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        about: Option<SettingName>,
    },
    Help,
    /// Opens the way to connect. The person still signs in themselves.
    Connect {
        provider: ProviderId,
    },
    Disconnect {
        provider: ProviderId,
    },
    ShowMachine {
        about: MachineQuestion,
    },
    /// Without `change`: the newest change that can be undone.
    Undo {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        change: Option<u64>,
    },
    ShowHistory,
    /// What was deleted and can still come back.
    ShowBin,
    /// The earlier versions of a whole project, each with what going back to it would change.
    ShowVersions {
        project: ProjectId,
        /// The one to look at first. Without it, that's the newest.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<CheckpointId>,
    },
    /// Puts a whole project back to one of its versions. What is there now is kept before, so
    /// going back to that undoes this.
    GoBack {
        project: ProjectId,
        to: CheckpointId,
        scope: RestoreScope,
        /// [`RestorePreview::seen`](crate::RestorePreview::seen) of what the person has read.
        /// What changed since stays.
        seen: CheckpointId,
    },
    /// Keeps a version of a whole project as it is now.
    KeepVersion {
        project: ProjectId,
    },
    /// Opens the person's list, optionally narrowed down. Never forgets anything.
    ShowMemories {
        words: String,
    },
    /// Focus the download button. Opening the page never saves a file.
    ShowMemoryExport,
    /// Focus the import button. Only a separate press can choose a file.
    ShowMemoryImport,
    /// The exact words after the instruction in the person's typed submission.
    Remember {
        sentence: String,
    },
    EnableMemory,
    /// Only after showing the effect and getting a yes.
    ForgetMemories {
        target: Forget,
        seen: String,
    },

    /// Everything, from far away.
    ShowWorld,
    Go {
        place: PlaceId,
    },
    /// The next thing that needs the person.
    ShowNeeds,

    OpenFile {
        project: ProjectId,
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line: Option<u32>,
    },
    /// Without `project`: in all of them.
    Find {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<ProjectId>,
        words: String,
    },
    Compare {
        project: ProjectId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
    },
    OpenTerminal {
        project: ProjectId,
    },
    ShowTerminal {
        session: SessionId,
    },
    /// The person's own server on this computer.
    OpenServer {
        port: u16,
    },

    /// Shows what the agent would be allowed to do. It starts only when the person says so.
    PrepareRun {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<ProjectId>,
        task: String,
        /// The person explicitly asked for practice, even if a model is connected.
        #[serde(default)]
        practice: bool,
    },
    AnswerRun {
        run: RunId,
        question: QuestionId,
        choice: u32,
        /// Everyone else this answer is for, because they ask the same. An agent that asks
        /// later isn't meant.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        also: Vec<AskedBy>,
    },
    /// Only the window that received the sample answer can offer to take it back.
    /// The window keeps its receipt separately. A service offer cannot invoke this.
    #[serde(skip)]
    UndoSampleAnswer {
        run: RunId,
        question: QuestionId,
    },
    ReviewRun {
        run: RunId,
    },
    StopRun {
        run: RunId,
    },
    /// Writes to one, some or all agents. The words can be taken back from whoever hasn't read
    /// them yet.
    SayToRuns {
        to: RunAudience,
        text: String,
    },
    /// Opens a pull request once more that the person has just closed. The window has the way
    /// back that came with closing it, and without that nothing happens.
    ReopenPull {
        project: ProjectId,
        number: u64,
    },
    /// The pictures and pages that agents made. Without `project`: in all of them.
    ShowMade {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<ProjectId>,
    },
    /// Pull requests on GitHub: the person's own, and those that wait for their review. It only
    /// shows them. Merging, sending back and closing have a way of their own.
    ShowPulls {
        /// Without it: those of all projects.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<ProjectId>,
        /// The one to look at first. It says nothing without a project.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        number: Option<u64>,
    },

    /// Answers in the window, beside what the person is at.
    Ask {
        request: String,
    },
    /// A question about the project itself. It starts a run that may change nothing, and the
    /// answer forms in place, with the lines that show it. The offer's `effect` names who gets
    /// to read the files. Never offered while no agent is connected.
    AskProject {
        project: ProjectId,
        question: String,
    },
    ShowItem {
        id: ItemId,
    },
    ActOnItem {
        id: ItemId,
        action: ItemAction,
    },
    /// Into the bin, at once. Undoing that change takes it out again, and so does
    /// `BringBack`.
    Delete {
        id: ItemId,
    },
    /// Out of the bin, as it was.
    BringBack {
        id: ItemId,
    },

    /// Usually `what` finishes "AkashOS can't …". For `NoMatch` it is the whole message.
    NotPossible {
        what: String,
        #[serde(default)]
        why: WhyNot,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "setting", content = "value", rename_all = "snake_case")]
pub enum Setting {
    Appearance(Appearance),
    /// A theme id, defined by the design system.
    Theme(String),
    Motion(MotionPreference),
    /// Who answers requests. `None` means the local composer.
    Provider(Option<ProviderId>),
    TextSize(u8),
    CodeSize(u8),
    WrapLines(bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingName {
    Appearance,
    Theme,
    Motion,
    Provider,
    TextSize,
    CodeSize,
    WrapLines,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhyNot {
    /// Nobody has built it.
    #[default]
    Yet,
    /// The computer around AkashOS looks after that: its volume, its network, its power.
    OutOfReach,
    /// A scoped lookup found nothing. Only for the current glance. Show the plain
    /// sentence in the field without submitting or remembering an action.
    NoMatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MachineQuestion {
    WhySlow,
    Processor,
    Memory,
    Storage,
    Network,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RunId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct QuestionId(pub String);

/// An agent, and the version of the question it waits with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AskedBy {
    pub run: RunId,
    pub question: QuestionId,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undoing_a_sample_answer_is_local_to_the_window() {
        let undo = Deed::UndoSampleAnswer {
            run: RunId("larch".into()),
            question: QuestionId("1".into()),
        };
        assert!(serde_json::to_value(undo).is_err());
        let offer = serde_json::json!({"do":"undo_sample_answer","run":"larch","question":"1"});
        assert!(serde_json::from_value::<Deed>(offer).is_err());
    }

    #[test]
    fn a_scoped_miss_is_a_sentence_and_older_refusals_still_default_to_yet() {
        let what = "No pending agent review in Boats.";
        let miss = Deed::NotPossible {
            what: what.into(),
            why: WhyNot::NoMatch,
        };
        let wire = serde_json::json!({"do":"not_possible","what":what,"why":"no_match"});
        assert_eq!(serde_json::to_value(&miss).unwrap(), wire);
        assert_eq!(serde_json::from_value::<Deed>(wire).unwrap(), miss);
        let old = serde_json::json!({"do":"not_possible","what":"print"});
        assert_eq!(
            serde_json::from_value::<Deed>(old).unwrap(),
            Deed::NotPossible {
                what: "print".into(),
                why: WhyNot::Yet
            }
        );
    }
}

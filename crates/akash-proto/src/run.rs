//! Agents that work on a copy of a project.
//!
//! An agent only ever changes its copy. The project changes when the person
//! applies a result they reviewed, never because an agent said so.
//!
//! Every text here is written by AkashOS, except [`Said`] and paths. A run keeps its id
//! and its question when the service restarts.

use serde::{Deserialize, Serialize};

use crate::{
    DiffHunk, DiffLine, Made, ProjectId, ProviderId, QuestionId, RunId, RunMessage, RunStuck,
};

/// An agent's own words. Untrusted: show them as a quotation ("The agent says"),
/// never as a label, a button or a fact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Said(pub String);

/// `POST /api/run/start`: answers with the new [`Run`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunStart {
    pub project_id: ProjectId,
    /// What the agent should do, in the person's words.
    pub task: String,
    /// Where they were when they wrote it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<RunAbout>,
    #[serde(default)]
    pub may_change: MayChange,
    /// How many others it may start for parts of its task, counting those that they start. At
    /// most [`RUN_OTHERS`](crate::RUN_OTHERS). Without this it works alone.
    #[serde(default)]
    pub others: u32,
    pub with: RunWith,
}

/// What an agent may change in its copy. Every tool that writes asks AkashOS first, so the
/// window can say this as a fact. It can read the rest either way.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case", deny_unknown_fields)]
pub enum MayChange {
    #[default]
    Everything,
    /// These files, and all there is or will be in these folders. A folder ends with a slash.
    /// At most 50, and each of them has to be there.
    Only { paths: Vec<String> },
    /// Everything but these.
    Except { paths: Vec<String> },
    /// The task is a question, and what comes back is an answer.
    Nothing,
}

/// The place a task is about, as it stands on the person's screen. The agent gets it with the
/// task and reads the file first. Nothing starts when no agent may have it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunAbout {
    pub path: String,
    /// The first of the lines, counted from 1.
    pub line: u32,
    /// Without line breaks, and at most 200. Empty when it is about the file as a whole.
    pub lines: Vec<String>,
    /// The revision `/api/live/read` gave for this file. AkashOS keeps it for the window, and
    /// compares the lines themselves.
    #[serde(default)]
    pub revision: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "agent", rename_all = "snake_case", deny_unknown_fields)]
pub enum RunWith {
    /// Follows a script and needs no model. Without a script it shows what a run looks like,
    /// with as many others as it may start.
    Practice {
        #[serde(default)]
        script: Vec<PracticeStep>,
    },
    Model {
        provider: ProviderId,
    },
}

/// The practice agent uses the same tools as a model and gets the same refusals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum PracticeStep {
    /// Says this word by word.
    Say {
        text: String,
    },
    Think {
        text: String,
    },
    Wait {
        ms: u32,
    },
    /// Names of others aren't known beforehand. `"#1"` stands for the first one it started.
    Use {
        tool: String,
        input: serde_json::Value,
    },
    /// Starts another practice agent for a part of the task, within the same limits as a model.
    Start {
        task: String,
        /// What this one may change, without it.
        #[serde(default)]
        may_change: Option<MayChange>,
        /// It gets a copy of its own instead of sharing this one.
        #[serde(default)]
        own_copy: bool,
        script: Vec<PracticeStep>,
    },
}

/// Who does the work. The service sets it, and nothing an agent says changes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "agent", rename_all = "snake_case")]
pub enum RunAgent {
    /// No model took part. Always show this as a practice run.
    Practice,
    /// Nobody is at work: the service plays it from its [`SampleDay`](crate::SampleDay).
    Sample,
    Model {
        provider: ProviderId,
        model: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Working,
    /// Waits for the answer to its question.
    NeedsYou,
    /// Finished, and waiting for a review.
    Ready,
    /// Finished, with nothing left to decide here: the agent that started it has its report, or
    /// its result went another way, such as a pull request.
    Reported,
    Applied,
    /// By the person, because the service restarted, or because the person wanted nothing of
    /// its result. What it changed can still be reviewed.
    Stopped,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub run_id: RunId,
    /// What the agent is called. AkashOS gives it, and no other run in the list has the same.
    pub name: String,
    /// Its part in a few words, "The harbour", when somebody gave it one. Otherwise its
    /// [task in short](in_short) has to do.
    #[serde(default)]
    pub part: Option<String>,
    /// `None` when the project isn't granted any more. The run can still be read.
    pub project_id: Option<ProjectId>,
    pub project: String,
    /// The agent that started it for a part of its own task. `None` when the person did.
    pub under: Option<RunId>,
    /// The one whose copy it works in. `None` when it has a copy of its own.
    pub shares: Option<RunId>,
    /// In the person's words. With `under` they are those of the agent above it, as untrusted
    /// as everything an agent says: show them as a quotation.
    pub task: String,
    /// Leads back to where the person was. The project can have other lines there by now.
    pub about: Option<RunAbout>,
    /// Never more than the one above it may.
    pub may_change: MayChange,
    /// How many more its tree can still have. 0 when it can't start any.
    pub others: u32,
    pub by: RunAgent,
    pub state: RunState,
    /// A restart of AkashOS stopped it, not the person. It can go on where it was.
    pub cut_off: bool,
    /// The person wanted nothing of its result. Its copy is still here, and words send it back.
    pub refused: bool,
    /// Only while it is at work.
    pub stuck: Option<RunStuck>,
    pub since_ms: i64,
    /// Why it is in this state, in one sentence.
    pub because: String,
    pub started_ms: i64,
    /// The latest question, also after it was answered or withdrawn.
    pub question: Option<RunQuestion>,
    /// Questions before that one that found their own answer: the last five, the oldest first.
    pub earlier: Vec<RunQuestion>,
    /// What the person and the agents next to it told it, the oldest first: all that it hasn't
    /// read yet, and the last ten before those.
    pub messages: Vec<RunMessage>,
    /// The sentence it is in the middle of.
    pub saying: Option<Said>,
    /// What its work is about and how far that got, in two or three sentences, as it was told
    /// last. `None` until somebody has told it. Who waits for whom and what it hasn't read isn't
    /// in it: that changes with one press, and this sentence doesn't.
    #[serde(default)]
    pub summary: Option<Said>,
    /// What it reported at the end. When it may change nothing, this is the answer.
    pub report: Option<Said>,
    /// The person has opened what it handed over. An answer doesn't need them any more then.
    pub seen: bool,
    pub last: RunStep,
    pub steps: u32,
    pub read: u32,
    pub changed: u32,
    pub left_out: u32,
    /// Pictures and pages that it made itself. `/api/run/made` lists them.
    pub made: u32,
    pub newest: Option<Made>,
    /// Applying can be undone.
    pub can_undo: bool,
}

/// What someone asked for, short enough to stand in front of what is said about it. That is
/// how people tell agents apart, sooner than by a name.
pub fn in_short(task: &str) -> String {
    const LONGEST: usize = 40;
    let task = task.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some((end, next)) = task.char_indices().nth(LONGEST) else {
        return task.trim_end_matches('.').into();
    };
    let whole_words = task[..end + next.len_utf8()].rfind(' ');
    format!("{} …", &task[..whole_words.unwrap_or(end)])
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunStep {
    /// Grows within a run.
    pub seq: u32,
    pub at_ms: i64,
    pub kind: RunStepKind,
    /// One plain sentence.
    pub text: String,
    pub path: Option<String>,
    pub said: Option<Said>,
    /// The other agent it is about.
    #[serde(default)]
    pub run: Option<RunId>,
    /// What came of it, line by line: what a check printed, which files were written. It is
    /// output and not the agent's words, so untrusted, as [`RunPlace::lines`] are. At most 4000
    /// characters, the last ones. Where something is missing, the first line says so.
    #[serde(default)]
    pub shows: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStepKind {
    Started,
    /// What it thought, as far as its program shows that.
    Thought,
    /// To the agent in `run`, or to the person.
    Said,
    Looked,
    Read,
    Changed,
    Deleted,
    /// The agent asked for something it doesn't get, or that couldn't be done.
    Refused,
    Asked,
    Answered,
    Withdrawn,
    /// It started another agent, stopped one, waits for some, or took over what one changed.
    Delegated,
    /// An agent below it has ended. `said` is what that one reported.
    Reported,
    /// Somebody wrote to it: the person, or the agent in `run`.
    Told,
    Finished,
    Stopped,
    Failed,
    /// The person let it go on, or sent it back.
    Resumed,
    Applied,
    Undone,
}

/// Everything someone needs to answer after an hour away. What the person asked for, and
/// when, is the run's `task` and `started_ms`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunQuestion {
    /// Stands for exactly these words and choices. An answer names it.
    pub question_id: QuestionId,
    /// The id it had when it was first asked. The agent may look again and ask the same
    /// thing with other choices; this stays, and so can a half-written answer.
    pub first: QuestionId,
    /// Equal for questions that one answer fits: the project, the place with its lines, the
    /// sentence and the choices are the same. Send the answer to each of these runs.
    pub cause: String,
    pub asked_ms: i64,
    pub doing: Said,
    /// The sentence to be completed, on both sides of its gap. A whole question has no gap: it
    /// ends with its question mark, and nothing stands after it. [`Self::sentence`] knows both.
    pub before: Said,
    pub after: Said,
    pub place: Option<RunPlace>,
    /// What the agent already knows about it.
    pub found: Vec<RunFinding>,
    /// At most four, the one the agent would take first. None when only words can answer.
    pub choices: Vec<RunChoice>,
    /// Why it would take the first choice. `None` when only the person can decide this.
    pub suggestion: Option<Said>,
    /// What can't go on, and what happens without an answer.
    pub waiting: Said,
    /// Files it rests on that have changed since, while no agent was there to look again.
    pub outdated: Vec<String>,
    pub state: QuestionState,
}

impl RunQuestion {
    /// In one line: "The house closes at … on Saturdays.", or a whole question as it is.
    pub fn sentence(&self) -> String {
        let (before, after) = (&self.before.0, &self.after.0);
        if after.trim().is_empty() && before.trim_end().ends_with('?') {
            return before.trim_end().into();
        }
        format!("{before}…{after}")
    }
}

/// The agent names the place. AkashOS checks it and reads the lines itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunPlace {
    pub path: String,
    /// The one it named. The others stand around it, in one piece.
    pub line: u32,
    pub first_line: u32,
    /// From the agent's copy, as project text: untrusted.
    pub lines: Vec<String>,
}

/// Without a place the agent can't show it. Mark it as a guess.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunFinding {
    pub says: Said,
    pub place: Option<RunPlace>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunChoice {
    /// Fills the gap.
    pub answer: Said,
    pub effect: Said,
    /// Exactly what AkashOS writes into the agent's copy together with this answer. Empty
    /// when the agent works it out afterwards.
    pub writes: Vec<RunLines>,
    /// What it would look like, as the agent drew it.
    #[serde(default)]
    pub picture: Option<Made>,
}

/// Lines of one file and what takes their place, in the agent's copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunLines {
    pub path: String,
    pub line: u32,
    pub was: Vec<String>,
    pub becomes: Vec<String>,
}

/// Only what is known. Whether an answer can reach the service at all is for the window to say.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum QuestionState {
    Open,
    /// The place in `path` has changed. The agent looks again before the person answers.
    LookingAgain {
        since_ms: i64,
        path: String,
    },
    Answered {
        at_ms: i64,
        answer: RunReply,
        /// The agent has done something with it in hand. Until then it is only sent.
        read_ms: Option<i64>,
        /// Where the agent's copy is different because of it.
        used: Option<RunPlace>,
        /// Only in the sample day, while [`RunAnswerUndo`](crate::RunAnswerUndo) can take
        /// this answer back.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seen: Option<String>,
    },
    /// The place had changed, and the project has the answer by now. The agent goes on with it.
    /// The person can still decide otherwise.
    Found {
        at_ms: i64,
        answer: Said,
        /// The line that says so. AkashOS read it in the project, where the agent had changed
        /// nothing.
        place: RunPlace,
    },
    /// It no longer matters. `why` is one sentence, about `path` if there is one.
    Withdrawn {
        at_ms: i64,
        why: String,
        path: Option<String>,
    },
}

/// `POST /api/run/answer`: answers with the [`Run`]. After a restart of the service
/// this is also what sets the agent to work again. An answer to a question that has
/// changed or is closed is refused.
///
/// A question that found its own answer takes one, in the person's words or as a choice. An
/// agent at work hears it with its next step, and one that has ended goes on at once. A result
/// that is in the project has to be undone first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunAnswer {
    pub run_id: RunId,
    pub question_id: QuestionId,
    pub answer: RunReply,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "with", rename_all = "snake_case", deny_unknown_fields)]
pub enum RunReply {
    /// Counted from 0.
    Choice {
        choice: u32,
    },
    Words {
        text: String,
    },
    /// "You decide": the first choice, for the reason in `suggestion`. Only with one.
    Agent,
}

/// `POST /api/run/resume`: answers with the [`Run`]. Lets a stopped or failed run go on, and
/// sends back a finished one. The agent keeps its copy with its changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunResume {
    pub run_id: RunId,
    /// What the agent hears first, in the person's words. A finished run needs them.
    #[serde(default)]
    pub words: Option<String>,
    /// What it may change from now on. Without this, what it may change already.
    #[serde(default)]
    pub may_change: Option<MayChange>,
}

/// `POST /api/run/stop` and `/api/run/seen` answer with the [`Run`], `/api/run/get` with
/// [`RunDetail`], `/api/run/review` with [`RunReview`], `/api/run/undo` with [`RunResult`].
/// `/api/run/remove` deletes a run and its copy. It never touches the project.
///
/// Stopping also stops everyone below. Only a run that the person started can be applied,
/// undone and removed, and then with its whole tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunRef {
    pub run_id: RunId,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunDetail {
    pub run: Run,
    /// The person's rules, as this agent got them.
    pub rules: Vec<String>,
    pub steps: Vec<RunStep>,
    pub read: Vec<RunRead>,
    pub changed: Vec<RunChange>,
    pub left_out: Vec<LeftOut>,
}

/// A file whose text the agent received. With a model, its provider has it too.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRead {
    pub path: String,
    pub at_ms: i64,
    /// Only some lines were handed out: a search found them, or the task is about them.
    pub in_part: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunChange {
    pub path: String,
    pub kind: RunChangeKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunChangeKind {
    Added,
    Modified,
    Deleted,
}

/// Something in the project that no agent gets to see.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftOut {
    pub path: String,
    pub why: LeftOutWhy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeftOutWhy {
    /// Its name says that it holds a key, a password or another secret.
    Private,
    /// A private key or an access key stands in it, under an ordinary name.
    HoldsKey,
    /// The repository's own data.
    Git,
    /// The project's ignore rules leave it out. An agent gets it only if the person names it,
    /// as the place of the task or in what it may change.
    Ignored,
    /// A link, or a name that isn't safe to use.
    Unsafe,
    TooLarge,
    NotText,
}

/// `POST /api/run/preview`: a run as it could begin, while the person still writes its task.
/// Nothing starts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunPlan {
    pub project_id: ProjectId,
    #[serde(default)]
    pub about: Option<RunAbout>,
    #[serde(default)]
    pub may_change: MayChange,
    #[serde(default)]
    pub others: u32,
    /// `None` as long as nobody is chosen.
    #[serde(default)]
    pub with: Option<RunWith>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunPreview {
    /// What stands in the way of a start. Without any, a task is all that is missing.
    pub hurdles: Vec<RunHurdle>,
    /// The project has other lines than those in `about`: the file as it was saved last. The
    /// copy gets these.
    pub unsaved: bool,
    /// The person's rules, which it gets with the task.
    pub rules: Vec<String>,
    /// What stays out of its copy, the first 500 of `left_out_count`.
    pub left_out: Vec<LeftOut>,
    pub left_out_count: u32,
    /// What the agent gets although Git ignores it, because the plan names it. Worth a word
    /// before the start: people keep passwords in such files.
    pub given_anyway: Vec<String>,
    /// `false` when AkashOS didn't get to look at every file, because the project is large or
    /// the computer busy. What it missed stays out as well, but nobody knows of it before an
    /// agent asks for it.
    pub whole: bool,
    /// One sentence when AkashOS can't see all rules about what to ignore. An agent can get
    /// what only those leave out.
    pub blind_spot: Option<String>,
    /// When it may start others: how many can be at work at once, and what that takes.
    pub crowd: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunHurdle {
    pub at: RunGap,
    /// For the place, and for a name in what it may change: the one that can't be used, as it
    /// was sent.
    pub path: Option<String>,
    /// One sentence for the person.
    pub says: String,
}

/// The part of a plan that has to change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunGap {
    About,
    MayChange,
    /// This agent can't start others, or not so many.
    Others,
    With,
    /// Nothing in the plan. There are too many runs.
    Room,
}

/// `POST /api/run/rules` with a [`ProjectRef`](crate::ProjectRef): what the person wants of
/// every agent in a project, a sentence each. Agents get them as the person's own words, and
/// one that is at work keeps those it has. Nothing in a project's files counts as a rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRules {
    pub rules: Vec<String>,
}

/// `POST /api/run/rules/change`: answers with the [`RunRules`] as they are kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangeRules {
    pub project_id: ProjectId,
    /// The rules as the window had them. If they are others by now, nothing changes.
    pub was: Vec<String>,
    /// All of them. Every line of an entry becomes a rule of its own.
    pub rules: Vec<String>,
}

/// The whole result of a run against the project as it is now. Project text: untrusted.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunReview {
    pub run_id: RunId,
    /// Stands for exactly what this review shows. Applying needs it.
    pub revision: String,
    /// Why nothing of it can be applied now, in one sentence: the agent is still at work, it
    /// is in the project already, or there would be no way back. `None` when it can.
    pub why_not: Option<String>,
    /// What the agent says about exactly this change. `None` when it was stopped or failed
    /// before it could say anything, or is still at work.
    pub handed: Option<RunHandover>,
    /// Every changed place, file by file and from top to bottom. Whatever names a block
    /// means its position here, counted from 0.
    pub blocks: Vec<RunBlock>,
    pub files: Vec<ReviewFile>,
    /// Files the agent read that have changed since. Its work may rest on the older text.
    pub outdated: Vec<String>,
    /// Files it wanted to change and may not. Its work can lack something without them.
    pub wanted: Vec<String>,
}

/// The agent names the lines behind each of its sentences. AkashOS checks that they are
/// there and counts what no sentence names, but can't tell whether a sentence is true.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunHandover {
    pub sentences: Vec<RunSentence>,
    /// Blocks that no sentence names. Nobody asked for them, as far as anyone can tell.
    pub unsaid: Vec<u32>,
    /// What it was asked to do and didn't, or to find out and couldn't.
    pub not_done: Vec<RunNotDone>,
    /// What it found out, each with the line that shows it. What has no place is a guess.
    pub found: Vec<RunFinding>,
}

/// Something that is true once its blocks are in the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSentence {
    pub says: Said,
    /// What was true before.
    pub was: Option<Said>,
    /// What the person should know about it.
    pub note: Option<Said>,
    /// Why the agent did it although nobody asked. `None` when it says it was asked to.
    pub unasked: Option<Said>,
    pub blocks: Vec<u32>,
    /// Sentences it can't go in without, by their position. One that shares a block is
    /// always among them.
    pub needs: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunNotDone {
    pub says: Said,
    pub why: Said,
}

/// Neighbouring lines that changed together. A new file, a deleted one and one that
/// can't be compared as text are one block each.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunBlock {
    pub path: String,
    /// From the start to the agent's version, with up to three unchanged lines around it.
    /// Empty when there is no text to show.
    pub lines: Vec<DiffLine>,
    /// Changed lines that aren't in `lines`. `/api/run/file` has all of them.
    pub more: u32,
    pub added: u32,
    pub removed: u32,
    pub standing: BlockStanding,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum BlockStanding {
    /// Nobody changed these lines since the agent started on them. Other changes in the
    /// same file stay.
    Fits,
    /// The project has something else in this place meanwhile. That stays unless the person
    /// decides otherwise.
    ChangedMeanwhile {
        /// From the start to the version in the project now.
        yours: Vec<DiffLine>,
        /// Changed lines that aren't in `yours`.
        more: u32,
    },
    /// The project already has exactly this.
    AlreadyThere,
    /// Can't be applied. `why` is one sentence.
    Blocked { why: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewFile {
    pub path: String,
    pub kind: RunChangeKind,
    /// Lines, from the start to the agent's version.
    pub added: u32,
    pub removed: u32,
    /// The project has changes in this file that aren't the agent's.
    pub changed_meanwhile: bool,
    /// Never part of what one button accepts, whatever the agent says about it. The person
    /// says yes to each such file alone, through [`RunApply::runs_later`].
    pub runs_later: Option<RunsLater>,
    /// What to mark in the agent's new lines, the first 100 of `unseen_count`. Persian, Arabic
    /// and emoji need such characters, so an agent may write them.
    pub unseen: Vec<Unseen>,
    pub unseen_count: u32,
}

/// A character that whoever reads the line doesn't see, or takes for an ordinary space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unseen {
    /// In the agent's version, as in [`DiffLine::new_line`].
    pub line: u32,
    /// How many characters are before it in its line, as in [`TextSpan`](crate::TextSpan).
    pub at: u32,
    pub char: char,
}

/// A file that takes effect without being opened, outside the limits of the run. A deleted
/// one can be a check that is missing from then on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunsLater {
    pub kind: RunsLaterKind,
    /// One or two sentences: "Git can run it when you commit, check out or push."
    pub why: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunsLaterKind {
    Build,
    Packages,
    Lockfile,
    Ci,
    Editor,
    /// Git hooks and settings kept in the project.
    Git,
    Script,
    /// Other agents take instructions or tools from it.
    Agents,
    /// Another program reads or runs it by itself. Names that start with a dot are meant for
    /// that, so each of them counts.
    Program,
    /// It keeps files out of Git, of a release or of an agent's reach, and may let some in now.
    Ignore,
}

/// `POST /api/run/file`: answers with [`RunFile`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunPath {
    pub run_id: RunId,
    pub path: String,
}

/// The three versions that decide. Project text: untrusted.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunFile {
    pub path: String,
    /// What the agent started from.
    pub start: Version,
    pub agent: Version,
    pub now: Version,
    /// From the start to the agent's version. `None` when it can't be compared as text.
    pub by_agent: Option<Vec<DiffHunk>>,
    /// From the start to the version in the project now. Empty when nobody changed it.
    pub meanwhile: Option<Vec<DiffHunk>>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum Version {
    Missing,
    Text {
        text: String,
    },
    /// It can't be shown: it isn't text, is too large, can't be read or has a key in it.
    Other {
        bytes: u64,
    },
}

/// `POST /api/run/apply`: answers with [`RunResult`]. Everything named here goes into the
/// project, or nothing. It is refused when the review would show something else by now,
/// and when there would be no way back.
///
/// Without any `blocks` it closes the result: nothing goes in, the run is stopped and its
/// copy stays. That is only refused when the agent has done something else since.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunApply {
    pub run_id: RunId,
    pub revision: String,
    /// What the person wants, as positions in the review's `blocks`.
    pub blocks: Vec<u32>,
    /// Those of `blocks` that take the place of what was changed in the project meanwhile.
    #[serde(default)]
    pub replace: Vec<u32>,
    /// Files with [`ReviewFile::runs_later`] that the person said yes to one by one, by path.
    /// A block in one that isn't named here is refused, so no window fills this in by itself.
    #[serde(default)]
    pub runs_later: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunResult {
    pub run: Run,
    pub files: Vec<FileResult>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileResult {
    pub path: String,
    pub result: FileOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum FileOutcome {
    /// What the person chose is in it.
    Applied,
    /// Undo brought the earlier version back.
    Restored,
    /// The project's own version stayed.
    KeptYours,
    AlreadyThere,
    /// The person wanted nothing of it.
    LeftOut,
    Blocked {
        why: String,
    },
}

/// `POST /api/run/updates`: answers with [`RunUpdates`]. Start with 0 for every run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunCursor {
    pub after: u64,
}

/// What changed after a cursor, for the shared stream.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunUpdates {
    pub cursor: u64,
    /// Each one whole, newest first.
    pub runs: Vec<Run>,
    /// Every run there is, when some were removed. Drop the others.
    pub present: Option<Vec<RunId>>,
}

#[test]
fn a_task_in_short_ends_with_a_whole_word() {
    for (task, short) in [
        ("Open later\n on Saturdays.", "Open later on Saturdays"),
        ("What does rounding do here?", "What does rounding do here?"),
        (
            "Correct the sign that hangs on the door.",
            "Correct the sign that hangs on the door",
        ),
        (
            "Correct the sign that hangs on the doors in winter",
            "Correct the sign that hangs on the doors …",
        ),
        (
            "Correct the sign that hangs on the doorway",
            "Correct the sign that hangs on the …",
        ),
        (
            "ααααααααααααααααααααααααααααααααααααααααα",
            "αααααααααααααααααααααααααααααααααααααααα …",
        ),
    ] {
        assert_eq!(in_short(task), short);
    }
}

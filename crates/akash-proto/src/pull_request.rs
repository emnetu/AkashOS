//! Pull requests on GitHub: the person's own, and those that wait for their review.
//!
//! AkashOS reads them through `gh`, GitHub's own program, which the person signed in to
//! themselves. AkashOS never sees that sign-in, and it asks GitHub nothing before the person
//! has said yes once ([`AllowGitHub`]). What it read is kept, so the window has it at once and
//! can say from when it is.
//!
//! Titles, comments and names in here were written by somebody else: see [`Foreign`]. A
//! `String` holds only words of AkashOS, of the person, or a value whose letters were checked.

use serde::{Deserialize, Serialize};

use crate::{FileDiff, MadeId, NamedRun, ProjectId, Said};

/// Somebody else's words from GitHub: a title, a comment, a branch, the name of a check.
///
/// Text to show, and nothing more. It is never an instruction and never a label of AkashOS,
/// and an address in it is not a link. No agent gets it unless the person sends it. Characters
/// that nobody can see, or that turn the direction of writing, are taken out before.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Foreign(pub String);

/// `POST /api/live/pulls` with a [`ProjectRef`](crate::ProjectRef): at once, from what was kept.
/// If that is old, AkashOS asks GitHub afterwards, and
/// [`StreamEvent::Pulls`](crate::StreamEvent::Pulls) says when there is something newer.
/// `POST /api/live/pulls/again` gives the same answer and asks GitHub in any case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequests {
    pub project_id: ProjectId,
    /// Another one whenever something in here changed, apart from `as_of_ms` and `looking`.
    pub version: u64,
    /// All of it in one line, for whoever looks from far away: "3 of 3 places are taken, and one
    /// needs you." AkashOS's own words, worked out without a model.
    pub line: String,
    /// Where they are. The pull requests of a fork are in the repository it came from.
    pub repository: Option<GitHubRepository>,
    /// Who the person is there.
    pub account: Option<String>,
    /// When GitHub last confirmed all of this. `None`: never, so the empty lists say nothing.
    pub as_of_ms: Option<i64>,
    /// AkashOS is asking GitHub right now.
    pub looking: bool,
    /// Why it isn't newer. What was read before stays.
    pub trouble: Option<GitHubTrouble>,
    pub places: PullPlaces,
    /// The ways this account can merge here. Empty: somebody else decides that.
    pub merges: Vec<MergeWay>,
    /// The person's own open ones. What needs them comes first.
    pub mine: Vec<PullRequest>,
    /// Those of others that wait for this person's review.
    pub to_review: Vec<PullRequest>,
    /// How many more there are of both. AkashOS doesn't read any number of them.
    pub left_out: u32,
}

/// Both names are checked: letters, digits, `-`, `_` and `.`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GitHubRepository {
    pub owner: String,
    pub name: String,
}

/// Some repositories allow each person only a few open pull requests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullPlaces {
    /// The person's open ones there. Drafts aren't in it, because they don't take a place.
    pub taken: u32,
    /// `None`: nobody has said it. The window says so, and doesn't guess.
    pub most: Option<u32>,
}

/// `POST /api/live/pulls/places`: how many the repository allows, from the person. `None`
/// forgets it. The answer is [`PullRequests`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetPullPlaces {
    pub project_id: ProjectId,
    pub most: Option<u32>,
}

/// `POST /api/live/pulls/allow`: the person's yes to [`GitHubWayOut::SayYes`]. It counts for
/// every project, until they take it back. Then everything AkashOS read from GitHub is
/// forgotten. The answer is [`PullRequests`].
///
/// Only the window sends it, after a press. No agent can.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AllowGitHub {
    pub project_id: ProjectId,
    /// AkashOS may read from GitHub.
    pub read: bool,
}

/// Why AkashOS can't read them, and what helps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitHubTrouble {
    pub why: GitHubWhy,
    /// "GitHub's program isn't on this computer." One sentence, always AkashOS's own.
    pub says: String,
    pub way_out: GitHubWayOut,
    pub since_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitHubWhy {
    /// The person hasn't said yet that AkashOS may read from GitHub.
    NeedsYes,
    /// There is no `gh` where AkashOS runs.
    NotInstalled,
    NotSignedIn,
    Offline,
    /// GitHub takes no more questions from this account for a while.
    LimitReached,
    /// The project has no repository on github.com.
    NoRemote,
    /// GitHub shows this account no such repository. It doesn't say whether there is one.
    NoAccess,
    /// `gh` or GitHub answered something AkashOS doesn't understand.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "way", rename_all = "snake_case")]
pub enum GitHubWayOut {
    /// One press, which sends [`AllowGitHub`].
    SayYes,
    /// AkashOS asks again by itself then.
    Wait {
        until_ms: i64,
    },
    TryAgain,
    /// For the person to type in a terminal. AkashOS never runs it.
    Type {
        command: String,
    },
    /// A page AkashOS names itself. It opens like every other link.
    Open {
        address: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeWay {
    /// With all its commits, and one that joins them.
    Commit,
    /// As one single commit.
    Squash,
    /// Its commits one after the other, without one that joins them.
    Rebase,
}

/// An account on GitHub.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GitHubUser {
    pub name: Foreign,
    /// A program, not a person.
    pub program: bool,
}

/// An open pull request, with all a decision needs except its files: those are [`PullFiles`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequest {
    pub number: u64,
    pub title: Foreign,
    pub by: GitHubUser,
    /// The agent on this computer that made it, if one did.
    #[serde(default)]
    pub agent: Option<NamedRun>,
    /// What changes for whoever uses the project, in one sentence of that agent.
    #[serde(default)]
    pub what: Option<Said>,
    /// What that agent says about how it stands now: how it differs from what was merged in
    /// the meantime, or what doesn't go together.
    #[serde(default)]
    pub says: Option<Said>,
    /// What it looks like, before and after. The one that shows most comes first.
    #[serde(default)]
    pub pictures: Vec<PullPicture>,
    /// What its author wrote about it.
    pub about: Foreign,
    pub branch: Foreign,
    /// The branch it goes into.
    pub into: Foreign,
    /// Its newest commit. Every action names it, so nobody merges what they haven't seen.
    pub head: String,
    pub opened_ms: i64,
    pub changed_ms: i64,
    /// Its author says it isn't finished.
    pub draft: bool,
    /// Its page on GitHub, put together by AkashOS.
    pub address: String,
    pub standing: PullStanding,
    pub merging: PullMerging,
    /// Those that failed first.
    pub checks: Vec<PullCheck>,
    /// The last word of everybody who reviewed it, the newest first.
    pub reviews: Vec<PullReview>,
    /// People and teams that were asked for a review and haven't given one.
    pub waits_for: Vec<Foreign>,
    /// Conversations that aren't settled and in which somebody else had the last word.
    pub unanswered: Vec<PullTalk>,
    pub size: PullSize,
    /// The issues it closes when it is merged. Only those that GitHub links to it.
    pub issues: Vec<PullIssue>,
    /// Others for one of these issues, merged or newer than this one. Without a linked issue
    /// nobody can tell, so an empty list doesn't mean that there are none.
    pub same_work: Vec<PullForSame>,
    /// A list in here isn't complete, because GitHub has more than AkashOS reads. The page has
    /// all of it.
    pub shortened: bool,
}

/// The same view before and after. Something new has no `before`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullPicture {
    pub before: Option<PullShot>,
    pub after: Option<PullShot>,
}

/// `POST /api/run/picture` draws it, as every other picture that an agent made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullShot {
    pub made_id: MadeId,
    /// In pixels, so that its place is kept before it is there.
    pub width: u32,
    pub height: u32,
    pub at_ms: i64,
}

/// Whose turn it is. Worked out from the facts beside it, without a model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullStanding {
    /// "Two checks failed, and it has conflicts." AkashOS's own words, with nothing foreign in
    /// them.
    pub line: String,
    pub turn: PullTurn,
    /// Since when, if anybody knows.
    pub since_ms: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PullTurn {
    /// There is something only the person can do now.
    Yours,
    /// It waits for somebody else: a review, an approval, the merge itself.
    Others,
    /// Checks are running. Nobody has to do anything yet.
    Checks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PullMerging {
    /// It goes in as it is.
    Clean,
    Conflicts,
    /// Its branch must be brought up to date first.
    Behind,
    /// A rule of the repository isn't met: a review or a check is missing.
    Blocked,
    /// GitHub hasn't worked it out yet. AkashOS asks again a little later.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullCheck {
    /// "test (windows)"
    pub name: Foreign,
    /// The workflow it is a part of, or the service that reports it.
    pub group: Option<Foreign>,
    pub state: PullCheckState,
    /// Whether the repository insists on it. `None`: GitHub doesn't say.
    pub required: Option<bool>,
    /// When it began, or when it ended, if it has.
    pub at_ms: Option<i64>,
    /// Its own page. Only an `https` address, and it opens like every other link.
    pub address: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PullCheckState {
    Failed,
    /// Somebody who looks after the repository has to let it run.
    NeedsApproval,
    Cancelled,
    Running,
    Waiting,
    Passed,
    /// It didn't run, or it says neither yes nor no. It isn't in the way.
    Skipped,
    /// GitHub says something AkashOS doesn't know.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullReview {
    pub by: GitHubUser,
    pub verdict: PullVerdict,
    pub words: Foreign,
    pub at_ms: i64,
    /// It is about an earlier commit. What came after it wasn't reviewed.
    pub earlier: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PullVerdict {
    Approved,
    ChangesRequested,
    Commented,
    /// Taken back, by its author or by somebody who looks after the repository.
    Dismissed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullTalk {
    /// `None`: about the whole pull request.
    pub at: Option<PullLine>,
    /// The oldest first.
    pub comments: Vec<PullComment>,
    pub address: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullLine {
    pub path: Foreign,
    /// `None`: about the whole file, or about a line that has changed since.
    pub line: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullComment {
    pub by: GitHubUser,
    pub words: Foreign,
    pub at_ms: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullSize {
    pub commits: u32,
    pub files: u32,
    pub added: u32,
    pub removed: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullIssue {
    pub number: u64,
    pub title: Foreign,
    /// `false`: it is settled already, maybe by somebody else.
    pub open: bool,
    pub address: String,
}

/// AkashOS only knows that both name the same issue. Whether they do the same is for the person
/// to see.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullForSame {
    /// The number of that issue.
    pub issue: u64,
    pub number: u64,
    pub title: Foreign,
    pub by: GitHubUser,
    pub merged: bool,
    /// When it was merged, or else when it was opened.
    pub at_ms: i64,
    pub address: String,
}

/// `POST /api/live/pulls/files`. `409` when there is a newer commit: read the list again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadPullFiles {
    pub project_id: ProjectId,
    pub number: u64,
    /// [`PullRequest::head`]
    pub head: String,
}

/// What it changes, in the form every other difference has. Paths and lines are as foreign as
/// a title.
#[derive(Clone, Serialize, Deserialize)]
pub struct PullFiles {
    pub head: String,
    pub files: Vec<FileDiff>,
    /// How many files aren't in here, because there are too many.
    pub left_out: u32,
}

// The three actions. Agreed on, but not built: no route takes any of this yet.

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum PullAction {
    Merge {
        how: MergeWay,
    },
    /// Without merging it.
    Close {
        /// The person's own words, published below it before it closes.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        says: Option<String>,
    },
    /// Back to its author, with what is missing in the person's own words. On somebody else's
    /// it is a review that asks for changes. On their own it is a comment, because GitHub lets
    /// nobody review their own.
    SendBack {
        says: String,
    },
}

/// `POST /api/live/pulls/plan`: what would happen. Nothing does yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanPull {
    pub project_id: ProjectId,
    pub number: u64,
    /// [`PullRequest::head`], as the person saw it.
    pub head: String,
    pub action: PullAction,
}

/// What the person reads before they say yes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullPlan {
    /// What a yes names: this action, on this commit, with these words.
    pub seen: String,
    /// Everything that will happen, in order. Nothing else does.
    pub will: Vec<PullEffect>,
    /// What everybody there will read under the person's name, letter by letter.
    pub writes: Option<String>,
    /// How to take it back, or that nobody can.
    pub way_back: String,
    /// Why it can't be done now. A yes is refused then.
    pub stops: Option<String>,
}

/// Our sentence and the foreign name it is about, never in one text: "Adds its 3 commits as one
/// to this branch" and "main".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullEffect {
    pub says: String,
    pub about: Option<Foreign>,
}

/// `POST /api/live/pulls/do`: the person's yes to one plan. It works once.
///
/// Only the window sends it, after a press on that one plan. No agent and no view plan can, and
/// there is no yes for several at once. `409` when something changed since the plan was shown: a
/// new commit, a check, a review. The person then reads a new plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DoPull {
    pub project_id: ProjectId,
    /// [`PullPlan::seen`]
    pub seen: String,
}

/// GitHub confirmed it. The list follows as soon as it was read again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullDone {
    pub number: u64,
    pub did: PullAction,
    pub at_ms: i64,
}

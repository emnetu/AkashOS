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

use crate::{Deed, FileDiff, MadeId, NamedRun, Need, NeedFrom, Offer, ProjectId, RunId, Said};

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
    /// A higher one whenever something in here changed, apart from `as_of_ms` and `looking`.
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
    /// What agents have for this repository that isn't open there yet, in the order in which it
    /// goes in. When a place gets free, the first one takes it, but not before the closing that
    /// freed it can't be taken back any more ([`PullBack::until_ms`]).
    #[serde(default)]
    pub next: Vec<PullWaiting>,
}

/// An agent's work that is going to be a pull request. Nobody on GitHub can see it yet, and it may
/// open by itself only if the person agreed to that for this one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullWaiting {
    pub run: NamedRun,
    /// What it will be called there.
    pub title: Said,
    /// What changes for whoever uses the project, in one sentence of that agent.
    #[serde(default)]
    pub what: Option<Said>,
    /// As [`PullRequest::pictures`].
    #[serde(default)]
    pub pictures: Vec<PullPicture>,
    /// "All 61 checks passed. It takes the next free place." AkashOS's own words. The time isn't
    /// in them, because everybody reads that their own way: it is in `since_ms`.
    pub line: String,
    /// It is finished, and only a place is missing.
    pub ready: bool,
    /// Since when it has been like that.
    pub since_ms: Option<i64>,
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
    /// Its page on GitHub, put together by AkashOS. Empty on the
    /// [sample day](crate::SampleDay), like every other address in here: what is invented has no
    /// page, and somebody real could have one under that name. Then there is no link.
    pub address: String,
    pub standing: PullStanding,
    pub merging: PullMerging,
    /// What it doesn't go together with, the newest first. GitHub only says that there is a
    /// conflict, so this is empty for one that no agent on this computer made.
    #[serde(default)]
    pub conflicts: Vec<PullConflict>,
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

/// One change that went in meanwhile and touches the same places. What the agent says about both
/// is in [`PullRequest::says`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullConflict {
    /// `None`: nobody knows which one it was.
    pub with: Option<PullMerged>,
    pub files: Vec<PullClash>,
}

/// Another pull request that is in already.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullMerged {
    pub number: u64,
    pub title: Foreign,
    pub by: GitHubUser,
    pub at_ms: i64,
    pub address: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullClash {
    pub path: Foreign,
    /// How many places of it both changed. `None`: the whole file, because one of them deleted
    /// it, or because it isn't text.
    pub places: Option<u32>,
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
    /// The agent that made it is at it again: it repairs a check, or the person sent it back.
    Agent,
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
    /// What it says about its result, in one line: "houses/house-09.png has 3.4 MB".
    #[serde(default)]
    pub says: Option<Foreign>,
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

// What can be done about one. Nothing of it reaches GitHub yet: only the sample day has these two
// routes, and it answers them out of its own memory.

/// Words that only its agent should read aren't in here. They go out with
/// [`RunSay::pull`](crate::RunSay::pull) and never appear on GitHub.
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
    /// A comment below it, in the person's own words and under their name. Everybody there can
    /// read it.
    Answer {
        says: String,
    },
    /// Opens it again after it was closed. It takes a place like before.
    Reopen,
    /// Opens a second pull request that undoes this one after it was merged. Everybody there can
    /// read that one too.
    Revert,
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

/// `POST /api/live/pulls/do`: the person's yes to one plan, or to one [`PullBack`]. It works once.
/// The answer is [`PullDone`].
///
/// Only the window sends it, after a press on that one plan. No agent and no view plan can, and
/// there is no yes for several at once. `409` when something changed since the plan was shown: a
/// new commit, a check, a review. The person then reads a new plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DoPull {
    pub project_id: ProjectId,
    /// [`PullPlan::seen`] or [`PullBack::seen`]
    pub seen: String,
}

/// GitHub confirmed it. The list follows as soon as it was read again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullDone {
    pub number: u64,
    pub did: PullAction,
    pub at_ms: i64,
    /// `None`: nobody can take it back, like an answer that others may have read.
    #[serde(default)]
    pub back: Option<PullBack>,
}

/// The way back, where the person just did something. One press is enough, because `says` is all
/// there is to read before it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullBack {
    /// What a yes to it names.
    pub seen: String,
    /// [`PullAction::Reopen`] after closing, [`PullAction::Revert`] after merging. Only the first
    /// one is an undo: the second makes something new that everybody can see.
    pub does: PullAction,
    /// "It can be opened again until Woad takes its place." AkashOS's own words.
    pub says: String,
    /// It works until then, and before that nobody takes the place it freed. `None`: nobody
    /// waits for the place, so it stays possible.
    pub until_ms: Option<i64>,
}

/// What is asked, as the [id](Need::id) of a need names it.
const SOLVED: &str = "solved";
const READY: &str = "merge";

impl PullRequests {
    /// What waits for the person, each as one [`Need`] of the project. Made from what was read
    /// last, so it never asks GitHub. The sentences leave out the titles, because somebody else
    /// wrote those.
    pub fn needs(&self) -> Vec<Need> {
        let mine = yours(&self.mine).map(|pull| {
            let (what, says) = pull.waits_for_you(!self.merges.is_empty());
            self.need(pull, what, &says)
        });
        let to_review =
            yours(&self.to_review).map(|pull| self.need(pull, "review", "waits for your review."));
        mine.chain(to_review).collect()
    }

    /// Puts [these](Self::needs) among the other needs of the project.
    ///
    /// One piece of work is one need: while a pull request waits for the person, the agent that
    /// made it doesn't also ask them to look at its result. A question of its own stays.
    ///
    /// Whoever has done its part and waits for a place isn't a need either: nothing can be done
    /// about it there. The pull request that would free the place names it in `holds_up`.
    pub fn add_needs(&self, needs: &mut Vec<Need>) {
        let agents: Vec<&RunId> = yours(&self.mine)
            .filter_map(|pull| Some(&pull.agent.as_ref()?.run_id))
            .collect();
        let next = self.next.iter().filter(|next| next.ready);
        let next: Vec<&RunId> = next.map(|next| &next.run.run_id).collect();
        needs.retain(|need| match &need.from {
            NeedFrom::Run { run } => {
                let result = need.is_finished_work() && agents.contains(&run);
                let place = need.offers.is_empty() && next.contains(&run);
                !(result || place)
            }
            _ => true,
        });
        needs.extend(self.needs());
        needs.sort_by_key(Need::urgency);
    }

    fn need(&self, pull: &PullRequest, what: &str, says: &str) -> Need {
        let number = pull.number;
        let place = match &self.repository {
            Some(at) => format!("{}/{}", at.owner, at.name),
            None => self.project_id.0.clone(),
        };
        let full = self
            .places
            .most
            .is_some_and(|most| self.places.taken >= most);
        let next = self.next.iter().find(|next| next.ready);
        let holds_up = next.filter(|_| full && what == SOLVED);
        Need {
            id: format!("pull:{place}:{number}:{what}"),
            asks: format!("{number} {says}"),
            since_ms: pull.standing.since_ms.unwrap_or(pull.changed_ms),
            by_ms: None,
            holds_up: holds_up
                .map(|next| next.run.name.clone())
                .into_iter()
                .collect(),
            from: NeedFrom::PullRequest {
                project: self.project_id.clone(),
                number,
                title: pull.title.clone(),
                ready: what == READY,
            },
            offers: vec![Offer {
                label: "Look at it".into(),
                effect: "Shows what it changes, and what you can do about it.".into(),
                way_back: true,
                deed: Deed::ShowPulls {
                    project: Some(self.project_id.clone()),
                    number: Some(number),
                },
            }],
        }
    }
}

fn yours(pulls: &[PullRequest]) -> impl Iterator<Item = &PullRequest> {
    let waits = |pull: &&PullRequest| pull.standing.turn == PullTurn::Yours;
    pulls.iter().filter(waits)
}

impl PullRequest {
    /// Why it is the person's turn: a word for the id, and what follows after the number.
    fn waits_for_you(&self, may_merge: bool) -> (&'static str, String) {
        let failed = |check: &&PullCheck| check.state == PullCheckState::Failed;
        let failed = self.checks.iter().filter(failed).count();
        let asks_for_changes = |review: &PullReview| {
            review.verdict == PullVerdict::ChangesRequested && !review.earlier
        };

        if self.same_work.iter().any(|other| other.merged) {
            let says = "can be closed. Another fix for the same issue went in.";
            return (SOLVED, says.into());
        }
        if self.merging == PullMerging::Conflicts {
            let other = self.conflicts.iter().find_map(|it| it.with.as_ref());
            let with = other.map(|other| format!(" with {}", other.number));
            let says = format!("has a conflict{}.", with.unwrap_or_default());
            return ("conflict", says);
        }
        if failed > 0 {
            let says = match failed {
                1 => "failed one check.".into(),
                many => format!("failed {many} checks."),
            };
            return ("checks", says);
        }
        if !self.unanswered.is_empty() {
            let says = match self.unanswered.len() {
                1 => "has a comment without an answer.".into(),
                many => format!("has {many} comments without an answer."),
            };
            return ("answer", says);
        }
        if self.reviews.iter().any(asks_for_changes) {
            return ("changes", "has a review that asks for changes.".into());
        }
        if may_merge && !self.draft && self.merging == PullMerging::Clean {
            let fine = |check: &PullCheck| {
                matches!(
                    check.state,
                    PullCheckState::Passed | PullCheckState::Skipped
                )
            };
            let says = match self.checks.is_empty() || !self.checks.iter().all(fine) {
                true => "is ready.",
                false => "is ready. Every check passed.",
            };
            return (READY, says.into());
        }
        ("you", "needs you.".into())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn pull(number: u64, turn: PullTurn, merging: PullMerging) -> PullRequest {
        let passed = json!({
            "name": "test",
            "group": null,
            "state": "passed",
            "required": null,
            "at_ms": null,
            "address": null,
        });
        let pull = json!({
            "number": number,
            "title": "Paint the pier",
            "by": { "name": "mara", "program": false },
            "about": "",
            "branch": "pier",
            "into": "main",
            "head": "a1",
            "opened_ms": 10,
            "changed_ms": 20,
            "draft": false,
            "address": "",
            "standing": { "line": "", "turn": turn, "since_ms": 30 },
            "merging": merging,
            "checks": [passed],
            "reviews": [],
            "waits_for": [],
            "unanswered": [],
            "size": { "commits": 1, "files": 1, "added": 1, "removed": 1 },
            "issues": [],
            "same_work": [],
            "shortened": false,
        });
        serde_json::from_value(pull).unwrap()
    }

    fn list(mine: Vec<PullRequest>) -> PullRequests {
        PullRequests {
            project_id: ProjectId("harbour".into()),
            version: 1,
            line: String::new(),
            repository: None,
            account: None,
            as_of_ms: None,
            looking: false,
            trouble: None,
            places: PullPlaces::default(),
            merges: vec![MergeWay::Squash],
            mine,
            to_review: vec![],
            left_out: 0,
            next: vec![],
        }
    }

    fn agent(name: &str) -> NamedRun {
        NamedRun {
            run_id: RunId(name.to_lowercase()),
            name: name.into(),
            task: "Paint it".into(),
        }
    }

    #[test]
    fn each_one_that_waits_for_the_person_is_a_need_in_our_own_words() {
        use PullMerging::{Clean, Conflicts};
        let yours = |number, merging| pull(number, PullTurn::Yours, merging);
        let mut failed = yours(12, Clean);
        failed.checks[0].state = PullCheckState::Failed;
        let mut crossed = yours(13, Conflicts);
        crossed.conflicts = vec![PullConflict {
            with: Some(PullMerged {
                number: 9,
                title: Foreign("Paint the wall".into()),
                by: crossed.by.clone(),
                at_ms: 5,
                address: String::new(),
            }),
            files: vec![],
        }];
        let mut solved = yours(14, Clean);
        solved.same_work = vec![PullForSame {
            issue: 3,
            number: 10,
            title: Foreign("Paint the pier too".into()),
            by: solved.by.clone(),
            merged: true,
            at_ms: 5,
            address: String::new(),
        }];
        let checked = pull(15, PullTurn::Checks, Clean);

        let mut pulls = list(vec![yours(11, Clean), failed, crossed, solved, checked]);
        pulls.to_review = vec![yours(16, Clean)];
        pulls.places = PullPlaces {
            taken: 5,
            most: Some(5),
        };
        let waiting = |name: &str, ready| PullWaiting {
            run: agent(name),
            title: Said("Paint the boat".into()),
            what: None,
            pictures: vec![],
            line: String::new(),
            ready,
            since_ms: None,
        };
        pulls.next = vec![waiting("Teal", false), waiting("Finch", true)];

        let needs = pulls.needs();
        let said = needs.iter().map(|need| (&*need.id, &*need.asks));
        assert_eq!(
            said.collect::<Vec<_>>(),
            [
                ("pull:harbour:11:merge", "11 is ready. Every check passed."),
                ("pull:harbour:12:checks", "12 failed one check."),
                ("pull:harbour:13:conflict", "13 has a conflict with 9."),
                (
                    "pull:harbour:14:solved",
                    "14 can be closed. Another fix for the same issue went in."
                ),
                ("pull:harbour:16:review", "16 waits for your review."),
            ]
        );
        let finished = needs.iter().filter(|need| need.is_finished_work());
        assert_eq!(finished.collect::<Vec<_>>(), [&needs[0]]);
        // The one that can be closed frees the place that Finch's finished work waits for.
        let holds_up = needs.iter().map(|need| need.holds_up.len());
        assert_eq!(holds_up.collect::<Vec<_>>(), [0, 0, 0, 1, 0]);
        assert_eq!(needs[3].holds_up, ["Finch"]);

        // Where somebody else decides about it, a yes of the person isn't what is missing.
        pulls.merges.clear();
        assert!(!pulls.needs()[0].is_finished_work());
    }

    #[test]
    fn a_result_and_the_pull_request_it_became_are_one_need() {
        let question = |name: &str| Need {
            id: format!("{name} asks"),
            asks: "Which blue?".into(),
            since_ms: 1,
            by_ms: None,
            holds_up: vec![],
            from: NeedFrom::Run {
                run: agent(name).run_id,
            },
            offers: vec![],
        };
        let result = |name: &str| Need {
            id: format!("{name} is finished"),
            offers: vec![Offer {
                label: "Look at it".into(),
                effect: "Shows every change.".into(),
                way_back: true,
                deed: Deed::ReviewRun {
                    run: agent(name).run_id,
                },
            }],
            ..question(name)
        };
        let of_the_agents = [result("Finch"), result("Kite"), question("Kite")];
        let with = |turn| {
            let mut by_kite = pull(11, turn, PullMerging::Clean);
            by_kite.agent = Some(agent("Kite"));
            let mut needs = of_the_agents.to_vec();
            list(vec![by_kite]).add_needs(&mut needs);
            needs.into_iter().map(|need| need.id).collect::<Vec<_>>()
        };
        assert_eq!(
            with(PullTurn::Yours),
            ["pull:harbour:11:merge", "Finch is finished", "Kite asks"]
        );
        assert_eq!(
            with(PullTurn::Checks),
            ["Finch is finished", "Kite is finished", "Kite asks"]
        );
    }

    #[test]
    fn whoever_only_waits_for_a_place_is_no_need_of_its_own() {
        let need = |offers| Need {
            id: "Finch".into(),
            asks: "Finch is stuck.".into(),
            since_ms: 1,
            by_ms: None,
            holds_up: vec!["Finch".into()],
            from: NeedFrom::Run {
                run: agent("Finch").run_id,
            },
            offers,
        };
        let left = |ready, offers| {
            let mut pulls = list(vec![]);
            pulls.next = vec![PullWaiting {
                run: agent("Finch"),
                title: Said("Paint the boat".into()),
                what: None,
                pictures: vec![],
                line: String::new(),
                ready,
                since_ms: None,
            }];
            let mut needs = vec![need(offers)];
            pulls.add_needs(&mut needs);
            needs.len()
        };
        let stop = Offer {
            label: "Stop it".into(),
            effect: "It ends at once.".into(),
            way_back: true,
            deed: Deed::StopRun {
                run: agent("Finch").run_id,
            },
        };
        assert_eq!(left(true, vec![]), 0);
        // It isn't done yet, or there is something to do about it.
        assert_eq!(left(false, vec![]), 1);
        assert_eq!(left(true, vec![stop]), 1);
    }
}

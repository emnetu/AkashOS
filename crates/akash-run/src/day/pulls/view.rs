//! The pull requests of the day as the window reads them.

use std::cmp::Reverse;

use akash_proto::{
    Foreign, GitHubUser, Need, NeedFrom, ProjectId, PullCheck, PullCheckState, PullClash,
    PullConflict, PullForSame, PullIssue, PullMerged, PullMerging, PullPicture, PullPlaces,
    PullRequest, PullRequests, PullReview, PullShot, PullSize, PullStanding, PullTurn, PullVerdict,
    PullWaiting, Said,
};

use super::{
    Open,
    told::{Conflict, Pull, Stands},
};
use crate::{
    day::{scene::Scene, when::Time},
    office::active,
};

impl Scene {
    /// Everything except its version and when somebody looked.
    pub fn pull_requests(&self, project: &ProjectId) -> PullRequests {
        let own = self.story.pulls.project(&project.0);
        let open = self.pulls.open.iter().filter(|it| it.project == project.0);
        let mine: Vec<_> = open.filter_map(|it| self.pull_request(it)).collect();
        let mut list = PullRequests {
            project_id: project.clone(),
            version: 0,
            line: String::new(),
            repository: None,
            account: None,
            as_of_ms: None,
            looking: false,
            trouble: None,
            places: PullPlaces {
                taken: mine.len() as u32,
                most: own.and_then(|own| own.most),
            },
            merges: own.map(|own| own.merges.clone()).unwrap_or_default(),
            mine,
            to_review: Vec::new(),
            left_out: 0,
            next: self.next(&project.0),
        };
        let mut needs = list.needs();
        needs.sort_by_key(Need::urgency);
        let place = |pull: &PullRequest| {
            let is_it = |need: &Need| matches!(need.from, NeedFrom::PullRequest { number, .. } if number == pull.number);
            needs.iter().position(is_it).unwrap_or(needs.len())
        };
        list.mine
            .sort_by_key(|pull| (place(pull), Reverse(pull.opened_ms)));
        list.line = line(&list);
        list
    }

    fn pull_request(&self, it: &Open) -> Option<PullRequest> {
        let pull = self.story.pull(it.number)?;
        let details = self.story.pulls.details(it.number)?;
        let conflict = pull.conflict.as_ref();
        let conflict = conflict.filter(|_| it.stands == Stands::Conflict);
        let solved = pull.solved_by.as_ref();
        let solved = solved.filter(|_| it.stands == Stands::Solved);
        let says = match (conflict, solved) {
            (Some(conflict), _) => Some(conflict.agent_says.clone()),
            (None, Some(solved)) => solved.agent_says.clone(),
            (None, None) => None,
        };
        let issue = pull.issue.and_then(|number| {
            let issue = self.story.pulls.issue(number)?;
            Some(PullIssue {
                number,
                title: Foreign(issue.title.clone()),
                open: solved.is_none(),
                address: String::new(),
            })
        });
        let same_work = pull.issue.zip(solved).map(|(issue, other)| PullForSame {
            issue,
            number: other.number,
            title: Foreign(other.title.clone()),
            by: user(&other.by),
            merged: true,
            at_ms: self.real(other.merged),
            address: String::new(),
        });
        let review = pull.last_word.as_ref().zip(it.reviewed_ms);
        let review = review.map(|(word, at_ms)| PullReview {
            by: user(&word.by),
            verdict: PullVerdict::Commented,
            words: Foreign(word.text.clone()),
            at_ms,
            earlier: false,
        });
        Some(PullRequest {
            number: it.number,
            title: Foreign(pull.title.clone()),
            by: user("you"),
            agent: self.way(&it.by).pop(),
            what: Some(Said(pull.what.clone())),
            says: says.map(Said),
            pictures: self.pictures(pull),
            about: Foreign(details.about.clone()),
            branch: Foreign(details.branch.clone()),
            into: Foreign("main".into()),
            head: details.head.clone(),
            opened_ms: it.opened_ms,
            changed_ms: it.changed_ms,
            draft: false,
            address: String::new(),
            standing: self.how_it_stands(it, pull),
            merging: match it.stands {
                Stands::Conflict => PullMerging::Conflicts,
                Stands::Ready | Stands::Solved => PullMerging::Clean,
                Stands::Checking | Stands::Failed | Stands::InReview => PullMerging::Blocked,
            },
            conflicts: conflict.map(|it| self.clash(it)).into_iter().collect(),
            checks: self.checks(it, pull),
            waits_for: review.iter().map(|it| it.by.name.clone()).collect(),
            reviews: review.into_iter().collect(),
            unanswered: Vec::new(),
            size: PullSize {
                commits: details.commits,
                files: pull.size.files,
                added: pull.size.added,
                removed: pull.size.removed,
            },
            issues: issue.into_iter().collect(),
            same_work: same_work.into_iter().collect(),
            shortened: false,
        })
    }

    fn how_it_stands(&self, it: &Open, pull: &Pull) -> PullStanding {
        let agent = self.actor(&it.by).map(|agent| &agent.run);
        let at_work = agent.filter(|run| active(run.state));
        if let Some((back, run)) = it.sent_back.as_ref().zip(at_work) {
            return PullStanding {
                line: format!("{} is at it again.", run.name),
                turn: PullTurn::Agent,
                since_ms: Some(back.at_ms),
            };
        }
        let mut since_ms = it.since_ms;
        let (turn, line) = match it.stands {
            Stands::Checking => (PullTurn::Checks, "The checks are running.".into()),
            Stands::Failed if at_work.is_some() => (PullTurn::Agent, pull.line.clone()),
            Stands::Failed => {
                since_ms = since_ms.max(agent.map_or(since_ms, |run| run.since_ms));
                // The rest says that its agent repairs it.
                let failed = pull.line.split_inclusive(". ").next();
                (PullTurn::Yours, failed.unwrap_or_default().trim().into())
            }
            Stands::InReview => {
                let word = pull.last_word.as_ref();
                let line = match word.filter(|_| it.reviewed_ms.is_some()) {
                    Some(word) if it.answered => {
                        format!("Waits for a review. You have answered {}.", word.by)
                    }
                    Some(_) => pull.line.clone(),
                    None => "Waits for a review.".into(),
                };
                (PullTurn::Others, line)
            }
            Stands::Ready | Stands::Solved | Stands::Conflict => {
                (PullTurn::Yours, pull.line.clone())
            }
        };
        PullStanding {
            line,
            turn,
            since_ms: Some(since_ms),
        }
    }

    fn clash(&self, conflict: &Conflict) -> PullConflict {
        let other = &conflict.with;
        PullConflict {
            with: Some(PullMerged {
                number: other.number,
                title: Foreign(other.title.clone()),
                by: user(&other.by),
                at_ms: self.real(other.merged),
                address: String::new(),
            }),
            files: vec![PullClash {
                path: Foreign(conflict.file.clone()),
                places: Some(conflict.places),
            }],
        }
    }

    fn checks(&self, it: &Open, pull: &Pull) -> Vec<PullCheck> {
        let own = self.story.pulls.project(&it.project);
        let groups = own.into_iter().flat_map(|own| &own.checks);
        let checks = groups.flat_map(|group| group.names.iter().map(move |name| (group, name)));
        let failed = pull.checks.as_ref();
        let failed = failed.filter(|_| it.stands == Stands::Failed);
        let checks = checks.map(|(group, name)| {
            let failed = failed.filter(|failed| failed.name.as_ref() == Some(name));
            PullCheck {
                name: Foreign(name.clone()),
                group: group.group.clone().map(Foreign),
                state: match failed {
                    Some(_) => PullCheckState::Failed,
                    None if it.stands == Stands::Checking => PullCheckState::Running,
                    None => PullCheckState::Passed,
                },
                required: Some(true),
                at_ms: Some(it.checked_ms),
                says: failed.and_then(|failed| failed.says.clone().map(Foreign)),
                address: None,
            }
        });
        let mut checks: Vec<_> = checks.collect();
        checks.sort_by_key(|check| check.state != PullCheckState::Failed);
        checks
    }

    /// What it changes to look at, as far as its agent has made pictures of it.
    fn pictures(&self, pull: &Pull) -> Vec<PullPicture> {
        let picture = pull.picture.as_ref();
        let picture = picture.and_then(|id| self.story.picture(id));
        let picture = picture.and_then(|picture| {
            let shot = |id: &str| {
                self.made(id).map(|made| PullShot {
                    made_id: made.made_id.clone(),
                    width: picture.width,
                    height: picture.height,
                    at_ms: made.at_ms,
                })
            };
            let before = picture.before.as_ref();
            Some(PullPicture {
                after: Some(shot(&picture.id)?),
                before: before.and_then(|before| shot(&before.id)),
            })
        });
        picture.into_iter().collect()
    }

    /// Whoever only waits for a place comes first.
    fn next(&self, project: &str) -> Vec<PullWaiting> {
        let rooms = self.rooms();
        let here = self.pulls.waiting.iter().filter(|it| it.project == project);
        let next = here.filter_map(|it| {
            let pull = self.story.pull(it.number)?;
            let at_work = self.is_at_work(&it.by);
            let mut rooms = rooms.iter();
            let has_room = rooms.any(|(number, from)| *number == it.number && from.is_some());
            Some(PullWaiting {
                run: self.way(&it.by).pop()?,
                title: Said(pull.title.clone()),
                what: Some(Said(pull.what.clone())),
                pictures: self.pictures(pull),
                line: match (at_work, it.ready) {
                    (true, true) if has_room => "Every check passed. It goes in next.".into(),
                    (true, _) => it.line.clone(),
                    (false, true) => "It is finished, but you stopped its agent.".into(),
                    (false, false) => "You stopped its agent.".into(),
                },
                ready: it.ready && at_work,
                since_ms: Some(it.since_ms),
            })
        });
        let mut next: Vec<_> = next.collect();
        next.sort_by_key(|next| !next.ready);
        next
    }

    fn real(&self, written: Time) -> i64 {
        let clock = &self.story.clock;
        clock.real(clock.moment.when(written).unwrap_or(written))
    }
}

fn user(name: &str) -> GitHubUser {
    GitHubUser {
        name: Foreign(name.into()),
        program: false,
    }
}

/// How many places are taken, and what could be done about it.
fn line(list: &PullRequests) -> String {
    let taken = list.places.taken;
    let Some(most) = list.places.most else {
        let open = match taken {
            0 => return "Nothing is open.".into(),
            1 => "One is open.".into(),
            many => format!("{many} are open."),
        };
        let is_ready = |pull: &&PullRequest| {
            pull.standing.turn == PullTurn::Yours && pull.merging == PullMerging::Clean
        };
        return match list.mine.iter().find(is_ready) {
            Some(pull) => format!("{open} {} is ready.", pull.number),
            None => open,
        };
    };
    let is = if taken == 1 { "is" } else { "are" };
    let places = format!("{taken} of {most} places {is} taken.");
    let next = list.next.iter().find(|next| next.ready);
    let next = next.map(|next| &next.run.name);
    let is_solved = |pull: &&PullRequest| pull.same_work.iter().any(|other| other.merged);
    let solved = list.mine.iter().find(is_solved).map(|pull| pull.number);
    match (next, solved) {
        (Some(name), Some(number)) if taken >= most => {
            format!("{places} Close {number} and {name}'s fix can go in.")
        }
        (Some(name), None) if taken >= most => {
            format!("{places} {name} is finished and waits for one.")
        }
        (Some(name), _) => format!("{places} {name} is next."),
        (None, Some(number)) => format!("{places} {number} isn't needed any more."),
        (None, None) => places,
    }
}

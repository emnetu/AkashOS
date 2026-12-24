//! Made-up pull requests for the tests of this folder.

use akash_proto::{
    Foreign, GitHubUser, MergeWay, NamedRun, ProjectId, PullCheck, PullCheckState, PullForSame,
    PullMerging, PullPlaces, PullRequest, PullRequests, PullReview, PullSize, PullStanding,
    PullTurn, PullVerdict, RunId,
};

/// Finished, and nothing speaks against it.
pub fn pull(number: u64) -> PullRequest {
    let text = |text: &str| Foreign(text.to_owned());
    PullRequest {
        number,
        title: text("The boat leaves a wake"),
        by: user("harbour"),
        agent: Some(NamedRun {
            run_id: RunId(format!("run-{number}")),
            name: "Dunlin".into(),
            task: "The boat leaves a wake".into(),
        }),
        what: None,
        says: None,
        pictures: Vec::new(),
        about: text("The water closes behind the boat. It takes four seconds."),
        branch: text("wake"),
        into: text("main"),
        head: "a1".into(),
        opened_ms: 0,
        changed_ms: 0,
        draft: false,
        address: "https://github.com/harbour/boat/pull/1".into(),
        standing: PullStanding {
            line: "Ready. All 2 checks passed.".into(),
            turn: PullTurn::Yours,
            since_ms: None,
        },
        merging: PullMerging::Clean,
        checks: checks(&[PullCheckState::Passed, PullCheckState::Passed]),
        reviews: Vec::new(),
        waits_for: Vec::new(),
        unanswered: Vec::new(),
        size: PullSize {
            commits: 3,
            files: 3,
            added: 118,
            removed: 9,
        },
        issues: Vec::new(),
        same_work: Vec::new(),
        shortened: false,
    }
}

pub fn user(name: &str) -> GitHubUser {
    GitHubUser {
        name: Foreign(name.to_owned()),
        program: false,
    }
}

pub fn checks(states: &[PullCheckState]) -> Vec<PullCheck> {
    let one = |(at, state): (usize, &PullCheckState)| PullCheck {
        name: Foreign(format!("test {}", at + 1)),
        group: None,
        state: *state,
        required: None,
        at_ms: None,
        address: None,
    };
    states.iter().enumerate().map(one).collect()
}

pub fn review(by: &str, verdict: PullVerdict, words: &str) -> PullReview {
    PullReview {
        by: user(by),
        verdict,
        words: Foreign(words.to_owned()),
        at_ms: 0,
        earlier: false,
    }
}

/// Somebody else's for the same issue, merged.
pub fn went_in(number: u64) -> PullForSame {
    PullForSame {
        issue: 1140,
        number,
        title: Foreign("Wrap long names in every list".into()),
        by: user("bastian"),
        merged: true,
        at_ms: 0,
        address: "https://github.com/harbour/boat/pull/2".into(),
    }
}

/// All of them the person's own, in a repository where they may merge.
pub fn list(numbers: &[u64]) -> PullRequests {
    PullRequests {
        project_id: ProjectId("boat".into()),
        version: 1,
        line: String::new(),
        repository: None,
        account: None,
        as_of_ms: Some(0),
        looking: false,
        trouble: None,
        places: PullPlaces {
            taken: numbers.len() as u32,
            most: None,
        },
        merges: vec![MergeWay::Squash],
        mine: numbers.iter().map(|number| pull(*number)).collect(),
        to_review: Vec::new(),
        left_out: 0,
    }
}

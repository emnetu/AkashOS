//! What somebody can do about a pull request, the likeliest first, and what each of it does.
//! What isn't possible yet stays visible and says what it waits for. What isn't theirs to
//! decide isn't there.

use akash_proto::{
    MergeWay, PullCheckState as Check, PullMerging, PullPlaces, PullRequest, PullTurn,
};

use super::{
    rows::{Did, Done, Row},
    says::{Part, number, own},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Does {
    Merge(MergeWay),
    /// Words for the agent that made it. Nothing appears on GitHub.
    SendBack,
    Close,
    /// Words that everybody at GitHub can read.
    Answer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Act {
    pub does: Does,
    pub label: String,
    /// What it does and who will read it, or what it waits for.
    pub says: Vec<Part>,
    /// It can't be done now, whatever the service can.
    pub waits: bool,
}

/// Nothing speaks against merging it, and the person may.
pub fn can_go_in(pull: &PullRequest, ways: &[MergeWay]) -> bool {
    !ways.is_empty() && stops(pull).is_none() && pull.standing.turn == PullTurn::Yours
}

/// All there is to press for this one. Empty as soon as it was decided.
pub fn acts(row: &Row, ways: &[MergeWay], places: &PullPlaces, did: Option<&Did>) -> Vec<Act> {
    let pull = &row.pull;
    let answered = did.is_some_and(|did| did.what == Done::Answered);
    if row.is_gone || (did.is_some() && !answered) {
        return Vec::new();
    }
    let merge = ways.first().map(|way| merge(pull, *way));
    let back = pull.agent.as_ref().map(|agent| send_back(&agent.name));
    let close = row.is_mine.then(|| close(pull, places));
    let is_split = pull.merging == PullMerging::Conflicts;
    let is_solved = pull.same_work.iter().any(|other| other.merged);
    if is_solved && !is_split && close.is_some() {
        // Somebody else's went in, and there is nothing left to repair in this one.
        return close.into_iter().collect();
    }
    if is_split {
        return [back, merge, close].into_iter().flatten().collect();
    }
    // Whoever looks at it is waited for, not its agent.
    let is_looked_at = pull.standing.turn == PullTurn::Others && merge.is_none();
    let answer = (is_looked_at || back.is_none()).then(|| answer(pull));
    let back = back.filter(|_| !is_looked_at);
    [merge, back, answer, close].into_iter().flatten().collect()
}

fn merge(pull: &PullRequest, way: MergeWay) -> Act {
    let stops = stops(pull);
    Act {
        does: Does::Merge(way),
        label: format!("Merge {}", pull.number),
        waits: stops.is_some(),
        says: stops.unwrap_or_else(|| {
            let into = Part::Branch(pull.into.0.clone());
            let count = pull.size.commits;
            let (does, how) = match way {
                MergeWay::Squash => ("Adds it to ".to_owned(), " as one commit."),
                _ if count < 2 => ("Adds its commit to ".to_owned(), "."),
                MergeWay::Rebase => (format!("Adds its {count} commits one by one to "), "."),
                MergeWay::Commit => (format!("Adds its {count} commits to "), "."),
            };
            let back = "A second pull request can take it back.";
            vec![own(does), into, own(format!("{how} {back}"))]
        }),
    }
}

/// What a merge waits for.
fn stops(pull: &PullRequest) -> Option<Vec<Part>> {
    let is_through = |state| matches!(state, Check::Passed | Check::Skipped);
    let mut waits = pull.checks.iter().filter(|check| !is_through(check.state));
    let says = match pull.merging {
        _ if pull.draft => "Once it isn't a draft any more.",
        PullMerging::Conflicts => "Once nothing conflicts any more.",
        PullMerging::Behind => {
            let into = Part::Branch(pull.into.0.clone());
            return Some(vec![own("Once it has caught up with "), into, own(".")]);
        }
        _ if waits.any(|check| check.required != Some(false)) => "Once all checks have passed.",
        PullMerging::Blocked => "Once the rules of the repository are met.",
        PullMerging::Unknown => "Once GitHub has looked for conflicts.",
        PullMerging::Clean => return None,
    };
    Some(vec![own(says)])
}

fn send_back(agent: &str) -> Act {
    Act {
        does: Does::SendBack,
        label: "Send it back".to_owned(),
        says: vec![
            own("Only "),
            Part::Name(agent.to_owned()),
            own(" reads it, nothing appears on GitHub."),
        ],
        waits: false,
    }
}

fn answer(pull: &PullRequest) -> Act {
    let reviewer = pull.reviews.first().map(|review| &review.by.name);
    let reader = reviewer.or(pull.waits_for.first());
    let says = match reader {
        Some(reader) => vec![
            own("Under your name. "),
            Part::Name(reader.0.clone()),
            own(" and everybody else can read it."),
        ],
        None => vec![own("Under your name. Everybody there can read it.")],
    };
    Act {
        does: Does::Answer,
        label: "Answer on GitHub".to_owned(),
        says,
        waits: false,
    }
}

/// A draft takes no place, so closing one frees none.
fn close(pull: &PullRequest, places: &PullPlaces) -> Act {
    let freed = match places.most.filter(|_| !pull.draft) {
        Some(1) => " That frees your only place.".to_owned(),
        Some(most) => format!(" That frees one of your {} places.", number(most as usize)),
        None => String::new(),
    };
    Act {
        does: Does::Close,
        label: format!("Close {}", pull.number),
        says: vec![own(format!("Without merging.{freed}"))],
        waits: false,
    }
}

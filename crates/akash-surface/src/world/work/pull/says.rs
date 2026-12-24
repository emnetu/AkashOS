//! What the list of a project's pull requests says, and each row in it. Every sentence is
//! AkashOS's own. A name from GitHub is a [`Part`] of its own and never inside one.

use akash_proto::{MergeWay, PullMerging, PullRequest, PullRequests, PullTurn, PullWaiting};

use super::{
    super::back,
    acts::{can_go_in, reader},
    rows::{Did, Done, Row},
    words,
};
use crate::{
    canvas::cards::format::{Clock, capital, each, first},
    world::icon::Icon,
};

/// A piece of a sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Part {
    Own(String),
    /// Somebody else's words: what a person or a check is called.
    Name(String),
    /// The same, but a branch, a path or what a program wrote.
    Code(String),
}

/// One row, word for word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    /// What its button is called. A title from GitHub never is.
    pub name: String,
    pub sign: Icon,
    pub number: Option<u64>,
    pub title: String,
    pub line: String,
    pub maker: String,
    /// When it was opened. Empty while nobody on GitHub can see it.
    pub at: String,
}

impl Told {
    /// There is something that only the person can do.
    pub fn needs_them(&self) -> bool {
        self.sign == Icon::Flag
    }
}

pub fn own(says: impl Into<String>) -> Part {
    Part::Own(says.into())
}

/// Small numbers are words.
pub fn number(count: usize) -> String {
    const WORDS: [&str; 11] = [
        "none", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    let word = WORDS.get(count).map(|word| (*word).to_owned());
    word.unwrap_or_else(|| count.to_string())
}

/// "All three places are taken.", or, as soon as there is room, who is next. Where nobody said
/// how many places there are, it says how many are open.
pub fn title(list: &PullRequests) -> String {
    let taken = list.places.taken as usize;
    let most = list.places.most.map_or(0, |most| most as usize);
    let title = match (taken, most) {
        (_, 0) => return open(list),
        (0, 1) => "The only place is free.".to_owned(),
        (_, 1) => "The only place is taken.".to_owned(),
        (0, 2) => "Both places are free.".to_owned(),
        (2.., 2) => "Both places are taken.".to_owned(),
        (0, most) => format!("All {} places are free.", number(most)),
        (taken, most) if taken >= most => format!("All {} places are taken.", number(most)),
        (taken, most) => {
            let are = if taken == 1 { "is" } else { "are" };
            let taken = capital(&number(taken));
            format!("{taken} of {} places {are} taken.", number(most))
        }
    };
    match list.next.iter().find(|next| next.ready) {
        Some(next) if taken < most => format!("{title} {} is next.", next.run.name),
        _ => title,
    }
}

fn open(list: &PullRequests) -> String {
    let open = list.mine.len() + list.to_review.len() + list.left_out as usize;
    let ready = |pull: &&PullRequest| can_go_in(pull, &list.merges);
    let ready = list.mine.iter().filter(ready).count();
    match (open, ready) {
        (1, 0) => "One is open.".to_owned(),
        (1, _) => "One is open. It can go in.".to_owned(),
        (_, 0) => format!("{} are open.", capital(&number(open))),
        _ => {
            let (open, ready) = (capital(&number(open)), capital(&number(ready)));
            format!("{open} are open. {ready} can go in.")
        }
    }
}

/// Where all of this comes from, and how old it is.
pub fn source(list: &PullRequests, is_sample: bool, clock: &Clock) -> String {
    match list.as_of_ms {
        _ if is_sample => "Pull requests of the sample day. None is real.".to_owned(),
        Some(ms) => format!("Pull requests {}", at(ms, clock)),
        None => "Pull requests".to_owned(),
    }
}

/// What stands above those that nobody on GitHub can see yet.
pub fn waiting(list: &PullRequests) -> &'static str {
    match list.places.most {
        Some(_) => "Waiting for a place",
        None => "Not on GitHub yet",
    }
}

/// "at 15:18", "yesterday" or "on Friday".
fn at(ms: i64, clock: &Clock) -> String {
    match clock.days_away(ms) {
        0 => format!("at {}", clock.exact(ms)),
        -1 => "yesterday".to_owned(),
        _ => format!("on {}", back::day(ms, clock)),
    }
}

pub fn told(row: &Row, did: Option<&Did>, ways: &[MergeWay], clock: &Clock) -> Told {
    let pull = &row.pull;
    Told {
        name: words::named(pull.number),
        sign: sign(row, did),
        number: Some(pull.number),
        title: pull.title.0.clone(),
        line: line(row, did, can_go_in(pull, ways), clock),
        maker: maker(pull),
        at: words::long_ago(pull.opened_ms, clock),
    }
}

pub fn named_next(next: &PullWaiting) -> String {
    let has = if next.ready {
        "has finished"
    } else {
        "works on"
    };
    format!("What {} {has}", next.run.name)
}

pub fn told_next(next: &PullWaiting, clock: &Clock) -> Told {
    Told {
        name: named_next(next),
        sign: if next.ready { Icon::Clock } else { Icon::Ring },
        number: None,
        title: next.title.0.clone(),
        line: match next.since_ms.filter(|_| next.ready) {
            Some(ms) => format!("Finished {}.", at(ms, clock)),
            None => first(&next.line).0.to_owned(),
        },
        maker: next.run.name.clone(),
        at: String::new(),
    }
}

/// How one stands, in a few words. What somebody did here comes before what GitHub knows.
pub fn line(row: &Row, did: Option<&Did>, ready: bool, clock: &Clock) -> String {
    let standing = &row.pull.standing;
    if let Some(did) = did {
        let at = at(did.at_ms, clock);
        return match did.what {
            Done::Merged => format!("Merged {at}."),
            Done::Closed => format!("Closed {at}, without merging."),
            Done::SentBack => format!("You sent it back {at}."),
            Done::Answered => format!("You answered {at}."),
            Done::Reopened => format!("Open again since {}.", words::when(did.at_ms, clock)),
            Done::TakenBack => "Merged. A second pull request takes it back.".to_owned(),
        };
    }
    let is_split = row.pull.merging == PullMerging::Conflicts;
    match standing.since_ms.map(|ms| words::when(ms, clock)) {
        _ if row.is_gone => "It isn't open any more.".to_owned(),
        // The first sentence says what is wrong, the last one who is at it.
        _ if standing.turn == PullTurn::Agent => {
            each(&standing.line).last().unwrap_or_default().to_owned()
        }
        Some(since) if is_split => format!("Conflict since {since}."),
        Some(since) if ready => format!("Ready since {since}."),
        _ => first(&standing.line).0.to_owned(),
    }
}

fn sign(row: &Row, did: Option<&Did>) -> Icon {
    match (did.map(|did| did.what), row.pull.standing.turn) {
        (Some(Done::Merged | Done::Closed | Done::TakenBack), _) => Icon::Check,
        (Some(Done::SentBack), _) => Icon::Ring,
        (Some(Done::Answered | Done::Reopened), _) => Icon::Clock,
        (None, _) if row.is_gone => Icon::Check,
        (None, PullTurn::Yours) => Icon::Flag,
        (None, PullTurn::Agent | PullTurn::Checks) => Icon::Ring,
        (None, PullTurn::Others) => Icon::Clock,
    }
}

/// What stands where its buttons were, once it was decided.
pub fn decided(pull: &PullRequest, did: &Did) -> Vec<Part> {
    match did.what {
        Done::Merged => vec![own("It's in "), Part::Code(pull.into.0.clone()), own(".")],
        Done::Closed => {
            let back = did.back.iter().map(|back| own(back.says.clone()));
            back.collect()
        }
        Done::Reopened => Vec::new(),
        Done::TakenBack => {
            let says = "The second one comes here when it is ready, and waits for you.";
            vec![own(says)]
        }
        Done::SentBack => {
            let agent = pull.agent.as_ref().map_or("its agent", |agent| &agent.name);
            vec![own(format!("It comes back here when {agent} is done."))]
        }
        Done::Answered => match reader(pull) {
            Some(reader) => vec![Part::Name(reader.0.clone()), own(" is next.")],
            None => vec![own("Everybody there can read it now.")],
        },
    }
}

/// The agent that made it, or who opened it.
pub fn maker(pull: &PullRequest) -> String {
    let agent = pull.agent.as_ref().map(|agent| agent.name.clone());
    agent.unwrap_or_else(|| pull.by.name.0.clone())
}

#[cfg(test)]
mod tests;

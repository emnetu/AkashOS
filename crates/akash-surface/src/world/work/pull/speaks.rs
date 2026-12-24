//! What a decision about a pull request rests on: what it changes, who said something about it,
//! and what speaks for it and against it. A few words each. All of it stands one step closer.

use akash_proto::{
    PullCheckState as Check, PullClash, PullMerging, PullRequest, PullVerdict, PullWaiting,
};

use super::{
    super::spot::quantity,
    says::{Part, maker, own},
    words,
};
use crate::canvas::cards::format::sentences;

/// What speaks for a pull request, and what against it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Speaks {
    For,
    Against,
    /// Nobody knows yet.
    Neither,
}

/// What somebody said about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spoken {
    pub by: String,
    pub at_ms: Option<i64>,
    pub words: String,
}

/// What it changes, in a sentence or two.
pub fn what(pull: &PullRequest) -> String {
    match &pull.what {
        Some(what) => what.0.clone(),
        None => {
            let about = words::plain(&pull.about.0);
            let whole = sentences(&about, 200);
            let begun = if whole.is_empty() {
                words::beginning(&about)
            } else {
                whole
            };
            begun.to_owned()
        }
    }
}

pub fn what_next(next: &PullWaiting) -> String {
    next.what.as_ref().unwrap_or(&next.title).0.clone()
}

/// The newest words about it: from whoever looked at it, or from its own agent.
pub fn spoken(pull: &PullRequest) -> Option<Spoken> {
    let counts = |verdict| verdict != PullVerdict::Dismissed;
    let reviews = pull.reviews.iter().filter(|review| counts(review.verdict));
    let mut reviews = reviews.map(|review| Spoken {
        by: review.by.name.0.clone(),
        at_ms: Some(review.at_ms),
        words: sentences(&words::plain(&review.words.0), 240).to_owned(),
    });
    reviews.find(|review| !review.words.is_empty()).or_else(|| {
        Some(Spoken {
            by: maker(pull),
            at_ms: None,
            words: pull.says.as_ref()?.0.clone(),
        })
    })
}

pub fn facts(pull: &PullRequest) -> Vec<(Speaks, Vec<Part>)> {
    let verdict = pull.reviews.iter().find_map(|review| {
        let speaks = match review.verdict {
            PullVerdict::Approved => Speaks::For,
            PullVerdict::ChangesRequested => Speaks::Against,
            PullVerdict::Commented | PullVerdict::Dismissed => return None,
        };
        let says = own(format!(" {}", words::verdict(review)));
        Some((speaks, vec![Part::Name(review.by.name.0.clone()), says]))
    });
    let draft = pull
        .draft
        .then(|| (Speaks::Against, vec![own("Still a draft")]));
    [Some(checks(pull)), Some(merging(pull)), verdict, draft]
        .into_iter()
        .flatten()
        .collect()
}

fn checks(pull: &PullRequest) -> (Speaks, Vec<Part>) {
    let has = |states: &[Check]| {
        pull.checks
            .iter()
            .any(|check| states.contains(&check.state))
    };
    let mut says = vec![own(words::checks(&pull.checks))];
    let speaks = if has(&[Check::Failed, Check::NeedsApproval, Check::Cancelled]) {
        let mut failed = pull.checks.iter().filter(|one| one.state == Check::Failed);
        if let (Some(failed), None) = (failed.next(), failed.next()) {
            says.extend([own(": "), Part::Name(failed.name.0.clone())]);
            if let Some(result) = &failed.says {
                says.extend([own(". "), Part::Code(result.0.clone())]);
            }
        }
        Speaks::Against
    } else if !has(&[Check::Passed]) || has(&[Check::Running, Check::Waiting, Check::Unknown]) {
        Speaks::Neither
    } else {
        let is_split = pull.merging == PullMerging::Conflicts;
        says.extend(is_split.then(|| own(", before the conflict")));
        Speaks::For
    };
    (speaks, says)
}

fn merging(pull: &PullRequest) -> (Speaks, Vec<Part>) {
    let into = || Part::Code(pull.into.0.clone());
    match pull.merging {
        PullMerging::Clean => (Speaks::For, vec![own("No conflict")]),
        PullMerging::Conflicts => (Speaks::Against, conflict(pull)),
        PullMerging::Behind => {
            let says = vec![own("It has to catch up with "), into()];
            (Speaks::Against, says)
        }
        PullMerging::Blocked => {
            let says = own(words::merging(pull.merging).0);
            (Speaks::Against, vec![says])
        }
        PullMerging::Unknown => {
            let says = own(words::merging(pull.merging).0);
            (Speaks::Neither, vec![says])
        }
    }
}

/// Where it conflicts, as exactly as anybody knows.
fn conflict(pull: &PullRequest) -> Vec<Part> {
    let files: Vec<&PullClash> = pull.conflicts.iter().flat_map(|one| &one.files).collect();
    let mut paths: Vec<&str> = files.iter().map(|file| file.path.0.as_str()).collect();
    paths.sort_unstable();
    paths.dedup();
    let places = match files[..] {
        [one] => one.places,
        _ => None,
    };
    let code = |path: &str| Part::Code(path.to_owned());
    match (&paths[..], places) {
        ([], _) => vec![own("Conflict with "), code(&pull.into.0)],
        ([path], Some(places)) => {
            let places = quantity(places as usize, "place");
            vec![own(format!("Conflict in {places} of ")), code(path)]
        }
        ([path], None) => vec![own("Conflict in "), code(path)],
        (paths, _) => vec![own(format!("Conflict in {} files", paths.len()))],
    }
}

#[cfg(test)]
mod tests {
    use akash_proto::{Foreign, Said};

    use super::super::samples::{checks, conflict, pull, review};
    use super::*;

    #[test]
    fn a_name_from_github_never_stands_inside_a_sentence() {
        let mut one = pull(32);
        one.checks = checks(&[Check::Failed, Check::Passed]);
        let failed = [
            own("1 of 2 checks failed"),
            own(": "),
            Part::Name("test 1".into()),
        ];
        assert_eq!(facts(&one)[0], (Speaks::Against, failed.to_vec()));

        one.checks[0].says = Some(Foreign("house-09.png has 3.4 MB".into()));
        let says = [own(". "), Part::Code("house-09.png has 3.4 MB".into())];
        assert_eq!(facts(&one)[0].1, [&failed[..], &says[..]].concat());
    }

    #[test]
    fn a_conflict_says_where_as_exactly_as_anybody_knows() {
        let mut one = pull(1183);
        one.merging = PullMerging::Conflicts;
        let code = |text: &str| Part::Code(text.into());
        let passed = vec![own("All 2 checks passed"), own(", before the conflict")];
        let split = vec![own("Conflict with "), code("main")];
        assert_eq!(
            facts(&one),
            [(Speaks::For, passed), (Speaks::Against, split)]
        );

        one.conflicts = vec![conflict(1188, Some(2))];
        let said = |one: &PullRequest| facts(one).remove(1).1;
        assert_eq!(
            said(&one),
            [own("Conflict in 2 places of "), code("player/volume.ts")]
        );
        one.conflicts = vec![conflict(1188, Some(2)), conflict(1190, None)];
        assert_eq!(said(&one), [own("Conflict in "), code("player/volume.ts")]);
        one.conflicts[1].files[0].path.0 = "player/dial.ts".into();
        assert_eq!(said(&one), [own("Conflict in 2 files")]);
    }

    #[test]
    fn a_reviewer_speaks_before_the_agent_that_made_it() {
        let mut one = pull(1176);
        assert_eq!(spoken(&one), None);
        one.says = Some(Said("Mine keeps one for all.".into()));
        assert_eq!(spoken(&one).unwrap().by, "Dunlin");
        one.reviews = vec![
            review("Ilya", PullVerdict::Approved, ""),
            review("Odile", PullVerdict::Commented, "Tomorrow."),
        ];
        let said = spoken(&one).unwrap();
        assert_eq!(
            (said.by.as_str(), said.words.as_str()),
            ("Odile", "Tomorrow.")
        );
    }

    #[test]
    fn what_it_changes_is_whole_sentences() {
        let mut one = pull(31);
        assert!(what(&one).starts_with("The water closes behind the boat."));
        one.about.0 = "Short. ".to_owned() + &"long ".repeat(90);
        assert_eq!(what(&one), "Short.");
        one.about.0 = "long ".repeat(90);
        assert!(what(&one).starts_with("long long"));
        one.what = Some(Said("It wakes.".into()));
        assert_eq!(what(&one), "It wakes.");
    }
}

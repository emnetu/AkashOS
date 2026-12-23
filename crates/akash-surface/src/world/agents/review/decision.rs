//! The sentences point into the review, not into a later copy of the project.

use std::collections::{BTreeMap, BTreeSet};

use akash_proto::{BlockStanding, RunApply, RunBlock, RunId, RunReview, RunSentence};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Take {
    Asked,
    All,
    Nothing,
}

pub(super) struct Part {
    pub sentence: Option<RunSentence>,
    pub blocks: Vec<u32>,
}

pub(super) struct Reading {
    pub review: RunReview,
    pub parts: Vec<Part>,
    pub unasked: BTreeSet<u32>,
    pub together: bool,
    pub later: BTreeMap<String, String>,
}

#[derive(Default)]
pub(super) struct Permissions {
    pub allowed: BTreeSet<String>,
    pub shown: BTreeMap<u32, Progress>,
}

#[derive(Clone, Copy)]
pub(super) struct Progress {
    pub through: usize,
    pub left: usize,
}

pub(super) fn omitted(block: &RunBlock) -> usize {
    let yours = match block.standing {
        BlockStanding::ChangedMeanwhile { more, .. } => more,
        _ => 0,
    };
    block.more as usize + yours as usize
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Selection {
    pub request: RunApply,
    pub blocked: Option<String>,
    pub withheld: bool,
    pub first_unshown: Option<u32>,
    pub unshown: usize,
}

impl Selection {
    pub fn ready(&self, replace: bool) -> bool {
        self.blocked.is_none() && self.unshown == 0 && (replace || self.request.replace.is_empty())
    }

    pub fn decision(&self, replace: bool) -> Option<RunApply> {
        self.ready(replace).then(|| self.request.clone())
    }
}

impl Reading {
    pub fn new(id: &RunId, mut review: RunReview) -> Result<Self, String> {
        if review.run_id != *id || review.revision.is_empty() {
            return Err("The service didn’t identify this result. Look again.".into());
        }
        let mut named = vec![false; review.blocks.len()];
        let mut parts = Vec::new();
        if let Some(handed) = review.handed.as_mut() {
            let count = handed.sentences.len();
            for mut sentence in std::mem::take(&mut handed.sentences) {
                if sentence.needs.iter().any(|&at| at as usize >= count) {
                    return Err(
                        "A sentence depends on another that’s missing from this result.".into(),
                    );
                }
                let blocks = std::mem::take(&mut sentence.blocks);
                for &at in &blocks {
                    let Some(here) = named.get_mut(at as usize) else {
                        return Err("A sentence names lines missing from this result.".into());
                    };
                    *here = true;
                }
                parts.push(Part {
                    sentence: Some(sentence),
                    blocks,
                });
            }
            if handed
                .unsaid
                .iter()
                .any(|&at| named.get(at as usize) != Some(&false))
            {
                return Err(
                    "The list of lines without a sentence doesn’t match the result.".into(),
                );
            }
        }
        // A stopped agent may never have handed anything over. Its lines still count.
        for (at, named) in named.into_iter().enumerate() {
            if !named {
                parts.push(Part {
                    sentence: None,
                    blocks: vec![at as u32],
                });
            }
        }
        let asked = |part: &Part| part.sentence.as_ref().is_some_and(|s| s.unasked.is_none());
        let unasked: BTreeSet<u32> = parts
            .iter()
            .filter(|part| !asked(part))
            .flat_map(|part| part.blocks.iter().copied())
            .collect();
        // Apply knows only block numbers. Never complete a requested sentence
        // by silently including an unrequested dependency or shared block.
        let together = parts.iter().filter(|part| asked(part)).any(|part| {
            part.blocks.iter().any(|at| unasked.contains(at))
                || part
                    .sentence
                    .as_ref()
                    .is_some_and(|s| s.needs.iter().any(|&at| !asked(&parts[at as usize])))
        });
        let later = review
            .files
            .iter()
            .filter_map(|file| Some((file.path.clone(), file.runs_later.as_ref()?.why.clone())))
            .collect();
        Ok(Self {
            review,
            parts,
            unasked,
            together,
            later,
        })
    }

    pub fn initial(&self) -> Take {
        if self.together || self.unasked.len() == self.review.blocks.len() {
            Take::Nothing
        } else if self.unasked.is_empty() {
            Take::All
        } else {
            Take::Asked
        }
    }

    pub fn select(&self, take: Take, permissions: &Permissions) -> Selection {
        let mut request = RunApply {
            run_id: self.review.run_id.clone(),
            revision: self.review.revision.clone(),
            blocks: Vec::new(),
            replace: Vec::new(),
            runs_later: Vec::new(),
        };
        let mut blocked = None;
        let mut withheld = false;
        let mut first_unshown = None;
        let mut unshown = 0;
        if take != Take::Nothing {
            for (at, block) in (0..).zip(&self.review.blocks) {
                if take == Take::Asked && self.unasked.contains(&at) {
                    continue;
                }
                // Neither a sentence nor consent to unasked work grants this permission.
                if self.later.contains_key(&block.path) {
                    if !permissions.allowed.contains(&block.path) {
                        withheld = true;
                        continue;
                    }
                    if !request.runs_later.contains(&block.path) {
                        request.runs_later.push(block.path.clone());
                    }
                }
                request.blocks.push(at);
                let missing = permissions
                    .shown
                    .get(&at)
                    .map_or_else(|| omitted(block), |p| p.left);
                if missing > 0 {
                    first_unshown.get_or_insert(at);
                    unshown += missing;
                }
                match &block.standing {
                    BlockStanding::ChangedMeanwhile { .. } => request.replace.push(at),
                    BlockStanding::Blocked { why } => {
                        blocked.get_or_insert_with(|| why.clone());
                    }
                    _ => {}
                }
            }
            if request.blocks.is_empty() {
                blocked = Some("No changes are selected.".into());
            } else if (take == Take::Asked && self.initial() != Take::Asked)
                || (withheld && (self.together || self.incomplete(&request.blocks)))
            {
                blocked = Some("These changes depend on one another. Choose the files they need or put nothing in.".into());
            }
            if self.review.why_not.is_some() {
                blocked.clone_from(&self.review.why_not);
            }
        }
        Selection {
            request,
            blocked,
            withheld,
            first_unshown,
            unshown,
        }
    }

    fn incomplete(&self, blocks: &[u32]) -> bool {
        let chosen = |at: &u32| blocks.binary_search(at).is_ok();
        let missing = |part: &Part| !part.blocks.iter().all(chosen);
        self.parts.iter().any(|part| {
            part.blocks.iter().any(chosen)
                && (missing(part)
                    || part.sentence.as_ref().is_some_and(|sentence| {
                        sentence
                            .needs
                            .iter()
                            .any(|&n| missing(&self.parts[n as usize]))
                    }))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use akash_proto::{RunHandover, Said};

    fn decision(read: &Reading, take: Take, replace: bool) -> Option<RunApply> {
        read.select(take, &Permissions::default()).decision(replace)
    }

    fn result() -> RunReview {
        let block = RunBlock {
            path: "board.rs".into(),
            lines: vec![],
            more: 0,
            added: 1,
            removed: 0,
            standing: BlockStanding::Fits,
        };
        RunReview {
            run_id: RunId("practice".into()),
            revision: "shown".into(),
            why_not: None,
            handed: Some(RunHandover {
                sentences: vec![RunSentence {
                    says: Said("The ticket offers a refund.".into()),
                    was: None,
                    note: None,
                    unasked: None,
                    blocks: vec![2, 0],
                    needs: vec![],
                }],
                unsaid: vec![1],
                not_done: vec![],
                found: vec![],
            }),
            blocks: vec![block; 3],
            files: vec![],
            outdated: vec![],
            wanted: vec![],
        }
    }

    #[test]
    fn sentence_order_never_loses_an_unmentioned_change() {
        let mut review = result();
        let id = review.run_id.clone();
        let read = Reading::new(&id, review.clone()).unwrap();
        assert_eq!(read.parts[0].blocks, [2, 0]);
        assert!(read.parts[1].sentence.is_none());
        assert_eq!(read.parts[1].blocks, [1]);
        assert_eq!(read.initial(), Take::Asked);
        assert_eq!(
            decision(&read, read.initial(), false).unwrap().blocks,
            [0, 2]
        );
        assert_eq!(decision(&read, Take::All, false).unwrap().blocks, [0, 1, 2]);
        review.handed.as_mut().unwrap().sentences[0].blocks.push(9);
        assert!(Reading::new(&id, review.clone()).is_err());
        review.handed = None;
        let stopped = Reading::new(&id, review).unwrap();
        assert_eq!(stopped.parts.len(), 3);
        assert!(stopped.parts.iter().all(|part| part.sentence.is_none()));
        assert_eq!(stopped.initial(), Take::Nothing);
        assert!(decision(&stopped, Take::Asked, false).is_none());
    }

    #[test]
    fn unasked_sentences_stay_out_even_when_they_need_an_asked_sentence() {
        let mut review = result();
        let id = review.run_id.clone();
        let handed = review.handed.as_mut().unwrap();
        let mut extra = handed.sentences[0].clone();
        extra.unasked = Some(Said("I changed this too.".into()));
        extra.blocks = handed.unsaid.split_off(0);
        extra.needs = vec![0];
        handed.sentences.push(extra);
        let read = Reading::new(&id, review.clone()).unwrap();
        assert_eq!(
            decision(&read, read.initial(), false).unwrap().blocks,
            [0, 2]
        );

        review.handed.as_mut().unwrap().sentences[0].needs.push(1);
        let read = Reading::new(&id, review.clone()).unwrap();
        assert_eq!(read.initial(), Take::Nothing);
        assert!(decision(&read, Take::Asked, true).is_none());
        assert_eq!(decision(&read, Take::All, false).unwrap().blocks, [0, 1, 2]);

        let first = &mut review.handed.as_mut().unwrap().sentences[0];
        first.needs.clear();
        first.blocks.push(1);
        let read = Reading::new(&id, review).unwrap();
        assert_eq!(read.initial(), Take::Nothing);
        assert!(decision(&read, Take::Asked, false).is_none());
    }

    #[test]
    fn opting_into_extras_never_grants_a_file_permission_or_splits_a_sentence() {
        let mut review = result();
        let path = "build.rs".to_owned();
        review.blocks[1].path.clone_from(&path);
        let mut read = Reading::new(&review.run_id.clone(), review).unwrap();
        read.later
            .insert(path.clone(), "The build runs this file.".into());
        let mut allowed = Permissions::default();
        allowed.allowed.insert(path.clone());
        assert_eq!(decision(&read, Take::All, false).unwrap().blocks, [0, 2]);
        assert_eq!(read.select(Take::Asked, &allowed).request.blocks, [0, 2]);
        let all = read.select(Take::All, &allowed).request;
        assert_eq!(all.blocks, [0, 1, 2]);
        // The service refuses such a file unless it is named, and only what goes in is.
        assert_eq!(all.runs_later, [path.clone()]);
        let asked = read.select(Take::Asked, &allowed).request;
        assert!(asked.runs_later.is_empty());
        read.review.blocks[2].path = path;
        assert!(decision(&read, Take::All, true).is_none());
        assert!(decision(&read, Take::Asked, true).is_none());
        assert_eq!(
            read.select(Take::Asked, &allowed)
                .decision(false)
                .unwrap()
                .blocks,
            [0, 2]
        );
    }

    #[test]
    fn only_shown_changes_can_replace_project_lines_or_go_in_as_extras() {
        let mut review = result();
        review.blocks[0].more = 30;
        review.blocks[1].more = 12;
        review.blocks[2].standing = BlockStanding::ChangedMeanwhile {
            yours: vec![],
            more: 4,
        };
        let read = Reading::new(&review.run_id.clone(), review).unwrap();
        let mut seen = Permissions::default();
        let first = read.select(Take::Asked, &seen);
        assert_eq!(first.unshown, 34);
        assert!(first.decision(true).is_none());
        seen.shown.insert(
            0,
            Progress {
                through: 30,
                left: 0,
            },
        );
        assert_eq!(read.select(Take::Asked, &seen).first_unshown, Some(2));
        seen.shown.insert(
            2,
            Progress {
                through: 4,
                left: 0,
            },
        );
        assert!(read.select(Take::Asked, &seen).decision(false).is_none());
        assert_eq!(
            read.select(Take::Asked, &seen)
                .decision(true)
                .unwrap()
                .blocks,
            [0, 2]
        );
        let all = read.select(Take::All, &seen);
        assert_eq!(all.unshown, 12);
        assert!(all.decision(true).is_none());
        assert!(
            read.select(Take::Nothing, &seen)
                .decision(false)
                .unwrap()
                .blocks
                .is_empty()
        );
    }

    #[test]
    fn no_checkpoint_allows_nothing_but_not_acceptance() {
        let mut review = result();
        review.why_not = Some("There is no checkpoint.".into());
        let read = Reading::new(&review.run_id.clone(), review).unwrap();
        assert!(decision(&read, Take::Asked, true).is_none());
        assert!(decision(&read, Take::All, true).is_none());
        let none = decision(&read, Take::Nothing, true).unwrap();
        assert_eq!(none.revision, "shown");
        assert!(none.blocks.is_empty() && none.replace.is_empty());
    }

    #[test]
    fn reject_another_runs_review_or_contradictory_evidence() {
        let mut review = result();
        let id = review.run_id.clone();
        assert!(Reading::new(&RunId("another".into()), review.clone()).is_err());
        review.handed.as_mut().unwrap().unsaid.push(2);
        assert!(Reading::new(&id, review.clone()).is_err());
        review.handed = None;
        review.blocks.clear();
        let empty = Reading::new(&id, review.clone()).unwrap();
        assert!(decision(&empty, Take::All, false).is_none());
        review.revision.clear();
        assert!(Reading::new(&id, review).is_err());
    }

    #[test]
    fn replacing_a_project_edit_requires_an_explicit_choice() {
        let mut review = result();
        review.blocks[1].standing = BlockStanding::ChangedMeanwhile {
            yours: vec![],
            more: 0,
        };
        let mut read = Reading::new(&review.run_id.clone(), review).unwrap();
        let asked = decision(&read, Take::Asked, false).unwrap();
        assert_eq!(asked.blocks, [0, 2]);
        assert!(asked.replace.is_empty());
        assert!(decision(&read, Take::All, false).is_none());
        let all = decision(&read, Take::All, true).unwrap();
        assert_eq!(all.replace, [1]);
        assert_eq!(all.blocks, [0, 1, 2]);
        read.review.blocks[0].standing = BlockStanding::Blocked {
            why: "Not text.".into(),
        };
        assert!(decision(&read, Take::All, true).is_none());
        assert!(decision(&read, Take::Asked, true).is_none());
    }
}
